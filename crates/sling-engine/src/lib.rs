//! Async indexing, SQLite WAL persistence, debounced watcher, and immutable snapshot orchestration.

mod store;
mod watcher;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use sling_core::{
    AppDiscoverer, AppEntry, AppId, SearchHit, SlingConfig, SlingResult, StoragePaths,
};
use sling_portable::PortableDiscoverer;
use sling_search::SearchEngine;

pub use sling_search::eval_quick_calc;
pub use store::IndexedApp;
pub use watcher::DirectoryWatcher;

/// Immutable snapshot read lock-free by `sling-ui` on every keystroke.
#[derive(Clone, Debug, Default)]
pub struct IndexSnapshot {
    pub generation: u64,
    pub scan_duration_ms: u64,
    pub entries: Vec<IndexedApp>,
}

/// Thread-safe single source of truth coordinating discovery, SQLite WAL persistence,
/// user overrides, and immutable `Arc<IndexSnapshot>` publication.
pub struct SlingEngine {
    paths: StoragePaths,
    config: RwLock<SlingConfig>,
    store: Mutex<store::Store>,
    search: SearchEngine,
    snapshot: RwLock<Arc<IndexSnapshot>>,
}

impl SlingEngine {
    /// Opens storage paths, initializes SQLite WAL, and immediately loads any cached
    /// snapshot so UI can render frame 1 with zero wait.
    pub fn bootstrap(paths: StoragePaths) -> SlingResult<Self> {
        paths.ensure_dirs()?;
        let config = SlingConfig::load_or_default(&paths.config_file)?;
        if !paths.config_file.exists() {
            let _ = config.save(&paths.config_file);
        }

        let store = store::Store::open(&paths.database_file)?;
        let cached_entries = store.load_indexed_apps()?;
        let initial_gen = u64::from(!cached_entries.is_empty());

        Ok(Self {
            paths,
            config: RwLock::new(config),
            store: Mutex::new(store),
            search: SearchEngine::new(),
            snapshot: RwLock::new(Arc::new(IndexSnapshot {
                generation: initial_gen,
                scan_duration_ms: 0,
                entries: cached_entries,
            })),
        })
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    pub fn config(&self) -> SlingConfig {
        self.config.read().clone()
    }

    /// Lock-free-fast read of the latest published immutable snapshot.
    pub fn snapshot(&self) -> Arc<IndexSnapshot> {
        Arc::clone(&self.snapshot.read())
    }

    /// Directories that should be watched by `DirectoryWatcher` for live updates.
    pub fn watched_portable_dirs(&self) -> Vec<PathBuf> {
        self.config
            .read()
            .portable_roots
            .iter()
            .filter(|r| r.enabled && r.path.is_dir())
            .map(|r| r.path.clone())
            .collect()
    }

    /// Starts a debounced (`300ms`) filesystem watcher across portable roots and extra system dirs.
    pub fn start_watcher(
        &self,
        extra_dirs: Vec<PathBuf>,
        on_change: impl Fn() + Send + 'static,
    ) -> SlingResult<DirectoryWatcher> {
        let mut dirs = self.watched_portable_dirs();
        dirs.extend(extra_dirs);
        DirectoryWatcher::start(dirs, Duration::from_millis(300), on_change)
    }

    /// Runs portable + platform discoverers, persists discovered records without overwriting
    /// user overrides, and publishes a new immutable `Arc<IndexSnapshot>`.
    pub fn refresh_from(
        &self,
        extra_discoverers: &[&dyn AppDiscoverer],
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let started = Instant::now();
        let cfg = self.config.read().clone();
        let portable = PortableDiscoverer::new(
            cfg.portable_roots,
            cfg.ignored_dirs,
            cfg.ignored_file_patterns,
        );

        let mut discovered = portable.discover()?;
        for discoverer in extra_discoverers {
            discovered.extend(discoverer.discover()?);
        }

        let merged = {
            let mut store = self.store.lock();
            store.replace_discovered(&discovered)?;
            store.load_indexed_apps()?
        };

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let next = self.publish(merged, elapsed_ms);
        Ok(next)
    }

    pub fn toggle_pin(&self, app_id: &AppId) -> SlingResult<(bool, Arc<IndexSnapshot>)> {
        let (pinned, merged) = {
            let store = self.store.lock();
            let pinned = store.toggle_pin(app_id)?;
            let merged = store.load_indexed_apps()?;
            (pinned, merged)
        };
        let snap = self.publish(merged, 0);
        Ok((pinned, snap))
    }

    pub fn set_hidden(&self, app_id: &AppId, hidden: bool) -> SlingResult<Arc<IndexSnapshot>> {
        let merged = {
            let store = self.store.lock();
            store.set_hidden(app_id, hidden)?;
            store.load_indexed_apps()?
        };
        Ok(self.publish(merged, 0))
    }

    pub fn record_launch(
        &self,
        app_id: &AppId,
        query: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let merged = {
            let store = self.store.lock();
            store.record_launch(app_id, query)?;
            store.load_indexed_apps()?
        };
        Ok(self.publish(merged, 0))
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let snap = self.snapshot();
        let visible: Vec<AppEntry> = snap
            .entries
            .iter()
            .filter(|item| !item.hidden)
            .map(|item| item.entry.clone())
            .collect();
        self.search.search(&visible, query)
    }

    fn publish(&self, entries: Vec<IndexedApp>, scan_duration_ms: u64) -> Arc<IndexSnapshot> {
        let mut guard = self.snapshot.write();
        let next = Arc::new(IndexSnapshot {
            generation: guard.generation + 1,
            scan_duration_ms,
            entries,
        });
        *guard = Arc::clone(&next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sling_core::{SourceKind, StorageMode};

    struct MockDiscoverer;
    impl AppDiscoverer for MockDiscoverer {
        fn source_name(&self) -> &'static str {
            "mock"
        }

        fn discover(&self) -> SlingResult<Vec<AppEntry>> {
            Ok(vec![AppEntry {
                id: AppId::portable("root1", "Everything/Everything64.exe"),
                source: SourceKind::Portable,
                name: "Everything Portable".into(),
                subtitle: r"D:\Portable\Everything\Everything64.exe".into(),
                description: "Fast NTFS search".into(),
                target_path: PathBuf::from(r"D:\Portable\Everything\Everything64.exe"),
                working_dir: PathBuf::from(r"D:\Portable\Everything"),
                version: Some("1.5".into()),
                aliases: vec!["ev".into()],
                category: Some("Tools".into()),
                tags: vec!["search".into()],
                icon_key: None,
                score: None,
                usb_relative: true,
            }])
        }
    }

    #[test]
    fn engine_persists_snapshot_and_reloads_cache_on_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        let paths = StoragePaths::from_root(StorageMode::Portable, data_dir.clone());

        let engine = SlingEngine::bootstrap(paths.clone()).unwrap();
        assert_eq!(engine.snapshot().entries.len(), 0);

        let snap = engine.refresh_from(&[&MockDiscoverer]).unwrap();
        assert_eq!(snap.entries.len(), 1);
        let id = snap.entries[0].entry.id.clone();

        let (pinned, _) = engine.toggle_pin(&id).unwrap();
        assert!(pinned);
        engine.record_launch(&id, Some("ev")).unwrap();

        let hits = engine.search("ev");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].app_id, id);

        // Simulate app restart: second bootstrap loads cached SQLite snapshot immediately!
        let restarted = SlingEngine::bootstrap(paths).unwrap();
        let cached = restarted.snapshot();
        assert_eq!(cached.entries.len(), 1);
        assert!(cached.entries[0].pinned);
        assert_eq!(cached.entries[0].launch_count, 1);
    }
}

//! Async indexing, SQLite WAL persistence, icon cache pipeline, debounced watcher, and immutable snapshot orchestration.

mod icons;
mod store;
mod watcher;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use sling_core::{
    AppDiscoverer, AppEntry, AppId, IconExtractor, SearchHit, SlingConfig, SlingResult,
    StoragePaths,
};
use sling_portable::PortableDiscoverer;
use sling_search::{QueryMemoryMap, SearchDocument, SearchEngine};

pub use icons::{IconCache, compute_icon_key};
pub use sling_search::eval_quick_calc;
pub use store::IndexedApp;
pub use watcher::DirectoryWatcher;

/// Immutable snapshot read lock-free by `sling-ui` on every keystroke.
///
/// Pre-builds `search_docs` (including Chinese Pinyin & Frecency fields) and carries
/// `query_memory` so every keystroke executes purely in memory in < 2ms.
#[derive(Clone, Debug, Default)]
pub struct IndexSnapshot {
    pub generation: u64,
    pub scan_duration_ms: u64,
    pub entries: Vec<IndexedApp>,
    pub search_docs: Vec<SearchDocument>,
    pub query_memory: QueryMemoryMap,
}

impl IndexSnapshot {
    fn from_data(
        generation: u64,
        scan_duration_ms: u64,
        entries: Vec<IndexedApp>,
        query_memory: QueryMemoryMap,
    ) -> Self {
        let search_docs = entries
            .iter()
            .filter(|item| !item.hidden)
            .map(|item| {
                SearchDocument::from_entry(
                    &item.entry,
                    item.display_name().to_string(),
                    &item.custom_aliases,
                    item.pinned,
                    item.launch_count,
                    item.last_launched_at,
                )
            })
            .collect();

        Self {
            generation,
            scan_duration_ms,
            entries,
            search_docs,
            query_memory,
        }
    }
}

/// Thread-safe single source of truth coordinating discovery, SQLite WAL persistence,
/// user overrides, async icon caching, and immutable `Arc<IndexSnapshot>` publication.
pub struct SlingEngine {
    paths: StoragePaths,
    config: RwLock<SlingConfig>,
    store: Mutex<store::Store>,
    icons: IconCache,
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
        let query_memory = store.load_query_memory()?;
        let initial_gen = u64::from(!cached_entries.is_empty());
        let icons = IconCache::new(paths.icon_cache_dir.clone());
        let initial_snapshot = Arc::new(IndexSnapshot::from_data(
            initial_gen,
            0,
            cached_entries,
            query_memory,
        ));

        Ok(Self {
            paths,
            config: RwLock::new(config),
            store: Mutex::new(store),
            icons,
            search: SearchEngine::new(),
            snapshot: RwLock::new(initial_snapshot),
        })
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    pub fn config(&self) -> SlingConfig {
        self.config.read().clone()
    }

    pub fn icons(&self) -> &IconCache {
        &self.icons
    }

    /// Fast cache-only PNG icon lookup for UI rendering (never blocks on extraction).
    pub fn cached_icon_path(&self, entry: &AppEntry) -> Option<PathBuf> {
        let key = entry
            .icon_key
            .clone()
            .unwrap_or_else(|| compute_icon_key(&entry.target_path));
        self.icons.cached_path(&key)
    }

    /// Background helper that extracts and writes the entry's PNG icon into disk cache.
    pub fn ensure_icon_cached(
        &self,
        entry: &AppEntry,
        extractor: &dyn IconExtractor,
    ) -> SlingResult<Option<PathBuf>> {
        let key = entry
            .icon_key
            .clone()
            .unwrap_or_else(|| compute_icon_key(&entry.target_path));
        self.icons
            .ensure_cached(&entry.target_path, &key, extractor)
    }

    /// Lock-free-fast read of the latest published immutable snapshot.
    pub fn snapshot(&self) -> Arc<IndexSnapshot> {
        Arc::clone(&self.snapshot.read())
    }

    pub fn watched_portable_dirs(&self) -> Vec<PathBuf> {
        self.config
            .read()
            .portable_roots
            .iter()
            .filter(|r| r.enabled && r.path.is_dir())
            .map(|r| r.path.clone())
            .collect()
    }

    pub fn start_watcher(
        &self,
        extra_dirs: Vec<PathBuf>,
        on_change: impl Fn() + Send + 'static,
    ) -> SlingResult<DirectoryWatcher> {
        let mut dirs = self.watched_portable_dirs();
        dirs.extend(extra_dirs);
        DirectoryWatcher::start(dirs, Duration::from_millis(300), on_change)
    }

    /// Runs portable + platform discoverers, attaches content-addressed `IconKey`s,
    /// persists discovered apps without overwriting user overrides, and publishes a new snapshot.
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
        for entry in &mut discovered {
            if entry.icon_key.is_none() {
                entry.icon_key = Some(compute_icon_key(&entry.target_path));
            }
        }

        let (merged, query_memory) = {
            let mut store = self.store.lock();
            store.replace_discovered(&discovered)?;
            (store.load_indexed_apps()?, store.load_query_memory()?)
        };

        let elapsed_ms = started.elapsed().as_millis() as u64;
        Ok(self.publish(merged, query_memory, elapsed_ms))
    }

    pub fn toggle_pin(&self, app_id: &AppId) -> SlingResult<(bool, Arc<IndexSnapshot>)> {
        let (pinned, merged, mem) = {
            let store = self.store.lock();
            let pinned = store.toggle_pin(app_id)?;
            (
                pinned,
                store.load_indexed_apps()?,
                store.load_query_memory()?,
            )
        };
        let snap = self.publish(merged, mem, 0);
        Ok((pinned, snap))
    }

    pub fn set_hidden(&self, app_id: &AppId, hidden: bool) -> SlingResult<Arc<IndexSnapshot>> {
        let (merged, mem) = {
            let store = self.store.lock();
            store.set_hidden(app_id, hidden)?;
            (store.load_indexed_apps()?, store.load_query_memory()?)
        };
        Ok(self.publish(merged, mem, 0))
    }

    pub fn update_alias_and_category(
        &self,
        app_id: &AppId,
        aliases: &[String],
        category: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let (merged, mem) = {
            let store = self.store.lock();
            store.update_alias_and_category(app_id, aliases, category)?;
            (store.load_indexed_apps()?, store.load_query_memory()?)
        };
        Ok(self.publish(merged, mem, 0))
    }

    pub fn record_launch(
        &self,
        app_id: &AppId,
        query: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let (merged, mem) = {
            let store = self.store.lock();
            store.record_launch(app_id, query)?;
            (store.load_indexed_apps()?, store.load_query_memory()?)
        };
        Ok(self.publish(merged, mem, 0))
    }

    /// Pure in-memory `nucleo` + Pinyin + Frecency + query-memory search over a snapshot.
    pub fn search_in_snapshot(&self, snapshot: &IndexSnapshot, query: &str) -> Vec<SearchHit> {
        self.search
            .search_docs(&snapshot.search_docs, query, Some(&snapshot.query_memory))
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let snap = self.snapshot();
        self.search_in_snapshot(&snap, query)
    }

    fn publish(
        &self,
        entries: Vec<IndexedApp>,
        query_memory: QueryMemoryMap,
        scan_duration_ms: u64,
    ) -> Arc<IndexSnapshot> {
        let mut guard = self.snapshot.write();
        let next = Arc::new(IndexSnapshot::from_data(
            guard.generation + 1,
            scan_duration_ms,
            entries,
            query_memory,
        ));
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
            Ok(vec![
                AppEntry {
                    id: AppId::portable("root1", "CloudMusic/cloudmusic.exe"),
                    source: SourceKind::Portable,
                    name: "网易云音乐".into(),
                    subtitle: r"D:\Portable\CloudMusic\cloudmusic.exe".into(),
                    description: "Music player".into(),
                    target_path: PathBuf::from(r"D:\Portable\CloudMusic\cloudmusic.exe"),
                    working_dir: PathBuf::from(r"D:\Portable\CloudMusic"),
                    version: Some("3.1".into()),
                    aliases: vec![],
                    category: Some("Media".into()),
                    tags: vec!["music".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: true,
                },
                AppEntry {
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
                },
            ])
        }
    }

    #[test]
    fn engine_supports_pinyin_overrides_and_query_memory_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));

        let engine = SlingEngine::bootstrap(paths.clone()).unwrap();
        let snap = engine.refresh_from(&[&MockDiscoverer]).unwrap();
        assert_eq!(snap.entries.len(), 2);

        // Pinyin search hits Chinese app with zero manual aliases!
        let py_hits = engine.search("wyyyy");
        assert_eq!(py_hits.len(), 1);
        assert_eq!(
            py_hits[0].app_id.as_str(),
            "portable::root1::cloudmusic/cloudmusic.exe"
        );

        // Update custom alias & category and record launch with query memory
        let ev_id = AppId::portable("root1", "Everything/Everything64.exe");
        engine
            .update_alias_and_category(&ev_id, &["myfind".into()], Some("Utilities"))
            .unwrap();
        engine.toggle_pin(&ev_id).unwrap();
        engine.record_launch(&ev_id, Some("myfind")).unwrap();

        // Reload from SQLite WAL after simulated restart
        let restarted = SlingEngine::bootstrap(paths).unwrap();
        let cached = restarted.snapshot();
        let ev = cached.entries.iter().find(|e| e.entry.id == ev_id).unwrap();
        assert!(ev.pinned);
        assert_eq!(ev.effective_category(), Some("Utilities"));
        assert_eq!(ev.custom_aliases, vec!["myfind".to_string()]);
        assert_eq!(restarted.search("myfind")[0].app_id, ev_id);
    }
}

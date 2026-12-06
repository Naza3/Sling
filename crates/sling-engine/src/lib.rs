//! Async indexing, SQLite persistence, icon cache pipeline, and immutable snapshot orchestration.

use std::sync::Arc;

use sling_core::{AppDiscoverer, AppEntry, SearchHit, SlingConfig, SlingResult, StoragePaths};
use sling_portable::PortableDiscoverer;
use sling_search::SearchEngine;

pub use sling_search::eval_quick_calc;

/// Immutable snapshot read lock-free by `sling-ui` on every keystroke.
#[derive(Clone, Debug, Default)]
pub struct IndexSnapshot {
    pub generation: u64,
    pub entries: Vec<AppEntry>,
}

/// Single source of truth coordinating discovery, overrides, storage, and search.
pub struct SlingEngine {
    paths: StoragePaths,
    config: SlingConfig,
    portable: PortableDiscoverer,
    search: SearchEngine,
    snapshot: Arc<IndexSnapshot>,
}

impl SlingEngine {
    pub fn bootstrap(paths: StoragePaths) -> SlingResult<Self> {
        paths.ensure_dirs()?;
        let config = SlingConfig::load_or_default(&paths.config_file)?;
        let portable = PortableDiscoverer::new(
            config.portable_roots.clone(),
            config.ignored_dirs.clone(),
            config.ignored_file_patterns.clone(),
        );
        Ok(Self {
            paths,
            config,
            portable,
            search: SearchEngine::new(),
            snapshot: Arc::new(IndexSnapshot::default()),
        })
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    pub fn config(&self) -> &SlingConfig {
        &self.config
    }

    pub fn snapshot(&self) -> Arc<IndexSnapshot> {
        Arc::clone(&self.snapshot)
    }

    pub fn refresh_from(
        &mut self,
        extra_discoverers: &[&dyn AppDiscoverer],
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let mut entries = self.portable.discover()?;
        for discoverer in extra_discoverers {
            entries.extend(discoverer.discover()?);
        }
        let next = Arc::new(IndexSnapshot {
            generation: self.snapshot.generation + 1,
            entries,
        });
        self.snapshot = Arc::clone(&next);
        Ok(next)
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        self.search.search(&self.snapshot.entries, query)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use sling_core::{AppId, SourceKind, StorageMode};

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
    fn engine_bootstraps_and_publishes_immutable_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let mut engine = SlingEngine::bootstrap(paths).unwrap();
        assert_eq!(engine.snapshot().generation, 0);

        let snap = engine.refresh_from(&[&MockDiscoverer]).unwrap();
        assert_eq!(snap.generation, 1);
        assert_eq!(snap.entries.len(), 1);

        let hits = engine.search("ev");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].app_id, snap.entries[0].id);
    }
}

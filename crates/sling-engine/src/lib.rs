//! Async indexing, SQLite WAL persistence, icon cache pipeline, debounced watcher, and immutable snapshot orchestration.

mod ai;
mod catalog;
mod config_ops;
mod dedup;
mod icons;
pub mod providers;
mod store;
mod update;
mod watcher;
mod web_provider;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use sling_core::{
    AppDiscoverer, AppEntry, AppId, IconExtractor, JsonHttpClient, ProviderResult, ResultProvider,
    SearchHit, SlingConfig, SlingResult, StoragePaths,
};
use sling_portable::{PortableDiscoverer, VolumeMount};
use sling_search::{QueryMemoryMap, SearchDocument, SearchEngine};

use self::config_ops::build_offline_catalog_records;

pub use ai::{AiEnrichReport, is_loopback_url};
pub use catalog::{CatalogEntry, lookup_offline_catalog};
pub use dedup::{DedupMergeRecord, DedupResult, deduplicate_entries};
pub use icons::{IconCache, compute_icon_key};
pub use providers::{
    CMD_EMPTY_RECYCLE_ID, CMD_GRID_ID, CMD_LOCK_ID, CMD_RESCAN_ID, CMD_RESTART_EXPLORER_ID,
    CMD_SETTINGS_ID, CMD_SLEEP_ID, CalculatorProvider, SystemCommandProvider,
};
pub use sling_portable::VolumeMount as EngineVolumeMount;
pub use sling_search::eval_quick_calc;
pub use store::{AiEnrichmentRecord, IndexedApp};
pub use update::{
    check_github_latest_release, check_github_latest_release_from, parse_github_release_json,
};
pub use watcher::DirectoryWatcher;
pub use web_provider::WebSearchProvider;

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
    pub dedup_merges: Vec<DedupMergeRecord>,
}

impl IndexSnapshot {
    fn from_data(
        generation: u64,
        scan_duration_ms: u64,
        entries: Vec<IndexedApp>,
        query_memory: QueryMemoryMap,
        dedup_merges: Vec<DedupMergeRecord>,
    ) -> Self {
        let search_docs = entries
            .iter()
            .filter(|item| !item.hidden)
            .map(|item| {
                // Only index genuine offline-catalog / AI summaries (never boilerplate discovered descriptions).
                SearchDocument::from_entry(
                    &item.entry,
                    item.display_name().to_string(),
                    &item.custom_aliases,
                    item.pinned,
                    item.launch_count,
                    item.last_launched_at,
                )
                .with_functional_meta(item.ai_summary.as_deref(), &item.ai_keywords)
            })
            .collect();

        Self {
            generation,
            scan_duration_ms,
            entries,
            search_docs,
            query_memory,
            dedup_merges,
        }
    }
}

/// Thread-safe single source of truth coordinating discovery, SQLite WAL persistence,
/// user overrides, async icon caching, and immutable `Arc<IndexSnapshot>` publication.
pub struct SlingEngine {
    pub(crate) paths: StoragePaths,
    pub(crate) config: Arc<RwLock<SlingConfig>>,
    pub(crate) config_io_lock: Mutex<()>,
    store: Mutex<store::Store>,
    icons: IconCache,
    search: SearchEngine,
    providers: RwLock<Arc<[Arc<dyn ResultProvider>]>>,
    last_dedup_merges: RwLock<Vec<DedupMergeRecord>>,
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
            Vec::new(),
        ));

        let shared_config = Arc::new(RwLock::new(config));
        let default_providers: Arc<[Arc<dyn ResultProvider>]> = Arc::from(vec![
            Arc::new(CalculatorProvider) as Arc<dyn ResultProvider>,
            Arc::new(SystemCommandProvider) as Arc<dyn ResultProvider>,
            Arc::new(WebSearchProvider::new(Arc::clone(&shared_config))) as Arc<dyn ResultProvider>,
        ]);

        Ok(Self {
            paths,
            config: shared_config,
            config_io_lock: Mutex::new(()),
            store: Mutex::new(store),
            icons,
            search: SearchEngine::new(),
            providers: RwLock::new(default_providers),
            last_dedup_merges: RwLock::new(Vec::new()),
            snapshot: RwLock::new(initial_snapshot),
        })
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    /// Registers a pluggable [`ResultProvider`] extension (replacing any existing provider with
    /// the same [`ResultProvider::name`] so repeated registration stays idempotent).
    pub fn register_provider(&self, provider: Arc<dyn ResultProvider>) {
        let mut guard = self.providers.write();
        let mut next: Vec<Arc<dyn ResultProvider>> = guard.iter().cloned().collect();
        if let Some(existing) = next.iter_mut().find(|p| p.name() == provider.name()) {
            *existing = provider;
        } else {
            next.push(provider);
        }
        *guard = Arc::from(next);
    }

    /// Unregisters a previously registered [`ResultProvider`] by its [`ResultProvider::name`].
    pub fn unregister_provider(&self, name: &str) -> bool {
        let mut guard = self.providers.write();
        let prev_len = guard.len();
        let next: Vec<Arc<dyn ResultProvider>> =
            guard.iter().filter(|p| p.name() != name).cloned().collect();
        if next.len() == prev_len {
            return false;
        }
        *guard = Arc::from(next);
        true
    }

    /// Lists the names of all registered [`ResultProvider`] extensions in evaluation order.
    pub fn provider_names(&self) -> Vec<&'static str> {
        self.providers.read().iter().map(|p| p.name()).collect()
    }

    /// Queries all registered [`ResultProvider`] extensions via a zero-allocation `Arc` slice
    /// snapshot (built-in Calculator, System Commands, and custom registered providers).
    pub fn query_providers(&self, query: &str) -> Vec<ProviderResult> {
        let providers = Arc::clone(&self.providers.read());
        let mut out = Vec::new();
        for provider in providers.iter() {
            out.extend(provider.query(query));
        }
        out
    }

    /// Queries custom dynamic [`ResultProvider`] extensions (skipping built-in `"calculator"` and
    /// `"system-commands"`, which already have dedicated UI surfaces) for live UI card display.
    pub fn query_custom_providers(&self, query: &str) -> Vec<ProviderResult> {
        if query.trim().is_empty() {
            return Vec::new();
        }
        let providers = Arc::clone(&self.providers.read());
        let mut out = Vec::new();
        for provider in providers.iter() {
            if matches!(provider.name(), "calculator" | "system-commands") {
                continue;
            }
            out.extend(provider.query(query));
            if out.len() >= 6 {
                out.truncate(6);
                break;
            }
        }
        out
    }

    pub fn icons(&self) -> &IconCache {
        &self.icons
    }

    /// Pure in-memory PNG icon lookup for the GPUI UI thread (zero filesystem syscalls).
    pub fn memory_cached_icon_path(&self, entry: &AppEntry) -> Option<PathBuf> {
        let key = entry.icon_key.as_ref()?;
        self.icons.memory_cached_path(key)
    }

    /// Background helper that warms the in-memory icon table from existing disk PNG caches.
    pub fn warm_icons_from_disk(&self, snapshot: &IndexSnapshot) -> usize {
        let keys: Vec<_> = snapshot
            .entries
            .iter()
            .filter_map(|app| app.entry.icon_key.clone())
            .collect();
        self.icons.warm_from_disk(&keys)
    }

    /// Background cache lookup (checks memory and disk, never extracts).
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
        self.refresh_with_volumes(extra_discoverers, Vec::new())
    }

    /// Runs portable + platform discoverers with live USB volume serial mappings, attaches
    /// built-in system commands and `IconKey`s, persists without touching user overrides,
    /// and publishes a new immutable `Arc<IndexSnapshot>`.
    pub fn refresh_with_volumes(
        &self,
        extra_discoverers: &[&dyn AppDiscoverer],
        volume_mounts: Vec<VolumeMount>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let started = Instant::now();
        let cfg = self.config.read().clone();
        let portable = PortableDiscoverer::new(
            cfg.portable_roots,
            cfg.ignored_dirs,
            cfg.ignored_file_patterns,
        )
        .with_volume_mounts(volume_mounts);

        let mut discovered = Vec::new();
        if let Ok(portable_entries) = portable.discover() {
            discovered.extend(portable_entries);
        }
        for discoverer in extra_discoverers {
            if let Ok(items) = discoverer.discover() {
                discovered.extend(items);
            }
        }
        discovered.extend(SystemCommandProvider::catalog_entries());

        // Run canonical 3-stage cross-source deduplication (exact AppId -> physical target ->
        // logical app equivalence according to `cfg.deduplication_policy`) and fuse bilingual
        // aliases/metadata onto each winning entry.
        let mut deduped = dedup::deduplicate_entries(discovered, cfg.deduplication_policy);

        for entry in &mut deduped.entries {
            if entry.icon_key.is_none() && entry.source != sling_core::SourceKind::Command {
                entry.icon_key = Some(compute_icon_key(&entry.target_path));
            }
        }

        // Automatically enrich recognized apps from the zero-network offline catalog
        // without overwriting existing AI or manual user overrides.
        let offline_rows = build_offline_catalog_records(&deduped.entries);

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let mut store = self.store.lock();
        store.migrate_merged_user_data(&deduped.merged_ids)?;
        store.replace_discovered(&deduped.entries)?;
        store.sync_offline_catalog_enrichments(&offline_rows)?;
        *self.last_dedup_merges.write() = deduped.merges;
        let snap = self.publish_locked(&store, elapsed_ms)?;
        drop(store);
        self.warm_icons_from_disk(&snap);
        Ok(snap)
    }

    /// Runs privacy-sanitized AI auto-classification & summary enrichment via an OpenAI-compatible
    /// endpoint, persisting each completed batch incrementally so partial progress survives errors.
    pub fn enrich_with_ai(
        &self,
        http: &dyn JsonHttpClient,
        api_key: Option<&str>,
    ) -> SlingResult<(AiEnrichReport, Arc<IndexSnapshot>)> {
        let ai_cfg = self.config.read().ai.clone();
        let current = self.snapshot();
        let report = ai::enrich_apps_via_http_batched(
            &current.entries,
            &ai_cfg,
            http,
            api_key,
            &mut |batch| {
                let mut store = self.store.lock();
                store.upsert_ai_enrichments(batch)
            },
        )?;
        let store = self.store.lock();
        let snap = self.publish_locked(&store, 0)?;
        Ok((report, snap))
    }

    pub fn toggle_pin(&self, app_id: &AppId) -> SlingResult<(bool, Arc<IndexSnapshot>)> {
        let store = self.store.lock();
        let pinned = store.toggle_pin(app_id)?;
        let snap = self.publish_locked(&store, 0)?;
        Ok((pinned, snap))
    }

    pub fn set_hidden(&self, app_id: &AppId, hidden: bool) -> SlingResult<Arc<IndexSnapshot>> {
        let store = self.store.lock();
        store.set_hidden(app_id, hidden)?;
        self.publish_locked(&store, 0)
    }

    pub fn update_alias_and_category(
        &self,
        app_id: &AppId,
        aliases: &[String],
        category: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let store = self.store.lock();
        store.update_alias_and_category(app_id, aliases, category)?;
        self.publish_locked(&store, 0)
    }

    pub fn record_launch(
        &self,
        app_id: &AppId,
        query: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let store = self.store.lock();
        store.record_launch(app_id, query)?;
        self.publish_locked(&store, 0)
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

    /// Publishes the next immutable snapshot while the caller still holds `store.lock()`,
    /// guaranteeing strict monotonic ordering between SQLite commits and UI snapshots.
    fn publish_locked(
        &self,
        store: &store::Store,
        scan_duration_ms: u64,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let entries = store.load_indexed_apps()?;
        let query_memory = store.load_query_memory()?;
        let dedup_merges = self.last_dedup_merges.read().clone();
        let mut guard = self.snapshot.write();
        let next = Arc::new(IndexSnapshot::from_data(
            guard.generation + 1,
            scan_duration_ms,
            entries,
            query_memory,
            dedup_merges,
        ));
        *guard = Arc::clone(&next);
        Ok(next)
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
                    resolved_target: None,
                    distinct_instance: false,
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
                    resolved_target: None,
                    distinct_instance: false,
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
        assert_eq!(
            snap.entries.len(),
            2 + SystemCommandProvider::catalog_entries().len()
        );
        assert!(!engine.query_providers("128 * 4").is_empty());

        // Portable root add / remove persists into config.toml
        let cfg = engine
            .add_portable_root(
                "USB".into(),
                PathBuf::from(r"E:\Portable"),
                Some("1111-2222".into()),
            )
            .unwrap();
        assert_eq!(cfg.portable_roots.len(), 1);
        let root_id = cfg.portable_roots[0].root_id.clone();
        let cfg_after = engine.remove_portable_root(&root_id).unwrap();
        assert!(cfg_after.portable_roots.is_empty());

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

    struct DuplicateAndFailingDiscoverers;
    impl AppDiscoverer for DuplicateAndFailingDiscoverers {
        fn source_name(&self) -> &'static str {
            "failing"
        }

        fn discover(&self) -> SlingResult<Vec<AppEntry>> {
            Err(sling_core::SlingError::Platform("transient error".into()))
        }
    }

    #[test]
    fn refresh_deduplicates_app_ids_and_isolates_failing_discoverers() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();

        // Pass MockDiscoverer twice (exact duplicate AppIds) alongside a failing discoverer.
        let snap = engine
            .refresh_from(&[
                &MockDiscoverer,
                &DuplicateAndFailingDiscoverers,
                &MockDiscoverer,
            ])
            .expect("refresh must succeed despite duplicate AppIds and failing discoverer");

        assert_eq!(
            snap.entries.len(),
            2 + SystemCommandProvider::catalog_entries().len()
        );
    }

    struct WizTreeDiscoverer;
    impl AppDiscoverer for WizTreeDiscoverer {
        fn source_name(&self) -> &'static str {
            "wiz"
        }

        fn discover(&self) -> SlingResult<Vec<AppEntry>> {
            Ok(vec![
                AppEntry {
                    id: AppId::portable("root1", "WizTree/WizTree64.exe"),
                    source: SourceKind::Portable,
                    name: "WizTree".into(),
                    subtitle: r"D:\Portable\WizTree\WizTree64.exe".into(),
                    description: "WizTree".into(),
                    target_path: PathBuf::from(r"D:\Portable\WizTree\WizTree64.exe"),
                    working_dir: PathBuf::from(r"D:\Portable\WizTree"),
                    version: None,
                    aliases: vec![],
                    category: Some("Portable".into()),
                    tags: vec!["x64".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: true,
                    resolved_target: None,
                    distinct_instance: false,
                },
                AppEntry {
                    id: AppId::portable("root1", "CustomApp/hexpad64.exe"),
                    source: SourceKind::Portable,
                    name: "HexPad".into(),
                    subtitle: r"D:\Portable\CustomApp\hexpad64.exe".into(),
                    description: "Binary hex editor".into(),
                    target_path: PathBuf::from(r"D:\Portable\CustomApp\hexpad64.exe"),
                    working_dir: PathBuf::from(r"D:\Portable\CustomApp"),
                    version: None,
                    aliases: vec![],
                    category: Some("Portable".into()),
                    tags: vec!["x64".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: true,
                    resolved_target: None,
                    distinct_instance: false,
                },
            ])
        }
    }

    struct MockAiHttp;
    impl JsonHttpClient for MockAiHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            _body_json: &str,
            _timeout_ms: u32,
        ) -> SlingResult<String> {
            Ok(serde_json::json!({
                "choices": [{
                    "message": {
                        "content": "{\"items\":[{\"idx\":0,\"category\":\"开发编程\",\"summary\":\"轻量级二进制十六进制文件查看器\",\"keywords\":[\"二进制\",\"看十六进制\",\"hex\"]}]}"
                    }
                }]
            })
            .to_string())
        }
    }

    #[test]
    fn offline_catalog_ai_enrichment_and_override_precedence_enable_functional_search() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();

        let snap = engine.refresh_from(&[&WizTreeDiscoverer]).unwrap();
        let wiz_id = AppId::portable("root1", "WizTree/WizTree64.exe");
        let hex_id = AppId::portable("root1", "CustomApp/hexpad64.exe");

        // Offline catalog enriches WizTree automatically with zero network.
        let wiz = snap.entries.iter().find(|e| e.entry.id == wiz_id).unwrap();
        assert_eq!(wiz.effective_category(), Some("磁盘清理"));
        assert!(wiz.effective_summary().contains("大文件"));

        // Functional search in Chinese AND Pinyin initials finds WizTree immediately!
        assert_eq!(engine.search("查大文件")[0].app_id, wiz_id);
        assert_eq!(engine.search("cpfx")[0].app_id, wiz_id);

        // User manual category override strictly wins over offline/AI category.
        engine
            .update_alias_and_category(&wiz_id, &[], Some("我的装机必备"))
            .unwrap();
        let snap_override = engine.snapshot();
        let wiz_override = snap_override
            .entries
            .iter()
            .find(|e| e.entry.id == wiz_id)
            .unwrap();
        assert_eq!(wiz_override.effective_category(), Some("我的装机必备"));

        // Enable local AI and enrich the unrecognized app (HexPad).
        engine
            .update_config(|cfg| {
                cfg.ai.enabled = true;
                cfg.ai.local_only = true;
            })
            .unwrap();
        let (report, snap_ai) = engine.enrich_with_ai(&MockAiHttp, None).unwrap();
        assert_eq!(report.enriched_count, 1);
        let hex = snap_ai
            .entries
            .iter()
            .find(|e| e.entry.id == hex_id)
            .unwrap();
        assert_eq!(hex.effective_category(), Some("开发编程"));
        assert_eq!(engine.search("看十六进制")[0].app_id, hex_id);

        // Rescanning preserves both AI enrichment and user override priority.
        let snap_after = engine.refresh_from(&[&WizTreeDiscoverer]).unwrap();
        assert_eq!(
            snap_after
                .entries
                .iter()
                .find(|e| e.entry.id == wiz_id)
                .unwrap()
                .effective_category(),
            Some("我的装机必备")
        );
        assert_eq!(
            snap_after
                .entries
                .iter()
                .find(|e| e.entry.id == hex_id)
                .unwrap()
                .effective_category(),
            Some("开发编程")
        );
    }

    struct ManyAppsDiscoverer;
    impl AppDiscoverer for ManyAppsDiscoverer {
        fn source_name(&self) -> &'static str {
            "many"
        }

        fn discover(&self) -> SlingResult<Vec<AppEntry>> {
            Ok((0..18)
                .map(|i| AppEntry {
                    id: AppId::portable("root1", &format!("Tool{i}/customtool{i}.exe")),
                    source: SourceKind::Portable,
                    name: format!("CustomTool{i}"),
                    subtitle: format!(r"D:\Portable\Tool{i}\customtool{i}.exe"),
                    description: "Portable app discovered in MyTools".into(),
                    target_path: PathBuf::from(format!(r"D:\Portable\Tool{i}\customtool{i}.exe")),
                    working_dir: PathBuf::from(format!(r"D:\Portable\Tool{i}")),
                    version: None,
                    aliases: vec![],
                    category: Some("Portable".into()),
                    tags: vec!["x64".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: true,
                    resolved_target: None,
                    distinct_instance: false,
                })
                .collect())
        }
    }

    struct FailSecondBatchHttp {
        calls: std::sync::atomic::AtomicUsize,
    }
    impl JsonHttpClient for FailSecondBatchHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            _body_json: &str,
            _timeout_ms: u32,
        ) -> SlingResult<String> {
            let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                let items: Vec<_> = (0..15)
                    .map(|idx| {
                        serde_json::json!({
                            "idx": idx,
                            "category": "效率工具",
                            "summary": format!("自定义效率工具 {idx}"),
                            "keywords": ["效率工具"]
                        })
                    })
                    .collect();
                Ok(serde_json::json!({
                    "choices": [{
                        "message": {
                            "content": serde_json::json!({ "items": items }).to_string()
                        }
                    }]
                })
                .to_string())
            } else {
                Err(sling_core::SlingError::Platform(
                    "HTTP 429 rate limited".into(),
                ))
            }
        }
    }

    #[test]
    fn partial_batch_failure_persists_completed_batches_and_boilerplate_desc_is_not_indexed() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();
        engine.refresh_from(&[&ManyAppsDiscoverer]).unwrap();

        // Boilerplate "Portable app discovered in MyTools" must NOT pollute functional search!
        assert!(
            engine.search("discovered").is_empty(),
            "generic discovered description must not match functional search"
        );

        engine
            .update_config(|cfg| {
                cfg.ai.enabled = true;
                cfg.ai.local_only = true;
            })
            .unwrap();

        let http = FailSecondBatchHttp {
            calls: std::sync::atomic::AtomicUsize::new(0),
        };
        let (report, snap) = engine
            .enrich_with_ai(&http, None)
            .expect("partial progress must be returned instead of discarding batch 1");
        assert_eq!(report.enriched_count, 15);
        assert!(
            report
                .partial_error
                .as_deref()
                .is_some_and(|e| e.contains("429"))
        );

        let enriched_in_snap = snap
            .entries
            .iter()
            .filter(|a| {
                a.ai_summary
                    .as_deref()
                    .is_some_and(|s| s.starts_with("自定义效率工具"))
            })
            .count();
        assert_eq!(enriched_in_snap, 15);
    }

    struct StubPrefixProvider {
        label: &'static str,
    }
    impl ResultProvider for StubPrefixProvider {
        fn name(&self) -> &'static str {
            "stub-wiki"
        }

        fn query(&self, input: &str) -> Vec<ProviderResult> {
            let Some(term) = input.trim().strip_prefix("wiki ").map(str::trim) else {
                return Vec::new();
            };
            if term.is_empty() {
                return Vec::new();
            }
            vec![ProviderResult::copy(
                "wiki::result",
                format!("{}: {term}", self.label),
                format!("https://en.wikipedia.org/wiki/{term}"),
                format!("https://en.wikipedia.org/wiki/{term}"),
            )]
        }
    }

    #[test]
    fn register_provider_extends_and_replaces_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();

        assert_eq!(
            engine.provider_names(),
            vec!["calculator", "system-commands", "web-search"]
        );

        // Built-in WebSearchProvider resolves `gh sling` out of the box.
        let built_in_web = engine.query_custom_providers("gh sling");
        assert_eq!(built_in_web.len(), 1);
        assert_eq!(built_in_web[0].title, "GitHub: sling");

        engine.register_provider(Arc::new(StubPrefixProvider { label: "Wiki v1" }));
        assert_eq!(
            engine.provider_names(),
            vec!["calculator", "system-commands", "web-search", "stub-wiki"]
        );
        let hits = engine.query_providers("wiki rust");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Wiki v1: rust");

        // Re-registering the same provider name replaces in place without duplicates.
        engine.register_provider(Arc::new(StubPrefixProvider { label: "Wiki v2" }));
        assert_eq!(engine.provider_names().len(), 4);
        let hits_v2 = engine.query_custom_providers("wiki rust");
        assert_eq!(hits_v2.len(), 1);
        assert_eq!(hits_v2[0].title, "Wiki v2: rust");
        assert!(engine.query_custom_providers("128 * 4").is_empty());

        // Unregister removes the custom provider cleanly and returns false when absent.
        assert!(engine.unregister_provider("stub-wiki"));
        assert!(!engine.unregister_provider("stub-wiki"));
        assert_eq!(
            engine.provider_names(),
            vec!["calculator", "system-commands", "web-search"]
        );
        assert!(engine.query_custom_providers("wiki rust").is_empty());
    }

    struct CrossSourceDuplicateDiscoverer;
    impl AppDiscoverer for CrossSourceDuplicateDiscoverer {
        fn source_name(&self) -> &'static str {
            "cross-source-dup"
        }

        fn discover(&self) -> SlingResult<Vec<AppEntry>> {
            Ok(vec![
                AppEntry {
                    id: AppId::new("lnk::wechat"),
                    source: SourceKind::Installed,
                    name: "微信".into(),
                    subtitle: r"Start Menu · C:\Program Files\Tencent\WeChat\WeChat.exe".into(),
                    description: "Tencent WeChat desktop client".into(),
                    target_path: PathBuf::from(r"C:\Program Files\Tencent\WeChat\WeChat.exe"),
                    working_dir: PathBuf::from(r"C:\Program Files\Tencent\WeChat"),
                    version: None,
                    aliases: vec!["wechat".into()],
                    category: Some("Installed".into()),
                    tags: vec!["installed".into(), "start-menu".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: false,
                    resolved_target: None,
                    distinct_instance: false,
                },
                AppEntry {
                    id: AppId::portable("root1", "WeChat/WeChat.exe"),
                    source: SourceKind::Portable,
                    name: "WeChat".into(),
                    subtitle: r"D:\Portable\WeChat\WeChat.exe".into(),
                    description: "Portable app discovered in Apps".into(),
                    target_path: PathBuf::from(r"D:\Portable\WeChat\WeChat.exe"),
                    working_dir: PathBuf::from(r"D:\Portable\WeChat"),
                    version: Some("3.9.10".into()),
                    aliases: vec![],
                    category: Some("Portable".into()),
                    tags: vec!["portable".into()],
                    icon_key: None,
                    score: None,
                    usb_relative: true,
                    resolved_target: None,
                    distinct_instance: false,
                },
            ])
        }
    }

    #[test]
    fn engine_dedups_cross_source_apps_fuses_pinyin_and_migrates_user_equity_across_policies() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();

        let sm_id = AppId::new("lnk::wechat");
        let port_id = AppId::portable("root1", "WeChat/WeChat.exe");

        // Pre-seed user equity on the Start Menu entry (e.g. before adding Portable root).
        engine.toggle_pin(&sm_id).unwrap();
        engine
            .update_alias_and_category(&sm_id, &["liaotian".into()], Some("常用通讯"))
            .unwrap();
        engine.set_hidden(&sm_id, true).unwrap();
        engine.record_launch(&sm_id, Some("wx")).unwrap();
        engine.record_launch(&sm_id, Some("wx")).unwrap();

        // Default policy (`PortableFirst`) keeps Portable winner, absorbs Chinese alias + Pinyin,
        // migrates pin/category/alias/launches losslessly, and never propagates loser's `hidden`.
        let snap1 = engine
            .refresh_from(&[&CrossSourceDuplicateDiscoverer])
            .unwrap();
        let non_cmd: Vec<_> = snap1
            .entries
            .iter()
            .filter(|e| e.entry.source != SourceKind::Command)
            .collect();
        assert_eq!(non_cmd.len(), 1);
        assert_eq!(snap1.dedup_merges.len(), 1);
        assert_eq!(snap1.dedup_merges[0].winner_id, port_id);
        assert_eq!(snap1.dedup_merges[0].loser_name, "微信");
        let winner = non_cmd[0];
        assert_eq!(winner.entry.id, port_id);
        assert!(winner.pinned);
        assert!(!winner.hidden, "loser hidden state must not hide winner");
        assert_eq!(winner.launch_count, 2);
        assert_eq!(winner.effective_category(), Some("常用通讯"));
        assert!(winner.entry.aliases.iter().any(|a| a == "微信"));
        assert_eq!(engine.search("wx")[0].app_id, port_id);
        assert_eq!(engine.search("weixin")[0].app_id, port_id);
        assert_eq!(engine.search("微信")[0].app_id, port_id);
        assert_eq!(engine.search("liaotian")[0].app_id, port_id);

        // Rescanning again must stay strictly idempotent (launch_count stays 2, never 4).
        let snap2 = engine
            .refresh_from(&[&CrossSourceDuplicateDiscoverer])
            .unwrap();
        let winner2 = snap2
            .entries
            .iter()
            .find(|e| e.entry.id == port_id)
            .unwrap();
        assert_eq!(winner2.launch_count, 2);

        // Switching to `InstalledFirst` flips winner to Start Menu & migrates equity cleanly back.
        engine
            .update_config(|c| {
                c.deduplication_policy = sling_core::DeduplicationPolicy::InstalledFirst
            })
            .unwrap();
        let snap_inst = engine
            .refresh_from(&[&CrossSourceDuplicateDiscoverer])
            .unwrap();
        let non_cmd_inst: Vec<_> = snap_inst
            .entries
            .iter()
            .filter(|e| e.entry.source != SourceKind::Command)
            .collect();
        assert_eq!(non_cmd_inst.len(), 1);
        assert_eq!(non_cmd_inst[0].entry.id, sm_id);
        assert!(non_cmd_inst[0].pinned);
        assert_eq!(non_cmd_inst[0].launch_count, 2);

        // Switching to `ExactPathOnly` shows both distinct physical copies again.
        engine
            .update_config(|c| {
                c.deduplication_policy = sling_core::DeduplicationPolicy::ExactPathOnly
            })
            .unwrap();
        let snap_exact = engine
            .refresh_from(&[&CrossSourceDuplicateDiscoverer])
            .unwrap();
        let non_cmd_exact: Vec<_> = snap_exact
            .entries
            .iter()
            .filter(|e| e.entry.source != SourceKind::Command)
            .collect();
        assert_eq!(non_cmd_exact.len(), 2);
    }
}

use std::collections::HashSet;
use std::sync::{Arc, atomic::Ordering};
use std::time::Instant;

use sling_core::{AppDiscoverer, SlingResult};
use sling_portable::{PortableDiscoverer, VolumeMount};

use crate::config_ops::build_offline_catalog_records;
use crate::{IndexSnapshot, SlingEngine, SystemCommandProvider, compute_icon_key, dedup};

impl SlingEngine {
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
        self.refresh_with_volumes_in_scope(extra_discoverers, volume_mounts, |run| run())
    }

    /// Like [`Self::refresh_with_volumes`], but wraps ONLY the filesystem discovery phase in
    /// `run_discovery` (e.g., entering Windows `THREAD_MODE_BACKGROUND_BEGIN` low-I/O priority)
    /// and exits that scope before acquiring `self.store.lock()` so SQLite commits never suffer
    /// priority inversion against foreground user actions.
    pub fn refresh_with_volumes_in_scope<F>(
        &self,
        extra_discoverers: &[&dyn AppDiscoverer],
        volume_mounts: Vec<VolumeMount>,
        run_discovery: F,
    ) -> SlingResult<Arc<IndexSnapshot>>
    where
        F: FnOnce(&mut dyn FnMut()),
    {
        let started = Instant::now();
        let cfg = self.config.read().clone();
        let mut pe_cache = self.store.lock().load_pe_cache().unwrap_or_default();

        let portable = PortableDiscoverer::new(
            cfg.portable_roots,
            cfg.ignored_dirs,
            cfg.ignored_file_patterns,
        )
        .with_excluded_paths(vec![self.paths.root_dir.clone()])
        .with_volume_mounts(volume_mounts);

        let mut discovered = Vec::new();
        let mut preserved_roots = Vec::new();
        let mut discovery_phase = || {
            if extra_discoverers.is_empty() {
                if let Ok((portable_entries, preserved)) =
                    portable.discover_with_pe_cache_unpruned(&mut pe_cache)
                {
                    discovered.extend(portable_entries);
                    preserved_roots = preserved;
                }
            } else {
                // Run portable PE discovery and Windows platform discovery concurrently.
                let (portable_res, extra_batches) = std::thread::scope(|scope| {
                    let extra_handle = scope.spawn(|| {
                        let mut out = Vec::new();
                        for discoverer in extra_discoverers {
                            if let Ok(items) = discoverer.discover() {
                                out.extend(items);
                            }
                        }
                        out
                    });
                    let portable_res = portable.discover_with_pe_cache_unpruned(&mut pe_cache);
                    let extra_items = extra_handle.join().unwrap_or_default();
                    (portable_res, extra_items)
                });
                if let Ok((portable_entries, preserved)) = portable_res {
                    discovered.extend(portable_entries);
                    preserved_roots = preserved;
                }
                discovered.extend(extra_batches);
            }

            // Enrich non-portable `.exe` apps inside the low-I/O discovery scope BEFORE pruning
            // `pe_cache` so Start Menu / Registry / Scoop PE entries stay cached across rescans.
            for entry in &mut discovered {
                if entry.source == sling_core::SourceKind::Portable
                    || entry.source == sling_core::SourceKind::Command
                    || entry.source == sling_core::SourceKind::Uwp
                {
                    continue;
                }
                let target = entry.effective_target_path().to_path_buf();
                if target
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && let Some(pe) = pe_cache.inspect_or_fetch(&target, None)
                {
                    if entry.version.is_none() {
                        entry.version = pe.version.file_version.clone();
                    }
                    if dedup::is_boilerplate_desc(&entry.description)
                        && let Some(desc) = pe
                            .version
                            .file_description
                            .as_deref()
                            .or(pe.version.product_name.as_deref())
                            .map(str::trim)
                            .filter(|s| s.len() >= 2)
                    {
                        entry.description = desc.to_string();
                    }
                }
            }
            pe_cache.prune_orphaned(&preserved_roots);
        };
        run_discovery(&mut discovery_phase);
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
        let offline_rows = build_offline_catalog_records(&deduped.entries, &cfg.categories);

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (pe_cache_hits, pe_cache_misses) = pe_cache.stats();
        let mut store = self.store.lock();
        store.migrate_merged_user_data(&deduped.merged_ids)?;
        store.replace_discovered(&deduped.entries)?;
        store.sync_offline_catalog_enrichments(&offline_rows)?;
        if pe_cache.is_dirty()
            && let Err(err) = store.save_pe_cache(&pe_cache)
        {
            sling_core::log_warn(&format!("failed to persist incremental PE cache: {err}"));
        }
        *self.last_dedup_merges.write() = deduped.merges;
        let snap =
            self.publish_locked_with_stats(&store, elapsed_ms, pe_cache_hits, pe_cache_misses)?;
        store.checkpoint_truncate();
        store.shrink_memory();
        drop(store);
        self.warm_icons_from_disk(&snap);
        if !self.pruned_stale_icons.swap(true, Ordering::SeqCst) {
            let live: HashSet<&str> = snap
                .entries
                .iter()
                .filter_map(|app| app.entry.icon_key.as_ref().map(|k| k.0.as_str()))
                .collect();
            self.icons.prune_stale_files(&live);
        }
        Ok(snap)
    }
}

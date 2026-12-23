use std::collections::HashSet;
use std::sync::{Arc, atomic::Ordering};
use std::time::Instant;

use sling_core::{AppDiscoverer, AppEntry, SlingResult};
use sling_portable::{HostArch, PeMetadata, PeSubsystem, PortableDiscoverer, VolumeMount};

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

        let host_arch = self.host_arch();
        let portable = PortableDiscoverer::new(
            cfg.portable_roots,
            cfg.ignored_dirs,
            cfg.ignored_file_patterns,
        )
        .with_host_arch(host_arch)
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
            // Simultaneously enforce host-architecture compatibility across all sources and filter
            // headless iconless CLI utilities registered in Windows Registry App Paths.
            discovered.retain_mut(|entry| {
                if entry.source == sling_core::SourceKind::Portable
                    || entry.source == sling_core::SourceKind::Command
                    || entry.source == sling_core::SourceKind::Uwp
                {
                    return true;
                }
                let target = entry.effective_target_path().to_path_buf();
                if target
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    let Some(pe) = pe_cache.inspect_or_fetch(&target, None) else {
                        // Fail closed for Uninstall fallback entries so non-PE / unreadable stubs
                        // masquerading as `.exe` never enter the index.
                        return !dedup::is_uninstall_fallback_entry(entry);
                    };
                    if !should_retain_non_portable_exe(entry, &pe, host_arch) {
                        return false;
                    }
                    // Standalone parameterized shortcuts (`distinct_instance = true`, e.g. browser
                    // Web Apps or script wrappers) share a host executable and must not copy the
                    // host binary's PE version or file description onto themselves.
                    if !entry.distinct_instance {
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
                } else if dedup::is_uninstall_fallback_entry(entry) {
                    return false;
                }
                true
            });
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

/// Evaluates PE architecture compatibility (across all non-portable `.exe` sources) and Registry
/// App Paths quality filtering (dropping headless iconless CUI companions like `*-cli.exe`,
/// `winget.exe`, `store.exe`, and `WindowsApps` CLI aliases while keeping interactive icon-bearing
/// shells such as `pwsh.exe`).
pub(crate) fn should_retain_non_portable_exe(
    entry: &AppEntry,
    pe: &PeMetadata,
    host_arch: HostArch,
) -> bool {
    if pe.arch.compatibility_rank(host_arch).is_none() {
        return false;
    }
    // Windows Uninstall fallback entries must strictly be GUI desktop apps with an embedded icon
    // so pure CLI tools (e.g. git-lfs, xmake, conan, srs) never leak from Uninstall keys.
    if dedup::is_uninstall_fallback_entry(entry) {
        return pe.subsystem == PeSubsystem::WindowsGui && pe.has_icon_resource;
    }
    if dedup::is_registry_entry(entry) && pe.subsystem == PeSubsystem::WindowsCui {
        if !pe.has_icon_resource {
            return false;
        }
        let target = entry.effective_target_path();
        let norm_path = target
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        if norm_path.contains(r"\windowsapps\") {
            return false;
        }
        let stem = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if stem.len() > 3
            && (stem.ends_with("-cli")
                || stem.ends_with("_cli")
                || stem.ends_with("cmd")
                || stem.ends_with("coapp"))
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use sling_core::{AppId, SourceKind};
    use sling_portable::{PeArch, VersionStrings};

    use super::*;

    fn mk_reg(id: &str, path: &str) -> AppEntry {
        AppEntry {
            id: AppId::new(id),
            source: SourceKind::Installed,
            name: "Demo".into(),
            subtitle: path.into(),
            description: "Registered in Windows App Paths".into(),
            target_path: PathBuf::from(path),
            working_dir: PathBuf::from(r"C:\Program Files\Demo"),
            version: None,
            aliases: Vec::new(),
            category: Some("Installed".into()),
            tags: vec!["installed".into(), "registry".into()],
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: None,
            distinct_instance: false,
        }
    }

    #[test]
    fn filters_incompatible_arch_and_registry_cli_noise_while_keeping_gui_and_shells() {
        let gui_x64 = PeMetadata {
            arch: PeArch::X64,
            subsystem: PeSubsystem::WindowsGui,
            has_icon_resource: true,
            version: VersionStrings::default(),
        };
        let arm64_gui = PeMetadata {
            arch: PeArch::Arm64,
            ..gui_x64.clone()
        };
        let iconless_cui = PeMetadata {
            arch: PeArch::X64,
            subsystem: PeSubsystem::WindowsCui,
            has_icon_resource: false,
            version: VersionStrings::default(),
        };
        let icon_cui = PeMetadata {
            arch: PeArch::X64,
            subsystem: PeSubsystem::WindowsCui,
            has_icon_resource: true,
            version: VersionStrings::default(),
        };

        let gui_app = mk_reg(
            "apppath::craft-anything.exe",
            r"C:\Program Files\Craft Anything\craft-anything.exe",
        );
        let cli_app = mk_reg(
            "apppath::craft-anything-cli.exe",
            r"C:\Program Files\Craft Anything\craft-anything-cli.exe",
        );
        let pwsh = mk_reg(
            "apppath::pwsh.exe",
            r"C:\Program Files\PowerShell\7\pwsh.exe",
        );
        let iediag = mk_reg(
            "apppath::iediag.exe",
            r"C:\Program Files\Internet Explorer\IEDIAGCMD.EXE",
        );
        let coapp = mk_reg(
            "apppath::vdhcoapp.exe",
            r"C:\Program Files\DownloadHelper CoApp\vdhcoapp.exe",
        );

        assert!(should_retain_non_portable_exe(
            &gui_app,
            &gui_x64,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &gui_app,
            &arm64_gui,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &cli_app,
            &iconless_cui,
            HostArch::X64
        ));
        assert!(should_retain_non_portable_exe(
            &pwsh,
            &icon_cui,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &iediag,
            &icon_cui,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &coapp,
            &icon_cui,
            HostArch::X64
        ));

        // Uninstall fallback requires WindowsGui + embedded icon resource (rejects CUI & iconless).
        let mut uninstall_gui = mk_reg("uninstall::ths", r"C:\同花顺远航版\bin\happ.exe");
        uninstall_gui.tags.push("uninstall-fallback".into());
        let iconless_gui = PeMetadata {
            has_icon_resource: false,
            ..gui_x64.clone()
        };
        assert!(should_retain_non_portable_exe(
            &uninstall_gui,
            &gui_x64,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &uninstall_gui,
            &iconless_gui,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &uninstall_gui,
            &icon_cui,
            HostArch::X64
        ));
        assert!(!should_retain_non_portable_exe(
            &uninstall_gui,
            &iconless_cui,
            HostArch::X64
        ));
    }

    #[test]
    fn refresh_fails_closed_for_non_pe_and_non_exe_uninstall_fallback_entries() {
        use sling_core::{AppDiscoverer, StorageMode, StoragePaths};

        struct StubDiscoverer(Vec<AppEntry>);
        impl AppDiscoverer for StubDiscoverer {
            fn source_name(&self) -> &'static str {
                "stub-uninstall"
            }
            fn discover(&self) -> SlingResult<Vec<AppEntry>> {
                Ok(self.0.clone())
            }
        }

        let tmp = tempfile::tempdir().unwrap();
        let fake_exe = tmp.path().join("fake.exe");
        std::fs::write(&fake_exe, b"not a valid PE binary").unwrap();
        let fake_lnk = tmp.path().join("fake.txt");
        std::fs::write(&fake_lnk, b"text").unwrap();

        let mut bad_pe = mk_reg("uninstall::badpe", &fake_exe.to_string_lossy());
        bad_pe.tags.push("uninstall-fallback".into());
        let mut bad_ext = mk_reg("uninstall::badext", &fake_lnk.to_string_lossy());
        bad_ext.tags.push("uninstall-fallback".into());

        let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
        let engine = SlingEngine::bootstrap(paths).unwrap();
        let disc = StubDiscoverer(vec![bad_pe, bad_ext]);
        let snap = engine.refresh_from(&[&disc]).unwrap();
        assert!(
            !snap
                .entries
                .iter()
                .any(|e| e.entry.id.as_str().starts_with("uninstall::")),
            "non-PE and non-.exe uninstall-fallback entries must be dropped fail-closed"
        );
    }
}

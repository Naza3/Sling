//! Pure Rust portable-package discovery and PE header heuristic scoring engine.

pub mod metadata;
pub mod pe;
pub mod pe_cache;
pub mod scanner;
pub mod scorer;
pub mod volume;

use std::path::PathBuf;

pub use pe::{HostArch, PeArch, PeMetadata, PeSubsystem, VersionStrings};
pub use pe_cache::{PeCacheEntry, PeScanCache};
use sling_core::{AppDiscoverer, AppEntry, PortableRoot, SlingResult, normalize_windows_path};
pub use volume::VolumeMount;

/// Portable-root scanner combining directory blacklist pruning, metadata specs
/// (`.sling.toml`, `appinfo.ini`, `manifest.json`), USB volume rebinding, PE header scoring,
/// and host-architecture multi-arch sibling deduplication.
#[derive(Clone, Debug)]
pub struct PortableDiscoverer {
    roots: Vec<PortableRoot>,
    ignored_dirs: Vec<String>,
    ignored_patterns: Vec<String>,
    excluded_paths: Vec<PathBuf>,
    mounts: Vec<VolumeMount>,
    host_arch: HostArch,
}

impl Default for PortableDiscoverer {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            ignored_dirs: Vec::new(),
            ignored_patterns: Vec::new(),
            excluded_paths: Vec::new(),
            mounts: Vec::new(),
            host_arch: HostArch::current(),
        }
    }
}

impl PortableDiscoverer {
    pub fn new(
        roots: Vec<PortableRoot>,
        ignored_dirs: Vec<String>,
        ignored_patterns: Vec<String>,
    ) -> Self {
        Self {
            roots,
            ignored_dirs,
            ignored_patterns,
            excluded_paths: Vec::new(),
            mounts: Vec::new(),
            host_arch: HostArch::current(),
        }
    }

    pub fn with_excluded_paths(mut self, paths: Vec<PathBuf>) -> Self {
        self.excluded_paths = paths;
        self
    }

    pub fn with_volume_mounts(mut self, mounts: Vec<VolumeMount>) -> Self {
        self.mounts = mounts;
        self
    }

    pub fn with_host_arch(mut self, host_arch: HostArch) -> Self {
        self.host_arch = host_arch;
        self
    }

    pub fn is_ignored_dir(&self, dir_name: &str) -> bool {
        let lower = dir_name.to_ascii_lowercase();
        self.ignored_dirs
            .iter()
            .any(|d| d.eq_ignore_ascii_case(&lower))
    }

    pub fn is_blacklisted_file(&self, file_stem: &str) -> bool {
        let lower = file_stem.to_ascii_lowercase();
        self.ignored_patterns
            .iter()
            .any(|pat| wildcard_matches(&pat.to_ascii_lowercase(), &lower))
    }

    pub fn enabled_roots(&self) -> impl Iterator<Item = &PortableRoot> {
        self.roots.iter().filter(|r| r.enabled)
    }

    /// Runs portable discovery using an incremental [`PeScanCache`] and returns
    /// `(discovered_entries, preserved_roots)` without pruning yet, allowing callers that also
    /// inspect non-portable executables to finish before calling [`PeScanCache::prune_orphaned`].
    pub fn discover_with_pe_cache_unpruned(
        &self,
        pe_cache: &mut PeScanCache,
    ) -> SlingResult<(Vec<AppEntry>, Vec<String>)> {
        pe_cache.begin_scan();
        let mut results = Vec::new();
        let mut preserved_roots = Vec::new();
        for root in &self.roots {
            if !root.enabled {
                let norm = normalize_windows_path(&root.path);
                if !norm.is_empty() {
                    preserved_roots.push(norm);
                }
                continue;
            }
            let (entries, online_prefix) = scanner::scan_portable_root_with_cache(
                root,
                &self.mounts,
                self.host_arch,
                &self.excluded_paths,
                &|dir| self.is_ignored_dir(dir),
                &|stem| self.is_blacklisted_file(stem),
                Some(pe_cache),
            );
            results.extend(entries);
            if online_prefix.is_none() {
                let norm = normalize_windows_path(&root.path);
                if !norm.is_empty() {
                    preserved_roots.push(norm);
                }
            }
        }
        Ok((results, preserved_roots))
    }

    /// Runs portable discovery using an incremental [`PeScanCache`], skipping PE file opens for
    /// binaries whose `(file_size, mtime_ms)` matches the cache and pruning deleted, removed, or
    /// re-lettered entries while preserving disabled/offline USB roots.
    pub fn discover_with_pe_cache(&self, pe_cache: &mut PeScanCache) -> SlingResult<Vec<AppEntry>> {
        let (results, preserved_roots) = self.discover_with_pe_cache_unpruned(pe_cache)?;
        pe_cache.prune_orphaned(&preserved_roots);
        Ok(results)
    }
}

impl AppDiscoverer for PortableDiscoverer {
    fn source_name(&self) -> &'static str {
        "portable"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        let mut results = Vec::new();
        for root in self.enabled_roots() {
            results.extend(scanner::scan_portable_root(
                root,
                &self.mounts,
                self.host_arch,
                &self.excluded_paths,
                &|dir| self.is_ignored_dir(dir),
                &|stem| self.is_blacklisted_file(stem),
            ));
        }
        Ok(results)
    }
}

fn wildcard_matches(pattern: &str, text: &str) -> bool {
    match (pattern.starts_with('*'), pattern.ends_with('*')) {
        (true, true) => {
            let inner = pattern.trim_matches('*');
            !inner.is_empty() && text.contains(inner)
        }
        (true, false) => text.ends_with(pattern.trim_start_matches('*')),
        (false, true) => text.starts_with(pattern.trim_end_matches('*')),
        (false, false) => text == pattern,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::pe::test_util::build_synthetic_pe;
    use sling_core::SlingConfig;

    #[test]
    fn default_blacklist_rejects_helpers_and_uninstallers() {
        let cfg = SlingConfig::default();
        let d = PortableDiscoverer::new(vec![], cfg.ignored_dirs, cfg.ignored_file_patterns);

        assert!(d.is_ignored_dir("node_modules"));
        assert!(d.is_ignored_dir("Locales"));
        assert!(!d.is_ignored_dir("PotPlayer"));

        assert!(d.is_blacklisted_file("unins000"));
        assert!(d.is_blacklisted_file("ChromeUpdater"));
        assert!(d.is_blacklisted_file("crashpad_handler"));
        assert!(!d.is_blacklisted_file("PotPlayerMini64"));
    }

    #[test]
    fn discovers_gui_main_exes_and_filters_noise_in_portable_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root_path = tmp.path().join("Portable");

        // PotPlayer folder: valid GUI main exe + blacklisted uninstaller + ignored locales helper
        let pot_dir = root_path.join("PotPlayer");
        fs::create_dir_all(pot_dir.join("locales")).unwrap();
        fs::write(
            pot_dir.join("PotPlayerMini64.exe"),
            build_synthetic_pe(2, true, Some("PotPlayer Portable")),
        )
        .unwrap();
        fs::write(
            pot_dir.join("unins000.exe"),
            build_synthetic_pe(2, true, Some("Uninstaller")),
        )
        .unwrap();
        fs::write(
            pot_dir.join("locales").join("lang.exe"),
            build_synthetic_pe(2, true, Some("Locale Helper")),
        )
        .unwrap();
        // Iconless CUI auxiliary tool in same folder should not be kept
        fs::write(
            pot_dir.join("aux_cli.exe"),
            build_synthetic_pe(3, false, None),
        )
        .unwrap();

        // Multi-tool suite folder: two high-scoring GUI apps should both survive (>= 75)
        let suite_dir = root_path.join("SysTools");
        fs::create_dir_all(&suite_dir).unwrap();
        fs::write(
            suite_dir.join("ProcExp.exe"),
            build_synthetic_pe(2, true, Some("Process Explorer")),
        )
        .unwrap();
        fs::write(
            suite_dir.join("ProcMon.exe"),
            build_synthetic_pe(2, true, Some("Process Monitor")),
        )
        .unwrap();

        let cfg = SlingConfig::default();
        let root = PortableRoot {
            root_id: "d-port".into(),
            label: "D Portable".into(),
            path: root_path,
            volume_serial: Some("VOL-1".into()),
            max_depth: 3,
            enabled: true,
        };
        let discoverer =
            PortableDiscoverer::new(vec![root], cfg.ignored_dirs, cfg.ignored_file_patterns);
        let found = discoverer.discover().unwrap();

        let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.len(), 3, "unexpected entries: {names:?}");
        assert!(names.contains(&"PotPlayer Portable"));
        assert!(names.contains(&"Process Explorer"));
        assert!(names.contains(&"Process Monitor"));

        let pot = found
            .iter()
            .find(|e| e.name == "PotPlayer Portable")
            .unwrap();
        assert_eq!(
            pot.id.as_str(),
            "portable::d-port::potplayer/potplayermini64.exe"
        );
        assert_eq!(pot.working_dir, pot_dir);
        assert!(pot.usb_relative);
        assert!(pot.score.as_ref().unwrap().total() >= 100);
    }

    #[test]
    fn collapses_multi_arch_siblings_to_host_arch_while_keeping_suites_and_x86_only() {
        use crate::pe::test_util::build_synthetic_pe_with_arch;

        let tmp = tempfile::tempdir().unwrap();
        let root_path = tmp.path().join("Portable");

        // 1) Same folder: 32-bit + 64-bit suffix siblings -> keep ONLY 64-bit on x64 host
        let pot_dir = root_path.join("PotPlayer");
        fs::create_dir_all(&pot_dir).unwrap();
        fs::write(
            pot_dir.join("PotPlayerMini.exe"),
            build_synthetic_pe_with_arch(0x014C, 2, true, Some("PotPlayer")),
        )
        .unwrap();
        fs::write(
            pot_dir.join("PotPlayerMini64.exe"),
            build_synthetic_pe_with_arch(0x8664, 2, true, Some("PotPlayer")),
        )
        .unwrap();

        // 2) Arch subfolders (x86 / x64 / arm64) -> keep ONLY x64 on x64 host
        let ev_dir = root_path.join("Everything");
        fs::create_dir_all(ev_dir.join("x86")).unwrap();
        fs::create_dir_all(ev_dir.join("x64")).unwrap();
        fs::create_dir_all(ev_dir.join("arm64")).unwrap();
        fs::write(
            ev_dir.join("x86").join("Everything.exe"),
            build_synthetic_pe_with_arch(0x014C, 2, true, Some("Everything")),
        )
        .unwrap();
        fs::write(
            ev_dir.join("x64").join("Everything.exe"),
            build_synthetic_pe_with_arch(0x8664, 2, true, Some("Everything")),
        )
        .unwrap();
        fs::write(
            ev_dir.join("arm64").join("Everything.exe"),
            build_synthetic_pe_with_arch(0xAA64, 2, true, Some("Everything")),
        )
        .unwrap();

        // 3) Multi-tool suite (Sysinternals style): keep BOTH tools, each in 64-bit only
        let sys_dir = root_path.join("Sysinternals");
        fs::create_dir_all(&sys_dir).unwrap();
        for (file, mach, title) in [
            ("procexp.exe", 0x014C, "Process Explorer"),
            ("procexp64.exe", 0x8664, "Process Explorer"),
            ("procmon.exe", 0x014C, "Process Monitor"),
            ("procmon64.exe", 0x8664, "Process Monitor"),
        ] {
            fs::write(
                sys_dir.join(file),
                build_synthetic_pe_with_arch(mach, 2, true, Some(title)),
            )
            .unwrap();
        }

        // 4) Pure 32-bit-only legacy app -> must still be kept on x64 host
        let old_dir = root_path.join("LegacyTool");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(
            old_dir.join("LegacyTool.exe"),
            build_synthetic_pe_with_arch(0x014C, 2, true, Some("Legacy Tool")),
        )
        .unwrap();

        // 5) `_x32` / `_x64` naming (e.g. CPU-Z) -> collapse cleanly to x64 only
        let cpuz_dir = root_path.join("cpu-z_2.18");
        fs::create_dir_all(&cpuz_dir).unwrap();
        fs::write(
            cpuz_dir.join("cpuz_x32.exe"),
            build_synthetic_pe_with_arch(0x014C, 2, true, Some("CPU-Z")),
        )
        .unwrap();
        fs::write(
            cpuz_dir.join("cpuz_x64.exe"),
            build_synthetic_pe_with_arch(0x8664, 2, true, Some("CPU-Z")),
        )
        .unwrap();

        let cfg = SlingConfig::default();
        let root = PortableRoot {
            root_id: "usb".into(),
            label: "USB".into(),
            path: root_path,
            volume_serial: None,
            max_depth: 3,
            enabled: true,
        };
        let discoverer =
            PortableDiscoverer::new(vec![root], cfg.ignored_dirs, cfg.ignored_file_patterns)
                .with_host_arch(HostArch::X64);
        let found = discoverer.discover().unwrap();

        let ids: Vec<&str> = found.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.len(), 6, "expected 6 collapsed entries, got: {ids:?}");
        assert!(ids.contains(&"portable::usb::potplayer/potplayermini64.exe"));
        assert!(ids.contains(&"portable::usb::everything/x64/everything.exe"));
        assert!(ids.contains(&"portable::usb::sysinternals/procexp64.exe"));
        assert!(ids.contains(&"portable::usb::sysinternals/procmon64.exe"));
        assert!(ids.contains(&"portable::usb::legacytool/legacytool.exe"));
        assert!(ids.contains(&"portable::usb::cpu-z_2.18/cpuz_x64.exe"));
    }

    #[test]
    fn arm64_host_collapses_sysinternals_64a_x64_and_x86_to_arm64_only() {
        use crate::pe::test_util::build_synthetic_pe_with_arch;

        let tmp = tempfile::tempdir().unwrap();
        let root_path = tmp.path().join("Portable");
        let sys_dir = root_path.join("Sysinternals");
        fs::create_dir_all(&sys_dir).unwrap();
        for (file, mach) in [
            ("procexp.exe", 0x014C),
            ("procexp64.exe", 0x8664),
            ("procexp64a.exe", 0xAA64),
        ] {
            fs::write(
                sys_dir.join(file),
                build_synthetic_pe_with_arch(mach, 2, true, Some("Process Explorer")),
            )
            .unwrap();
        }

        let cfg = SlingConfig::default();
        let root = PortableRoot {
            root_id: "arm".into(),
            label: "Portable".into(),
            path: root_path,
            volume_serial: None,
            max_depth: 3,
            enabled: true,
        };
        let found =
            PortableDiscoverer::new(vec![root], cfg.ignored_dirs, cfg.ignored_file_patterns)
                .with_host_arch(HostArch::Arm64)
                .discover()
                .unwrap();

        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].target_path.file_name().and_then(|n| n.to_str()),
            Some("procexp64a.exe")
        );
        assert!(found[0].tags.contains(&"arm64".to_string()));
    }

    #[test]
    fn excludes_self_storage_tree_without_skipping_sibling_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let root_path = tmp.path().join("Portable");
        let sling_data = root_path.join("sling").join("data");
        let staged = sling_data.join("updates").join("v0.2.0");
        let sibling = root_path.join("sling").join("data2");
        fs::create_dir_all(&staged).unwrap();
        fs::create_dir_all(&sibling).unwrap();

        fs::write(
            staged.join("sling.exe"),
            build_synthetic_pe(2, true, Some("Sling Staged")),
        )
        .unwrap();
        fs::write(
            sibling.join("tool.exe"),
            build_synthetic_pe(2, true, Some("Sibling Tool")),
        )
        .unwrap();

        let cfg = SlingConfig::default();
        let root = PortableRoot {
            root_id: "self".into(),
            label: "Portable".into(),
            path: root_path,
            volume_serial: None,
            max_depth: 4,
            enabled: true,
        };
        let found =
            PortableDiscoverer::new(vec![root], cfg.ignored_dirs, cfg.ignored_file_patterns)
                .with_excluded_paths(vec![sling_data])
                .discover()
                .unwrap();

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Sibling Tool");
    }

    #[test]
    fn incremental_pe_cache_hits_unchanged_and_prunes_deleted_apps() {
        let tmp = tempfile::tempdir().unwrap();
        let root_path = tmp.path().join("Portable");
        let app_a = root_path.join("AppA");
        let app_b = root_path.join("AppB");
        fs::create_dir_all(&app_a).unwrap();
        fs::create_dir_all(&app_b).unwrap();
        let exe_a = app_a.join("AppA.exe");
        let exe_b = app_b.join("AppB.exe");
        fs::write(&exe_a, build_synthetic_pe(2, true, Some("Alpha"))).unwrap();
        fs::write(&exe_b, build_synthetic_pe(2, true, Some("Beta"))).unwrap();

        let cfg = SlingConfig::default();
        let root = PortableRoot {
            root_id: "inc".into(),
            label: "Portable".into(),
            path: root_path,
            volume_serial: None,
            max_depth: 3,
            enabled: true,
        };
        let discoverer =
            PortableDiscoverer::new(vec![root], cfg.ignored_dirs, cfg.ignored_file_patterns);

        let mut cache = PeScanCache::default();
        let first = discoverer.discover_with_pe_cache(&mut cache).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(cache.stats(), (0, 2));

        // Second pass with persisted cache must achieve 100% cache hits and zero dirtiness.
        let records: Vec<_> = cache
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let mut second_cache = PeScanCache::from_records(records);
        let second = discoverer
            .discover_with_pe_cache(&mut second_cache)
            .unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(second_cache.stats(), (2, 0));
        assert!(!second_cache.is_dirty());

        // Deleting AppB prunes its stale PE cache entry on next scan.
        fs::remove_file(&exe_b).unwrap();
        let third = discoverer
            .discover_with_pe_cache(&mut second_cache)
            .unwrap();
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].name, "Alpha");
        assert_eq!(second_cache.len(), 1);
        assert!(second_cache.is_dirty());
    }
}

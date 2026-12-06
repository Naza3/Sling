//! Pure Rust portable-package discovery and PE header heuristic scoring engine.

pub mod metadata;
pub mod pe;
pub mod scanner;
pub mod scorer;
pub mod volume;

use sling_core::{AppDiscoverer, AppEntry, PortableRoot, SlingResult};
pub use volume::VolumeMount;

/// Portable-root scanner combining directory blacklist pruning, metadata specs
/// (`.sling.toml`, `appinfo.ini`, `manifest.json`), USB volume rebinding, and PE header scoring.
#[derive(Clone, Debug, Default)]
pub struct PortableDiscoverer {
    roots: Vec<PortableRoot>,
    ignored_dirs: Vec<String>,
    ignored_patterns: Vec<String>,
    mounts: Vec<VolumeMount>,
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
            mounts: Vec::new(),
        }
    }

    pub fn with_volume_mounts(mut self, mounts: Vec<VolumeMount>) -> Self {
        self.mounts = mounts;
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
}

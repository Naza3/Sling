//! Pure Rust portable-package discovery and PE header heuristic scoring engine.

use sling_core::{AppDiscoverer, AppEntry, PortableRoot, SlingResult};

/// Portable-root scanner. PE header scoring & metadata parsing expand here in M1/M4.
#[derive(Clone, Debug, Default)]
pub struct PortableDiscoverer {
    roots: Vec<PortableRoot>,
    ignored_dirs: Vec<String>,
    ignored_patterns: Vec<String>,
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
        }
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
        // Real PE-heuristic traversal lands in Milestone 1.
        let _ = self.enabled_roots().count();
        Ok(Vec::new())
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
    use super::*;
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
}

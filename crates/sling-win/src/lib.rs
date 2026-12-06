//! Windows 10/11 native platform integrations (Start Menu, UWP, Registry AppPaths, Scoop).

mod registry;
mod scoop;
mod start_menu;
mod uwp;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sling_core::{
    AppDiscoverer, AppEntry, AppExecutor, IconExtractor, IconKey, LaunchSpec, SlingResult,
};

pub use scoop::scoop_roots;
pub use start_menu::start_menu_dirs;

/// Isolated Windows platform backend implementing `sling-core` traits.
#[derive(Clone, Debug, Default)]
pub struct WindowsPlatform;

impl WindowsPlatform {
    pub fn new() -> Self {
        Self
    }

    /// Directories that should be monitored for live Start Menu changes.
    pub fn watched_system_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = start_menu_dirs();
        for root in scoop_roots() {
            let shims = root.join("shims");
            if shims.is_dir() {
                dirs.push(shims);
            }
        }
        dirs
    }
}

impl AppDiscoverer for WindowsPlatform {
    fn source_name(&self) -> &'static str {
        "windows-multi-source"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        let mut entries = Vec::new();
        let mut seen_targets: HashSet<String> = HashSet::new();

        // Priority order: Start Menu (.lnk) -> UWP/MSIX -> Scoop -> Registry App Paths
        let sources = [
            start_menu::discover_start_menu(),
            uwp::discover_uwp_apps(),
            scoop::discover_scoop_apps(),
            registry::discover_app_paths(),
        ];

        for batch in sources {
            for entry in batch {
                let dedup_key = entry.target_path.to_string_lossy().to_ascii_lowercase();
                if seen_targets.insert(dedup_key) {
                    entries.push(entry);
                }
            }
        }

        Ok(entries)
    }
}

impl IconExtractor for WindowsPlatform {
    fn extract_png(&self, _target: &Path, _key: &IconKey) -> SlingResult<Option<Vec<u8>>> {
        // Native PE / LNK / IShellItemImageFactory extraction lands in Milestone 2.
        Ok(None)
    }
}

impl AppExecutor for WindowsPlatform {
    fn launch(&self, _spec: &LaunchSpec) -> SlingResult<()> {
        // ShellExecuteExW / CreateProcessW with portable CWD & runas lands in Milestone 2.
        Ok(())
    }

    fn open_containing_folder(&self, _target: &Path) -> SlingResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_platform_discovers_installed_apps_without_panicking() {
        let platform = WindowsPlatform::new();
        let entries = platform.discover().expect("windows discovery succeeds");
        // On any real Windows workstation, Start Menu + Registry + UWP yields entries.
        assert!(
            !entries.is_empty(),
            "expected at least one discovered Windows app"
        );
    }
}

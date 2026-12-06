//! Windows 10/11 native platform integrations (Start Menu, UWP, icons, hotkeys, process execution).

use std::path::Path;

use sling_core::{
    AppDiscoverer, AppEntry, AppExecutor, IconExtractor, IconKey, LaunchSpec, SlingResult,
};

/// Isolated Windows platform backend implementing `sling-core` traits.
/// Real Win32 / COM / WinRT implementations are incrementally filled in Milestones 1–3.
#[derive(Clone, Debug, Default)]
pub struct WindowsPlatform;

impl WindowsPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl AppDiscoverer for WindowsPlatform {
    fn source_name(&self) -> &'static str {
        "windows-installed"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        // Start Menu .lnk, Registry App Paths, UWP/MSIX, and Scoop land in Milestone 1.
        Ok(Vec::new())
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

//! Windows 10/11 native platform integrations (Start Menu, UWP, Registry, Scoop, icons, launch, hotkeys, tray).

mod app_icon;
pub mod autostart;
pub mod everything;
mod executor;
mod hotkey;
pub mod http;
mod icon;
mod locale;
mod registry;
mod scoop;
pub mod secret;
pub mod shell_host;
pub mod single_instance;
mod start_menu;
pub mod sys_commands;
pub mod uninstall;
pub mod updater;
mod uwp;
pub mod volume;
pub mod window_ctrl;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sling_core::{
    AppDiscoverer, AppEntry, AppExecutor, IconExtractor, IconKey, LaunchSpec, SlingResult,
};

pub use app_icon::init_process_app_identity;
pub use autostart::{is_autostart_enabled, set_autostart_enabled};
pub use everything::EverythingClient;
pub use http::WinHttpClient;
pub use locale::detect_system_locale;
pub use scoop::scoop_roots;
pub use secret::DpapiSecretStore;
pub use shell_host::{ParsedHotkey, ShellCommand, WinShellHost, parse_hotkey};
pub use single_instance::SingleInstanceGuard;
pub use start_menu::start_menu_dirs;
pub use updater::{
    WinUpdateInstaller,
    apply::{POST_UPDATE_FLAG, parse_apply_update_args, run_apply_update_helper},
    cleanup::cleanup_post_update_artifacts,
};
pub use volume::{enumerate_drive_volumes, volume_serial_for_path};
pub use window_ctrl::NativeWindowHandle;

/// Asks Windows to trim cold pages from the current process working set after sustained idle
/// background residency, keeping private physical RAM lean without unloading active code.
pub fn trim_process_working_set() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

    // SAFETY: Passing `usize::MAX` for both min and max is the documented Win32 idiom to request
    // a one-shot working set trim on the current process handle.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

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
        let mut seen_ids = HashSet::new();

        // Discover all 4 Windows sources concurrently via scoped OS threads (each COM-backed
        // discoverer initializes its own STA apartment) while preserving deterministic merge order.
        let sources = std::thread::scope(|scope| {
            let sm = scope.spawn(start_menu::discover_start_menu);
            let uwp = scope.spawn(uwp::discover_uwp_apps);
            let scoop = scope.spawn(scoop::discover_scoop_apps);
            let reg = registry::discover_app_paths();
            [
                sm.join().unwrap_or_default(),
                uwp.join().unwrap_or_default(),
                scoop.join().unwrap_or_default(),
                reg,
            ]
        });

        for batch in sources {
            for entry in batch {
                if seen_ids.insert(entry.id.clone()) {
                    entries.push(entry);
                }
            }
        }

        Ok(entries)
    }
}

impl IconExtractor for WindowsPlatform {
    fn extract_png(&self, target: &Path, _key: &IconKey) -> SlingResult<Option<Vec<u8>>> {
        icon::extract_icon_png(target)
    }
}

impl AppExecutor for WindowsPlatform {
    fn launch(&self, spec: &LaunchSpec) -> SlingResult<()> {
        executor::launch_app(spec)
    }

    fn open_containing_folder(&self, target: &Path) -> SlingResult<()> {
        executor::open_containing_folder(target)
    }

    fn uninstall_or_trash(
        &self,
        entry: &AppEntry,
        portable_roots: &[sling_core::PortableRoot],
    ) -> SlingResult<sling_core::UninstallOutcome> {
        uninstall::uninstall_or_trash(entry, portable_roots)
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

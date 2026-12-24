//! Windows 10/11 native platform integrations (Start Menu, UWP, Registry, Scoop, icons, launch, hotkeys, tray).

mod app_icon;
pub mod autostart;
pub mod everything;
mod executor;
mod hotkey;
pub mod http;
mod icon;
mod locale;
mod msi_shortcut;
mod registry;
mod scoop;
pub mod secret;
pub mod shell_host;
mod shortcut_classify;
pub mod single_instance;
mod start_menu;
pub mod sys_commands;
pub mod uninstall;
mod uninstall_discovery;
pub mod updater;
mod uwp;
pub mod volume;
pub mod window_ctrl;

use std::collections::HashSet;
use std::marker::PhantomData;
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
pub use window_ctrl::{NativeWindowHandle, supports_win11_backdrop};

/// Detects the real native Windows OS CPU architecture (`IMAGE_FILE_MACHINE_*`, e.g. `0x8664`
/// for x64, `0xAA64` for ARM64, `0x014C` for x86) via `IsWow64Process2`, ensuring an x64
/// `sling.exe` running under Windows 11 ARM64 Prism emulation still recognizes native ARM64 apps.
pub fn detect_native_machine() -> u16 {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::core::{s, w};

    type IsWow64Process2Fn = unsafe extern "system" fn(*mut c_void, *mut u16, *mut u16) -> i32;

    static CACHED: OnceLock<u16> = OnceLock::new();
    *CACHED.get_or_init(|| {
        let fallback = if cfg!(target_arch = "aarch64") {
            0xAA64
        } else if cfg!(target_arch = "x86") {
            0x014C
        } else {
            0x8664
        };
        // SAFETY: `kernel32.dll` is loaded strictly from System32; `GetCurrentProcess()` returns a
        // valid pseudo-handle and stack-allocated out-params satisfy `IsWow64Process2` ABI.
        unsafe {
            let Ok(k32) = LoadLibraryExW(w!("kernel32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            else {
                return fallback;
            };
            let Some(proc) = GetProcAddress(k32, s!("IsWow64Process2")) else {
                return fallback;
            };
            let func: IsWow64Process2Fn = std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                IsWow64Process2Fn,
            >(proc);
            let mut proc_machine: u16 = 0;
            let mut native_machine: u16 = 0;
            let handle = GetCurrentProcess();
            if func(handle.0, &mut proc_machine, &mut native_machine) != 0 && native_machine != 0 {
                native_machine
            } else {
                fallback
            }
        }
    })
}

/// RAII guard that lowers the current OS thread to Windows background CPU, memory-page, and
/// `Very Low` disk I/O priority (`THREAD_MODE_BACKGROUND_BEGIN`), automatically restoring normal
/// priority on drop so background scans never starve foreground hotkey reveals or HDD reads.
///
/// Intentionally `!Send` because Windows requires `THREAD_MODE_BACKGROUND_END` to execute on the
/// exact same OS thread that entered background mode.
pub struct BackgroundIoGuard {
    active: bool,
    _not_send: PhantomData<*const ()>,
}

impl BackgroundIoGuard {
    pub fn enter() -> Self {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };

        // SAFETY: `GetCurrentThread()` returns the current thread's valid pseudo-handle;
        // `THREAD_MODE_BACKGROUND_BEGIN` is a documented Win32 priority mode paired with
        // `THREAD_MODE_BACKGROUND_END` in `Drop` on the same thread (`!Send`).
        let active =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN).is_ok() };
        Self {
            active,
            _not_send: PhantomData,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for BackgroundIoGuard {
    fn drop(&mut self) {
        if self.active {
            use windows::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_END,
            };

            // SAFETY: Paired with `THREAD_MODE_BACKGROUND_BEGIN` on the same OS thread (`!Send`).
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            }
        }
    }
}

/// Isolated Windows platform backend implementing `sling-core` traits.
#[derive(Clone, Debug, Default)]
pub struct WindowsPlatform;

/// Lightweight adapter running [`WindowsPlatform`] multi-source discovery with each worker thread
/// lowered to Windows background I/O priority (`BackgroundIoGuard`).
pub struct BackgroundWindowsPlatform<'a>(&'a WindowsPlatform);

impl WindowsPlatform {
    pub fn new() -> Self {
        Self
    }

    /// Returns a low-I/O-priority [`AppDiscoverer`] view for automatic background rescans.
    pub fn as_background_discoverer(&self) -> BackgroundWindowsPlatform<'_> {
        BackgroundWindowsPlatform(self)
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

    fn discover_inner(&self, background_io: bool) -> SlingResult<Vec<AppEntry>> {
        let mut entries = Vec::new();
        let mut seen_ids = HashSet::new();

        // Discover all 4 Windows sources concurrently via scoped OS threads (each COM-backed
        // discoverer initializes its own STA apartment) while preserving deterministic merge order.
        let sources = std::thread::scope(|scope| {
            let sm = scope.spawn(move || {
                let _bg = background_io.then(BackgroundIoGuard::enter);
                start_menu::discover_start_menu()
            });
            let uwp = scope.spawn(move || {
                let _bg = background_io.then(BackgroundIoGuard::enter);
                uwp::discover_uwp_apps()
            });
            let scoop = scope.spawn(move || {
                let _bg = background_io.then(BackgroundIoGuard::enter);
                scoop::discover_scoop_apps()
            });
            let reg = {
                let _bg = background_io.then(BackgroundIoGuard::enter);
                let mut reg_entries = registry::discover_app_paths();
                reg_entries.extend(uninstall_discovery::discover_uninstall_apps());
                reg_entries
            };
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

impl AppDiscoverer for WindowsPlatform {
    fn source_name(&self) -> &'static str {
        "windows-multi-source"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        self.discover_inner(false)
    }
}

impl AppDiscoverer for BackgroundWindowsPlatform<'_> {
    fn source_name(&self) -> &'static str {
        "windows-multi-source-bg"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        self.0.discover_inner(true)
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

    fn uninstall_or_trash_with_options(
        &self,
        entry: &AppEntry,
        portable_roots: &[sling_core::PortableRoot],
        options: sling_core::UninstallOptions,
    ) -> SlingResult<sling_core::UninstallOutcome> {
        uninstall::uninstall_or_trash_with_options(entry, portable_roots, options)
    }

    fn inspect_running_processes(
        &self,
        entry: &AppEntry,
        portable_roots: &[sling_core::PortableRoot],
    ) -> SlingResult<Vec<sling_core::RunningProcessInfo>> {
        uninstall::inspect_running_processes(entry, portable_roots)
    }

    fn close_running_processes(
        &self,
        entry: &AppEntry,
        portable_roots: &[sling_core::PortableRoot],
        processes: &[sling_core::RunningProcessInfo],
        mode: sling_core::ProcessCloseMode,
    ) -> SlingResult<sling_core::CloseProcessOutcome> {
        uninstall::close_running_processes(entry, portable_roots, processes, mode)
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

    #[test]
    fn background_io_guard_enters_nests_and_exits_cleanly_on_same_thread() {
        let outer = BackgroundIoGuard::enter();
        assert!(outer.is_active());
        // Nested enter on the same thread gets ERROR_THREAD_MODE_ALREADY_BACKGROUND -> active=false,
        // so dropping inner must NOT prematurely exit background mode for outer.
        let inner = BackgroundIoGuard::enter();
        assert!(!inner.is_active());
        drop(inner);
        drop(outer);
        // Re-entering after outer drop proves `THREAD_MODE_BACKGROUND_END` ran cleanly.
        let second = BackgroundIoGuard::enter();
        assert!(second.is_active());
        drop(second);
    }

    #[test]
    fn detect_native_machine_returns_valid_windows_coff_architecture() {
        let machine = detect_native_machine();
        assert!(
            matches!(machine, 0x014C | 0x8664 | 0xAA64),
            "unexpected native COFF machine constant: 0x{machine:04X}"
        );
    }
}

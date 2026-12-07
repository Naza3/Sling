use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    GCLP_HICON, GCLP_HICONSM, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IDI_APPLICATION,
    IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadIconW, LoadImageW, SM_CXICON, SM_CXSMICON,
    SM_CYICON, SM_CYSMICON, SendMessageW, SetClassLongPtrW, WM_SETICON,
};
use windows::core::{PCWSTR, w};

/// Resource ID matching `1 ICON` in `apps/sling/sling.rc`.
pub(crate) const APP_ICON_RESOURCE_ID: u16 = 1;

/// Sets an explicit Windows AppUserModelID (`Sling.Launcher`) early at startup so Taskbar,
/// Task Manager, and Shell associate this process consistently with its embedded identity.
pub fn init_process_app_identity() {
    // SAFETY: Static null-terminated UTF-16 AppUserModelID passed to Win32 Shell API.
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Sling.Launcher"));
    }
}

/// Loads the embedded shared (`LR_SHARED`) Sling app icon at exact pixel size `(cx, cy)`.
/// Shared handles are owned by Windows for the process lifetime and must not be destroyed.
fn load_embedded_shared_icon(cx: i32, cy: i32) -> Option<HICON> {
    // SAFETY: `GetModuleHandleW(None)` returns the current executable module; `LoadImageW` with
    // `LR_SHARED` and integer resource ID `MAKEINTRESOURCEW(1)` loads the embedded icon resource.
    unsafe {
        let hmodule = GetModuleHandleW(None).ok()?;
        let handle = LoadImageW(
            Some(hmodule.into()),
            PCWSTR(APP_ICON_RESOURCE_ID as usize as *const u16),
            IMAGE_ICON,
            cx.max(16),
            cy.max(16),
            LR_SHARED,
        )
        .ok()?;
        if handle.0.is_null() {
            None
        } else {
            Some(HICON(handle.0))
        }
    }
}

/// Loads the embedded shared large app icon (`SM_CXICON × SM_CYICON`), falling back to
/// `LR_DEFAULTSIZE` if the exact size request fails.
pub(crate) fn load_big_app_icon() -> Option<HICON> {
    // SAFETY: `GetSystemMetrics` and `LoadImageW(..., LR_DEFAULTSIZE | LR_SHARED)` are standard Win32 calls.
    unsafe {
        let cx = GetSystemMetrics(SM_CXICON);
        let cy = GetSystemMetrics(SM_CYICON);
        if let Some(icon) = load_embedded_shared_icon(cx, cy) {
            return Some(icon);
        }
        let hmodule = GetModuleHandleW(None).ok()?;
        let handle = LoadImageW(
            Some(hmodule.into()),
            PCWSTR(APP_ICON_RESOURCE_ID as usize as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
        .ok()?;
        (!handle.0.is_null()).then_some(HICON(handle.0))
    }
}

/// Loads the embedded shared small app icon (`SM_CXSMICON × SM_CYSMICON`) used by Task Manager,
/// caption/switcher chrome, and the Windows notification tray.
pub(crate) fn load_small_app_icon() -> Option<HICON> {
    // SAFETY: `GetSystemMetrics` is a pure Win32 metric query.
    unsafe {
        let cx = GetSystemMetrics(SM_CXSMICON);
        let cy = GetSystemMetrics(SM_CYSMICON);
        load_embedded_shared_icon(cx, cy)
    }
}

/// Loads the crisp DPI-matched Sling icon for the Windows notification tray (`SM_CXSMICON`),
/// falling back gracefully to `IDI_APPLICATION` in test binaries without `.res` linked.
pub(crate) fn load_tray_icon() -> HICON {
    if let Some(icon) = load_small_app_icon() {
        return icon;
    }
    // SAFETY: Standard Win32 fallback icon handle owned by the system.
    unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() }
}

/// Applies the embedded multi-size Sling icon to BOTH the window class (`GCLP_HICON` /
/// `GCLP_HICONSM`) and window instance (`WM_SETICON` `ICON_BIG` / `ICON_SMALL`) so Task Manager,
/// Taskbar, and Alt+Tab always resolve crisp DPI-matched icons even when GPUI registers `WNDCLASSW`
/// without `hIconSm` or after Win10 frame-style stripping.
pub(crate) fn apply_window_app_icon(hwnd: HWND) {
    let big_icon = load_big_app_icon();
    let sm_icon = load_small_app_icon();
    // SAFETY: Valid HWND and process-lifetime shared HICONs from `LoadImageW(..., LR_SHARED)`.
    unsafe {
        if let Some(big) = big_icon {
            let _ = SetClassLongPtrW(hwnd, GCLP_HICON, big.0 as isize);
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big.0 as isize)),
            );
        }
        if let Some(sm) = sm_icon {
            let _ = SetClassLongPtrW(hwnd, GCLP_HICONSM, sm.0 as isize);
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(sm.0 as isize)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_loader_always_returns_valid_non_null_handle() {
        let icon = load_tray_icon();
        assert!(!icon.0.is_null(), "tray icon handle must never be null");
    }

    #[test]
    fn repo_sling_ico_contains_valid_multi_resolution_frames() {
        let ico_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("icons")
            .join("sling.ico");
        let bytes = std::fs::read(&ico_path).expect("assets/icons/sling.ico must exist");
        assert!(bytes.len() > 6, "ICO file too small");
        let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
        let kind = u16::from_le_bytes([bytes[2], bytes[3]]);
        let count = u16::from_le_bytes([bytes[4], bytes[5]]);
        assert_eq!(reserved, 0);
        assert_eq!(kind, 1, "expected ICO type 1");
        assert_eq!(count, 7, "expected 7 multi-DPI icon frames (16..256)");

        let mut dims = Vec::new();
        for i in 0..usize::from(count) {
            let off = 6 + i * 16;
            let w = if bytes[off] == 0 {
                256
            } else {
                u16::from(bytes[off])
            };
            dims.push(w);
        }
        assert_eq!(dims, vec![16, 24, 32, 48, 64, 128, 256]);
    }

    #[test]
    fn process_app_identity_initializes_without_error() {
        init_process_app_identity();
    }

    #[test]
    fn repo_rc_and_manifest_declare_icon_version_and_per_monitor_v2_dpi() {
        let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("apps")
            .join("sling");
        let rc = std::fs::read_to_string(app_dir.join("sling.rc")).expect("sling.rc must exist");
        assert!(rc.contains("1 ICON"), "sling.rc must embed icon ID 1");
        assert!(
            rc.contains("1 RT_MANIFEST \"sling.manifest.xml\""),
            "sling.rc must embed sling.manifest.xml for gpui-fast host manifest mode"
        );
        assert!(
            rc.contains("1 VERSIONINFO"),
            "sling.rc must embed VERSIONINFO"
        );
        assert!(
            rc.contains("SLING_VER_MAJOR") && rc.contains("SLING_VER_STR"),
            "sling.rc must source version fields dynamically from Cargo metadata"
        );

        let manifest = std::fs::read_to_string(app_dir.join("sling.manifest.xml"))
            .expect("sling.manifest.xml must exist");
        assert!(manifest.contains("PerMonitorV2"));
        assert!(manifest.contains("Microsoft.Windows.Common-Controls"));
        assert!(manifest.contains("SegmentHeap"));
    }
}

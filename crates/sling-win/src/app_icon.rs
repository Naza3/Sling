use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON, LR_SHARED,
    LoadIconW, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW,
    WM_SETICON,
};
use windows::core::PCWSTR;

/// Resource ID matching `1 ICON` in `apps/sling/sling.rc`.
pub(crate) const APP_ICON_RESOURCE_ID: u16 = 1;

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

/// Loads the crisp DPI-matched Sling icon for the Windows notification tray (`SM_CXSMICON`),
/// falling back gracefully to `IDI_APPLICATION` in test binaries without `.res` linked.
pub(crate) fn load_tray_icon() -> HICON {
    // SAFETY: `GetSystemMetrics` and `LoadIconW(None, IDI_APPLICATION)` are standard Win32 calls.
    unsafe {
        let cx = GetSystemMetrics(SM_CXSMICON);
        let cy = GetSystemMetrics(SM_CYSMICON);
        if let Some(icon) = load_embedded_shared_icon(cx, cy) {
            return icon;
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

/// Applies the embedded multi-size Sling icon to both `ICON_BIG` (Taskbar / Alt+Tab) and
/// `ICON_SMALL` (small caption / window switchers) on the given GPUI window handle.
pub(crate) fn apply_window_app_icon(hwnd: HWND) {
    // SAFETY: Valid HWND and shared HICONs returned by `LoadImageW(..., LR_SHARED)`.
    unsafe {
        let big_w = GetSystemMetrics(SM_CXICON);
        let big_h = GetSystemMetrics(SM_CYICON);
        if let Some(big_icon) = load_embedded_shared_icon(big_w, big_h) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big_icon.0 as isize)),
            );
        }

        let sm_w = GetSystemMetrics(SM_CXSMICON);
        let sm_h = GetSystemMetrics(SM_CYSMICON);
        if let Some(sm_icon) = load_embedded_shared_icon(sm_w, sm_h) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(sm_icon.0 as isize)),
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
}

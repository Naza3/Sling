use std::sync::OnceLock;

use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HWND, POINT, RECT, SetLastError};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos,
    WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX, WINDOW_STYLE, WS_CAPTION, WS_EX_DLGMODALFRAME,
    WS_EX_WINDOWEDGE, WS_THICKFRAME,
};
use windows::core::{s, w};

const FRAME_STYLE_MASK: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;
const FRAME_EXSTYLE_MASK: u32 = WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0;

type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type AdjustWindowRectExForDpiFn = unsafe extern "system" fn(*mut RECT, u32, i32, u32, u32) -> i32;

pub(crate) fn query_window_dpi(hwnd: HWND) -> u32 {
    static FN: OnceLock<Option<GetDpiForWindowFn>> = OnceLock::new();
    let func = *FN.get_or_init(|| {
        // SAFETY: `user32.dll` is always loaded in Win32 GUI processes; `GetDpiForWindow` exists on Win10 1607+.
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc = GetProcAddress(user32, s!("GetDpiForWindow"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                GetDpiForWindowFn,
            >(proc))
        }
    });
    if let Some(get_dpi) = func {
        // SAFETY: Valid HWND passed to `GetDpiForWindow`.
        let dpi = unsafe { get_dpi(hwnd) };
        if dpi > 0 {
            return dpi;
        }
    }
    96
}

fn adjust_rect_for_dpi(rect: &mut RECT, style: u32, ex_style: u32, dpi: u32) -> bool {
    static FN: OnceLock<Option<AdjustWindowRectExForDpiFn>> = OnceLock::new();
    let func = *FN.get_or_init(|| {
        // SAFETY: `user32.dll` is always loaded in Win32 GUI processes; `AdjustWindowRectExForDpi` exists on Win10 1607+.
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc = GetProcAddress(user32, s!("AdjustWindowRectExForDpi"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                AdjustWindowRectExForDpiFn,
            >(proc))
        }
    });
    if let Some(adjust_dpi) = func {
        // SAFETY: Stack-allocated `RECT` passed to `AdjustWindowRectExForDpi` with no menu (`0`).
        return unsafe { adjust_dpi(rect, style, 0, ex_style, dpi) != 0 };
    }
    // SAFETY: Stack-allocated `RECT` passed to legacy `AdjustWindowRectEx` fallback.
    unsafe {
        AdjustWindowRectEx(rect, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex_style)).is_ok()
    }
}

fn checked_get_window_long(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> Option<u32> {
    // SAFETY: Standard Win32 `SetLastError` + `GetWindowLongW` disambiguation for zero returns.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let val = GetWindowLongW(hwnd, index);
        if val == 0 && GetLastError() != ERROR_SUCCESS {
            return None;
        }
        Some(val as u32)
    }
}

/// Clears non-client border flags so `GetClientRect == GetWindowRect` on Win10 / WCA blur paths.
pub(crate) fn strip_frame_style_bits(style: u32, ex_style: u32) -> (u32, u32) {
    (style & !FRAME_STYLE_MASK, ex_style & !FRAME_EXSTYLE_MASK)
}

/// Restores `WS_CAPTION` and `WS_EX_WINDOWEDGE` when leaving WCA blur (e.g. Win11 Mica or Solid).
pub(crate) fn restore_frame_style_bits(style: u32, ex_style: u32) -> (u32, u32) {
    (style | WS_CAPTION.0, ex_style | WS_EX_WINDOWEDGE.0)
}

/// Strips non-client borders for WCA blur paths. Returns `true` only if style bits actually changed.
pub(super) fn strip_win32_nonclient_frame(hwnd: HWND) -> bool {
    let Some(style) = checked_get_window_long(hwnd, GWL_STYLE) else {
        return false;
    };
    let Some(ex_style) = checked_get_window_long(hwnd, GWL_EXSTYLE) else {
        return false;
    };
    let (next_style, next_ex) = strip_frame_style_bits(style, ex_style);
    if next_style == style && next_ex == ex_style {
        return false;
    }
    // SAFETY: Validated HWND style/geometry update preserving visible client area coordinates.
    unsafe {
        let mut client = RECT::default();
        let mut origin = POINT::default();
        let has_client = GetClientRect(hwnd, &mut client).is_ok()
            && client.right > 0
            && client.bottom > 0
            && ClientToScreen(hwnd, &mut origin).as_bool();

        let _ = SetWindowLongW(hwnd, GWL_STYLE, next_style as i32);
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);
        if has_client {
            let _ = SetWindowPos(
                hwnd,
                None,
                origin.x,
                origin.y,
                client.right - client.left,
                client.bottom - client.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    true
}

/// Restores the standard Win32 frame in a **single** `SetWindowPos` call using `AdjustWindowRectExForDpi`
/// (with top inset zeroed to match GPUI's `WM_NCCALCSIZE`). Returns `true` only if style bits changed.
pub(super) fn restore_win32_standard_frame(hwnd: HWND) -> bool {
    let Some(style) = checked_get_window_long(hwnd, GWL_STYLE) else {
        return false;
    };
    let Some(ex_style) = checked_get_window_long(hwnd, GWL_EXSTYLE) else {
        return false;
    };
    let (next_style, next_ex) = restore_frame_style_bits(style, ex_style);
    if next_style == style && next_ex == ex_style {
        return false;
    }
    // SAFETY: Validated HWND style/geometry update preserving exact client rect in a single SetWindowPos.
    unsafe {
        let mut old_client = RECT::default();
        let mut old_origin = POINT::default();
        let has_client = GetClientRect(hwnd, &mut old_client).is_ok()
            && old_client.right > 0
            && old_client.bottom > 0
            && ClientToScreen(hwnd, &mut old_origin).as_bool();

        let _ = SetWindowLongW(hwnd, GWL_STYLE, next_style as i32);
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);

        if has_client {
            let mut desired = RECT {
                left: old_origin.x,
                top: old_origin.y,
                right: old_origin.x + (old_client.right - old_client.left),
                bottom: old_origin.y + (old_client.bottom - old_client.top),
            };
            let dpi = query_window_dpi(hwnd);
            if adjust_rect_for_dpi(&mut desired, next_style, next_ex, dpi) {
                // GPUI's `WM_NCCALCSIZE` restores `rgrc[0].top = saved_top`, so top inset is 0.
                desired.top = old_origin.y;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    desired.left,
                    desired.top,
                    desired.right - desired.left,
                    desired.bottom - desired.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                return true;
            }
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    true
}

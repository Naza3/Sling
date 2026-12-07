use std::ffi::c_void;
use std::mem::size_of;

use sling_core::BackdropStyle;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, GetCursorPos, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SW_HIDE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow,
};

#[repr(C)]
struct DwmMargins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, p_mar_inset: *const DwmMargins) -> i32;
}

/// Send/Sync wrapper around a Win32 `HWND` for cursor-monitor positioning and fast show/hide.
#[derive(Clone, Copy, Debug)]
pub struct NativeWindowHandle(pub isize);

impl NativeWindowHandle {
    pub fn from_raw_hwnd(hwnd: isize) -> Self {
        Self(hwnd)
    }

    pub fn from_window_handle(handle: raw_window_handle::WindowHandle<'_>) -> Option<Self> {
        match handle.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(win32) => Some(Self(win32.hwnd.get())),
            _ => None,
        }
    }

    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    /// Requests native Windows 11 rounded corners for our frameless floating launcher.
    pub fn apply_rounded_corners(self) {
        let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        // SAFETY: Valid HWND and stack-allocated DWM_WINDOW_CORNER_PREFERENCE.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast::<c_void>(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
        }
    }

    /// Applies Windows 11 native backdrop (`Acrylic` / `Mica` / `MicaAlt`), dark-mode
    /// immersive frame tint, and full-client `DwmExtendFrameIntoClientArea(-1)` sheet-of-glass
    /// extension so DWM frosted glass renders across the entire frameless client area.
    ///
    /// Returns `true` if `DWMWA_SYSTEMBACKDROP_TYPE` succeeded (Windows 11 22H2+), or `false`
    /// on older Windows builds where callers can gracefully fall back to `WindowBackgroundAppearance::Blurred`.
    pub fn apply_backdrop(self, style: BackdropStyle, dark_mode: bool) -> bool {
        let dark_val: i32 = i32::from(dark_mode);
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = match style {
            BackdropStyle::Acrylic => DWMSBT_TRANSIENTWINDOW,
            BackdropStyle::Mica => DWMSBT_MAINWINDOW,
            BackdropStyle::MicaAlt => DWMSBT_TABBEDWINDOW,
            BackdropStyle::Blur | BackdropStyle::Solid => DWMSBT_NONE,
        };
        let margins = if style == BackdropStyle::Solid {
            DwmMargins {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            }
        } else {
            // Required on Windows 11 frameless windows so DWM system backdrops paint behind client pixels.
            DwmMargins {
                left: -1,
                right: -1,
                top: -1,
                bottom: -1,
            }
        };
        // SAFETY: Valid HWND and stack-allocated Win32 DWM attributes/margins; unsupported OS versions return error and are safely ignored.
        unsafe {
            let _ = DwmExtendFrameIntoClientArea(self.0 as *mut c_void, &margins);
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            );
            DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok()
        }
    }

    /// Toggles the Win32 `HWND_TOPMOST` / `HWND_NOTOPMOST` z-order live without moving or stealing focus.
    pub fn set_always_on_top(self, always_on_top: bool) {
        let z_insert = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        // SAFETY: Standard Win32 z-order update on valid HWND.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                Some(z_insert),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Positions the launcher horizontally centered and at Raycast's golden upper-third
    /// (`26%` from top) on the monitor currently holding the mouse cursor, respecting DPI.
    pub fn position_on_cursor_monitor(self, always_on_top: bool) {
        let z_insert = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        // SAFETY: Standard Win32 cursor/monitor/window rect geometry queries.
        unsafe {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor).is_err() {
                return;
            }
            let mut rect = RECT::default();
            if GetWindowRect(self.hwnd(), &mut rect).is_err() {
                return;
            }
            let width_px = (rect.right - rect.left).max(400);
            let height_px = (rect.bottom - rect.top).max(300);

            let hmon = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut info).as_bool() {
                return;
            }

            let work = info.rcWork;
            let (x, clamped_y) = compute_window_position(
                work.left,
                work.top,
                work.right,
                work.bottom,
                width_px,
                height_px,
            );

            let _ = SetWindowPos(
                self.hwnd(),
                Some(z_insert),
                x,
                clamped_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Instant show + optional topmost + reliable foreground focus takeover.
    pub fn show_and_focus(self, always_on_top: bool) {
        let z_insert = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        // SAFETY: Standard Win32 ShowWindow + AttachThreadInput focus handover.
        unsafe {
            let hwnd = self.hwnd();
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetWindowPos(
                hwnd,
                Some(z_insert),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );

            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !fg.is_invalid() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };

            let attached = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(fg_tid, cur_tid, true).as_bool();
            let _ = AllowSetForegroundWindow(u32::MAX);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(fg_tid, cur_tid, false);
            }
        }
    }

    pub fn hide(self) {
        // SAFETY: Standard Win32 ShowWindow(SW_HIDE).
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: Standard Win32 visibility query.
        unsafe { IsWindowVisible(self.hwnd()).as_bool() }
    }
}

/// Computes horizontally centered, upper-third (`26%`) window origin on a monitor's
/// work area without ever panicking when `height_px` exceeds the work area (e.g. high DPI).
pub(crate) fn compute_window_position(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    width_px: i32,
    height_px: i32,
) -> (i32, i32) {
    let work_w = (work_right - work_left).max(0);
    let work_h = (work_bottom - work_top).max(0);
    let x = work_left + ((work_w - width_px).max(0)) / 2;

    if work_h <= height_px {
        return (x, work_top);
    }
    let raw_y = work_top + ((work_h - height_px) as f32 * 0.26) as i32;
    let max_y = work_bottom - height_px;
    let min_y = (work_top + 16).min(max_y);
    (x, raw_y.clamp(min_y, max_y))
}

#[cfg(test)]
mod tests {
    use super::compute_window_position;

    #[test]
    fn centers_and_places_upper_third_on_standard_monitor() {
        let (x, y) = compute_window_position(0, 0, 1920, 1040, 820, 548);
        assert_eq!(x, 550);
        assert!((100..=180).contains(&y));
    }

    #[test]
    fn handles_small_high_dpi_monitor_without_panicking() {
        // 720p laptop at 150% DPI where scaled height (822) exceeds work area height (680)
        let (x, y) = compute_window_position(0, 0, 1280, 680, 1230, 822);
        assert_eq!(x, 25);
        assert_eq!(y, 0);

        // Tight monitor where work_h - height_px < 16 (previously caused i32::clamp min > max panic)
        let (_, y_tight) = compute_window_position(0, 40, 1366, 600, 820, 550);
        assert_eq!(y_tight, 50);
    }

    #[test]
    fn supports_negative_coordinates_on_secondary_monitor() {
        let (x, y) = compute_window_position(-1920, -200, 0, 840, 820, 548);
        assert_eq!(x, -1370);
        assert!((-184..=292).contains(&y));
    }
}

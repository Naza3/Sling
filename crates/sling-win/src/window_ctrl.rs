use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, GetCursorPos, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow,
};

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

    /// Positions the launcher horizontally centered and at Raycast's golden upper-third
    /// (`26%` from top) on the monitor currently holding the mouse cursor, respecting DPI.
    pub fn position_on_cursor_monitor(self) {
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
            let work_w = (work.right - work.left).max(width_px);
            let work_h = (work.bottom - work.top).max(height_px);
            let x = work.left + (work_w - width_px) / 2;
            let y = work.top + ((work_h - height_px) as f32 * 0.26) as i32;
            let clamped_y = y.clamp(work.top + 16, (work.bottom - height_px).max(work.top));

            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                x,
                clamped_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Instant show + topmost + reliable foreground focus takeover.
    pub fn show_and_focus(self) {
        // SAFETY: Standard Win32 ShowWindow + AttachThreadInput focus handover.
        unsafe {
            let hwnd = self.hwnd();
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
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

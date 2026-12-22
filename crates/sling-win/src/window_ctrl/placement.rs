use std::mem::size_of;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
};
use windows::core::{s, w};

use super::frame;

type GetDpiForMonitorFn = unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;

pub(super) fn query_monitor_dpi(hmon: HMONITOR, fallback_hwnd: HWND) -> u32 {
    static FN: OnceLock<Option<GetDpiForMonitorFn>> = OnceLock::new();
    let func = *FN.get_or_init(|| {
        // SAFETY: `shcore.dll` is a standard Windows 8.1+ system library; `GetDpiForMonitor`
        // (MDT_EFFECTIVE_DPI = 0) queries per-monitor DPI cleanly without mutating window state.
        unsafe {
            let shcore = LoadLibraryW(w!("shcore.dll")).ok()?;
            let proc = GetProcAddress(shcore, s!("GetDpiForMonitor"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                GetDpiForMonitorFn,
            >(proc))
        }
    });
    if let Some(get_mon_dpi) = func {
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        // SAFETY: Stack-allocated `dpi_x`/`dpi_y` out-params passed to `GetDpiForMonitor`.
        if unsafe { get_mon_dpi(hmon, 0, &mut dpi_x, &mut dpi_y) } == 0 && dpi_x > 0 {
            return dpi_x;
        }
    }
    frame::query_window_dpi(fallback_hwnd)
}

/// Computes physical outer window `(width, height)` from logical client size, monitor DPI,
/// and live `(GetWindowRect - GetClientRect)` non-client frame insets.
pub(crate) fn compute_physical_outer_size(
    logical_w: f32,
    logical_h: f32,
    dpi: u32,
    frame_w: i32,
    frame_h: i32,
) -> (i32, i32) {
    let scale = (dpi.max(96) as f32) / 96.0;
    let phys_client_w = (logical_w.max(320.0) * scale).round() as i32;
    let phys_client_h = (logical_h.max(44.0) * scale).round() as i32;
    (
        phys_client_w + frame_w.max(0),
        phys_client_h + frame_h.max(0),
    )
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

/// Computes the outer `(x, y, width, height)` for an edge-to-edge fullscreen window whose visible
/// client area maps pixel-for-pixel onto `rcMonitor` (covering the taskbar cleanly).
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_fullscreen_outer_rect(
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
    left_inset: i32,
    top_inset: i32,
    right_inset: i32,
    bottom_inset: i32,
) -> (i32, i32, i32, i32) {
    let mon_w = (mon_right - mon_left).max(320);
    let mon_h = (mon_bottom - mon_top).max(240);
    let l = left_inset.max(0);
    let t = top_inset.max(0);
    let r = right_inset.max(0);
    let b = bottom_inset.max(0);
    (mon_left - l, mon_top - t, mon_w + l + r, mon_h + t + b)
}

/// Maximum plausible non-client DWM frame inset on a single edge (in physical pixels).
/// Anything larger indicates a transient/minimized rect (`IsIconic` returns `-32000`).
const MAX_PLAUSIBLE_FRAME_INSET_PX: i32 = 64;

/// Computes sanitized `(frame_w, frame_h)` from window and client dimensions, rejecting empty or
/// minimized rects and clamping against implausible transient Win32 geometry.
pub(crate) fn compute_bounded_frame_insets(
    win_w: i32,
    win_h: i32,
    client_w: i32,
    client_h: i32,
) -> (i32, i32) {
    if client_w <= 0 || client_h <= 0 || win_w <= 0 || win_h <= 0 {
        return (0, 0);
    }
    let fw = (win_w - client_w).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX * 2);
    let fh = (win_h - client_h).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX * 2);
    (fw, fh)
}

/// Computes sanitized `(left, top, right, bottom)` non-client insets from screen-space window
/// bounds and client origin/size, rejecting empty/minimized rects and capping each edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_bounded_client_insets(
    win_left: i32,
    win_top: i32,
    win_right: i32,
    win_bottom: i32,
    client_origin_x: i32,
    client_origin_y: i32,
    client_w: i32,
    client_h: i32,
) -> (i32, i32, i32, i32) {
    if client_w <= 0 || client_h <= 0 || win_right <= win_left || win_bottom <= win_top {
        return (0, 0, 0, 0);
    }
    let left = (client_origin_x - win_left).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX);
    let top = (client_origin_y - win_top).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX);
    let right = (win_right - (client_origin_x + client_w)).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX);
    let bottom = (win_bottom - (client_origin_y + client_h)).clamp(0, MAX_PLAUSIBLE_FRAME_INSET_PX);
    (left, top, right, bottom)
}

pub(super) fn live_frame_insets(hwnd: HWND) -> (i32, i32) {
    // SAFETY: Standard Win32 geometry queries on valid HWND.
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_ok() && GetClientRect(hwnd, &mut cr).is_ok() {
            return compute_bounded_frame_insets(
                wr.right - wr.left,
                wr.bottom - wr.top,
                cr.right - cr.left,
                cr.bottom - cr.top,
            );
        }
    }
    (0, 0)
}

fn live_client_insets(hwnd: HWND) -> (i32, i32, i32, i32) {
    // SAFETY: Standard Win32 window/client rect + ClientToScreen geometry query on valid HWND.
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        let mut origin = POINT::default();
        if GetWindowRect(hwnd, &mut wr).is_ok()
            && GetClientRect(hwnd, &mut cr).is_ok()
            && ClientToScreen(hwnd, &mut origin).as_bool()
        {
            return compute_bounded_client_insets(
                wr.left,
                wr.top,
                wr.right,
                wr.bottom,
                origin.x,
                origin.y,
                cr.right - cr.left,
                cr.bottom - cr.top,
            );
        }
    }
    (0, 0, 0, 0)
}

pub(super) fn query_cursor_monitor_info(fallback_hwnd: HWND) -> Option<(HMONITOR, MONITORINFO)> {
    // SAFETY: Standard Win32 cursor & monitor info queries with window-monitor fallback.
    unsafe {
        let mut cursor = POINT::default();
        let hmon = if GetCursorPos(&mut cursor).is_ok() {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(fallback_hwnd, MONITOR_DEFAULTTOPRIMARY)
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return None;
        }
        Some((hmon, info))
    }
}

pub(super) fn resize_client_logical(hwnd: HWND, logical_w: f32, logical_h: f32) {
    let dpi = frame::query_window_dpi(hwnd);
    let (fw, fh) = live_frame_insets(hwnd);
    let (outer_w, outer_h) = compute_physical_outer_size(logical_w, logical_h, dpi, fw, fh);
    // SAFETY: Standard Win32 resize on valid HWND.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            outer_w,
            outer_h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub(super) fn position_and_size_on_cursor_monitor(
    hwnd: HWND,
    logical_w: f32,
    logical_h: f32,
    anchor_full_h: f32,
    always_on_top: bool,
) {
    let z_insert = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let Some((hmon, info)) = query_cursor_monitor_info(hwnd) else {
        return;
    };
    let work = info.rcWork;
    let dpi = query_monitor_dpi(hmon, hwnd);
    let (fw, fh) = live_frame_insets(hwnd);
    let (width_px, height_px) = compute_physical_outer_size(logical_w, logical_h, dpi, fw, fh);
    let (_, anchor_height_px) =
        compute_physical_outer_size(logical_w, anchor_full_h.max(logical_h), dpi, fw, fh);
    let (x, clamped_y) = compute_window_position(
        work.left,
        work.top,
        work.right,
        work.bottom,
        width_px,
        anchor_height_px,
    );
    // SAFETY: Standard Win32 placement on valid HWND.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(z_insert),
            x,
            clamped_y,
            width_px,
            height_px,
            SWP_NOACTIVATE,
        );

        // Cross-DPI protection: snap back once if `WM_DPICHANGED` stomped our intended height.
        let post_dpi = query_monitor_dpi(hmon, hwnd);
        let (post_fw, post_fh) = live_frame_insets(hwnd);
        let (final_w, final_h) =
            compute_physical_outer_size(logical_w, logical_h, post_dpi, post_fw, post_fh);
        let (_, final_anchor_h) = compute_physical_outer_size(
            logical_w,
            anchor_full_h.max(logical_h),
            post_dpi,
            post_fw,
            post_fh,
        );
        let (final_x, final_y) = compute_window_position(
            work.left,
            work.top,
            work.right,
            work.bottom,
            final_w,
            final_anchor_h,
        );
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_ok()
            && (actual.left != final_x
                || actual.top != final_y
                || (actual.right - actual.left) != final_w
                || (actual.bottom - actual.top) != final_h)
        {
            let _ = SetWindowPos(
                hwnd,
                Some(z_insert),
                final_x,
                final_y,
                final_w,
                final_h,
                SWP_NOACTIVATE,
            );
        }
    }
}

/// Positions the window edge-to-edge across the cursor monitor's full `rcMonitor` (covering the
/// Windows Taskbar cleanly via `HWND_TOPMOST`), compensating for any non-client insets and
/// defending against cross-monitor `WM_DPICHANGED` size stomps.
pub(super) fn position_fullscreen_on_cursor_monitor(hwnd: HWND) {
    let Some((_, info)) = query_cursor_monitor_info(hwnd) else {
        return;
    };
    let mon = info.rcMonitor;
    let (li, ti, ri, bi) = live_client_insets(hwnd);
    let (x, y, w, h) =
        compute_fullscreen_outer_rect(mon.left, mon.top, mon.right, mon.bottom, li, ti, ri, bi);
    // SAFETY: Standard Win32 fullscreen placement on valid HWND.
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);

        let (pli, pti, pri, pbi) = live_client_insets(hwnd);
        let (fx, fy, fw, fh) = compute_fullscreen_outer_rect(
            mon.left, mon.top, mon.right, mon.bottom, pli, pti, pri, pbi,
        );
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_ok()
            && (actual.left != fx
                || actual.top != fy
                || (actual.right - actual.left) != fw
                || (actual.bottom - actual.top) != fh)
        {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), fx, fy, fw, fh, SWP_NOACTIVATE);
        }
    }
}

pub(super) fn position_on_cursor_monitor(hwnd: HWND, always_on_top: bool) {
    let z_insert = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let Some((_, info)) = query_cursor_monitor_info(hwnd) else {
        return;
    };
    // SAFETY: Standard Win32 window rect & placement queries on valid HWND.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        let width_px = (rect.right - rect.left).max(400);
        let height_px = (rect.bottom - rect.top).max(300);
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
            hwnd,
            Some(z_insert),
            x,
            clamped_y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

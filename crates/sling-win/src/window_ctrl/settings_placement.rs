use std::mem::size_of;

use sling_core::SettingsWindowBounds;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SW_RESTORE,
    SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos, ShowWindow, WINDOWPLACEMENT,
};

use super::{focus, placement};

/// Minimum visible horizontal intersection (px) required before we trust a persisted window
/// origin instead of recentering onto the online monitor's work area.
const MIN_VISIBLE_OVERLAP_X: i32 = 200;
/// Minimum visible titlebar band (px) inside the work area.
const MIN_VISIBLE_TITLEBAR_Y: i32 = 48;

/// Clamps a persisted Settings window rectangle onto an online monitor's `rcWork`, preserving
/// exact user placement when still visible and gracefully recentering when a previous external
/// display was unplugged or shrunk.
#[allow(clippy::too_many_arguments)]
pub(crate) fn clamp_settings_window_rect(
    saved_x: i32,
    saved_y: i32,
    saved_w: i32,
    saved_h: i32,
    min_w: i32,
    min_h: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32, i32, i32) {
    let work_w = (work_right - work_left).max(320);
    let work_h = (work_bottom - work_top).max(240);
    let clamped_min_w = min_w.min(work_w).max(320);
    let clamped_min_h = min_h.min(work_h).max(240);
    let w = saved_w.clamp(clamped_min_w, work_w);
    let h = saved_h.clamp(clamped_min_h, work_h);

    let overlap_x = (saved_x + w).min(work_right) - saved_x.max(work_left);
    let titlebar_visible =
        saved_y >= work_top - 8 && saved_y <= work_bottom - MIN_VISIBLE_TITLEBAR_Y;
    let is_substantially_visible = overlap_x >= MIN_VISIBLE_OVERLAP_X.min(w) && titlebar_visible;

    if is_substantially_visible {
        let max_x = (work_right - w).max(work_left);
        let max_y = (work_bottom - h).max(work_top);
        (
            saved_x.clamp(work_left, max_x),
            saved_y.clamp(work_top, max_y),
            w,
            h,
        )
    } else {
        let cx = work_left + ((work_w - w).max(0)) / 2;
        let cy = work_top + ((work_h - h).max(0)) / 2;
        (cx, cy, w, h)
    }
}

/// Positions and reveals the standalone native Settings window using persisted multi-monitor
/// bounds (clamped against online monitors) or centered default dimensions on the cursor monitor.
pub(super) fn position_and_show_settings_window(hwnd: HWND, saved: Option<SettingsWindowBounds>) {
    let (hmon, info, desired_rect, maximize) = if let Some(raw) = saved {
        let b = raw.sanitized();
        let probe = RECT {
            left: b.x,
            top: b.y,
            right: b.x.saturating_add(b.width as i32),
            bottom: b.y.saturating_add(b.height as i32),
        };
        // SAFETY: Standard Win32 monitor lookup by rect with primary fallback.
        let hmon = unsafe { MonitorFromRect(&probe, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Valid MONITORINFO struct with initialized cbSize.
        let ok = unsafe { GetMonitorInfoW(hmon, &mut info).as_bool() };
        if ok {
            let dpi = placement::query_monitor_dpi(hmon, hwnd);
            let scale = (dpi.max(96) as f32) / 96.0;
            let min_w = (SettingsWindowBounds::MIN_WIDTH as f32 * scale).round() as i32;
            let min_h = (SettingsWindowBounds::MIN_HEIGHT as f32 * scale).round() as i32;
            let work = info.rcWork;
            let clamped = clamp_settings_window_rect(
                b.x,
                b.y,
                b.width as i32,
                b.height as i32,
                min_w,
                min_h,
                work.left,
                work.top,
                work.right,
                work.bottom,
            );
            (hmon, info, clamped, b.maximized)
        } else {
            let Some((hmon, info)) = placement::query_cursor_monitor_info(hwnd) else {
                // SAFETY: Fallback plain reveal on valid HWND.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                    let _ = SetForegroundWindow(hwnd);
                }
                return;
            };
            let rect = default_centered_rect(hwnd, hmon, info);
            (hmon, info, rect, b.maximized)
        }
    } else {
        let Some((hmon, info)) = placement::query_cursor_monitor_info(hwnd) else {
            // SAFETY: Fallback plain reveal on valid HWND.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            }
            return;
        };
        let rect = default_centered_rect(hwnd, hmon, info);
        (hmon, info, rect, false)
    };

    let (x, y, w, h) = desired_rect;
    // SAFETY: Standard Win32 window positioning & show on valid HWND.
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        // Defend against cross-monitor WM_DPICHANGED size stomps once before reveal.
        let post_dpi = placement::query_monitor_dpi(hmon, hwnd);
        let scale = (post_dpi.max(96) as f32) / 96.0;
        let min_w = (SettingsWindowBounds::MIN_WIDTH as f32 * scale).round() as i32;
        let min_h = (SettingsWindowBounds::MIN_HEIGHT as f32 * scale).round() as i32;
        let work = info.rcWork;
        let (fx, fy, fw, fh) = clamp_settings_window_rect(
            x,
            y,
            w,
            h,
            min_w,
            min_h,
            work.left,
            work.top,
            work.right,
            work.bottom,
        );
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_ok()
            && (actual.left != fx
                || actual.top != fy
                || (actual.right - actual.left) != fw
                || (actual.bottom - actual.top) != fh)
        {
            let _ = SetWindowPos(hwnd, None, fx, fy, fw, fh, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let _ = ShowWindow(
            hwnd,
            if maximize {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNORMAL
            },
        );
    }
    let _ = focus::focus_visible_window(hwnd);
}

fn default_centered_rect(
    hwnd: HWND,
    hmon: windows::Win32::Graphics::Gdi::HMONITOR,
    info: MONITORINFO,
) -> (i32, i32, i32, i32) {
    let dpi = placement::query_monitor_dpi(hmon, hwnd);
    let scale = (dpi.max(96) as f32) / 96.0;
    let def_w = (SettingsWindowBounds::DEFAULT_WIDTH as f32 * scale).round() as i32;
    let def_h = (SettingsWindowBounds::DEFAULT_HEIGHT as f32 * scale).round() as i32;
    let min_w = (SettingsWindowBounds::MIN_WIDTH as f32 * scale).round() as i32;
    let min_h = (SettingsWindowBounds::MIN_HEIGHT as f32 * scale).round() as i32;
    let work = info.rcWork;
    let w = def_w.clamp(
        min_w.min(work.right - work.left),
        (work.right - work.left).max(320),
    );
    let h = def_h.clamp(
        min_h.min(work.bottom - work.top),
        (work.bottom - work.top).max(240),
    );
    let x = work.left + ((work.right - work.left - w).max(0)) / 2;
    let y = work.top + ((work.bottom - work.top - h).max(0)) / 2;
    (x, y, w, h)
}

/// Captures the Settings window's physical screen-space normal rect + maximized state so reopening
/// restores exact position & size (and unmaximizing returns to the remembered normal size).
pub(super) fn capture_settings_window_bounds(hwnd: HWND) -> Option<SettingsWindowBounds> {
    // SAFETY: Standard Win32 state & geometry queries on valid HWND.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let maximized = IsZoomed(hwnd).as_bool();
        if !maximized {
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_err() {
                return None;
            }
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            if w <= 0 || h <= 0 {
                return None;
            }
            return Some(
                SettingsWindowBounds {
                    x: wr.left,
                    y: wr.top,
                    width: w as u32,
                    height: h as u32,
                    maximized: false,
                }
                .sanitized(),
            );
        }

        // Maximized: read `rcNormalPosition` (workspace coords) and translate back to screen coords
        // using the window monitor's `(rcWork - rcMonitor)` offset so restoration is exact.
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut wp).is_err() {
            return None;
        }
        let nr = wp.rcNormalPosition;
        let w = nr.right - nr.left;
        let h = nr.bottom - nr.top;
        if w <= 0 || h <= 0 {
            return None;
        }
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (dx, dy) = if GetMonitorInfoW(hmon, &mut info).as_bool() {
            (
                info.rcWork.left - info.rcMonitor.left,
                info.rcWork.top - info.rcMonitor.top,
            )
        } else {
            (0, 0)
        };
        Some(
            SettingsWindowBounds {
                x: nr.left + dx,
                y: nr.top + dy,
                width: w as u32,
                height: h as u32,
                maximized: true,
            }
            .sanitized(),
        )
    }
}

/// Positions a fixed-size studio dialog (e.g. Welcome Guide) centered on the cursor monitor's
/// work area with per-monitor DPI + live frame inset compensation and reveals it as a normal
/// non-topmost window.
pub(super) fn position_and_show_centered_window(hwnd: HWND, logical_w: f32, logical_h: f32) {
    let Some((hmon, info)) = placement::query_cursor_monitor_info(hwnd) else {
        // SAFETY: Fallback reveal on valid HWND.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    };
    let work = info.rcWork;
    let work_w = (work.right - work.left).max(320);
    let work_h = (work.bottom - work.top).max(240);
    let dpi = placement::query_monitor_dpi(hmon, hwnd);
    let (fw, fh) = placement::live_frame_insets(hwnd);
    let (raw_w, raw_h) = placement::compute_physical_outer_size(logical_w, logical_h, dpi, fw, fh);
    let w = raw_w.min(work_w);
    let h = raw_h.min(work_h);
    let x = work.left + ((work_w - w).max(0)) / 2;
    let y = work.top + ((work_h - h).max(0)) / 2;

    // SAFETY: Standard Win32 placement & reveal on valid HWND.
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let post_dpi = placement::query_monitor_dpi(hmon, hwnd);
        let (post_fw, post_fh) = placement::live_frame_insets(hwnd);
        let (pw, ph) = placement::compute_physical_outer_size(
            logical_w, logical_h, post_dpi, post_fw, post_fh,
        );
        let fw_clamped = pw.min(work_w);
        let fh_clamped = ph.min(work_h);
        let fx = work.left + ((work_w - fw_clamped).max(0)) / 2;
        let fy = work.top + ((work_h - fh_clamped).max(0)) / 2;
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_ok()
            && (actual.left != fx
                || actual.top != fy
                || (actual.right - actual.left) != fw_clamped
                || (actual.bottom - actual.top) != fh_clamped)
        {
            let _ = SetWindowPos(
                hwnd,
                None,
                fx,
                fy,
                fw_clamped,
                fh_clamped,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    let _ = focus::focus_visible_window(hwnd);
}

/// Brings an already-open Settings window to the foreground, restoring it only if minimized.
pub(super) fn restore_and_focus_settings_window(hwnd: HWND) {
    // SAFETY: Standard Win32 restore & foreground activation on valid HWND.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }
    let _ = focus::focus_visible_window(hwnd);
}

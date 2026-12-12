mod backdrop;
mod focus;
mod frame;

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use sling_core::BackdropStyle;
use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HWND, POINT, RECT, SetLastError};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClientRect, GetCursorPos, GetWindowLongW, GetWindowRect, HWND_NOTOPMOST,
    HWND_TOPMOST, IsWindowVisible, SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos, ShowWindow, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};
use windows::core::{s, w};

type GetDpiForMonitorFn = unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;

fn query_monitor_dpi(hmon: HMONITOR, fallback_hwnd: HWND) -> u32 {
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

fn live_frame_insets(hwnd: HWND) -> (i32, i32) {
    // SAFETY: Standard Win32 geometry queries on valid HWND.
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_ok() && GetClientRect(hwnd, &mut cr).is_ok() {
            let fw = ((wr.right - wr.left) - (cr.right - cr.left)).max(0);
            let fh = ((wr.bottom - wr.top) - (cr.bottom - cr.top)).max(0);
            return (fw, fh);
        }
    }
    (0, 0)
}

/// Converts a standard window's `GWL_EXSTYLE` into a floating launcher tool window by clearing
/// `WS_EX_APPWINDOW` and setting `WS_EX_TOOLWINDOW` (hidden from Taskbar and Alt+Tab) while
/// preserving DirectComposition, topmost, and frame bits.
pub(crate) fn apply_tool_window_ex_style_bits(ex_style: u32) -> u32 {
    (ex_style & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0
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

    /// Marks the launcher window as a floating `WS_EX_TOOLWINDOW` (clearing `WS_EX_APPWINDOW`)
    /// so it never appears on the Windows Taskbar or in `Alt+Tab`. Call while the window is
    /// hidden before its first reveal to guarantee zero taskbar button flash.
    pub fn apply_tool_window_style(self) {
        let hwnd = self.hwnd();
        // SAFETY: Standard Win32 `GWL_EXSTYLE` query/update + `SWP_FRAMECHANGED` on valid HWND.
        unsafe {
            SetLastError(ERROR_SUCCESS);
            let raw = GetWindowLongW(hwnd, GWL_EXSTYLE);
            if raw == 0 && GetLastError() != ERROR_SUCCESS {
                return;
            }
            let current = raw as u32;
            let next = apply_tool_window_ex_style_bits(current);
            if next == current {
                return;
            }
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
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

    /// Assigns the embedded multi-size Sling icon to the window's Taskbar & Alt+Tab slots.
    pub fn apply_app_icon(self) {
        crate::app_icon::apply_window_app_icon(self.hwnd());
    }

    /// Applies OS-appropriate native frosted glass (`Acrylic` / `Mica` / `MicaAlt` / `Blur` / `Solid`),
    /// skipping redundant Win11 DWM IPC when the exact state is already active on this HWND.
    pub fn apply_backdrop(self, style: BackdropStyle, dark_mode: bool) -> bool {
        self.apply_backdrop_inner(style, dark_mode, false)
    }

    /// Forces a full Win32 backdrop application (bypassing the Win11 DWM cache) for explicit
    /// material/theme transitions and OS `WM_SETTINGCHANGE` appearance resyncs.
    pub fn apply_backdrop_forced(self, style: BackdropStyle, dark_mode: bool) -> bool {
        self.apply_backdrop_inner(style, dark_mode, true)
    }

    fn apply_backdrop_inner(self, style: BackdropStyle, dark_mode: bool, force: bool) -> bool {
        let hwnd = self.hwnd();
        let outcome = backdrop::apply_backdrop_to_hwnd(hwnd, style, dark_mode, force);
        if outcome.frame_changed {
            crate::app_icon::apply_window_app_icon(hwnd);
        }
        let _ = focus::ensure_keyboard_focus(hwnd);
        outcome.dwm_supported
    }

    /// Returns `true` when cold-start reveal should re-apply the backdrop after `ShowWindow`
    /// (`Blur` or Win10 WCA glass paths).
    pub fn needs_post_show_backdrop_refresh(self, style: BackdropStyle) -> bool {
        backdrop::requires_post_show_backdrop_refresh(
            style,
            backdrop::is_win11_backdrop_supported(),
        )
    }

    /// Ensures Win32 keyboard focus (`GetFocus() == hwnd`) when our window is already visible and
    /// holds foreground status, without stealing focus from other applications.
    pub fn ensure_keyboard_focus(self) -> bool {
        focus::ensure_keyboard_focus(self.hwnd())
    }

    /// Explicitly activates a visible launcher window and claims Win32 keyboard focus (e.g. after
    /// external file drop or returning from a cancelled native Windows confirmation dialog).
    pub fn focus_if_visible(self) -> bool {
        focus::focus_visible_window(self.hwnd())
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

    /// Resizes the window to exact logical client dimensions using live DPI and live
    /// `(GetWindowRect - GetClientRect)` insets (bypassing GPUI's stale cached `border_offset`).
    pub fn resize_client_logical(self, logical_w: f32, logical_h: f32) {
        let hwnd = self.hwnd();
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
        let _ = focus::ensure_keyboard_focus(hwnd);
    }

    /// Positions AND sizes the launcher at exact logical client dimensions on the cursor monitor.
    /// The top `y` coordinate is anchored using `anchor_full_h` (expanded height) so Compact mode
    /// opens at the exact same Raycast upper-third line and grows downward with zero vertical jump.
    pub fn position_and_size_on_cursor_monitor(
        self,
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
        let hwnd = self.hwnd();
        // SAFETY: Standard Win32 cursor/monitor/window geometry queries and placement.
        unsafe {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor).is_err() {
                return;
            }
            let hmon = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut info).as_bool() {
                return;
            }
            let dpi = query_monitor_dpi(hmon, hwnd);
            let (fw, fh) = live_frame_insets(hwnd);
            let (width_px, height_px) =
                compute_physical_outer_size(logical_w, logical_h, dpi, fw, fh);
            let (_, anchor_height_px) =
                compute_physical_outer_size(logical_w, anchor_full_h.max(logical_h), dpi, fw, fh);

            let work = info.rcWork;
            let (x, clamped_y) = compute_window_position(
                work.left,
                work.top,
                work.right,
                work.bottom,
                width_px,
                anchor_height_px,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(z_insert),
                x,
                clamped_y,
                width_px,
                height_px,
                SWP_NOACTIVATE,
            );

            // Cross-DPI protection: when moving to a monitor with a different DPI, Windows fires
            // `WM_DPICHANGED` synchronously and GPUI applies the OS `suggested_rect` (scaled from
            // the window's *previous* height, e.g. 548px instead of Compact 58px). Re-verify using
            // post-move DPI & frame insets and snap back once if stomped.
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

    /// Positions the launcher horizontally centered and at Raycast's golden upper-third (`26%`)
    /// on the cursor monitor using its current physical window dimensions.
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

    /// Instant show + optional topmost + reliable foreground and Win32 keyboard focus takeover.
    pub fn show_and_focus(self, always_on_top: bool) {
        focus::show_and_focus_hwnd(self.hwnd(), always_on_top);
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
    use sling_core::BackdropStyle;

    use super::backdrop::{
        ACCENT_DISABLED, ACCENT_ENABLE_ACRYLICBLURBEHIND, ACCENT_ENABLE_BLURBEHIND,
        backdrop_uses_stripped_frame, requires_post_show_backdrop_refresh,
        should_skip_redundant_win11_dwm, win10_accent_policy,
    };
    use super::frame::{restore_frame_style_bits, strip_frame_style_bits};
    use super::{
        apply_tool_window_ex_style_bits, compute_physical_outer_size, compute_window_position,
    };

    #[test]
    fn win11_dwm_material_switches_do_not_strip_frame_or_require_post_show_refresh() {
        for style in [
            BackdropStyle::Acrylic,
            BackdropStyle::Mica,
            BackdropStyle::MicaAlt,
            BackdropStyle::Solid,
        ] {
            assert!(
                !backdrop_uses_stripped_frame(style, true),
                "Win11 {style:?} must stay on standard DWM frame"
            );
            assert!(
                !requires_post_show_backdrop_refresh(style, true),
                "Win11 {style:?} must not trigger redundant post-show backdrop refresh"
            );
        }
        assert!(backdrop_uses_stripped_frame(BackdropStyle::Blur, true));
        assert!(requires_post_show_backdrop_refresh(
            BackdropStyle::Blur,
            true
        ));
        // On Windows 10, all glass backdrops use stripped WCA frame + post-show refresh.
        for style in [
            BackdropStyle::Acrylic,
            BackdropStyle::Mica,
            BackdropStyle::MicaAlt,
            BackdropStyle::Blur,
        ] {
            assert!(backdrop_uses_stripped_frame(style, false));
            assert!(requires_post_show_backdrop_refresh(style, false));
        }
        assert!(!backdrop_uses_stripped_frame(BackdropStyle::Solid, false));
        assert!(!requires_post_show_backdrop_refresh(
            BackdropStyle::Solid,
            false
        ));
    }

    #[test]
    fn win11_dwm_cache_skips_only_identical_native_dwm_state() {
        let cached = Some((0x1234, BackdropStyle::Acrylic, false));
        assert!(should_skip_redundant_win11_dwm(
            cached,
            0x1234,
            BackdropStyle::Acrylic,
            false,
            false,
            true
        ));
        // Must NOT skip if dark mode, style, or HWND changed, or if WCA / Win10 / Blur is used.
        assert!(!should_skip_redundant_win11_dwm(
            cached,
            0x1234,
            BackdropStyle::Acrylic,
            true,
            false,
            true
        ));
        assert!(!should_skip_redundant_win11_dwm(
            cached,
            0x1234,
            BackdropStyle::Mica,
            false,
            false,
            true
        ));
        assert!(!should_skip_redundant_win11_dwm(
            cached,
            0x9999,
            BackdropStyle::Acrylic,
            false,
            false,
            true
        ));
        assert!(!should_skip_redundant_win11_dwm(
            cached,
            0x1234,
            BackdropStyle::Acrylic,
            false,
            true,
            true
        ));
        assert!(!should_skip_redundant_win11_dwm(
            cached,
            0x1234,
            BackdropStyle::Acrylic,
            false,
            false,
            false
        ));
        assert!(!should_skip_redundant_win11_dwm(
            Some((0x1234, BackdropStyle::Blur, false)),
            0x1234,
            BackdropStyle::Blur,
            false,
            false,
            true
        ));
    }

    #[test]
    fn tool_window_ex_style_clears_appwindow_and_sets_toolwindow_across_frame_changes() {
        let initial_ex = 0x0024_0108; // NOREDIRECTIONBITMAP | APPWINDOW | WINDOWEDGE | TOPMOST
        let tool_ex = apply_tool_window_ex_style_bits(initial_ex);
        assert_eq!(tool_ex & 0x0004_0000, 0, "WS_EX_APPWINDOW must be cleared");
        assert_ne!(tool_ex & 0x0000_0080, 0, "WS_EX_TOOLWINDOW must be set");
        assert_eq!(
            tool_ex & 0x0020_0108,
            0x0020_0108,
            "unrelated ex-style bits must be preserved"
        );
        assert_eq!(apply_tool_window_ex_style_bits(tool_ex), tool_ex);

        // Backdrop strip/restore on Win10/Win11 must preserve WS_EX_TOOLWINDOW and keep APPWINDOW off.
        let (_, stripped_ex) = strip_frame_style_bits(0x14C8_0000, tool_ex);
        assert_ne!(stripped_ex & 0x0000_0080, 0);
        assert_eq!(stripped_ex & 0x0004_0000, 0);
        let (_, restored_ex) = restore_frame_style_bits(0x1408_0000, stripped_ex);
        assert_ne!(restored_ex & 0x0000_0080, 0);
        assert_eq!(restored_ex & 0x0004_0000, 0);
    }

    #[test]
    fn strip_and_restore_frame_styles_preserve_core_window_flags() {
        let style = 0x14C8_0000;
        let ex_style = 0x0024_0100;

        let (stripped, stripped_ex) = strip_frame_style_bits(style, ex_style);
        assert_eq!(stripped, 0x1408_0000);
        assert_eq!(stripped_ex, 0x0024_0000);
        assert_eq!(
            strip_frame_style_bits(stripped, stripped_ex),
            (stripped, stripped_ex)
        );

        let (restored, restored_ex) = restore_frame_style_bits(stripped, stripped_ex);
        assert_eq!(restored, style);
        assert_eq!(restored_ex, ex_style);
    }

    #[test]
    fn physical_outer_size_scales_by_dpi_and_live_insets() {
        assert_eq!(
            compute_physical_outer_size(820.0, 548.0, 96, 0, 0),
            (820, 548)
        );
        assert_eq!(
            compute_physical_outer_size(820.0, 548.0, 120, 0, 0),
            (1025, 685)
        );
        assert_eq!(
            compute_physical_outer_size(820.0, 548.0, 96, 16, 8),
            (836, 556)
        );
        // Compact single-bar height (~58px) must NOT be clamped up to 240px.
        assert_eq!(
            compute_physical_outer_size(820.0, 58.0, 96, 0, 0),
            (820, 58)
        );
    }

    #[test]
    fn win10_accent_policy_uses_flags_2_and_nonzero_alpha_for_glass() {
        assert_eq!(
            win10_accent_policy(BackdropStyle::Solid, false),
            (ACCENT_DISABLED, 0, 0)
        );
        assert_eq!(
            win10_accent_policy(BackdropStyle::Blur, false),
            (ACCENT_ENABLE_BLURBEHIND, 2, 0)
        );
        let (state, flags, abgr_light) = win10_accent_policy(BackdropStyle::Acrylic, false);
        assert_eq!(state, ACCENT_ENABLE_ACRYLICBLURBEHIND);
        assert_eq!(flags, 2);
        assert!(abgr_light >> 24 >= 1);

        let (mica_state, mica_flags, abgr_dark) = win10_accent_policy(BackdropStyle::Mica, true);
        assert_eq!(mica_state, ACCENT_ENABLE_ACRYLICBLURBEHIND);
        assert_eq!(mica_flags, 2);
        assert!(abgr_dark >> 24 >= 1);
    }

    #[test]
    fn centers_and_places_upper_third_on_standard_monitor() {
        let (x, y) = compute_window_position(0, 0, 1920, 1040, 820, 548);
        assert_eq!(x, 550);
        assert!((100..=180).contains(&y));
    }

    #[test]
    fn handles_small_high_dpi_monitor_without_panicking() {
        let (x, y) = compute_window_position(0, 0, 1280, 680, 1230, 822);
        assert_eq!(x, 25);
        assert_eq!(y, 0);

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

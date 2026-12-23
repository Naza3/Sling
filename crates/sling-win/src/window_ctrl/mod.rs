mod backdrop;
mod backdrop_state;
mod focus;
mod frame;
mod placement;
mod settings_placement;

use std::ffi::c_void;
use std::mem::size_of;

use sling_core::{BackdropStyle, SettingsWindowBounds};
use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HWND, SetLastError};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SW_HIDE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW,
    SetWindowPos, ShowWindow, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// Converts a standard window's `GWL_EXSTYLE` into a floating launcher tool window by clearing
/// `WS_EX_APPWINDOW` and setting `WS_EX_TOOLWINDOW` (hidden from Taskbar and Alt+Tab) while
/// preserving DirectComposition, topmost, and frame bits.
pub(crate) fn apply_tool_window_ex_style_bits(ex_style: u32) -> u32 {
    (ex_style & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0
}

/// Returns `true` on Windows 11 22H2+ where native DWM system backdrops (`Acrylic`/`Mica`/`MicaAlt`)
/// can be applied to standard resizable windows while preserving `WS_CAPTION | WS_THICKFRAME`.
pub fn supports_win11_backdrop() -> bool {
    backdrop::is_win11_backdrop_supported()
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

    /// Toggles Windows 11 native DWM rounded corners (`DWMWCP_ROUND` for floating palettes,
    /// `DWMWCP_DONOTROUND` for edge-to-edge fullscreen Launchpad).
    pub fn set_rounded_corners(self, rounded: bool) {
        let pref: DWM_WINDOW_CORNER_PREFERENCE = if rounded {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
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

    /// Requests native Windows 11 rounded corners for our frameless floating launcher.
    pub fn apply_rounded_corners(self) {
        self.set_rounded_corners(true);
    }

    /// Assigns the embedded multi-size Sling icon to the window's Taskbar & Alt+Tab slots.
    pub fn apply_app_icon(self) {
        crate::app_icon::apply_window_app_icon(self.hwnd());
    }

    /// Applies OS-appropriate native frosted glass (`Acrylic` / `Mica` / `MicaAlt` / `Blur` / `Solid`),
    /// skipping redundant Win11 DWM IPC when the exact state is already active on this HWND.
    pub fn apply_backdrop(self, style: BackdropStyle, dark_mode: bool) -> bool {
        self.apply_backdrop_inner(style, dark_mode, false, false)
    }

    /// Forces a full Win32 backdrop application (bypassing the Win11 DWM cache) for explicit
    /// material/theme transitions and OS `WM_SETTINGCHANGE` appearance resyncs.
    pub fn apply_backdrop_forced(self, style: BackdropStyle, dark_mode: bool) -> bool {
        self.apply_backdrop_inner(style, dark_mode, true, false)
    }

    /// Applies backdrop & dark/light titlebar theming to a standard resizable window (e.g.
    /// standalone Settings) while strictly preserving its native `WS_CAPTION | WS_THICKFRAME`
    /// chrome and Aero Snap behavior across Windows 10 and Windows 11.
    pub fn apply_settings_backdrop(self, style: BackdropStyle, dark_mode: bool) -> bool {
        self.apply_backdrop_inner(style, dark_mode, true, true)
    }

    /// Prunes cached per-HWND WCA/DWM backdrop state when a transient window (Settings) closes.
    pub fn release_backdrop_state(self) {
        backdrop_state::release_hwnd_backdrop_state(self.hwnd());
    }

    fn apply_backdrop_inner(
        self,
        style: BackdropStyle,
        dark_mode: bool,
        force: bool,
        preserve_native_frame: bool,
    ) -> bool {
        let hwnd = self.hwnd();
        let outcome =
            backdrop::apply_backdrop_to_hwnd(hwnd, style, dark_mode, force, preserve_native_frame);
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
        placement::resize_client_logical(hwnd, logical_w, logical_h);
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
        placement::position_and_size_on_cursor_monitor(
            self.hwnd(),
            logical_w,
            logical_h,
            anchor_full_h,
            always_on_top,
        );
    }

    /// Expands the launcher edge-to-edge across the cursor monitor (`rcMonitor`, covering the
    /// taskbar cleanly with zero rounded corners) for Fullscreen Launchpad mode.
    pub fn position_fullscreen_on_cursor_monitor(self) {
        self.set_rounded_corners(false);
        let hwnd = self.hwnd();
        placement::position_fullscreen_on_cursor_monitor(hwnd);
        let _ = focus::ensure_keyboard_focus(hwnd);
    }

    /// Restores rounded corners and positions the launcher back in floating palette geometry
    /// on the cursor monitor when exiting Fullscreen Launchpad mode.
    pub fn restore_floating_on_cursor_monitor(
        self,
        logical_w: f32,
        logical_h: f32,
        anchor_full_h: f32,
        always_on_top: bool,
    ) {
        self.set_rounded_corners(true);
        let hwnd = self.hwnd();
        placement::position_and_size_on_cursor_monitor(
            hwnd,
            logical_w,
            logical_h,
            anchor_full_h,
            always_on_top,
        );
        let _ = focus::ensure_keyboard_focus(hwnd);
    }

    /// While hidden in tray residency, shrinks a previously fullscreen HWND back to compact
    /// floating bounds so DirectComposition releases full-monitor 2K/4K swapchain memory.
    pub fn shrink_hidden_to_floating(self, logical_w: f32, logical_h: f32) {
        if self.is_visible() {
            return;
        }
        self.set_rounded_corners(true);
        placement::resize_client_logical(self.hwnd(), logical_w, logical_h);
    }

    /// Positions the launcher horizontally centered and at Raycast's golden upper-third (`26%`)
    /// on the cursor monitor using its current physical window dimensions.
    pub fn position_on_cursor_monitor(self, always_on_top: bool) {
        placement::position_on_cursor_monitor(self.hwnd(), always_on_top);
    }

    /// Instant show + optional topmost + reliable foreground and Win32 keyboard focus takeover.
    pub fn show_and_focus(self, always_on_top: bool) {
        focus::show_and_focus_hwnd(self.hwnd(), always_on_top);
    }

    /// Positions and reveals the standalone resizable Settings window using persisted bounds
    /// (clamped onto online monitors) or centered default dimensions on the cursor monitor.
    pub fn position_and_show_settings(self, saved: Option<SettingsWindowBounds>) {
        settings_placement::position_and_show_settings_window(self.hwnd(), saved);
    }

    /// Positions a fixed-size borderless studio dialog (e.g. Welcome Guide) dead-center on the
    /// cursor monitor's work area with DPI & live frame inset compensation and reveals it cleanly.
    pub fn position_and_show_centered(self, logical_w: f32, logical_h: f32) {
        settings_placement::position_and_show_centered_window(self.hwnd(), logical_w, logical_h);
    }

    /// Reads the standalone Settings window's physical screen-space normal rect + maximized state.
    pub fn capture_settings_bounds(self) -> Option<SettingsWindowBounds> {
        settings_placement::capture_settings_window_bounds(self.hwnd())
    }

    /// Restores (if minimized) and brings an already-open Settings window to the foreground.
    pub fn restore_and_focus_settings(self) {
        settings_placement::restore_and_focus_settings_window(self.hwnd());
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

#[cfg(test)]
mod tests {
    use sling_core::BackdropStyle;

    use super::apply_tool_window_ex_style_bits;
    use super::backdrop::{
        ACCENT_DISABLED, ACCENT_ENABLE_ACRYLICBLURBEHIND, ACCENT_ENABLE_BLURBEHIND,
        backdrop_uses_stripped_frame, effective_frame_preserving_backdrop,
        requires_post_show_backdrop_refresh, should_skip_redundant_win11_dwm, win10_accent_policy,
    };
    use super::backdrop_state::BackdropStateTracker;
    use super::frame::{restore_frame_style_bits, strip_frame_style_bits};
    use super::placement::{
        compute_bounded_client_insets, compute_bounded_frame_insets, compute_fullscreen_outer_rect,
        compute_physical_outer_size, compute_window_position,
    };
    use super::settings_placement::clamp_settings_window_rect;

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
        let initial_ex = 0x0024_0108;
        let tool_ex = apply_tool_window_ex_style_bits(initial_ex);
        assert_eq!(tool_ex & 0x0004_0000, 0, "WS_EX_APPWINDOW must be cleared");
        assert_ne!(tool_ex & 0x0000_0080, 0, "WS_EX_TOOLWINDOW must be set");
        assert_eq!(tool_ex & 0x0020_0108, 0x0020_0108);
        assert_eq!(apply_tool_window_ex_style_bits(tool_ex), tool_ex);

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
        assert_eq!(
            compute_physical_outer_size(820.0, 58.0, 96, 0, 0),
            (820, 58)
        );
    }

    #[test]
    fn fullscreen_outer_rect_covers_full_monitor_and_compensates_frame_insets() {
        assert_eq!(
            compute_fullscreen_outer_rect(0, 0, 1920, 1080, 0, 0, 0, 0),
            (0, 0, 1920, 1080)
        );
        assert_eq!(
            compute_fullscreen_outer_rect(0, 0, 2560, 1440, 8, 0, 8, 8),
            (-8, 0, 2576, 1448)
        );
        // Secondary monitor to the left with negative coordinates.
        assert_eq!(
            compute_fullscreen_outer_rect(-1920, -120, 0, 960, 7, 0, 7, 7),
            (-1927, -120, 1934, 1087)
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

    #[test]
    fn bounded_insets_reject_minimized_rects_and_clamp_implausible_edges() {
        // Minimized (`IsIconic`) HWND reports (-32000, -32000) window rect with 0x0 client rect.
        assert_eq!(
            compute_bounded_client_insets(-32000, -32000, -31840, -31972, 0, 0, 0, 0),
            (0, 0, 0, 0)
        );
        assert_eq!(compute_bounded_frame_insets(160, 28, 0, 0), (0, 0));
        // Typical Win11 invisible resize border (8px left/right/bottom, 0px top) passes intact.
        assert_eq!(
            compute_bounded_client_insets(100, 100, 936, 656, 108, 100, 820, 548),
            (8, 0, 8, 8)
        );
        assert_eq!(compute_bounded_frame_insets(836, 556, 820, 548), (16, 8));
        // Implausibly large transient offsets are clamped cleanly to <= 64px per edge.
        assert_eq!(
            compute_bounded_client_insets(-500, -500, 2000, 2000, 0, 0, 800, 600),
            (64, 64, 64, 64)
        );
    }

    #[test]
    fn settings_window_bounds_preserve_visible_position_and_recenter_unplugged_monitors() {
        // Normal visible placement on primary 1920x1040 work area stays exact.
        assert_eq!(
            clamp_settings_window_rect(320, 140, 900, 640, 680, 500, 0, 0, 1920, 1040),
            (320, 140, 900, 640)
        );
        // Saved on unplugged right-side monitor (x=2800) recenters cleanly onto 1920x1040 work area.
        assert_eq!(
            clamp_settings_window_rect(2800, 140, 900, 640, 680, 500, 0, 0, 1920, 1040),
            (510, 200, 900, 640)
        );
        // Saved size smaller than minimum or larger than small 1280x680 laptop screen clamps safely.
        assert_eq!(
            clamp_settings_window_rect(100, 60, 400, 300, 680, 500, 0, 0, 1280, 680),
            (100, 60, 680, 500)
        );
        assert_eq!(
            clamp_settings_window_rect(100, 60, 2200, 1400, 680, 500, 0, 0, 1280, 680),
            (0, 0, 1280, 680)
        );
        // Negative secondary monitor coordinates preserved cleanly.
        assert_eq!(
            clamp_settings_window_rect(-1600, 120, 860, 620, 680, 500, -1920, 0, 0, 1040),
            (-1600, 120, 860, 620)
        );
    }

    #[test]
    fn settings_backdrop_preserves_native_frame_and_tracker_isolates_multiple_hwnds() {
        // Win11 keeps native DWM Acrylic/Mica/MicaAlt/Solid and maps Blur -> Solid (never strips).
        assert_eq!(
            effective_frame_preserving_backdrop(BackdropStyle::Acrylic, true),
            BackdropStyle::Acrylic
        );
        assert_eq!(
            effective_frame_preserving_backdrop(BackdropStyle::Mica, true),
            BackdropStyle::Mica
        );
        assert_eq!(
            effective_frame_preserving_backdrop(BackdropStyle::MicaAlt, true),
            BackdropStyle::MicaAlt
        );
        assert_eq!(
            effective_frame_preserving_backdrop(BackdropStyle::Blur, true),
            BackdropStyle::Solid
        );
        // Win10 maps every backdrop on a standard resizable Settings window to Solid so
        // WS_CAPTION | WS_THICKFRAME are never stripped.
        for style in BackdropStyle::ALL {
            assert_eq!(
                effective_frame_preserving_backdrop(style, false),
                BackdropStyle::Solid
            );
        }

        // Per-HWND tracker keeps Launcher (0x1001) and Settings (0x2002) completely isolated.
        let mut tracker = BackdropStateTracker::default();
        tracker.set_wca_active(0x1001, true);
        tracker.set_wca_active(0x2002, true);
        assert!(tracker.take_wca_active(0x1001));
        assert!(!tracker.is_wca_active(0x1001));
        assert!(
            tracker.is_wca_active(0x2002),
            "clearing WCA on HWND A must not clear WCA active state on HWND B"
        );
        assert!(tracker.take_wca_active(0x2002));

        tracker.set_win11_cache(0x1001, Some((BackdropStyle::Acrylic, true)));
        tracker.set_win11_cache(0x2002, Some((BackdropStyle::Mica, false)));
        assert_eq!(
            tracker.cached_win11(0x1001),
            Some((0x1001, BackdropStyle::Acrylic, true))
        );
        assert_eq!(
            tracker.cached_win11(0x2002),
            Some((0x2002, BackdropStyle::Mica, false))
        );
        tracker.release(0x2002);
        assert!(tracker.cached_win11(0x2002).is_none());
        assert_eq!(
            tracker.cached_win11(0x1001),
            Some((0x1001, BackdropStyle::Acrylic, true))
        );
    }
}

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use sling_core::BackdropStyle;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, GWL_EXSTYLE, GWL_STYLE, GetClientRect,
    GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SW_HIDE, SW_SHOW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongW,
    SetWindowPos, ShowWindow, WS_CAPTION, WS_EX_DLGMODALFRAME, WS_EX_WINDOWEDGE, WS_THICKFRAME,
};
use windows::core::{s, w};

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const FRAME_STYLE_MASK: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;
const FRAME_EXSTYLE_MASK: u32 = WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0;

#[repr(C)]
struct DwmMargins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *const c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, p_mar_inset: *const DwmMargins) -> i32;
}

fn load_set_window_composition_attribute() -> Option<SetWindowCompositionAttributeFn> {
    static FN: OnceLock<Option<SetWindowCompositionAttributeFn>> = OnceLock::new();
    *FN.get_or_init(|| {
        // SAFETY: `user32.dll` is always loaded in Win32 GUI processes; `GetProcAddress` returns
        // the exact `SetWindowCompositionAttribute` entry point or `None` on unsupported builds.
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetWindowCompositionAttributeFn,
            >(proc))
        }
    })
}

/// Computes the Windows 10 `SetWindowCompositionAttribute` `(state, flags, abgr_tint)` tuple.
///
/// Uses `accent_flags = 2` (required on Windows 10 1903–22H2 for Acrylic/Blur policy activation)
/// and minimal non-zero alpha (`0x01`) for Acrylic so GPUI's `shell_bg` controls exact 10%–100%
/// opacity smoothly without overriding the user's slider.
pub(crate) fn win10_accent_policy(style: BackdropStyle, dark_mode: bool) -> (u32, u32, u32) {
    match style {
        BackdropStyle::Solid => (ACCENT_DISABLED, 0, 0),
        BackdropStyle::Blur => (ACCENT_ENABLE_BLURBEHIND, 2, 0),
        BackdropStyle::Acrylic | BackdropStyle::Mica | BackdropStyle::MicaAlt => {
            let abgr = if dark_mode {
                0x01_14_0F_0D
            } else {
                0x01_FC_FA_FA
            };
            (ACCENT_ENABLE_ACRYLICBLURBEHIND, 2, abgr)
        }
    }
}

fn apply_win10_accent(hwnd: HWND, state: u32, flags: u32, gradient_color: u32) {
    let Some(func) = load_set_window_composition_attribute() else {
        return;
    };
    let accent = AccentPolicy {
        accent_state: state,
        accent_flags: flags,
        gradient_color,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&accent as *const AccentPolicy).cast::<c_void>(),
        cb_data: size_of::<AccentPolicy>(),
    };
    // SAFETY: Valid HWND and stack-allocated `WindowCompositionAttribData` pointing to `accent`
    // for the full duration of the synchronous `SetWindowCompositionAttribute` call.
    unsafe {
        let _ = func(hwnd, &mut data);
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

/// Removes the Win32 non-client frame (`L=8, R=8, B=8` invisible border left by GPUI's
/// `WM_NCCALCSIZE`) so `SetWindowCompositionAttribute` never blurs an 8px naked strip
/// outside GPUI's rendered client area, keeping screen position and client size unchanged.
fn strip_win32_nonclient_frame(hwnd: HWND) {
    // SAFETY: Standard Win32 style/geometry inspection and update on valid HWND.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let (next_style, next_ex) = strip_frame_style_bits(style, ex_style);
        if next_style == style && next_ex == ex_style {
            return;
        }
        let visible = IsWindowVisible(hwnd).as_bool();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        let has_client = visible
            && GetClientRect(hwnd, &mut client).is_ok()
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
}

/// Restores the standard Win32 frame (`WS_CAPTION | WS_EX_WINDOWEDGE`) while preserving the
/// exact screen coordinates and pixel size of the visible client area (zero drift across toggles).
fn restore_win32_standard_frame(hwnd: HWND) {
    // SAFETY: Standard Win32 style/geometry inspection and update on valid HWND.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let (next_style, next_ex) = restore_frame_style_bits(style, ex_style);
        if next_style == style && next_ex == ex_style {
            return;
        }
        let visible = IsWindowVisible(hwnd).as_bool();
        let mut old_client = RECT::default();
        let mut old_origin = POINT::default();
        let has_client = visible
            && GetClientRect(hwnd, &mut old_client).is_ok()
            && old_client.right > 0
            && old_client.bottom > 0
            && ClientToScreen(hwnd, &mut old_origin).as_bool();

        let _ = SetWindowLongW(hwnd, GWL_STYLE, next_style as i32);
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );

        if has_client {
            let mut wr = RECT::default();
            let mut new_client = RECT::default();
            let mut new_origin = POINT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok()
                && GetClientRect(hwnd, &mut new_client).is_ok()
                && ClientToScreen(hwnd, &mut new_origin).as_bool()
            {
                let frame_w = (wr.right - wr.left) - (new_client.right - new_client.left);
                let frame_h = (wr.bottom - wr.top) - (new_client.bottom - new_client.top);
                let inset_l = new_origin.x - wr.left;
                let inset_t = new_origin.y - wr.top;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    old_origin.x - inset_l,
                    old_origin.y - inset_t,
                    (old_client.right - old_client.left) + frame_w,
                    (old_client.bottom - old_client.top) + frame_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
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

    /// Applies OS-appropriate native frosted glass (`Acrylic` / `Mica` / `MicaAlt` / `Blur`):
    /// - **Windows 11 (22H2+)**: Uses official `DWMWA_SYSTEMBACKDROP_TYPE` + full-client
    ///   `DwmExtendFrameIntoClientArea(-1)` (and disables legacy Win10 accent to avoid drag lag).
    /// - **Windows 10 (1809–22H2)**: Keeps DWM frame margins at `(0, 0, 0, 0)` (NEVER `-1`,
    ///   which on Win10 fills the client area with an opaque `#FFFFFF` titlebar frame and ghost
    ///   caption buttons!) and applies `SetWindowCompositionAttribute(WCA_ACCENT_POLICY)` with
    ///   `accent_flags = 2` directly.
    ///
    /// Returns `true` if Windows 11 native DWM backdrop succeeded (or `Solid`/`Blur` applied),
    /// or `false` when Windows 10 `SetWindowCompositionAttribute` fallback was engaged.
    pub fn apply_backdrop(self, style: BackdropStyle, dark_mode: bool) -> bool {
        let dark_val: i32 = i32::from(dark_mode);
        let zero_margins = DwmMargins {
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
        };
        let full_margins = DwmMargins {
            left: -1,
            right: -1,
            top: -1,
            bottom: -1,
        };

        // SAFETY: Valid HWND and stack-allocated Win32 DWM attributes; unsupported OS versions return error.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            );
        }

        if style == BackdropStyle::Solid {
            apply_win10_accent(self.hwnd(), ACCENT_DISABLED, 0, 0);
            restore_win32_standard_frame(self.hwnd());
            let none_backdrop = DWMSBT_NONE;
            // SAFETY: Resets DWM client glass margins and system backdrop on valid HWND.
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(self.0 as *mut c_void, &zero_margins);
                let _ = DwmSetWindowAttribute(
                    self.hwnd(),
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    (&none_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                    size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
                );
            }
            return true;
        }

        if style == BackdropStyle::Blur {
            let none_backdrop = DWMSBT_NONE;
            // SAFETY: Resets Win11 system backdrop & DWM margins before engaging classic BlurBehind.
            unsafe {
                let _ = DwmSetWindowAttribute(
                    self.hwnd(),
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    (&none_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                    size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
                );
                let _ = DwmExtendFrameIntoClientArea(self.0 as *mut c_void, &zero_margins);
            }
            strip_win32_nonclient_frame(self.hwnd());
            let (state, flags, abgr) = win10_accent_policy(style, dark_mode);
            apply_win10_accent(self.hwnd(), state, flags, abgr);
            return true;
        }

        let dwm_backdrop: DWM_SYSTEMBACKDROP_TYPE = match style {
            BackdropStyle::Acrylic => DWMSBT_TRANSIENTWINDOW,
            BackdropStyle::Mica => DWMSBT_MAINWINDOW,
            BackdropStyle::MicaAlt => DWMSBT_TABBEDWINDOW,
            BackdropStyle::Blur | BackdropStyle::Solid => DWMSBT_NONE,
        };

        // Probe Win11 DWMWA_SYSTEMBACKDROP_TYPE FIRST before touching DwmExtendFrameIntoClientArea.
        // SAFETY: Valid HWND and stack-allocated DWM_SYSTEMBACKDROP_TYPE; returns Err on Win10.
        let win11_supported = unsafe {
            DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&dwm_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok()
        };

        if win11_supported {
            apply_win10_accent(self.hwnd(), ACCENT_DISABLED, 0, 0);
            restore_win32_standard_frame(self.hwnd());
            // SAFETY: Only extend sheet-of-glass margins on Win11 where DWMWA_SYSTEMBACKDROP_TYPE succeeded.
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(self.0 as *mut c_void, &full_margins);
            }
            true
        } else {
            // Windows 10 path: keep zero frame margins (avoiding white titlebar/ghost `×`) AND
            // strip the invisible 8px L/R/B non-client border so Acrylic doesn't bleed outside.
            // SAFETY: Valid HWND and stack-allocated zero DwmMargins.
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(self.0 as *mut c_void, &zero_margins);
            }
            strip_win32_nonclient_frame(self.hwnd());
            let (state, flags, abgr) = win10_accent_policy(style, dark_mode);
            apply_win10_accent(self.hwnd(), state, flags, abgr);
            false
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
    use sling_core::BackdropStyle;

    use super::{
        ACCENT_DISABLED, ACCENT_ENABLE_ACRYLICBLURBEHIND, ACCENT_ENABLE_BLURBEHIND,
        compute_window_position, restore_frame_style_bits, strip_frame_style_bits,
        win10_accent_policy,
    };

    #[test]
    fn strip_and_restore_frame_styles_preserve_core_window_flags() {
        // Typical GPUI WindowKind::Normal on Win10: WS_VISIBLE | WS_CLIPSIBLINGS | WS_CAPTION | WS_SYSMENU
        let style = 0x14C8_0000;
        let ex_style = 0x0024_0100; // WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_WINDOWEDGE

        let (stripped, stripped_ex) = strip_frame_style_bits(style, ex_style);
        assert_eq!(stripped, 0x1408_0000);
        assert_eq!(stripped_ex, 0x0024_0000);
        // Idempotent when called repeatedly
        assert_eq!(
            strip_frame_style_bits(stripped, stripped_ex),
            (stripped, stripped_ex)
        );

        let (restored, restored_ex) = restore_frame_style_bits(stripped, stripped_ex);
        assert_eq!(restored, style);
        assert_eq!(restored_ex, ex_style);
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
        assert!(
            abgr_light >> 24 >= 1,
            "Win10 Acrylic requires non-zero alpha"
        );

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

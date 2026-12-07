use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use sling_core::BackdropStyle;
use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HWND, POINT, RECT, SetLastError};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos,
    WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_EX_DLGMODALFRAME, WS_EX_WINDOWEDGE,
    WS_THICKFRAME,
};
use windows::core::{s, w};

const WCA_ACCENT_POLICY: u32 = 19;
pub(crate) const ACCENT_DISABLED: u32 = 0;
pub(crate) const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
pub(crate) const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const FRAME_STYLE_MASK: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;
const FRAME_EXSTYLE_MASK: u32 = WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0;
const WIN11_22H2_BUILD: u32 = 22621;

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

#[repr(C)]
struct RtlOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;
type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type AdjustWindowRectExForDpiFn = unsafe extern "system" fn(*mut RECT, u32, i32, u32, u32) -> i32;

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

/// Queries the real Windows build number via `ntdll.dll::RtlGetVersion` (cached) without mutating
/// any HWND state; returns `true` on Windows 11 22H2+ (`build >= 22621`).
pub(crate) fn is_win11_backdrop_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        // SAFETY: `ntdll.dll` is loaded in every Win32 process; `RtlGetVersion` fills the
        // stack-allocated `RtlOsVersionInfoW` struct whose size field is initialized.
        unsafe {
            let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
                return false;
            };
            let Some(proc) = GetProcAddress(ntdll, s!("RtlGetVersion")) else {
                return false;
            };
            let rtl_get_version: RtlGetVersionFn =
                std::mem::transmute::<unsafe extern "system" fn() -> isize, RtlGetVersionFn>(proc);
            let mut info = RtlOsVersionInfoW {
                dw_os_version_info_size: size_of::<RtlOsVersionInfoW>() as u32,
                dw_major_version: 0,
                dw_minor_version: 0,
                dw_build_number: 0,
                dw_platform_id: 0,
                sz_csd_version: [0; 128],
            };
            rtl_get_version(&mut info) == 0 && info.dw_build_number >= WIN11_22H2_BUILD
        }
    })
}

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

fn checked_get_window_long(
    hwnd: HWND,
    index: windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX,
) -> Option<u32> {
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

/// Computes the Windows 10 `SetWindowCompositionAttribute` `(state, flags, abgr_tint)` tuple.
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
    // SAFETY: Valid HWND and stack-allocated `WindowCompositionAttribData` pointing to `accent`.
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

fn strip_win32_nonclient_frame(hwnd: HWND) {
    let Some(style) = checked_get_window_long(hwnd, GWL_STYLE) else {
        return;
    };
    let Some(ex_style) = checked_get_window_long(hwnd, GWL_EXSTYLE) else {
        return;
    };
    let (next_style, next_ex) = strip_frame_style_bits(style, ex_style);
    if next_style == style && next_ex == ex_style {
        return;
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
}

/// Restores the standard Win32 frame in a **single** `SetWindowPos` call using `AdjustWindowRectExForDpi`
/// (with top inset zeroed to match GPUI's `WM_NCCALCSIZE`), eliminating double swapchain resize flicker.
fn restore_win32_standard_frame(hwnd: HWND) {
    let Some(style) = checked_get_window_long(hwnd, GWL_STYLE) else {
        return;
    };
    let Some(ex_style) = checked_get_window_long(hwnd, GWL_EXSTYLE) else {
        return;
    };
    let (next_style, next_ex) = restore_frame_style_bits(style, ex_style);
    if next_style == style && next_ex == ex_style {
        return;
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
                return;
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
}

/// Applies OS-appropriate native frosted glass (`Acrylic` / `Mica` / `MicaAlt` / `Blur` / `Solid`).
/// On Win11 (22H2+), executes in strict order: `ACCENT_DISABLED` -> restore standard frame ->
/// `DwmExtendFrameIntoClientArea(-1)` -> `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` last.
pub(super) fn apply_backdrop_to_hwnd(hwnd: HWND, style: BackdropStyle, dark_mode: bool) -> bool {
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
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
    }

    if style == BackdropStyle::Solid {
        apply_win10_accent(hwnd, ACCENT_DISABLED, 0, 0);
        restore_win32_standard_frame(hwnd);
        let none_backdrop = DWMSBT_NONE;
        // SAFETY: Resets DWM client glass margins and system backdrop on valid HWND.
        unsafe {
            let _ = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins);
            let _ = DwmSetWindowAttribute(
                hwnd,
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
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&none_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
            let _ = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins);
        }
        strip_win32_nonclient_frame(hwnd);
        let (state, flags, abgr) = win10_accent_policy(style, dark_mode);
        apply_win10_accent(hwnd, state, flags, abgr);
        return true;
    }

    let dwm_backdrop: DWM_SYSTEMBACKDROP_TYPE = match style {
        BackdropStyle::Acrylic => DWMSBT_TRANSIENTWINDOW,
        BackdropStyle::Mica => DWMSBT_MAINWINDOW,
        BackdropStyle::MicaAlt => DWMSBT_TABBEDWINDOW,
        BackdropStyle::Blur | BackdropStyle::Solid => DWMSBT_NONE,
    };

    if is_win11_backdrop_supported() {
        apply_win10_accent(hwnd, ACCENT_DISABLED, 0, 0);
        restore_win32_standard_frame(hwnd);
        // SAFETY: Win11 22H2+ native sheet-of-glass extension followed by DWMWA_SYSTEMBACKDROP_TYPE last.
        let ok = unsafe {
            let _ = DwmExtendFrameIntoClientArea(hwnd.0, &full_margins);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&dwm_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok()
        };
        if ok {
            return true;
        }
    }

    // Windows 10 path: keep zero frame margins (avoiding white titlebar/ghost `×`) AND
    // strip the invisible 8px L/R/B non-client border so Acrylic doesn't bleed outside.
    // SAFETY: Valid HWND and stack-allocated zero DwmMargins.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins);
    }
    strip_win32_nonclient_frame(hwnd);
    let (state, flags, abgr) = win10_accent_policy(style, dark_mode);
    apply_win10_accent(hwnd, state, flags, abgr);
    false
}

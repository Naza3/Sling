use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use sling_core::BackdropStyle;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{s, w};

use super::backdrop_state::BACKDROP_TRACKER;
use super::frame::{restore_win32_standard_frame, strip_win32_nonclient_frame};

const WCA_ACCENT_POLICY: u32 = 19;
pub(crate) const ACCENT_DISABLED: u32 = 0;
pub(crate) const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
pub(crate) const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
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

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, p_mar_inset: *const DwmMargins) -> i32;
}

/// Result of applying a Win32 backdrop to an HWND.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BackdropApplyOutcome {
    pub(super) dwm_supported: bool,
    pub(super) frame_changed: bool,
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

/// Returns `true` when the given backdrop style uses the WCA stripped-frame path (`Blur` on all
/// Windows builds, or glass styles on Windows 10 before 22H2's `DWMWA_SYSTEMBACKDROP_TYPE`)
/// for frameless non-resizable palettes (`preserve_native_frame == false`). Standard resizable
/// windows (e.g. standalone Settings) NEVER strip `WS_CAPTION | WS_THICKFRAME`.
pub(crate) fn backdrop_uses_stripped_frame(style: BackdropStyle, win11_supported: bool) -> bool {
    match style {
        BackdropStyle::Solid => false,
        BackdropStyle::Blur => true,
        BackdropStyle::Acrylic | BackdropStyle::Mica | BackdropStyle::MicaAlt => !win11_supported,
    }
}

/// Resolves the effective native backdrop style for a standard resizable frame-preserving window
/// (`WS_CAPTION | WS_THICKFRAME`, e.g. standalone Settings): Win11 22H2+ uses native DWM
/// `Acrylic`/`Mica`/`MicaAlt`/`Solid`, while Win10 and classic `Blur` fall back cleanly to
/// `Solid` + dark/light titlebar so native resizing, Aero Snap, and caption buttons stay intact.
pub(crate) fn effective_frame_preserving_backdrop(
    style: BackdropStyle,
    win11_supported: bool,
) -> BackdropStyle {
    if !win11_supported || style == BackdropStyle::Blur {
        BackdropStyle::Solid
    } else {
        style
    }
}

/// Returns `true` when cold-start reveal should re-apply the backdrop after `ShowWindow(SW_SHOW)`.
/// Only WCA-backed styles (`Blur` or Win10 glass) need post-show re-application; Win11 22H2+
/// native DWM backdrops (`Acrylic`/`Mica`/`MicaAlt`/`Solid`) stick cleanly when applied pre-show.
pub(crate) fn requires_post_show_backdrop_refresh(
    style: BackdropStyle,
    win11_supported: bool,
) -> bool {
    backdrop_uses_stripped_frame(style, win11_supported)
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

fn clear_wca_accent_if_active(hwnd: HWND) {
    if BACKDROP_TRACKER.lock().take_wca_active(hwnd.0 as isize) {
        apply_win10_accent(hwnd, ACCENT_DISABLED, 0, 0);
    }
}

fn set_wca_accent(hwnd: HWND, state: u32, flags: u32, gradient_color: u32) {
    BACKDROP_TRACKER
        .lock()
        .set_wca_active(hwnd.0 as isize, state != ACCENT_DISABLED);
    apply_win10_accent(hwnd, state, flags, gradient_color);
}

/// Returns `true` when Win11 22H2+ already has the exact same native DWM backdrop & dark-mode
/// state applied on `hwnd_raw` with no active WCA accent, so `show_launcher_window` can skip
/// redundant `DwmSetWindowAttribute` / `DwmExtendFrameIntoClientArea` IPC on every reveal.
pub(crate) fn should_skip_redundant_win11_dwm(
    cached: Option<(isize, BackdropStyle, bool)>,
    hwnd_raw: isize,
    style: BackdropStyle,
    dark_mode: bool,
    wca_active: bool,
    win11_supported: bool,
) -> bool {
    win11_supported
        && !wca_active
        && !requires_post_show_backdrop_refresh(style, true)
        && cached == Some((hwnd_raw, style, dark_mode))
}

/// Applies OS-appropriate native frosted glass (`Acrylic` / `Mica` / `MicaAlt` / `Blur` / `Solid`).
/// When `preserve_native_frame` is `true` (used by standard resizable windows such as standalone
/// Settings), Win32 `WS_CAPTION | WS_THICKFRAME` styles are NEVER stripped or rewritten: Win11
/// 22H2+ applies pure DWM backdrop attributes while Win10 / `Blur` fall back cleanly to `Solid`
/// with immersive dark/light titlebar theming.
pub(super) fn apply_backdrop_to_hwnd(
    hwnd: HWND,
    style: BackdropStyle,
    dark_mode: bool,
    force: bool,
    preserve_native_frame: bool,
) -> BackdropApplyOutcome {
    let hwnd_raw = hwnd.0 as isize;
    let win11 = is_win11_backdrop_supported();
    let effective_style = if preserve_native_frame {
        effective_frame_preserving_backdrop(style, win11)
    } else {
        style
    };

    if !force {
        let (cached, wca_active) = {
            let tracker = BACKDROP_TRACKER.lock();
            (
                tracker.cached_win11(hwnd_raw),
                tracker.is_wca_active(hwnd_raw),
            )
        };
        if should_skip_redundant_win11_dwm(
            cached,
            hwnd_raw,
            effective_style,
            dark_mode,
            wca_active,
            win11,
        ) {
            return BackdropApplyOutcome {
                dwm_supported: true,
                frame_changed: false,
            };
        }
    }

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
    let dark_ok = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
        .is_ok()
    };

    if effective_style == BackdropStyle::Solid {
        clear_wca_accent_if_active(hwnd);
        let frame_changed = if preserve_native_frame {
            false
        } else {
            restore_win32_standard_frame(hwnd)
        };
        let none_backdrop = DWMSBT_NONE;
        // SAFETY: Resets DWM client glass margins and system backdrop on valid HWND.
        let (margins_ok, backdrop_ok) = unsafe {
            let m_ok = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins) == 0;
            let b_ok = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&none_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok();
            (m_ok, b_ok)
        };
        BACKDROP_TRACKER.lock().set_win11_cache(
            hwnd_raw,
            (win11 && dark_ok && margins_ok && backdrop_ok).then_some((effective_style, dark_mode)),
        );
        return BackdropApplyOutcome {
            dwm_supported: win11 || style == BackdropStyle::Solid,
            frame_changed,
        };
    }

    if effective_style == BackdropStyle::Blur {
        BACKDROP_TRACKER.lock().set_win11_cache(hwnd_raw, None);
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
        let frame_changed = strip_win32_nonclient_frame(hwnd);
        let (state, flags, abgr) = win10_accent_policy(effective_style, dark_mode);
        set_wca_accent(hwnd, state, flags, abgr);
        return BackdropApplyOutcome {
            dwm_supported: true,
            frame_changed,
        };
    }

    let dwm_backdrop: DWM_SYSTEMBACKDROP_TYPE = match effective_style {
        BackdropStyle::Acrylic => DWMSBT_TRANSIENTWINDOW,
        BackdropStyle::Mica => DWMSBT_MAINWINDOW,
        BackdropStyle::MicaAlt => DWMSBT_TABBEDWINDOW,
        BackdropStyle::Blur | BackdropStyle::Solid => DWMSBT_NONE,
    };

    if win11 {
        clear_wca_accent_if_active(hwnd);
        let frame_changed = if preserve_native_frame {
            false
        } else {
            restore_win32_standard_frame(hwnd)
        };
        // SAFETY: Win11 22H2+ native sheet-of-glass extension followed by DWMWA_SYSTEMBACKDROP_TYPE last.
        let (margins_ok, ok) = unsafe {
            let m_ok = DwmExtendFrameIntoClientArea(hwnd.0, &full_margins) == 0;
            let b_ok = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&dwm_backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok();
            (m_ok, b_ok)
        };
        if ok {
            BACKDROP_TRACKER.lock().set_win11_cache(
                hwnd_raw,
                (dark_ok && margins_ok).then_some((effective_style, dark_mode)),
            );
            return BackdropApplyOutcome {
                dwm_supported: true,
                frame_changed,
            };
        }
        if preserve_native_frame {
            BACKDROP_TRACKER.lock().set_win11_cache(hwnd_raw, None);
            // SAFETY: Revert margins cleanly if DWM backdrop failed on a standard framed window.
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins);
            }
            return BackdropApplyOutcome {
                dwm_supported: false,
                frame_changed: false,
            };
        }
    }

    BACKDROP_TRACKER.lock().set_win11_cache(hwnd_raw, None);

    // Windows 10 frameless launcher path: keep zero frame margins (avoiding white titlebar/ghost `×`)
    // AND strip the invisible 8px L/R/B non-client border so Acrylic doesn't bleed outside.
    // SAFETY: Valid HWND and stack-allocated zero DwmMargins.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd.0, &zero_margins);
    }
    let frame_changed = strip_win32_nonclient_frame(hwnd);
    let (state, flags, abgr) = win10_accent_policy(effective_style, dark_mode);
    set_wca_accent(hwnd, state, flags, abgr);
    BackdropApplyOutcome {
        dwm_supported: false,
        frame_changed,
    }
}

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;
use std::time::Instant;

use sling_core::{
    DoubleTapDetector, DoubleTapKeyEvent, DoubleTapModifier, ModifierKey, UiLanguage,
};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_LBUTTON,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0};

const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
const HID_USAGE_GENERIC_KEYBOARD: u16 = 0x06;
const SCANCODE_RSHIFT: u16 = 0x36;

pub(super) fn encode_lang(lang: UiLanguage) -> u8 {
    match lang {
        UiLanguage::ZhCn => 0,
        UiLanguage::EnUs => 1,
    }
}

pub(super) fn decode_lang(raw: u8) -> UiLanguage {
    if raw == 0 {
        UiLanguage::ZhCn
    } else {
        UiLanguage::EnUs
    }
}

pub(super) fn encode_double_tap(m: DoubleTapModifier) -> u8 {
    match m {
        DoubleTapModifier::Disabled => 0,
        DoubleTapModifier::Ctrl => 1,
        DoubleTapModifier::Alt => 2,
        DoubleTapModifier::Shift => 3,
    }
}

pub(super) fn decode_double_tap(raw: u8) -> DoubleTapModifier {
    match raw {
        1 => DoubleTapModifier::Ctrl,
        2 => DoubleTapModifier::Alt,
        3 => DoubleTapModifier::Shift,
        _ => DoubleTapModifier::Disabled,
    }
}

fn monotonic_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Registers asynchronous keyboard Raw Input (`RIDEV_INPUTSINK`) ONLY when a double-tap modifier
/// is enabled, and unregisters (`RIDEV_REMOVE`) when disabled so idle overhead stays strictly zero.
pub(super) unsafe fn apply_raw_keyboard_registration(hwnd: HWND, modifier: DoubleTapModifier) {
    let device = if modifier == DoubleTapModifier::Disabled {
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_KEYBOARD,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: HWND::default(),
        }
    } else {
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_KEYBOARD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        }
    };
    // SAFETY: Caller invokes on the shell message-loop thread with a valid `hwnd` (or null on remove).
    let res = unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) };
    if let Err(err) = res
        && modifier != DoubleTapModifier::Disabled
    {
        sling_core::log_warn(&format!(
            "failed to register Raw Input keyboard listener for double-tap: {err}"
        ));
    }
}

pub(super) unsafe fn register_hotkey_raw(hwnd: HWND, id: i32, hk: crate::ParsedHotkey) -> bool {
    // SAFETY: Caller runs on shell message-loop thread with live `hwnd`.
    unsafe { RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(hk.modifiers), hk.vk).is_ok() }
}

pub(super) unsafe fn unregister_hotkey_raw(hwnd: HWND, id: i32) {
    // SAFETY: Caller runs on shell message-loop thread with live `hwnd`.
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), id);
    }
}

/// Processes a single `WM_INPUT` notification using a stack buffer (zero heap allocations).
/// Returns `true` when a clean double-tap of the configured modifier key completes.
pub(super) unsafe fn handle_raw_input(
    lparam: LPARAM,
    detector: &mut DoubleTapDetector,
    suspended: bool,
) -> bool {
    if suspended || detector.target() == DoubleTapModifier::Disabled {
        return false;
    }

    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: `raw` is a properly aligned stack buffer sized for `RAWINPUT`; `lparam` is the
    // valid `HRAWINPUT` passed by Windows to `WM_INPUT`.
    let copied = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut c_void),
            RID_INPUT,
            Some(&mut raw as *mut RAWINPUT as *mut c_void),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    let min_kb_bytes = size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>();
    if copied == u32::MAX
        || (copied as usize) < min_kb_bytes
        || raw.header.dwType != RIM_TYPEKEYBOARD.0
    {
        return false;
    }

    // SAFETY: `dwType == RIM_TYPEKEYBOARD` and `copied >= header + RAWKEYBOARD` guarantee valid read.
    let kb = unsafe { raw.data.keyboard };
    let target = detector.target();
    let Some(event) = translate_raw_keyboard(
        kb.VKey,
        kb.MakeCode,
        u32::from(kb.Flags),
        target,
        monotonic_ms(),
        |is_up| query_chord_active(target, is_up),
    ) else {
        return false;
    };

    detector.on_event(event)
}

/// Detects mouse buttons (including fast mid-hold `Ctrl+Click` via bit 0 transition on key-up)
/// AND any other held non-target modifiers (`Win` plus the other two modifier groups, blocking
/// `Alt+Shift` layout switches and `AltGr` false triggers). Only called on target-modifier events.
fn query_chord_active(target: DoubleTapModifier, is_up: bool) -> bool {
    let mouse_buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
    let mut chord = false;
    // SAFETY: Standard Win32 key-state queries for mouse buttons and sibling modifiers.
    unsafe {
        for vk in mouse_buttons {
            let st = GetAsyncKeyState(i32::from(vk.0));
            // On down: drain bit 0 (`0x0001`) and check held (`< 0`).
            // On up: reject if held (`< 0`) OR clicked mid-hold (`& 1 != 0`).
            if st < 0 || (is_up && (st & 0x0001) != 0) {
                chord = true;
            }
        }
        if GetAsyncKeyState(i32::from(VK_LWIN.0)) < 0 || GetAsyncKeyState(i32::from(VK_RWIN.0)) < 0
        {
            chord = true;
        }
        let other_mods = match target {
            DoubleTapModifier::Ctrl => [VK_MENU, VK_SHIFT],
            DoubleTapModifier::Alt => [VK_CONTROL, VK_SHIFT],
            DoubleTapModifier::Shift => [VK_CONTROL, VK_MENU],
            DoubleTapModifier::Disabled => return false,
        };
        for vk in other_mods {
            if GetAsyncKeyState(i32::from(vk.0)) < 0 {
                chord = true;
            }
        }
    }
    chord
}

fn translate_raw_keyboard(
    vkey: u16,
    make_code: u16,
    flags: u32,
    target: DoubleTapModifier,
    now_ms: u64,
    query_chord: impl FnOnce(bool) -> bool,
) -> Option<DoubleTapKeyEvent> {
    if vkey == 0 || vkey == 0xFF || make_code == 0xFF {
        return None;
    }
    let is_up = (flags & RI_KEY_BREAK) != 0;
    let is_e0 = (flags & RI_KEY_E0) != 0;

    let modifier = match vkey {
        k if k == VK_CONTROL.0 => Some(if is_e0 {
            ModifierKey::RightCtrl
        } else {
            ModifierKey::LeftCtrl
        }),
        k if k == VK_LCONTROL.0 => Some(ModifierKey::LeftCtrl),
        k if k == VK_RCONTROL.0 => Some(ModifierKey::RightCtrl),
        k if k == VK_MENU.0 => Some(if is_e0 {
            ModifierKey::RightAlt
        } else {
            ModifierKey::LeftAlt
        }),
        k if k == VK_LMENU.0 => Some(ModifierKey::LeftAlt),
        k if k == VK_RMENU.0 => Some(ModifierKey::RightAlt),
        k if k == VK_SHIFT.0 => Some(if make_code == SCANCODE_RSHIFT {
            ModifierKey::RightShift
        } else {
            ModifierKey::LeftShift
        }),
        k if k == VK_LSHIFT.0 => Some(ModifierKey::LeftShift),
        k if k == VK_RSHIFT.0 => Some(ModifierKey::RightShift),
        _ => None,
    };

    if let Some(key) = modifier {
        let chord_active = if key.group() == target {
            query_chord(is_up)
        } else {
            false
        };
        if is_up {
            Some(DoubleTapKeyEvent::ModifierUp {
                key,
                now_ms,
                chord_active,
            })
        } else {
            Some(DoubleTapKeyEvent::ModifierDown {
                key,
                now_ms,
                chord_active,
            })
        }
    } else if !is_up {
        Some(DoubleTapKeyEvent::OtherKeyDown { now_ms })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_left_and_right_modifiers_and_ignores_overrun_codes() {
        assert_eq!(
            translate_raw_keyboard(VK_CONTROL.0, 0x1D, 0, DoubleTapModifier::Ctrl, 10, |_| {
                false
            }),
            Some(DoubleTapKeyEvent::ModifierDown {
                key: ModifierKey::LeftCtrl,
                now_ms: 10,
                chord_active: false,
            })
        );
        assert_eq!(
            translate_raw_keyboard(
                VK_CONTROL.0,
                0x1D,
                RI_KEY_E0 | RI_KEY_BREAK,
                DoubleTapModifier::Ctrl,
                20,
                |is_up| is_up,
            ),
            Some(DoubleTapKeyEvent::ModifierUp {
                key: ModifierKey::RightCtrl,
                now_ms: 20,
                chord_active: true,
            })
        );
        assert_eq!(
            translate_raw_keyboard(
                VK_SHIFT.0,
                SCANCODE_RSHIFT,
                0,
                DoubleTapModifier::Shift,
                30,
                |_| false
            ),
            Some(DoubleTapKeyEvent::ModifierDown {
                key: ModifierKey::RightShift,
                now_ms: 30,
                chord_active: false,
            })
        );
        assert_eq!(
            translate_raw_keyboard(0xFF, 0x2A, 0, DoubleTapModifier::Ctrl, 40, |_| false),
            None
        );
        assert_eq!(
            translate_raw_keyboard(b'C' as u16, 0x2E, 0, DoubleTapModifier::Ctrl, 50, |_| false),
            Some(DoubleTapKeyEvent::OtherKeyDown { now_ms: 50 })
        );
        assert_eq!(
            translate_raw_keyboard(
                b'C' as u16,
                0x2E,
                RI_KEY_BREAK,
                DoubleTapModifier::Ctrl,
                60,
                |_| false
            ),
            None
        );
    }
}

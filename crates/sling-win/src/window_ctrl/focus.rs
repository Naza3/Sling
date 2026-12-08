use std::mem::size_of;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, SetActiveWindow, SetFocus, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
    HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetWindowPos, ShowWindow,
};

/// Ensures Win32 keyboard focus (`GetFocus() == hwnd`) when our window is already visible and
/// holds OS foreground status. Never steals foreground focus from other applications.
///
/// This guards against `gpui-fast-windows`'s `WM_LBUTTONDOWN` handler never calling `SetFocus`
/// and against `SetWindowLongW` / `SWP_FRAMECHANGED` transitions clearing keyboard focus while
/// the window remains active.
pub(super) fn ensure_keyboard_focus(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: Read-only Win32 visibility/foreground/focus checks on a valid HWND, followed by
    // `SetActiveWindow` + `SetFocus` only when our own window is already the foreground window.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetForegroundWindow() != hwnd {
            return false;
        }
        if GetFocus() == hwnd {
            return true;
        }
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        GetFocus() == hwnd
    }
}

/// Explicitly activates a visible window and claims Win32 keyboard focus (`GetForegroundWindow`
/// and `GetFocus`), with a balanced Alt-key fallback when UIPI blocks `AttachThreadInput` against
/// an elevated foreground process (e.g. Task Manager or Admin Terminal).
pub(super) fn focus_visible_window(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: Standard Win32 foreground handover (`AttachThreadInput` -> `SetForegroundWindow` ->
    // `SetActiveWindow` -> `SetFocus`) on a valid visible HWND owned by this thread.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }

        let fg = GetForegroundWindow();
        if fg != hwnd {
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
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            if attached {
                let _ = AttachThreadInput(fg_tid, cur_tid, false);
            }

            // Fallback when the previous foreground window is elevated (UIPI rejects thread attach):
            // unlock the foreground lock with a balanced Alt press around `SetForegroundWindow`,
            // skipping synthetic key injection if the user is already physically holding Alt
            // (e.g. during an `Alt+Space` global hotkey summon).
            if GetForegroundWindow() != hwnd {
                let alt_physically_held = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                if alt_physically_held {
                    let _ = BringWindowToTop(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                } else {
                    let alt_down = [INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_MENU,
                                dwFlags: KEYBD_EVENT_FLAGS(0),
                                ..Default::default()
                            },
                        },
                    }];
                    let alt_up = [INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_MENU,
                                dwFlags: KEYEVENTF_KEYUP,
                                ..Default::default()
                            },
                        },
                    }];
                    let _ = SendInput(&alt_down, size_of::<INPUT>() as i32);
                    let _ = BringWindowToTop(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SendInput(&alt_up, size_of::<INPUT>() as i32);
                }
            }
        }

        if GetForegroundWindow() == hwnd && GetFocus() != hwnd {
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }

        GetForegroundWindow() == hwnd && GetFocus() == hwnd
    }
}

/// Instant show + z-order placement + reliable Win32 foreground and keyboard focus takeover.
pub(super) fn show_and_focus_hwnd(hwnd: HWND, always_on_top: bool) {
    let z_insert = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: Standard Win32 `ShowWindow` + `SetWindowPos` z-order update on valid HWND.
    unsafe {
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
    }
    let _ = focus_visible_window(hwnd);
}

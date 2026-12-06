use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;

use sling_core::{SlingError, SlingResult};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, HICON,
    IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_APP,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR};

use crate::autostart::is_autostart_enabled;
use crate::single_instance::wake_message_id;

const HOTKEY_ID: i32 = 0x534C;
const TRAY_UID: u32 = 1;
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_REBIND_HOTKEY: u32 = WM_APP + 2;

const MENU_TOGGLE: usize = 1001;
const MENU_GRID: usize = 1002;
const MENU_RESCAN: usize = 1003;
const MENU_SETTINGS: usize = 1004;
const MENU_AUTOSTART: usize = 1005;
const MENU_QUIT: usize = 1006;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellCommand {
    ToggleWindow,
    ShowWindow,
    ToggleGrid,
    OpenSettings,
    Rescan,
    ToggleAutostart,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedHotkey {
    pub modifiers: u32,
    pub vk: u32,
}

/// Parses human-readable hotkey specs like `"Alt+Space"`, `"Ctrl+Space"`, `"Ctrl+Alt+S"`.
pub fn parse_hotkey(spec: &str) -> Option<ParsedHotkey> {
    let mut mods = MOD_NOREPEAT.0;
    let mut vk: Option<u32> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "alt" => mods |= MOD_ALT.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" | "cmd" => mods |= MOD_WIN.0,
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "esc" | "escape" => vk = Some(0x1B),
            other => {
                if other.len() == 1 {
                    let b = other.as_bytes()[0].to_ascii_uppercase();
                    if b.is_ascii_alphanumeric() {
                        vk = Some(u32::from(b));
                    }
                } else if let Some(rest) = other.strip_prefix('f')
                    && let Ok(num) = rest.parse::<u32>()
                    && (1..=12).contains(&num)
                {
                    vk = Some(0x6F + num); // VK_F1 = 0x70
                }
            }
        }
    }

    // Require at least one modifier alongside the key so typing isn't hijacked.
    let has_mod = (mods & (MOD_ALT.0 | MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_WIN.0)) != 0;
    if !has_mod {
        return None;
    }
    vk.map(|vk| ParsedHotkey {
        modifiers: mods,
        vk,
    })
}

struct ShellThreadState {
    wake_msg: u32,
    on_command: Arc<dyn Fn(ShellCommand) + Send + Sync>,
    pending_hotkey: parking_lot::Mutex<Option<ParsedHotkey>>,
}

/// Hosts the Windows global hotkey (`RegisterHotKey`), native system tray icon/menu
/// (`Shell_NotifyIconW`), and single-instance wake receiver on one tiny background thread.
pub struct WinShellHost {
    hwnd: isize,
    state: Arc<ShellThreadState>,
    thread: Option<thread::JoinHandle<()>>,
}

impl WinShellHost {
    pub fn start(
        hotkey_spec: &str,
        on_command: impl Fn(ShellCommand) + Send + Sync + 'static,
    ) -> SlingResult<Self> {
        let initial_hotkey = parse_hotkey(hotkey_spec).or_else(|| parse_hotkey("Alt+Space"));
        let state = Arc::new(ShellThreadState {
            wake_msg: wake_message_id(),
            on_command: Arc::new(on_command),
            pending_hotkey: parking_lot::Mutex::new(initial_hotkey),
        });

        let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, String>>();
        let state_bg = Arc::clone(&state);

        let handle = thread::Builder::new()
            .name("sling-win-shell".into())
            .spawn(move || run_shell_loop(state_bg, ready_tx))
            .map_err(SlingError::Io)?;

        let hwnd = ready_rx
            .recv()
            .map_err(|_| SlingError::Platform("shell host thread exited prematurely".into()))?
            .map_err(SlingError::Platform)?;

        Ok(Self {
            hwnd,
            state,
            thread: Some(handle),
        })
    }

    pub fn update_hotkey(&self, hotkey_spec: &str) -> bool {
        let Some(parsed) = parse_hotkey(hotkey_spec) else {
            return false;
        };
        *self.state.pending_hotkey.lock() = Some(parsed);
        // SAFETY: Posts a custom message to our live hidden shell window.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut c_void)),
                WM_REBIND_HOTKEY,
                WPARAM(0),
                LPARAM(0),
            );
        }
        true
    }
}

impl Drop for WinShellHost {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            // SAFETY: Triggers clean teardown (removes tray icon & hotkey, calls PostQuitMessage).
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_shell_loop(state: Arc<ShellThreadState>, ready_tx: mpsc::Sender<Result<isize, String>>) {
    static CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();
    let class_name = HSTRING::from("SlingHiddenShellWindowClass");

    // SAFETY: Standard Win32 hidden top-level message loop for tray, hotkey, and wake broadcast.
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            let _ = ready_tx.send(Err("GetModuleHandleW failed".into()));
            return;
        };

        CLASS_REGISTERED.get_or_init(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(shell_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc) != 0
        });

        let title = HSTRING::from("SlingShellHost");
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &class_name,
            &title,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            None,
        ) else {
            let _ = ready_tx.send(Err("CreateWindowExW failed".into()));
            return;
        };

        // Store raw Arc pointer in GWLP_USERDATA; balanced by Arc::from_raw on loop exit.
        let state_ptr = Arc::into_raw(Arc::clone(&state));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        if let Some(hk) = *state.pending_hotkey.lock() {
            let _ = RegisterHotKey(
                Some(hwnd),
                HOTKEY_ID,
                HOT_KEY_MODIFIERS(hk.modifiers),
                hk.vk,
            );
        }
        add_tray_icon(hwnd);

        let _ = ready_tx.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        remove_tray_icon(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = Arc::from_raw(state_ptr);
    }
}

unsafe fn add_tray_icon(hwnd: HWND) {
    // SAFETY: Valid HWND and standard NOTIFYICONDATAW struct.
    unsafe {
        let icon: HICON = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        let mut tip = [0u16; 128];
        for (dst, src) in tip
            .iter_mut()
            .zip("Sling Launcher (Alt+Space)".encode_utf16())
        {
            *dst = src;
        }
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: icon,
            szTip: tip,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    // SAFETY: Matches add_tray_icon's (hwnd, TRAY_UID).
    unsafe {
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    // SAFETY: Standard Win32 TrackPopupMenu on the tray message window.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let auto_flags = if is_autostart_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_TOGGLE,
            &HSTRING::from("显示 / 隐藏 Sling"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_GRID,
            &HSTRING::from("便携分类网格 (Ctrl+G)"),
        );
        let _ = AppendMenuW(menu, MF_STRING, MENU_RESCAN, &HSTRING::from("重新扫描目录"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_SETTINGS,
            &HSTRING::from("设置 (Ctrl+,)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            menu,
            auto_flags,
            MENU_AUTOSTART,
            &HSTRING::from("开机自动启动"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, &HSTRING::from("退出 Sling"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

unsafe extern "system" fn shell_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: ptr is set to a valid Arc<ShellThreadState> for the window's entire lifetime.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ShellThreadState;
        if !ptr.is_null() {
            let state = &*ptr;
            if state.wake_msg != 0 && msg == state.wake_msg {
                (state.on_command)(ShellCommand::ShowWindow);
                return LRESULT(0);
            }
            match msg {
                WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
                    (state.on_command)(ShellCommand::ToggleWindow);
                    return LRESULT(0);
                }
                WM_REBIND_HOTKEY => {
                    if let Some(hk) = *state.pending_hotkey.lock() {
                        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                        let _ = RegisterHotKey(
                            Some(hwnd),
                            HOTKEY_ID,
                            HOT_KEY_MODIFIERS(hk.modifiers),
                            hk.vk,
                        );
                    }
                    return LRESULT(0);
                }
                WM_TRAY_CALLBACK => {
                    let event = (lparam.0 as u32) & 0xFFFF;
                    if event == WM_LBUTTONUP {
                        (state.on_command)(ShellCommand::ToggleWindow);
                    } else if event == WM_RBUTTONUP {
                        show_tray_menu(hwnd);
                    }
                    return LRESULT(0);
                }
                WM_COMMAND => {
                    let cmd_id = wparam.0 & 0xFFFF;
                    let cmd = match cmd_id {
                        MENU_TOGGLE => Some(ShellCommand::ToggleWindow),
                        MENU_GRID => Some(ShellCommand::ToggleGrid),
                        MENU_RESCAN => Some(ShellCommand::Rescan),
                        MENU_SETTINGS => Some(ShellCommand::OpenSettings),
                        MENU_AUTOSTART => Some(ShellCommand::ToggleAutostart),
                        MENU_QUIT => Some(ShellCommand::Quit),
                        _ => None,
                    };
                    if let Some(c) = cmd {
                        (state.on_command)(c);
                    }
                    return LRESULT(0);
                }
                WM_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_windows_hotkey_combinations() {
        let alt_space = parse_hotkey("Alt+Space").expect("valid Alt+Space");
        assert_eq!(alt_space.vk, 0x20);
        assert_ne!(alt_space.modifiers & MOD_ALT.0, 0);

        let ctrl_shift_s = parse_hotkey("Ctrl+Shift+S").expect("valid Ctrl+Shift+S");
        assert_eq!(ctrl_shift_s.vk, u32::from(b'S'));
        assert_ne!(ctrl_shift_s.modifiers & MOD_CONTROL.0, 0);
        assert_ne!(ctrl_shift_s.modifiers & MOD_SHIFT.0, 0);

        let f4 = parse_hotkey("Alt+F4").expect("valid Alt+F4");
        assert_eq!(f4.vk, 0x73);

        // Plain key without modifiers must be rejected.
        assert!(parse_hotkey("Space").is_none());
        assert!(parse_hotkey("").is_none());
    }
}

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use sling_core::{SlingError, SlingResult};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, HICON,
    IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR};

use crate::autostart::is_autostart_enabled;
use crate::single_instance::wake_message_id;

const HOTKEY_ID: i32 = 0x534C;
const TRAY_UID: u32 = 1;
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_REBIND_HOTKEY: u32 = WM_APP + 2;
const WM_SET_TRAY_VISIBLE: u32 = WM_APP + 3;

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

struct HotkeyRebindRequest {
    hotkey: ParsedHotkey,
    label: String,
    reply: mpsc::Sender<bool>,
}

struct ShellThreadState {
    wake_msg: u32,
    taskbar_created_msg: u32,
    tray_visible: AtomicBool,
    tray_added: AtomicBool,
    on_command: Arc<dyn Fn(ShellCommand) + Send + Sync>,
    active_hotkey: parking_lot::Mutex<Option<(ParsedHotkey, String)>>,
    rebind_request: parking_lot::Mutex<Option<HotkeyRebindRequest>>,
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
        show_tray: bool,
        on_command: impl Fn(ShellCommand) + Send + Sync + 'static,
    ) -> SlingResult<Self> {
        let (initial_hotkey, initial_label) = match parse_hotkey(hotkey_spec) {
            Some(hk) => (Some(hk), hotkey_spec.trim().to_string()),
            None => (parse_hotkey("Alt+Space"), "Alt+Space".to_string()),
        };
        let taskbar_msg_name = HSTRING::from("TaskbarCreated");
        // SAFETY: Standard Win32 RegisterWindowMessageW for Explorer restart recovery.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(&taskbar_msg_name) };
        let state = Arc::new(ShellThreadState {
            wake_msg: wake_message_id(),
            taskbar_created_msg,
            tray_visible: AtomicBool::new(show_tray),
            tray_added: AtomicBool::new(false),
            on_command: Arc::new(on_command),
            active_hotkey: parking_lot::Mutex::new(
                initial_hotkey.map(|hk| (hk, initial_label.clone())),
            ),
            rebind_request: parking_lot::Mutex::new(None),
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

    /// Attempts to rebind the Windows global hotkey synchronously, rolling back to the
    /// previous hotkey if `RegisterHotKey` fails (e.g. conflict with another application).
    pub fn update_hotkey(&self, hotkey_spec: &str) -> bool {
        let Some(parsed) = parse_hotkey(hotkey_spec) else {
            return false;
        };
        let (reply_tx, reply_rx) = mpsc::channel::<bool>();
        *self.state.rebind_request.lock() = Some(HotkeyRebindRequest {
            hotkey: parsed,
            label: hotkey_spec.trim().to_string(),
            reply: reply_tx,
        });
        // SAFETY: Posts a custom rebind message to our live hidden shell window.
        let posted = unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut c_void)),
                WM_REBIND_HOTKEY,
                WPARAM(0),
                LPARAM(0),
            )
            .is_ok()
        };
        if !posted {
            return false;
        }
        reply_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or(false)
    }

    /// Dynamically shows or hides the Windows system tray icon without restarting Sling.
    pub fn set_tray_visible(&self, visible: bool) {
        self.state.tray_visible.store(visible, Ordering::SeqCst);
        // SAFETY: Posts a custom tray-visibility message to our live hidden shell window.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut c_void)),
                WM_SET_TRAY_VISIBLE,
                WPARAM(usize::from(visible)),
                LPARAM(0),
            );
        }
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

        let initial_label = {
            let active = state.active_hotkey.lock();
            if let Some((hk, ref label)) = *active {
                let _ = RegisterHotKey(
                    Some(hwnd),
                    HOTKEY_ID,
                    HOT_KEY_MODIFIERS(hk.modifiers),
                    hk.vk,
                );
                label.clone()
            } else {
                "Alt+Space".to_string()
            }
        };
        if state.tray_visible.load(Ordering::SeqCst) {
            add_tray_icon(hwnd, &initial_label);
            state.tray_added.store(true, Ordering::SeqCst);
        }

        let _ = ready_tx.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Balance Arc::into_raw after message loop has exited and WM_DESTROY cleaned up tray/hotkey.
        let _ = Arc::from_raw(state_ptr);
    }
}

fn format_tray_tip(hotkey_label: &str) -> [u16; 128] {
    let text = format!("Sling Launcher ({hotkey_label})");
    let mut tip = [0u16; 128];
    for (dst, src) in tip.iter_mut().take(127).zip(text.encode_utf16()) {
        *dst = src;
    }
    tip
}

unsafe fn add_tray_icon(hwnd: HWND, hotkey_label: &str) {
    // SAFETY: Valid HWND and standard NOTIFYICONDATAW struct.
    unsafe {
        let icon: HICON = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: icon,
            szTip: format_tray_tip(hotkey_label),
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

unsafe fn update_tray_tooltip(hwnd: HWND, hotkey_label: &str) {
    // SAFETY: Updates existing tray icon tooltip matching (hwnd, TRAY_UID).
    unsafe {
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_TIP,
            szTip: format_tray_tip(hotkey_label),
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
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
        // Microsoft KB135788: ensures clicking outside the popup menu dismisses it cleanly.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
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
            if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
                if state.tray_visible.load(Ordering::SeqCst) {
                    let label = state
                        .active_hotkey
                        .lock()
                        .as_ref()
                        .map_or_else(|| "Alt+Space".to_string(), |(_, l)| l.clone());
                    add_tray_icon(hwnd, &label);
                    state.tray_added.store(true, Ordering::SeqCst);
                } else {
                    state.tray_added.store(false, Ordering::SeqCst);
                }
                return LRESULT(0);
            }
            match msg {
                WM_SET_TRAY_VISIBLE => {
                    // Always converge to the latest atomic desired state (not stale queued `wparam`).
                    let want = state.tray_visible.load(Ordering::SeqCst);
                    let currently_added = state.tray_added.load(Ordering::SeqCst);
                    if want && !currently_added {
                        let label = state
                            .active_hotkey
                            .lock()
                            .as_ref()
                            .map_or_else(|| "Alt+Space".to_string(), |(_, l)| l.clone());
                        add_tray_icon(hwnd, &label);
                        state.tray_added.store(true, Ordering::SeqCst);
                    } else if !want && currently_added {
                        remove_tray_icon(hwnd);
                        state.tray_added.store(false, Ordering::SeqCst);
                    }
                    return LRESULT(0);
                }
                WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
                    (state.on_command)(ShellCommand::ToggleWindow);
                    return LRESULT(0);
                }
                WM_REBIND_HOTKEY => {
                    if let Some(req) = state.rebind_request.lock().take() {
                        let prev = state.active_hotkey.lock().clone();
                        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                        let ok = RegisterHotKey(
                            Some(hwnd),
                            HOTKEY_ID,
                            HOT_KEY_MODIFIERS(req.hotkey.modifiers),
                            req.hotkey.vk,
                        )
                        .is_ok();
                        if ok {
                            *state.active_hotkey.lock() = Some((req.hotkey, req.label.clone()));
                            update_tray_tooltip(hwnd, &req.label);
                        } else if let Some((old_hk, _)) = prev {
                            // Roll back to previous working hotkey when the new binding conflicts.
                            let _ = RegisterHotKey(
                                Some(hwnd),
                                HOTKEY_ID,
                                HOT_KEY_MODIFIERS(old_hk.modifiers),
                                old_hk.vk,
                            );
                        }
                        let _ = req.reply.send(ok);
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
                    let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                    remove_tray_icon(hwnd);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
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

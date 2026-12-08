use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use sling_core::{SlingError, SlingResult, UiLanguage};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, HICON,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR};

use crate::autostart::is_autostart_enabled;
pub use crate::hotkey::{ParsedHotkey, parse_hotkey};
use crate::single_instance::wake_message_id;

const HOTKEY_ID: i32 = 0x534C;
const TRAY_UID: u32 = 1;
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_REBIND_HOTKEY: u32 = WM_APP + 2;
const WM_SET_TRAY_VISIBLE: u32 = WM_APP + 3;
const WM_SUSPEND_HOTKEY: u32 = WM_APP + 4;

fn encode_lang(lang: UiLanguage) -> u8 {
    match lang {
        UiLanguage::ZhCn => 0,
        UiLanguage::EnUs => 1,
    }
}

fn decode_lang(raw: u8) -> UiLanguage {
    if raw == 0 {
        UiLanguage::ZhCn
    } else {
        UiLanguage::EnUs
    }
}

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
    hotkey_suspended: AtomicBool,
    language: AtomicU8,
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
        language: UiLanguage,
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
            hotkey_suspended: AtomicBool::new(false),
            language: AtomicU8::new(encode_lang(language)),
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

    /// Temporarily unregisters (`true`) or restores (`false`) the active global hotkey while
    /// the Settings hotkey recorder is actively listening for key presses.
    pub fn set_hotkey_suspended(&self, suspended: bool) {
        self.state
            .hotkey_suspended
            .store(suspended, Ordering::SeqCst);
        // SAFETY: Posts a custom suspend/resume message to our live hidden shell window.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut c_void)),
                WM_SUSPEND_HOTKEY,
                WPARAM(usize::from(suspended)),
                LPARAM(0),
            );
        }
    }

    /// Dynamically updates the language used by the native Windows system tray menu.
    pub fn set_language(&self, lang: UiLanguage) {
        self.state
            .language
            .store(encode_lang(lang), Ordering::SeqCst);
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
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(shell_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: crate::app_icon::load_big_app_icon().unwrap_or_default(),
                hIconSm: crate::app_icon::load_small_app_icon().unwrap_or_default(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc) != 0
        });

        let title = HSTRING::from("SlingShellHost");
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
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
        crate::app_icon::apply_window_app_icon(hwnd);

        // Store raw Arc pointer in GWLP_USERDATA; balanced by Arc::from_raw on loop exit.
        let state_ptr = Arc::into_raw(Arc::clone(&state));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        let initial_label = {
            let active = state.active_hotkey.lock();
            if let Some((hk, ref label)) = *active {
                if let Err(err) = RegisterHotKey(
                    Some(hwnd),
                    HOTKEY_ID,
                    HOT_KEY_MODIFIERS(hk.modifiers),
                    hk.vk,
                ) {
                    sling_core::log_warn(&format!(
                        "failed to register initial global hotkey '{label}' (possibly in use): {err}"
                    ));
                }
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
    // SAFETY: Valid HWND and standard NOTIFYICONDATAW struct with shared HICON.
    unsafe {
        let icon: HICON = crate::app_icon::load_tray_icon();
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

unsafe fn show_tray_menu(hwnd: HWND, lang: UiLanguage) {
    let (m_toggle, m_grid, m_rescan, m_settings, m_autostart, m_quit) = match lang {
        UiLanguage::ZhCn => (
            "显示 / 隐藏 Sling",
            "便携分类网格 (Ctrl+G)",
            "重新扫描目录",
            "设置 (Ctrl+,)",
            "开机自动启动",
            "退出 Sling",
        ),
        UiLanguage::EnUs => (
            "Show / Hide Sling",
            "Portable Category Grid (Ctrl+G)",
            "Rescan Directories",
            "Settings (Ctrl+,)",
            "Launch at Startup",
            "Quit Sling",
        ),
    };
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
        let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE, &HSTRING::from(m_toggle));
        let _ = AppendMenuW(menu, MF_STRING, MENU_GRID, &HSTRING::from(m_grid));
        let _ = AppendMenuW(menu, MF_STRING, MENU_RESCAN, &HSTRING::from(m_rescan));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, &HSTRING::from(m_settings));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            menu,
            auto_flags,
            MENU_AUTOSTART,
            &HSTRING::from(m_autostart),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, &HSTRING::from(m_quit));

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
                WM_SUSPEND_HOTKEY => {
                    let suspend = state.hotkey_suspended.load(Ordering::SeqCst);
                    let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                    if !suspend && let Some((hk, _)) = *state.active_hotkey.lock() {
                        let _ = RegisterHotKey(
                            Some(hwnd),
                            HOTKEY_ID,
                            HOT_KEY_MODIFIERS(hk.modifiers),
                            hk.vk,
                        );
                    }
                    return LRESULT(0);
                }
                WM_REBIND_HOTKEY => {
                    if let Some(req) = state.rebind_request.lock().take() {
                        state.hotkey_suspended.store(false, Ordering::SeqCst);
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
                        show_tray_menu(hwnd, decode_lang(state.language.load(Ordering::SeqCst)));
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

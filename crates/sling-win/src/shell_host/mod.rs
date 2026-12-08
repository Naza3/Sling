mod raw_input;
mod tray;

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use sling_core::{DoubleTapDetector, DoubleTapModifier, SlingError, SlingResult, UiLanguage};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetWindowLongPtrW, TranslateMessage,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_INPUT, WM_LBUTTONUP, WM_POWERBROADCAST,
    WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR};

use self::raw_input::{
    apply_raw_keyboard_registration, decode_double_tap, decode_lang, encode_double_tap,
    encode_lang, handle_raw_input, register_hotkey_raw, unregister_hotkey_raw,
};
use self::tray::{
    WM_TRAY_CALLBACK, add_tray_icon, menu_command_from_id, remove_tray_icon, show_tray_menu,
    update_tray_tooltip,
};
pub use crate::hotkey::{ParsedHotkey, parse_hotkey};
use crate::single_instance::wake_message_id;

const HOTKEY_ID: i32 = 0x534C;
const WM_REBIND_HOTKEY: u32 = WM_APP + 2;
const WM_SET_TRAY_VISIBLE: u32 = WM_APP + 3;
const WM_SUSPEND_HOTKEY: u32 = WM_APP + 4;
const WM_SET_DOUBLE_TAP: u32 = WM_APP + 5;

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
    double_tap_target: AtomicU8,
    double_tap_detector: parking_lot::Mutex<DoubleTapDetector>,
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
        double_tap: DoubleTapModifier,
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
            double_tap_target: AtomicU8::new(encode_double_tap(double_tap)),
            double_tap_detector: parking_lot::Mutex::new(DoubleTapDetector::new(double_tap)),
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

    fn post_msg(&self, msg: u32, wparam: usize) -> bool {
        // SAFETY: Posts a control message to our live hidden shell window.
        unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut c_void)),
                msg,
                WPARAM(wparam),
                LPARAM(0),
            )
            .is_ok()
        }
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
        if !self.post_msg(WM_REBIND_HOTKEY, 0) {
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
        self.post_msg(WM_SUSPEND_HOTKEY, usize::from(suspended));
    }

    /// Live-updates the optional double-tap modifier shortcut (registers or removes Raw Input).
    pub fn update_double_tap(&self, modifier: DoubleTapModifier) {
        self.state
            .double_tap_target
            .store(encode_double_tap(modifier), Ordering::SeqCst);
        self.post_msg(WM_SET_DOUBLE_TAP, 0);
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
        self.post_msg(WM_SET_TRAY_VISIBLE, usize::from(visible));
    }
}

impl Drop for WinShellHost {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            self.post_msg(WM_CLOSE, 0);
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
                if !register_hotkey_raw(hwnd, HOTKEY_ID, hk) {
                    sling_core::log_warn(&format!(
                        "failed to register initial global hotkey '{label}' (possibly in use)"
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
        let init_dt = decode_double_tap(state.double_tap_target.load(Ordering::SeqCst));
        if init_dt != DoubleTapModifier::Disabled {
            apply_raw_keyboard_registration(hwnd, init_dt);
        }

        let _ = ready_tx.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        // `GetMessageW` returns > 0 on message, 0 on WM_QUIT, and -1 on error (never spin on -1).
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Ensure window userdata is cleared before reclaiming `Arc::from_raw` even on abnormal exit.
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
        }
        let _ = Arc::from_raw(state_ptr);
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
                    let want = state.tray_visible.load(Ordering::SeqCst);
                    if want && !state.tray_added.load(Ordering::SeqCst) {
                        add_tray_icon(hwnd, &current_hotkey_label(state));
                        state.tray_added.store(true, Ordering::SeqCst);
                    } else if !want && state.tray_added.load(Ordering::SeqCst) {
                        remove_tray_icon(hwnd);
                        state.tray_added.store(false, Ordering::SeqCst);
                    }
                    return LRESULT(0);
                }
                WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
                    (state.on_command)(ShellCommand::ToggleWindow);
                    return LRESULT(0);
                }
                WM_INPUT => {
                    let suspended = state.hotkey_suspended.load(Ordering::SeqCst);
                    if handle_raw_input(lparam, &mut state.double_tap_detector.lock(), suspended) {
                        (state.on_command)(ShellCommand::ToggleWindow);
                    }
                    // MSDN requires passing `WM_INPUT` to `DefWindowProcW` for Raw Input cleanup.
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                WM_POWERBROADCAST
                    if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC
                        || wparam.0 as u32 == PBT_APMRESUMESUSPEND =>
                {
                    state.double_tap_detector.lock().reset();
                }
                WM_SET_DOUBLE_TAP => {
                    let target = decode_double_tap(state.double_tap_target.load(Ordering::SeqCst));
                    state.double_tap_detector.lock().set_target(target);
                    apply_raw_keyboard_registration(hwnd, target);
                    return LRESULT(0);
                }
                WM_SUSPEND_HOTKEY => {
                    state.double_tap_detector.lock().reset();
                    unregister_hotkey_raw(hwnd, HOTKEY_ID);
                    if !state.hotkey_suspended.load(Ordering::SeqCst)
                        && let Some((hk, _)) = *state.active_hotkey.lock()
                    {
                        let _ = register_hotkey_raw(hwnd, HOTKEY_ID, hk);
                    }
                    return LRESULT(0);
                }
                WM_REBIND_HOTKEY => {
                    if let Some(req) = state.rebind_request.lock().take() {
                        state.hotkey_suspended.store(false, Ordering::SeqCst);
                        let prev = state.active_hotkey.lock().clone();
                        unregister_hotkey_raw(hwnd, HOTKEY_ID);
                        let ok = register_hotkey_raw(hwnd, HOTKEY_ID, req.hotkey);
                        if ok {
                            *state.active_hotkey.lock() = Some((req.hotkey, req.label.clone()));
                            update_tray_tooltip(hwnd, &req.label);
                        } else if let Some((old_hk, _)) = prev {
                            let _ = register_hotkey_raw(hwnd, HOTKEY_ID, old_hk);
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
                    if let Some(cmd) = menu_command_from_id(wparam.0 & 0xFFFF) {
                        (state.on_command)(cmd);
                    }
                    return LRESULT(0);
                }
                WM_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                WM_DESTROY => {
                    unregister_hotkey_raw(hwnd, HOTKEY_ID);
                    apply_raw_keyboard_registration(hwnd, DoubleTapModifier::Disabled);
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

fn current_hotkey_label(state: &ShellThreadState) -> String {
    state
        .active_hotkey
        .lock()
        .as_ref()
        .map_or_else(|| "Alt+Space".to_string(), |(_, l)| l.clone())
}

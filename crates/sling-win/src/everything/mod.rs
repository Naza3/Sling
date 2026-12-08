mod protocol;

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use sling_core::{FileSearchBackend, FileSearchItem, FileSearchOutcome};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, HWND_MESSAGE, KillTimer, MSG,
    MSGFLT_ALLOW, RegisterClassExW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetTimer,
    SetWindowLongPtrW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WM_TIMER,
    WNDCLASSEXW,
};
use windows::core::{HSTRING, PCWSTR};

use self::protocol::{
    EVERYTHING_IPC_COPYDATA_QUERY2W, EVERYTHING_IPC_COPYDATAQUERYW, decode_list1_packet,
    decode_list2_packet, encode_query1_packet, encode_query2_packet,
};

const EVERYTHING_WNDCLASS_DEFAULT: &str = "EVERYTHING_TASKBAR_NOTIFICATION";
const EVERYTHING_WNDCLASS_15A: &str = "EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)";
const IPC_SEND_TIMEOUT_MS: u32 = 250;
const IPC_REPLY_TIMEOUT_MS: u32 = 300;
const REPLY_TIMER_ID: usize = 1;
const MAX_REPLY_BYTES: usize = 8 * 1024 * 1024;

/// Zero-DLL pure-Win32 Voidtools Everything IPC client (`WM_COPYDATA`).
///
/// Supports Everything 1.4.1+ & 1.5 Alpha (`EVERYTHING_IPC_COPYDATA_QUERY2W`) with automatic
/// fallback to IPC v1 (`EVERYTHING_IPC_COPYDATAQUERYW`) for older Everything versions.
#[derive(Clone, Debug, Default)]
pub struct EverythingClient;

impl EverythingClient {
    pub fn new() -> Self {
        Self
    }
}

impl FileSearchBackend for EverythingClient {
    fn search_files(&self, query: &str, max_results: usize) -> FileSearchOutcome {
        let Some(everything_hwnd) = find_everything_hwnd() else {
            return FileSearchOutcome {
                available: false,
                total_count: 0,
                items: Vec::new(),
            };
        };
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return FileSearchOutcome {
                available: true,
                total_count: 0,
                items: Vec::new(),
            };
        }
        let limit = max_results.clamp(1, 50) as u32;
        match query_ipc(everything_hwnd, trimmed, limit) {
            Some((total_count, items)) => FileSearchOutcome {
                available: true,
                total_count,
                items,
            },
            None => FileSearchOutcome {
                available: false,
                total_count: 0,
                items: Vec::new(),
            },
        }
    }
}

fn find_everything_hwnd() -> Option<HWND> {
    for class_name in [EVERYTHING_WNDCLASS_DEFAULT, EVERYTHING_WNDCLASS_15A] {
        let wide = HSTRING::from(class_name);
        // SAFETY: Standard Win32 FindWindowW probe for Everything's taskbar notification window.
        if let Ok(hwnd) = unsafe { FindWindowW(&wide, None) }
            && !hwnd.0.is_null()
        {
            return Some(hwnd);
        }
    }
    None
}

struct ReplySlot {
    expected_msg_id: usize,
    reply_received: bool,
    payload: Option<Vec<u8>>,
    timed_out: bool,
}

/// RAII guard guaranteeing `GWLP_USERDATA` is cleared and `DestroyWindow` finishes strictly BEFORE
/// the pinned `RefCell<ReplySlot>` is dropped (prevents LIFO drop UAF on any return or unwind).
struct ReplyWindowGuard {
    hwnd: HWND,
    slot: Box<RefCell<ReplySlot>>,
}

impl ReplyWindowGuard {
    fn new(hwnd: HWND, expected_msg_id: usize) -> Self {
        let slot = Box::new(RefCell::new(ReplySlot {
            expected_msg_id,
            reply_received: false,
            payload: None,
            timed_out: false,
        }));
        let ptr = (&*slot as *const RefCell<ReplySlot>) as isize;
        // SAFETY: `slot` is heap-allocated (`Box`) and owned by `self`; `Drop` clears
        // `GWLP_USERDATA` and destroys `hwnd` before `slot` is freed.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        }
        Self { hwnd, slot }
    }
}

impl Drop for ReplyWindowGuard {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // SAFETY: Clears `GWLP_USERDATA` and destroys `hwnd` while `self.slot` is still alive.
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn query_ipc(
    everything_hwnd: HWND,
    query: &str,
    max_results: u32,
) -> Option<(u32, Vec<FileSearchItem>)> {
    static CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();
    static NEXT_TOKEN: AtomicU32 = AtomicU32::new(0x534C_0001);

    let class_name = HSTRING::from("SlingEverythingIpcReplyClass");
    let v2_token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);

    // SAFETY: Creates a dedicated message-only reply window on the calling background thread,
    // sends an Everything IPC `WM_COPYDATA` request without `SMTO_BLOCK` so synchronous replies
    // are processed without deadlocking, and destroys the window before dropping `ReplySlot`.
    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        CLASS_REGISTERED.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(reply_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc) != 0
        });

        let reply_hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &class_name,
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()?;
        let _ = ChangeWindowMessageFilterEx(reply_hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let guard = ReplyWindowGuard::new(reply_hwnd, v2_token as usize);

        let mut is_v2 = true;
        let v2_buf = encode_query2_packet(reply_hwnd.0 as u32, v2_token, query, max_results);
        if !send_copydata(
            everything_hwnd,
            reply_hwnd,
            EVERYTHING_IPC_COPYDATA_QUERY2W,
            &v2_buf,
        ) {
            // Allocate a distinct token for v1 fallback so a late v2 reply cannot mismatch formats.
            is_v2 = false;
            let v1_token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
            {
                let mut slot = guard.slot.borrow_mut();
                slot.expected_msg_id = v1_token as usize;
                slot.reply_received = false;
                slot.payload = None;
                slot.timed_out = false;
            }
            let v1_buf = encode_query1_packet(reply_hwnd.0 as u32, v1_token, query, max_results);
            if !send_copydata(
                everything_hwnd,
                reply_hwnd,
                EVERYTHING_IPC_COPYDATAQUERYW,
                &v1_buf,
            ) {
                return None;
            }
        }

        if !guard.slot.borrow().reply_received {
            let _ = SetTimer(Some(reply_hwnd), REPLY_TIMER_ID, IPC_REPLY_TIMEOUT_MS, None);
            let mut msg = MSG::default();
            while !guard.slot.borrow().reply_received && !guard.slot.borrow().timed_out {
                // `GetMessageW` returns > 0 on message, 0 on WM_QUIT, and -1 on error.
                if GetMessageW(&mut msg, Some(reply_hwnd), 0, 0).0 <= 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(Some(reply_hwnd), REPLY_TIMER_ID);
        }

        let raw = guard.slot.borrow_mut().payload.take()?;
        let limit = max_results as usize;
        if is_v2 {
            decode_list2_packet(&raw, limit)
        } else {
            decode_list1_packet(&raw, limit)
        }
    }
}

unsafe fn send_copydata(target: HWND, reply_hwnd: HWND, dw_data: usize, payload: &[u8]) -> bool {
    let cds = COPYDATASTRUCT {
        dwData: dw_data,
        cbData: payload.len() as u32,
        lpData: payload.as_ptr() as *mut c_void,
    };
    let mut send_result: usize = 0;
    // SAFETY: `cds` and `payload` remain alive across `SendMessageTimeoutW`. Using
    // `SMTO_ABORTIFHUNG` (without `SMTO_BLOCK`) allows our thread to service Everything's
    // synchronous `WM_COPYDATA` reply without deadlocking.
    let lr = unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(reply_hwnd.0 as usize),
            LPARAM(&cds as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            IPC_SEND_TIMEOUT_MS,
            Some(&mut send_result),
        )
    };
    lr.0 != 0 && send_result != 0
}

unsafe extern "system" fn reply_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `GWLP_USERDATA` points to a live `RefCell<ReplySlot>` cleared before `DestroyWindow`.
    // Using `try_borrow_mut()` prevents aliasing UB even on synchronous `SendMessageTimeoutW` re-entry.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<ReplySlot>;
        if !ptr.is_null()
            && let Ok(mut slot) = (*ptr).try_borrow_mut()
        {
            if msg == WM_COPYDATA {
                let cds_ptr = lparam.0 as *const COPYDATASTRUCT;
                if !cds_ptr.is_null() {
                    let cds = &*cds_ptr;
                    if cds.dwData == slot.expected_msg_id {
                        slot.reply_received = true;
                        let len = cds.cbData as usize;
                        if !cds.lpData.is_null() && len > 0 && len <= MAX_REPLY_BYTES {
                            let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, len);
                            slot.payload = Some(bytes.to_vec());
                        }
                        return LRESULT(1);
                    }
                }
            } else if msg == WM_TIMER && wparam.0 == REPLY_TIMER_ID {
                slot.timed_out = true;
                return LRESULT(0);
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

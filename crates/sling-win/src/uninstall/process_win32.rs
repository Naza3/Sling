use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sling_core::{RunningProcessInfo, SlingError, SlingResult};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, FILETIME, HANDLE, HWND, LPARAM,
    WPARAM,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, PWSTR};

/// RAII wrapper guaranteeing `CloseHandle` on every exit path.
pub(super) struct HandleGuard(pub(super) HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned valid Win32 handle returned by `OpenProcess` or
            // `CreateToolhelp32Snapshot` and closed exactly once here.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Snapshot of a single matched live OS process with full image path and creation timestamp.
#[derive(Clone, Debug)]
pub(super) struct LiveProcess {
    pub pid: u32,
    pub creation_time: u64,
    pub image_name: String,
    pub exe_path: PathBuf,
    pub has_visible_window: bool,
    pub can_terminate: bool,
}

pub(super) fn filetime_to_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

pub(super) fn query_process_image_path(handle: HANDLE) -> Option<PathBuf> {
    let mut cap = 512usize;
    while cap <= 32_768 {
        let mut buf = vec![0u16; cap];
        let mut len = cap as u32;
        // SAFETY: `handle` is open with `PROCESS_QUERY_LIMITED_INFORMATION`; `buf` is valid for
        // `len` UTF-16 code units and `QueryFullProcessImageNameW` writes the NUL-terminated path.
        match unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        } {
            Ok(()) => {
                let safe_len = (len as usize).min(buf.len());
                let path = String::from_utf16_lossy(&buf[..safe_len]);
                if !path.is_empty() {
                    return Some(PathBuf::from(path));
                }
                return None;
            }
            Err(err) if err.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                cap *= 2;
            }
            Err(_) => return None,
        }
    }
    None
}

pub(super) fn query_process_creation_time(handle: HANDLE) -> u64 {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `handle` is open with `PROCESS_QUERY_LIMITED_INFORMATION` and all four out-params
    // point to valid stack-allocated `FILETIME` structs.
    let ok = unsafe {
        GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok()
    };
    if ok { filetime_to_u64(creation) } else { 0 }
}

fn can_terminate_pid(pid: u32) -> bool {
    // SAFETY: Opening a matched target PID with `PROCESS_TERMINATE` only checks access rights and
    // is immediately closed by `HandleGuard` without mutating the target process.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }) else {
        return false;
    };
    let _guard = HandleGuard(handle);
    true
}

/// Enumerates visible top-level windows grouped by owning PID.
pub(super) fn visible_windows_by_pid() -> HashMap<u32, Vec<HWND>> {
    let mut map: HashMap<u32, Vec<HWND>> = HashMap::new();

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points to the stack-local `HashMap<u32, Vec<HWND>>` for the duration
        // of synchronous `EnumWindows`.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let map = &mut *(lparam.0 as *mut HashMap<u32, Vec<HWND>>);
                map.entry(pid).or_default().push(hwnd);
            }
            BOOL(1)
        }
    }

    let ptr = (&mut map as *mut HashMap<u32, Vec<HWND>>) as isize;
    // SAFETY: `enum_proc` strictly writes into `map` while `EnumWindows` executes synchronously on
    // this stack frame.
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(ptr));
    }
    map
}

/// Captures accessible live processes matching `matches_scope` (excluding Sling's own PID).
///
/// Uses `PROCESS_QUERY_LIMITED_INFORMATION` for enumeration (so Administrator-elevated targets are
/// visible) and defers `OpenProcess(PROCESS_TERMINATE)` strictly to matched processes so unrelated
/// OS/EDR/anti-cheat processes are never probed for terminate rights.
pub(super) fn enumerate_live_processes_matching<F>(
    matches_scope: F,
) -> SlingResult<Vec<LiveProcess>>
where
    F: Fn(&Path) -> bool,
{
    let self_pid = std::process::id();

    // SAFETY: `TH32CS_SNAPPROCESS` takes a read-only process table snapshot closed by `HandleGuard`.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|e| SlingError::Platform(format!("failed to snapshot running processes: {e}")))?;
    let _snap_guard = HandleGuard(snap);

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    // SAFETY: `entry.dwSize` is initialized to `size_of::<PROCESSENTRY32W>()` and `snap` is valid.
    if let Err(err) = unsafe { Process32FirstW(snap, &mut entry) } {
        return Err(SlingError::Platform(format!(
            "failed to read process snapshot: {err}"
        )));
    }

    let mut matched = Vec::new();
    loop {
        let pid = entry.th32ProcessID;
        if pid != 0 && pid != self_pid {
            // SAFETY: `PROCESS_QUERY_LIMITED_INFORMATION` is read-only and works across standard
            // and elevated user processes; closed immediately via `HandleGuard`.
            let proc_res = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) };
            if let Ok(proc_handle) = proc_res {
                let _guard = HandleGuard(proc_handle);
                if let Some(exe_path) = query_process_image_path(proc_handle)
                    && matches_scope(&exe_path)
                {
                    let creation_time = query_process_creation_time(proc_handle);
                    let image_name = exe_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| utf16_cstr_to_string(&entry.szExeFile));
                    matched.push(LiveProcess {
                        pid,
                        creation_time,
                        image_name,
                        exe_path,
                        has_visible_window: false,
                        can_terminate: can_terminate_pid(pid),
                    });
                }
            }
        }
        // SAFETY: Advancing iteration on valid snapshot `snap` with initialized `entry.dwSize`.
        if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
            break;
        }
    }

    if !matched.is_empty() {
        let visible_pids: HashSet<u32> = visible_windows_by_pid().into_keys().collect();
        for proc in &mut matched {
            proc.has_visible_window = visible_pids.contains(&proc.pid);
        }
    }

    Ok(matched)
}

/// Sends graceful `WM_CLOSE` to visible top-level windows of verified PIDs (never self PID).
/// Returns `(signaled_pids_count, access_denied_pids)`.
pub(super) fn send_graceful_close<F>(
    targets: &[RunningProcessInfo],
    matches_scope: F,
) -> (usize, HashSet<u32>)
where
    F: Fn(&Path) -> bool,
{
    let self_pid = std::process::id();
    let windows_map = visible_windows_by_pid();
    let mut signaled_pids = HashSet::new();
    let mut access_denied_pids = HashSet::new();

    for target in targets {
        if target.pid == 0 || target.pid == self_pid || target.is_external_lock {
            continue;
        }
        if !verify_live_pid(target.pid, target.creation_time, &matches_scope) {
            continue;
        }
        if !target.can_terminate {
            access_denied_pids.insert(target.pid);
        }
        let Some(hwnds) = windows_map.get(&target.pid) else {
            continue;
        };
        for &hwnd in hwnds {
            // SAFETY: `PostMessageW(WM_CLOSE)` is asynchronous and safe for any valid top-level
            // HWND; UIPI-blocked elevated windows cleanly return `ERROR_ACCESS_DENIED`.
            match unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
                Ok(()) => {
                    signaled_pids.insert(target.pid);
                }
                Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                    access_denied_pids.insert(target.pid);
                }
                Err(_) => {}
            }
        }
    }

    (signaled_pids.len(), access_denied_pids)
}

/// Explicitly force-terminates verified PIDs (`can_terminate == true`, `!is_external_lock`,
/// matching `creation_time` and executable scope on the exact open handle) to prevent PID reuse.
/// Returns `(terminated_count, access_denied_pids)`.
pub(super) fn force_terminate_verified<F>(
    targets: &[RunningProcessInfo],
    matches_scope: F,
) -> (usize, HashSet<u32>)
where
    F: Fn(&Path) -> bool,
{
    let self_pid = std::process::id();
    let mut terminated = 0usize;
    let mut access_denied_pids = HashSet::new();
    let mut waited_handles: Vec<HandleGuard> = Vec::new();

    for target in targets {
        if target.pid == 0 || target.pid == self_pid || target.is_external_lock {
            continue;
        }
        if !target.can_terminate {
            if verify_live_pid(target.pid, target.creation_time, &matches_scope) {
                access_denied_pids.insert(target.pid);
            }
            continue;
        }
        // SAFETY: Open a single handle with query + terminate + wait rights so identity
        // verification and `TerminateProcess` execute against the exact same kernel process object.
        let handle = match unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                false,
                target.pid,
            )
        } {
            Ok(h) => HandleGuard(h),
            Err(err) => {
                if err.code() == ERROR_ACCESS_DENIED.to_hresult() {
                    access_denied_pids.insert(target.pid);
                }
                continue;
            }
        };

        let live_creation = query_process_creation_time(handle.0);
        if target.creation_time != 0 && live_creation != target.creation_time {
            continue;
        }
        let Some(live_exe) = query_process_image_path(handle.0) else {
            continue;
        };
        if !matches_scope(&live_exe) {
            continue;
        }

        // SAFETY: Handle identity (`creation_time` and executable scope) was verified immediately
        // above on this exact kernel handle and target PID is guaranteed != self PID.
        match unsafe { TerminateProcess(handle.0, 1) } {
            Ok(()) => {
                terminated += 1;
                waited_handles.push(handle);
            }
            Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                access_denied_pids.insert(target.pid);
            }
            Err(_) => {}
        }
    }

    let deadline = Instant::now() + Duration::from_millis(1500);
    for guard in &waited_handles {
        let rem_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(1500) as u32;
        if rem_ms == 0 {
            break;
        }
        // SAFETY: `guard.0` is open with `PROCESS_SYNCHRONIZE`.
        unsafe {
            let _ = WaitForSingleObject(guard.0, rem_ms);
        }
    }

    (terminated, access_denied_pids)
}

fn verify_live_pid<F>(pid: u32, expected_creation: u64, matches_scope: &F) -> bool
where
    F: Fn(&Path) -> bool,
{
    // SAFETY: Read-only handle closed immediately by `HandleGuard`.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let _guard = HandleGuard(h);
    let live_creation = query_process_creation_time(h);
    if expected_creation != 0 && live_creation != expected_creation {
        return false;
    }
    let Some(live_exe) = query_process_image_path(h) else {
        return false;
    };
    matches_scope(&live_exe)
}

pub(super) fn utf16_cstr_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

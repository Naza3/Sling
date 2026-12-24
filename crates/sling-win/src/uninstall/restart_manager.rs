use std::collections::HashSet;
use std::path::PathBuf;

use sling_core::{RunningProcessInfo, SlingError, SlingResult};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmCritical, RmEndSession, RmExplorer, RmGetList,
    RmRegisterResources, RmStartSession,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::portable::{clean_local_drive_path, normalize_win_path};
use super::process_win32::{
    HandleGuard, filetime_to_u64, query_process_creation_time, query_process_image_path,
    utf16_cstr_to_string, visible_windows_by_pid,
};

const MAX_RM_LOCK_ENTRIES: u32 = 4096;

/// RAII wrapper guaranteeing `RmEndSession` for Restart Manager handles.
struct RmSessionGuard(u32);

impl Drop for RmSessionGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an active session handle returned by `RmStartSession`.
        unsafe {
            let _ = RmEndSession(self.0);
        }
    }
}

/// Queries Windows Restart Manager for any process currently locking the given local file paths.
/// External lockers (and `RmExplorer` / `RmCritical`) are returned with `can_terminate = false`
/// and `is_external_lock = true` so Sling blocks unsafe deletion without ever force-killing
/// unrelated external applications.
pub(super) fn query_restart_manager_locks(
    file_paths: &[PathBuf],
) -> SlingResult<Vec<RunningProcessInfo>> {
    let self_pid = std::process::id();
    let mut seen_paths = HashSet::new();
    let clean_files: Vec<HSTRING> = file_paths
        .iter()
        .filter_map(|p| clean_local_drive_path(p))
        .filter(|p| p.is_file() && seen_paths.insert(normalize_win_path(p)))
        .map(|p| HSTRING::from(p.as_os_str()))
        .collect();
    if clean_files.is_empty() {
        return Ok(Vec::new());
    }

    let mut session = 0u32;
    let mut key_buf = [0u16; (CCH_RM_SESSION_KEY as usize) + 1];
    // SAFETY: `key_buf` holds `CCH_RM_SESSION_KEY + 1` UTF-16 code units as required by Win32;
    // on `ERROR_SUCCESS`, `RmSessionGuard` guarantees `RmEndSession`.
    let start_err = unsafe { RmStartSession(&mut session, Some(0), PWSTR(key_buf.as_mut_ptr())) };
    if start_err != ERROR_SUCCESS {
        return Ok(Vec::new());
    }
    let _session_guard = RmSessionGuard(session);

    let wide_ptrs: Vec<PCWSTR> = clean_files.iter().map(|s| PCWSTR(s.as_ptr())).collect();
    // SAFETY: `wide_ptrs` borrow NUL-terminated `HSTRING`s living in `clean_files` for this call.
    let reg_err = unsafe { RmRegisterResources(session, Some(&wide_ptrs), None, None) };
    if reg_err != ERROR_SUCCESS {
        return Ok(Vec::new());
    }

    let mut needed = 0u32;
    let mut count = 0u32;
    let mut reboot_reasons = 0u32;
    let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
    let mut succeeded = false;

    for _ in 0..6 {
        // SAFETY: `infos` has length `count` and valid pointer when `count > 0`.
        let err = unsafe {
            RmGetList(
                session,
                &mut needed,
                &mut count,
                if count == 0 {
                    None
                } else {
                    Some(infos.as_mut_ptr())
                },
                &mut reboot_reasons,
            )
        };
        if err == ERROR_MORE_DATA {
            if needed > MAX_RM_LOCK_ENTRIES {
                return Err(SlingError::Platform(format!(
                    "Restart Manager reported {needed} locking processes (exceeded safety cap)"
                )));
            }
            let next_cap = needed.saturating_add(16).clamp(1, MAX_RM_LOCK_ENTRIES) as usize;
            infos.resize(next_cap, RM_PROCESS_INFO::default());
            count = next_cap as u32;
            continue;
        }
        if err != ERROR_SUCCESS {
            return Ok(Vec::new());
        }
        succeeded = true;
        break;
    }

    if !succeeded {
        return Err(SlingError::Platform(
            "Restart Manager lock query did not converge".into(),
        ));
    }

    let visible_pids: HashSet<u32> = if count > 0 {
        visible_windows_by_pid().into_keys().collect()
    } else {
        HashSet::new()
    };

    let mut out = Vec::new();
    for info in infos.into_iter().take(count as usize) {
        let pid = info.Process.dwProcessId;
        if pid == 0 || pid == self_pid {
            continue;
        }
        let mut creation_time = filetime_to_u64(info.Process.ProcessStartTime);
        let mut exe_path = PathBuf::new();
        // SAFETY: Read-only query handle closed immediately by `HandleGuard`.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) };
        if let Ok(h) = handle {
            let _guard = HandleGuard(h);
            let live_creation = query_process_creation_time(h);
            // Verify PID identity before adopting live executable path so fast PID reuse cannot
            // mislabel the locking process.
            let identity_ok = creation_time == 0 || live_creation == creation_time;
            if identity_ok {
                if let Some(p) = query_process_image_path(h) {
                    exe_path = p;
                }
                if creation_time == 0 {
                    creation_time = live_creation;
                }
            }
        }
        let app_name = utf16_cstr_to_string(&info.strAppName);
        let image_name = exe_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if app_name.is_empty() {
                    format!("PID {pid}")
                } else {
                    app_name
                }
            });
        // Never allow Sling to force-terminate Explorer, critical OS processes, or external
        // lockers discovered solely through Restart Manager.
        let is_protected_role =
            info.ApplicationType == RmExplorer || info.ApplicationType == RmCritical;
        out.push(RunningProcessInfo {
            pid,
            creation_time,
            image_name,
            exe_path,
            has_visible_window: !is_protected_role && visible_pids.contains(&pid),
            can_terminate: false,
            is_external_lock: true,
        });
    }
    Ok(out)
}

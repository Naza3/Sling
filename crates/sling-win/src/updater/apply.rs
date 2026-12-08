use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use sling_core::{SlingError, SlingResult, is_safe_apply_update_target, is_valid_sha256_hex};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use super::sha256::sha256_hex;
use super::zip_extract::is_valid_host_pe;

/// Internal CLI flag invoking the self-contained post-exit update swapper.
pub const APPLY_UPDATE_FLAG: &str = "--apply-update";

/// Internal CLI flag passed to the relaunched `sling.exe` so `SingleInstanceGuard` briefly
/// tolerates kernel mutex teardown lag from the departing old instance.
pub const POST_UPDATE_FLAG: &str = "--post-update";

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const PARENT_WAIT_TIMEOUT_MS: u32 = 15_000;
const SWAP_MAX_ATTEMPTS: usize = 15;
const SWAP_RETRY_DELAY_MS: u64 = 150;
const ROLLBACK_ATTEMPTS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyUpdateRequest {
    pub parent_pid: u32,
    pub parent_created_100ns: Option<u64>,
    pub target_exe: PathBuf,
    pub expected_sha256: String,
}

/// Parses `--apply-update --pid <u32> --target <path> --sha256 <64-hex> [--parent-created <u64>]`.
/// Returns `Ok(None)` for normal launcher invocations, `Ok(Some(req))` for valid helper runs,
/// and `Err(reason)` for malformed `--apply-update` invocations (never falls through to GUI).
pub fn parse_apply_update_args<I: IntoIterator<Item = String>>(
    args: I,
) -> Result<Option<ApplyUpdateRequest>, String> {
    let mut iter = args.into_iter().skip(1);
    if iter.next().as_deref() != Some(APPLY_UPDATE_FLAG) {
        return Ok(None);
    }

    let mut parent_pid: Option<u32> = None;
    let mut parent_created_100ns: Option<u64> = None;
    let mut target_exe: Option<PathBuf> = None;
    let mut expected_sha256: Option<String> = None;

    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--pid" => {
                if parent_pid.is_some() {
                    return Err("duplicate --pid flag".into());
                }
                let val = iter.next().ok_or("missing --pid value")?;
                let parsed = val
                    .parse::<u32>()
                    .ok()
                    .filter(|&p| p > 0)
                    .ok_or("invalid --pid value")?;
                parent_pid = Some(parsed);
            }
            "--parent-created" => {
                if parent_created_100ns.is_some() {
                    return Err("duplicate --parent-created flag".into());
                }
                let val = iter.next().ok_or("missing --parent-created value")?;
                let parsed = val
                    .parse::<u64>()
                    .map_err(|_| "invalid --parent-created value")?;
                parent_created_100ns = Some(parsed);
            }
            "--target" => {
                if target_exe.is_some() {
                    return Err("duplicate --target flag".into());
                }
                let val = iter.next().ok_or("missing --target value")?;
                target_exe = Some(PathBuf::from(val));
            }
            "--sha256" => {
                if expected_sha256.is_some() {
                    return Err("duplicate --sha256 flag".into());
                }
                let val = iter.next().ok_or("missing --sha256 value")?;
                let lower = val.trim().to_ascii_lowercase();
                if !is_valid_sha256_hex(&lower) {
                    return Err("invalid --sha256 digest".into());
                }
                expected_sha256 = Some(lower);
            }
            other => return Err(format!("unknown --apply-update flag: {other}")),
        }
    }

    Ok(Some(ApplyUpdateRequest {
        parent_pid: parent_pid.ok_or("missing required --pid flag")?,
        parent_created_100ns,
        target_exe: target_exe.ok_or("missing required --target flag")?,
        expected_sha256: expected_sha256.ok_or("missing required --sha256 flag")?,
    }))
}

/// Returns the current process creation timestamp in 100ns FILETIME ticks (for PID-reuse protection).
pub(crate) fn current_process_creation_time_100ns() -> Option<u64> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that does not need closing.
    let handle = unsafe { GetCurrentProcess() };
    query_process_creation_time_100ns(handle)
}

/// Executes the post-exit atomic update replacement and relaunches the updated `sling.exe`.
/// Runs strictly inside the staged helper binary before acquiring `SingleInstanceGuard`.
pub fn run_apply_update_helper(req: &ApplyUpdateRequest) -> SlingResult<()> {
    if !is_safe_apply_update_target(&req.target_exe) {
        return Err(SlingError::Platform(
            "apply-update target path failed safety validation".into(),
        ));
    }
    if req.parent_pid == 0 || req.parent_pid == std::process::id() {
        return Err(SlingError::Platform(
            "apply-update parent PID is invalid".into(),
        ));
    }

    let staged_exe = std::env::current_exe().map_err(|source| SlingError::IoPath {
        path: PathBuf::from("<current_exe>"),
        source,
    })?;

    wait_for_process_exit(
        req.parent_pid,
        req.parent_created_100ns,
        PARENT_WAIT_TIMEOUT_MS,
    )?;
    let expected_lower = req.expected_sha256.to_ascii_lowercase();
    let canon_target =
        swap_executable_with_rollback(&staged_exe, &req.target_exe, &expected_lower)?;

    // Re-verify canonical installed target integrity right before relaunch.
    let installed_bytes = fs::read(&canon_target).map_err(|source| SlingError::IoPath {
        path: canon_target.clone(),
        source,
    })?;
    if !is_valid_host_pe(&installed_bytes) || sha256_hex(&installed_bytes)? != expected_lower {
        return Err(SlingError::Platform(
            "installed sling.exe failed final integrity check before relaunch".into(),
        ));
    }

    let launch_exe = strip_verbatim_drive_prefix(&canon_target);
    let mut cmd = Command::new(&launch_exe);
    cmd.arg(POST_UPDATE_FLAG);
    if let Some(parent_dir) = launch_exe.parent() {
        cmd.current_dir(parent_dir);
    }
    cmd.spawn().map_err(|source| SlingError::IoPath {
        path: launch_exe,
        source,
    })?;
    Ok(())
}

/// Reads and verifies `staged_exe` once in memory (host PE + SHA-256), rejects reparse points on
/// `staged_exe` / `target_exe` / `target_dir`, writes verified bytes to a PID-unique sibling file
/// inside the canonical target directory, and swaps atomically without ever deleting `sling.exe.old`
/// while `sling.exe` is absent.
pub(crate) fn swap_executable_with_rollback(
    staged_exe: &Path,
    target_exe: &Path,
    expected_sha256: &str,
) -> SlingResult<PathBuf> {
    if !is_safe_apply_update_target(target_exe) {
        return Err(SlingError::Platform(
            "update target path is not a safe sling.exe location".into(),
        ));
    }
    if !is_valid_sha256_hex(expected_sha256) {
        return Err(SlingError::Platform(
            "invalid expected SHA-256 digest".into(),
        ));
    }

    reject_reparse_point(staged_exe, false)?;
    reject_reparse_point(target_exe, false)?;
    let raw_target_dir = target_exe
        .parent()
        .ok_or_else(|| SlingError::Platform("target path has no parent directory".into()))?;
    reject_reparse_point(raw_target_dir, true)?;

    let canon_staged = fs::canonicalize(staged_exe).map_err(|source| SlingError::IoPath {
        path: staged_exe.to_path_buf(),
        source,
    })?;
    let canon_target = fs::canonicalize(target_exe).map_err(|source| SlingError::IoPath {
        path: target_exe.to_path_buf(),
        source,
    })?;
    if !is_safe_apply_update_target(&canon_target) {
        return Err(SlingError::Platform(
            "canonical update target failed safety validation".into(),
        ));
    }
    if canon_staged == canon_target {
        return Err(SlingError::Platform(
            "staged update executable matches target executable".into(),
        ));
    }
    let canon_target_dir = canon_target
        .parent()
        .ok_or_else(|| SlingError::Platform("canonical target has no parent directory".into()))?;

    // Read staged binary ONCE into memory and verify host PE + SHA-256 to close local TOCTOU.
    let staged_bytes = fs::read(&canon_staged).map_err(|source| SlingError::IoPath {
        path: canon_staged.clone(),
        source,
    })?;
    if !is_valid_host_pe(&staged_bytes) {
        return Err(SlingError::Platform(
            "staged executable failed host-architecture PE header check".into(),
        ));
    }
    if sha256_hex(&staged_bytes)? != expected_sha256.to_ascii_lowercase() {
        return Err(SlingError::Platform(
            "staged executable SHA-256 mismatch".into(),
        ));
    }

    let backup_exe = canon_target_dir.join("sling.exe.old");
    let temp_new_exe = canon_target_dir.join(format!("sling.exe.new.{}", std::process::id()));

    // Write verified in-memory bytes via `create_new` onto canonical target volume first.
    let _ = fs::remove_file(&temp_new_exe);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_new_exe)
            .map_err(|source| SlingError::IoPath {
                path: temp_new_exe.clone(),
                source,
            })?;
        f.write_all(&staged_bytes)
            .and_then(|()| f.sync_all())
            .map_err(|source| {
                let _ = fs::remove_file(&temp_new_exe);
                SlingError::IoPath {
                    path: temp_new_exe.clone(),
                    source,
                }
            })?;
    }

    // Track `backed_up` explicitly so `backup_exe` is NEVER deleted once `canon_target` is moved.
    let mut backed_up = false;
    let mut last_err = None;
    for attempt in 0..SWAP_MAX_ATTEMPTS {
        if !backed_up {
            let _ = fs::remove_file(&backup_exe);
            match fs::rename(&canon_target, &backup_exe) {
                Ok(()) => backed_up = true,
                Err(err) => {
                    last_err = Some(err);
                    if attempt + 1 < SWAP_MAX_ATTEMPTS {
                        thread::sleep(Duration::from_millis(SWAP_RETRY_DELAY_MS));
                    }
                    continue;
                }
            }
        }

        match fs::rename(&temp_new_exe, &canon_target) {
            Ok(()) => return Ok(canon_target),
            Err(err) => {
                last_err = Some(err);
                if attempt + 1 < SWAP_MAX_ATTEMPTS {
                    thread::sleep(Duration::from_millis(SWAP_RETRY_DELAY_MS));
                }
            }
        }
    }

    // All swap attempts failed: restore `backup_exe -> canon_target` with retries, and NEVER delete `backup_exe`.
    if backed_up {
        for attempt in 0..ROLLBACK_ATTEMPTS {
            if fs::rename(&backup_exe, &canon_target).is_ok() {
                break;
            }
            if attempt + 1 < ROLLBACK_ATTEMPTS {
                thread::sleep(Duration::from_millis(SWAP_RETRY_DELAY_MS));
            }
        }
    }
    let _ = fs::remove_file(&temp_new_exe);
    Err(SlingError::IoPath {
        path: target_exe.to_path_buf(),
        source: last_err
            .unwrap_or_else(|| std::io::Error::other("failed to swap sling.exe after retries")),
    })
}

fn strip_verbatim_drive_prefix(path: &Path) -> PathBuf {
    if let Some(s) = path.to_str()
        && let Some(rest) = s.strip_prefix(r"\\?\")
        && rest.len() >= 3
        && rest.as_bytes()[0].is_ascii_alphabetic()
        && rest.as_bytes()[1] == b':'
        && rest.as_bytes()[2] == b'\\'
    {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

fn reject_reparse_point(path: &Path, expect_dir: bool) -> SlingResult<()> {
    let meta = fs::symlink_metadata(path).map_err(|source| SlingError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(SlingError::Platform(format!(
            "refusing to operate on symlink or junction: {}",
            path.display()
        )));
    }
    if expect_dir && !meta.is_dir() {
        return Err(SlingError::Platform(format!(
            "expected regular directory: {}",
            path.display()
        )));
    }
    if !expect_dir && !meta.is_file() {
        return Err(SlingError::Platform(format!(
            "expected regular file: {}",
            path.display()
        )));
    }
    Ok(())
}

struct ProcessHandleGuard(HANDLE);

impl Drop for ProcessHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned process handle returned by `OpenProcess`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn query_process_creation_time_100ns(handle: HANDLE) -> Option<u64> {
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `handle` is a valid process handle and all 4 `FILETIME` pointers are writable.
    unsafe { GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user).ok()? };
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn wait_for_process_exit(
    pid: u32,
    expected_created_100ns: Option<u64>,
    timeout_ms: u32,
) -> SlingResult<()> {
    let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    // SAFETY: requesting synchronize + limited query access on `pid`.
    let handle = match unsafe { OpenProcess(access, false, pid) } {
        Ok(h) => h,
        Err(err) => {
            // `ERROR_INVALID_PARAMETER` means the parent PID has already exited.
            if err.code() == ERROR_INVALID_PARAMETER.to_hresult() {
                return Ok(());
            }
            return Err(SlingError::Platform(format!(
                "OpenProcess({pid}) failed while waiting for parent exit: {err}"
            )));
        }
    };
    let guard = ProcessHandleGuard(handle);

    // Guard against Windows PID reuse: if creation timestamps differ, original parent already exited.
    if let (Some(expected), Some(actual)) = (
        expected_created_100ns,
        query_process_creation_time_100ns(guard.0),
    ) && actual != expected
    {
        return Ok(());
    }

    // SAFETY: `guard.0` is a valid waitable process handle owned for the duration of this call.
    let wait_res = unsafe { WaitForSingleObject(guard.0, timeout_ms) };
    if wait_res == WAIT_OBJECT_0 || wait_res == WAIT_ABANDONED {
        return Ok(());
    }
    Err(SlingError::Platform(format!(
        "timed out waiting for parent Sling (PID {pid}) to exit before update swap"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::cleanup::{cleanup_exe_dir_leftovers, prune_stale_staged_dirs};
    use crate::updater::zip_extract::make_valid_host_pe_bytes;

    #[test]
    fn parses_apply_update_cli_flags_strictly_and_rejects_duplicates() {
        let digest = "a".repeat(64);
        let ok = parse_apply_update_args([
            "sling.exe".to_string(),
            "--apply-update".to_string(),
            "--pid".to_string(),
            "4242".to_string(),
            "--parent-created".to_string(),
            "133500000000000000".to_string(),
            "--target".to_string(),
            r"D:\Portable\Sling\sling.exe".to_string(),
            "--sha256".to_string(),
            digest.clone(),
        ])
        .unwrap()
        .expect("valid apply-update args");
        assert_eq!(ok.parent_pid, 4242);
        assert_eq!(ok.parent_created_100ns, Some(133_500_000_000_000_000));
        assert_eq!(ok.target_exe, PathBuf::from(r"D:\Portable\Sling\sling.exe"));
        assert_eq!(ok.expected_sha256, digest);

        assert!(
            parse_apply_update_args(["sling.exe".to_string()])
                .unwrap()
                .is_none()
        );
        assert!(
            parse_apply_update_args([
                "sling.exe".to_string(),
                "--apply-update".to_string(),
                "--pid".to_string(),
                "0".to_string(),
                "--target".to_string(),
                r"D:\Portable\Sling\sling.exe".to_string(),
                "--sha256".to_string(),
                digest.clone(),
            ])
            .is_err()
        );
        assert!(
            parse_apply_update_args([
                "sling.exe".to_string(),
                "--apply-update".to_string(),
                "--pid".to_string(),
                "1".to_string(),
                "--pid".to_string(),
                "2".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn swaps_verified_executable_rejects_hash_mismatch_and_prunes_old_staged_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let install_dir = tmp.path().join("install");
        let updates_dir = tmp.path().join("data").join("updates");
        let staged_v020 = updates_dir.join("v0.2.0");
        let staged_v030 = updates_dir.join("v0.3.0");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&staged_v020).unwrap();
        fs::create_dir_all(&staged_v030).unwrap();

        let target = install_dir.join("sling.exe");
        let staged = staged_v020.join("sling.exe");

        let old_pe = make_valid_host_pe_bytes(0x11);
        let new_pe = make_valid_host_pe_bytes(0x22);
        let new_hash = sha256_hex(&new_pe).unwrap();

        fs::write(&target, &old_pe).unwrap();
        fs::write(&staged, &new_pe).unwrap();

        // Wrong expected SHA-256 must fail before touching `target`.
        assert!(swap_executable_with_rollback(&staged, &target, &"f".repeat(64)).is_err());
        assert_eq!(fs::read(&target).unwrap(), old_pe);

        // Correct SHA-256 swaps atomically and leaves `sling.exe.old` backup.
        swap_executable_with_rollback(&staged, &target, &new_hash).unwrap();
        assert_eq!(fs::read(&target).unwrap(), new_pe);
        assert_eq!(fs::read(install_dir.join("sling.exe.old")).unwrap(), old_pe);
        assert!(cleanup_exe_dir_leftovers(&install_dir));
        assert!(!install_dir.join("sling.exe.old").exists());

        assert!(prune_stale_staged_dirs(&updates_dir, "0.2.0"));
        assert!(
            !staged_v020.exists(),
            "installed version dir must be pruned"
        );
        assert!(staged_v030.exists(), "newer staged dir must be preserved");
    }
}

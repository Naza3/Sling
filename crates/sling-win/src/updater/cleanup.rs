use std::fs;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use sling_core::SemVer;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const CLEANUP_ATTEMPTS: usize = 5;
const CLEANUP_RETRY_DELAY_MS: u64 = 250;

/// Best-effort startup cleanup with brief retries (waits out departing helper binary locks):
/// removes leftover `sling.exe.old` / `sling.exe.new*` beside the active executable and prunes
/// staged `<updates_dir>/v<ver>` directories at or below `current_version` without following reparse points.
pub fn cleanup_post_update_artifacts(updates_dir: &Path, current_version: &str) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));

    for attempt in 0..CLEANUP_ATTEMPTS {
        let mut any_remaining = false;
        if let Some(dir) = exe_dir.as_deref()
            && !cleanup_exe_dir_leftovers(dir)
        {
            any_remaining = true;
        }
        if !prune_stale_staged_dirs(updates_dir, current_version) {
            any_remaining = true;
        }
        if !any_remaining {
            break;
        }
        if attempt + 1 < CLEANUP_ATTEMPTS {
            thread::sleep(Duration::from_millis(CLEANUP_RETRY_DELAY_MS));
        }
    }
}

pub(crate) fn cleanup_exe_dir_leftovers(exe_dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(exe_dir) else {
        return true;
    };
    let mut all_clean = true;
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        if name == "sling.exe.old" || name == "sling.exe.new" || name.starts_with("sling.exe.new.")
        {
            let path = entry.path();
            if is_non_reparse_file(&path) && fs::remove_file(&path).is_err() {
                all_clean = false;
            }
        }
    }
    all_clean
}

pub(crate) fn prune_stale_staged_dirs(updates_dir: &Path, current_version: &str) -> bool {
    let Some(current) = SemVer::parse(current_version) else {
        return true;
    };
    let Ok(entries) = fs::read_dir(updates_dir) else {
        return true;
    };
    let mut all_clean = true;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(staged_ver) = SemVer::parse(name)
            && staged_ver <= current
            && fs::remove_dir_all(&path).is_err()
        {
            all_clean = false;
        }
    }
    all_clean
}

fn is_non_reparse_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file() && (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0)
}

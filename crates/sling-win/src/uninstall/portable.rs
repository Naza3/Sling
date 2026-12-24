use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};

use sling_core::{PortableRoot, SlingError, SlingResult};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
};
use windows::core::PCWSTR;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const DE_OPCANCELLED: i32 = 0x75;
const ERROR_CANCELLED: i32 = 1223;

/// Resolves and verifies a safe portable Recycle Bin target using live mounted volume serials,
/// checking on-disk reparse-point / canonical containment and self-protection before deletion.
pub(super) fn resolve_verified_portable_trash_target(
    target_path: &Path,
    portable_roots: &[PortableRoot],
) -> SlingResult<Option<PathBuf>> {
    let mounts = crate::volume::enumerate_drive_volumes();
    let Some((live_root, trash_target)) =
        resolve_safe_portable_trash_target_with_mounts(target_path, portable_roots, &mounts)
    else {
        return Ok(None);
    };
    verify_disk_target_before_trash(&live_root, &trash_target)?;
    Ok(Some(trash_target))
}

/// Returns `true` if `trash_target` equals or encloses the running `self_exe` binary.
pub(crate) fn is_self_protected_target(trash_target: &Path, self_exe: &Path) -> bool {
    let target_norm = normalize_win_path(trash_target);
    let self_norm = normalize_win_path(self_exe);
    if target_norm.is_empty() || self_norm.is_empty() {
        return false;
    }
    self_norm == target_norm
        || self_norm
            .strip_prefix(&target_norm)
            .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
}

/// Returns `true` if `trash_target` equals, encloses, or lies inside Sling's active data root
/// (protecting portable `data/`, `config.toml`, `sling.db`, and `%LOCALAPPDATA%\Sling`).
pub(crate) fn is_self_data_protected_target(trash_target: &Path, data_root: &Path) -> bool {
    is_self_protected_target(trash_target, data_root)
        || is_self_protected_target(data_root, trash_target)
}

/// Pure helper (tested directly) resolving `(matched_live_root, clean_candidate_path)`:
/// - Skips disabled roots and unmounted USB `volume_serial` roots (never falls back to stale letters).
/// - Rejects relative paths, UNC paths, `..` traversal, wildcards/NULs, and protected system dirs.
/// - Picks the **longest** matching enabled root and forbids deleting any other configured root.
pub(crate) fn resolve_safe_portable_trash_target_with_mounts(
    target_path: &Path,
    portable_roots: &[PortableRoot],
    mounts: &[(PathBuf, String)],
) -> Option<(PathBuf, PathBuf)> {
    let target_clean = clean_local_drive_path(target_path)?;
    let target_norm = normalize_win_path(&target_clean);
    if target_norm.is_empty() || is_protected_system_path(&target_norm) {
        return None;
    }

    let mut all_known_root_norms: Vec<String> = Vec::new();
    let mut active_roots: Vec<(PathBuf, String)> = Vec::new();
    for root in portable_roots {
        if let Some(raw_clean) = clean_local_drive_path(&root.path) {
            all_known_root_norms.push(normalize_win_path(&raw_clean));
        }
        let Some(live_path) = resolve_live_root_path(root, mounts) else {
            continue;
        };
        let Some(live_clean) = clean_local_drive_path(&live_path) else {
            continue;
        };
        let root_norm = normalize_win_path(&live_clean);
        all_known_root_norms.push(root_norm.clone());
        if root.enabled && !is_protected_system_path(&root_norm) {
            active_roots.push((live_clean, root_norm));
        }
    }

    // Choose the longest (most specific) matching enabled portable root so nested roots
    // like `D:\Portable\Games` under `D:\Portable` resolve to `Games\Hades`, never `Games`.
    let (best_root_path, best_root_norm) = active_roots
        .into_iter()
        .filter(|(_, root_norm)| {
            target_norm
                .strip_prefix(root_norm.as_str())
                .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
        })
        .max_by_key(|(_, root_norm)| root_norm.len())?;

    let root_depth = best_root_path.components().count();
    let first_seg = target_clean
        .components()
        .nth(root_depth)
        .and_then(|c| match c {
            Component::Normal(os) => Some(os.to_os_string()),
            _ => None,
        })?;
    let first_str = first_seg.to_string_lossy();
    if first_str.is_empty() || first_str == "." || first_str == ".." {
        return None;
    }

    let candidate = best_root_path.join(first_seg);
    let cand_norm = normalize_win_path(&candidate);
    if cand_norm == best_root_norm || is_protected_system_path(&cand_norm) {
        return None;
    }

    // Never allow a trash target to equal or enclose any other configured portable root.
    if all_known_root_norms.iter().any(|other| {
        other == &cand_norm
            || other
                .strip_prefix(&cand_norm)
                .is_some_and(|rest| rest.starts_with('\\'))
    }) {
        return None;
    }

    Some((best_root_path, candidate))
}

fn resolve_live_root_path(root: &PortableRoot, mounts: &[(PathBuf, String)]) -> Option<PathBuf> {
    let Some(expected_serial) = root.volume_serial.as_deref() else {
        return Some(root.path.clone());
    };
    let drive_root = mounts
        .iter()
        .find(|(_, serial)| serial.eq_ignore_ascii_case(expected_serial))
        .map(|(drive, _)| drive)?;

    let clean = clean_local_drive_path(&root.path)?;
    let raw = clean.to_string_lossy();
    let rel = raw.get(2..)?.trim_start_matches('\\');
    if rel.is_empty() {
        return None;
    }
    Some(drive_root.join(rel))
}

/// Validates and normalizes a local Windows drive path (`C:\...`), rejecting relative paths,
/// UNC paths (`\\server\share`, `\\?\UNC\...`), `..` parent traversal, NULs, and wildcards.
pub(crate) fn clean_local_drive_path(path: &Path) -> Option<PathBuf> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['\0', '*', '?']) {
        return None;
    }
    let normalized = trimmed.replace('/', "\\");
    if normalized.starts_with(r"\\?\UNC\") || normalized.starts_with(r"\\?\unc\") {
        return None;
    }
    let stripped = normalized.strip_prefix(r"\\?\").unwrap_or(&normalized);
    if stripped.starts_with(r"\\") {
        return None;
    }
    let p = Path::new(stripped);
    let mut has_disk = false;
    let mut rebuilt = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Prefix(pref) => match pref.kind() {
                Prefix::Disk(_) => {
                    has_disk = true;
                    rebuilt.push(comp.as_os_str());
                }
                _ => return None,
            },
            Component::RootDir => rebuilt.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => return None,
            Component::Normal(seg) => rebuilt.push(seg),
        }
    }
    if !has_disk || rebuilt.components().count() < 2 {
        return None;
    }
    Some(rebuilt)
}

/// On-disk containment & reparse-point check right before invoking `SHFileOperationW`.
pub(crate) fn verify_disk_target_before_trash(
    root_path: &Path,
    candidate_path: &Path,
) -> SlingResult<()> {
    let meta = fs::symlink_metadata(candidate_path).map_err(|_| {
        SlingError::Platform(format!(
            "target path does not exist: {}",
            candidate_path.display()
        ))
    })?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(SlingError::Platform(
            "safety guardrail: refusing to delete symlink or directory junction".into(),
        ));
    }

    let canon_root = fs::canonicalize(root_path).map_err(|source| SlingError::IoPath {
        path: root_path.to_path_buf(),
        source,
    })?;
    let canon_cand = fs::canonicalize(candidate_path).map_err(|source| SlingError::IoPath {
        path: candidate_path.to_path_buf(),
        source,
    })?;
    let root_norm = normalize_win_path(&canon_root);
    let cand_norm = normalize_win_path(&canon_cand);
    let inside = cand_norm
        .strip_prefix(&root_norm)
        .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1);
    if !inside || is_protected_system_path(&root_norm) || is_protected_system_path(&cand_norm) {
        return Err(SlingError::Platform(
            "safety guardrail: canonical containment check failed; deletion rejected".into(),
        ));
    }
    if let Ok(self_exe) = std::env::current_exe() {
        let self_canon = fs::canonicalize(&self_exe).unwrap_or(self_exe);
        if is_self_protected_target(&canon_cand, &self_canon) {
            return Err(SlingError::Platform(
                "safety guardrail: refusing to delete running Sling application directory".into(),
            ));
        }
    }
    if let Ok(paths) = sling_core::StoragePaths::detect() {
        let data_canon = fs::canonicalize(&paths.root_dir).unwrap_or(paths.root_dir);
        if is_self_data_protected_target(&canon_cand, &data_canon) {
            return Err(SlingError::Platform(
                "safety guardrail: refusing to delete active Sling data directory".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn send_to_recycle_bin(path: &Path) -> SlingResult<bool> {
    let _com = crate::start_menu::ComApartmentGuard::enter();
    let Some(clean) = clean_local_drive_path(path) else {
        return Err(SlingError::Platform(
            "safety guardrail: Recycle Bin deletion requires an absolute local drive path".into(),
        ));
    };
    let path_str = clean.to_string_lossy();
    if path_str.contains(['\0', '*', '?']) {
        return Err(SlingError::Platform(
            "safety guardrail: path contains disallowed wildcard or NUL characters".into(),
        ));
    }

    // SHFileOperationW requires a double-NUL-terminated UTF-16 path list.
    let mut wide: Vec<u16> = clean.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };

    // SAFETY: `wide` stays pinned and double-NUL-terminated for the entire synchronous
    // `SHFileOperationW` call; `FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` displays Windows' native
    // confirmation UI and warns if an item cannot fit in the Recycle Bin.
    let code = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() || matches!(code, DE_OPCANCELLED | ERROR_CANCELLED) {
        return Ok(false);
    }
    if code != 0 {
        return Err(SlingError::Platform(format!(
            "failed to move item to Recycle Bin (SHFileOperationW error {code})"
        )));
    }
    Ok(true)
}

pub(crate) fn normalize_win_path(path: &Path) -> String {
    sling_core::normalize_windows_path(path)
}

/// Drive-agnostic protection covering drive roots, system directories (and all their subpaths),
/// plus `\Users` and depth-1 user profile roots (`\Users\<name>`).
pub(crate) fn is_protected_system_path(norm_lower: &str) -> bool {
    let clean = norm_lower.strip_prefix(r"\\?\").unwrap_or(norm_lower);
    if clean.len() <= 3 || clean.starts_with(r"\\") {
        return true;
    }
    let bytes = clean.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return true;
    }
    let rest = &clean[2..];
    const SYSTEM_TREES: &[&str] = &[
        "\\windows",
        "\\program files",
        "\\program files (x86)",
        "\\programdata",
        "\\$recycle.bin",
        "\\system volume information",
    ];
    if SYSTEM_TREES
        .iter()
        .any(|tree| rest == *tree || rest.starts_with(&format!("{tree}\\")))
    {
        return true;
    }
    if rest == "\\users" {
        return true;
    }
    if let Some(after_users) = rest.strip_prefix("\\users\\")
        && !after_users.contains('\\')
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_root(id: &str, path: &str, enabled: bool, serial: Option<&str>) -> PortableRoot {
        PortableRoot {
            root_id: id.into(),
            label: id.into(),
            path: PathBuf::from(path),
            volume_serial: serial.map(str::to_string),
            max_depth: 3,
            enabled,
        }
    }

    #[test]
    fn portable_trash_resolves_app_subfolder_and_enforces_guardrails() {
        let roots = vec![
            mk_root("r1", r"D:/Portable", true, None),
            mk_root("r_disabled", r"D:\Disabled", false, None),
            mk_root("r_sys", r"C:\Users", true, None),
            mk_root("r_win", r"C:\Windows", true, None),
            mk_root("r_rel", r"tools\portable", true, None),
            mk_root("r_unc", r"\\fileserver\share\apps", true, None),
        ];

        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"D:\Portable\FSViewer77\bin\FSViewer.exe"),
                &roots,
                &[],
            )
            .map(|(_, c)| c),
            Some(PathBuf::from(r"D:\Portable\FSViewer77"))
        );
        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"D:\Portable\SingleTool.exe"),
                &roots,
                &[],
            )
            .map(|(_, c)| c),
            Some(PathBuf::from(r"D:\Portable\SingleTool.exe"))
        );

        // System subdirectories, disabled roots, relative/UNC paths, and `..` traversal are blocked.
        for blocked in [
            r"C:\Users\Alice\Desktop\tool.exe",
            r"C:\Windows\System32\notepad.exe",
            r"D:\Disabled\App\app.exe",
            r"tools\portable\App\app.exe",
            r"\\fileserver\share\apps\App\app.exe",
            r"D:\Portable\Sub\..\..\Outside\app.exe",
            r"D:\Portable\App*\app.exe",
            r"D:\PortableExtra\App\app.exe",
        ] {
            assert_eq!(
                resolve_safe_portable_trash_target_with_mounts(Path::new(blocked), &roots, &[]),
                None,
                "expected blocked path: {blocked}"
            );
        }
    }

    #[test]
    fn nested_portable_roots_pick_longest_match_and_never_delete_child_root() {
        let roots = vec![
            mk_root("outer", r"D:\Portable", true, None),
            mk_root("inner", r"D:\Portable\Games", true, None),
        ];

        // Inside nested root -> resolves to `Games\Hades`, NOT `Games`!
        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"D:\Portable\Games\Hades\Hades.exe"),
                &roots,
                &[],
            ),
            Some((
                PathBuf::from(r"D:\Portable\Games"),
                PathBuf::from(r"D:\Portable\Games\Hades")
            ))
        );

        // Even if inner root is disabled, outer root must NEVER delete `D:\Portable\Games`.
        let roots_disabled_inner = vec![
            mk_root("outer", r"D:\Portable", true, None),
            mk_root("inner", r"D:\Portable\Games", false, None),
        ];
        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"D:\Portable\Games\Hades\Hades.exe"),
                &roots_disabled_inner,
                &[],
            ),
            None
        );
    }

    #[test]
    fn usb_volume_serial_rebinds_drive_letter_and_blocks_unmounted_serial() {
        let roots = vec![mk_root("usb", r"E:\Portable", true, Some("A1B2-C3D4"))];
        let mounts = vec![(PathBuf::from(r"F:\"), "A1B2-C3D4".into())];

        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"F:\Portable\WizTree\WizTree64.exe"),
                &roots,
                &mounts,
            ),
            Some((
                PathBuf::from(r"F:\Portable"),
                PathBuf::from(r"F:\Portable\WizTree")
            ))
        );

        // If the USB serial is not mounted, stale E:\ path must NOT match!
        assert_eq!(
            resolve_safe_portable_trash_target_with_mounts(
                Path::new(r"E:\Portable\WizTree\WizTree64.exe"),
                &roots,
                &[],
            ),
            None
        );
    }

    #[test]
    fn disk_verification_accepts_regular_subfolder_under_temp_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Portable");
        let app = root.join("MyApp");
        fs::create_dir_all(&app).unwrap();
        assert!(verify_disk_target_before_trash(&root, &app).is_ok());
        let err = verify_disk_target_before_trash(&root, &root)
            .unwrap_err()
            .to_string();
        assert!(
            err.is_ascii(),
            "backend uninstall guardrail errors must stay locale-neutral ASCII: {err}"
        );
        let missing_err = verify_disk_target_before_trash(&root, &root.join("Missing"))
            .unwrap_err()
            .to_string();
        assert!(
            missing_err.is_ascii(),
            "missing-path error must stay locale-neutral ASCII: {missing_err}"
        );
    }

    #[test]
    fn self_protection_blocks_deleting_running_sling_exe_or_enclosing_dir() {
        let self_exe = Path::new(r"D:\Portable\Sling\sling.exe");
        assert!(is_self_protected_target(
            Path::new(r"D:\Portable\Sling"),
            self_exe
        ));
        assert!(is_self_protected_target(self_exe, self_exe));
        assert!(!is_self_protected_target(
            Path::new(r"D:\Portable\SlingBackup"),
            self_exe
        ));
        assert!(!is_self_protected_target(
            Path::new(r"D:\Portable\OtherApp"),
            self_exe
        ));

        // Active Sling `data/` root protection (both direct match, enclosing dir, and inner subdir).
        let data_root = Path::new(r"D:\Portable\data");
        assert!(is_self_data_protected_target(
            Path::new(r"D:\Portable\data"),
            data_root
        ));
        assert!(is_self_data_protected_target(
            Path::new(r"D:\Portable\data\updates"),
            data_root
        ));
        assert!(is_self_data_protected_target(
            Path::new(r"D:\Portable"),
            data_root
        ));
        assert!(!is_self_data_protected_target(
            Path::new(r"D:\Portable\data_backup"),
            data_root
        ));

        // Non-ASCII Unicode case folding aligns with NTFS semantics.
        assert_eq!(
            normalize_win_path(Path::new(r"D:\Übungen\App.exe")),
            normalize_win_path(Path::new(r"d:\übungen\app.exe"))
        );
    }
}

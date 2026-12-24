use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sling_core::{
    AppEntry, CloseProcessOutcome, PortableRoot, ProcessCloseMode, RunningProcessInfo, SlingResult,
    SourceKind,
};

use super::portable::{
    clean_local_drive_path, normalize_win_path, resolve_verified_portable_trash_target,
};
use super::process_win32::{
    LiveProcess, enumerate_live_processes_matching, force_terminate_verified, send_graceful_close,
};
use super::registry::{
    MatchedUninstall, find_installed_uninstall_match, is_disallowed_install_location,
};
use super::restart_manager::query_restart_manager_locks;
use super::{collect_scoop_roots_with_scope, extract_scoop_target_with_roots};

/// Pure path-based scope describing which live executables belong to an app being uninstalled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MatchScope {
    ExactFiles(Vec<String>),
    DirectoryAndFiles {
        dirs: Vec<String>,
        files: Vec<String>,
    },
    None,
}

impl MatchScope {
    pub(crate) fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub(crate) fn matches_normalized(&self, proc_norm: &str) -> bool {
        if proc_norm.is_empty() {
            return false;
        }
        match self {
            Self::None => false,
            Self::ExactFiles(files) => files.iter().any(|f| f == proc_norm),
            Self::DirectoryAndFiles { dirs, files } => {
                files.iter().any(|f| f == proc_norm)
                    || dirs
                        .iter()
                        .any(|d| path_is_strictly_inside_dir(proc_norm, d))
            }
        }
    }

    fn shares_drive_letter(&self, proc_norm: &str) -> bool {
        let Some(drive) = proc_norm.get(..2) else {
            return false;
        };
        match self {
            Self::None => false,
            Self::ExactFiles(files) => files.iter().any(|f| f.starts_with(drive)),
            Self::DirectoryAndFiles { dirs, files } => {
                files.iter().any(|f| f.starts_with(drive))
                    || dirs.iter().any(|d| d.starts_with(drive))
            }
        }
    }

    pub(crate) fn matches_path(&self, exe_path: &Path) -> bool {
        let Some(clean) = clean_local_drive_path(exe_path) else {
            return false;
        };
        let direct = normalize_win_path(&clean);
        if self.matches_normalized(&direct) {
            return true;
        }
        // Only touch disk (`canonicalize`) when on a matching drive to handle junctions / 8.3 paths
        // without opening handles on hundreds of unrelated processes across other drives.
        if !self.shares_drive_letter(&direct) {
            return false;
        }
        fs::canonicalize(&clean).is_ok_and(|canon| {
            let canon_norm = normalize_win_path(&canon);
            canon_norm != direct && self.matches_normalized(&canon_norm)
        })
    }
}

fn path_is_strictly_inside_dir(child_norm: &str, dir_norm: &str) -> bool {
    !dir_norm.is_empty()
        && child_norm
            .strip_prefix(dir_norm)
            .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
}

fn push_unique(out: &mut Vec<String>, val: String) {
    if !val.is_empty() && !out.iter().any(|existing| existing == &val) {
        out.push(val);
    }
}

/// Collects normalized path variants (direct + canonicalized for local drive paths only so UNC
/// network paths never stall SMB and relative paths never probe CWD).
fn push_local_path_variants(path: &Path, out: &mut Vec<String>) {
    let Some(clean) = clean_local_drive_path(path) else {
        return;
    };
    push_unique(out, normalize_win_path(&clean));
    if let Ok(canon) = fs::canonicalize(&clean) {
        push_unique(out, normalize_win_path(&canon));
    }
}

/// Pure scope resolver for portable apps given the already-verified Recycle Bin target.
pub(crate) fn scope_for_portable_target(
    entry: &AppEntry,
    trash_target: &Path,
    trash_is_dir: bool,
) -> MatchScope {
    let mut files = Vec::new();
    push_local_path_variants(entry.effective_target_path(), &mut files);
    if trash_is_dir {
        let mut dirs = Vec::new();
        push_local_path_variants(trash_target, &mut dirs);
        // If a regular portable folder contains an internal file symlink pointing outside the
        // folder, never widen `files` to the external symlink target.
        if !dirs.is_empty() {
            files.retain(|f| dirs.iter().any(|d| path_is_strictly_inside_dir(f, d)));
        }
        if dirs.is_empty() && files.is_empty() {
            MatchScope::None
        } else {
            MatchScope::DirectoryAndFiles { dirs, files }
        }
    } else {
        push_local_path_variants(trash_target, &mut files);
        if files.is_empty() {
            MatchScope::None
        } else {
            MatchScope::ExactFiles(files)
        }
    }
}

/// Pure scope resolver for Scoop packages (`<scoop_root>\apps\<pkg>\...`).
pub(crate) fn scope_for_scoop_package(entry: &AppEntry, package_dir: Option<&Path>) -> MatchScope {
    let mut files = Vec::new();
    push_local_path_variants(entry.effective_target_path(), &mut files);
    let mut dirs = Vec::new();
    if let Some(dir) = package_dir {
        push_local_path_variants(dir, &mut dirs);
    }
    if !dirs.is_empty() {
        files.retain(|f| dirs.iter().any(|d| path_is_strictly_inside_dir(f, d)));
    }
    if dirs.is_empty() && files.is_empty() {
        MatchScope::None
    } else if dirs.is_empty() {
        MatchScope::ExactFiles(files)
    } else {
        MatchScope::DirectoryAndFiles { dirs, files }
    }
}

/// Pure scope resolver for Installed apps with a matched official uninstaller.
/// Distinct parameterized instances (Web Apps / PWAs / script wrappers sharing a host binary)
/// return `MatchScope::None` so uninstalling a PWA never blocks or closes the host browser.
pub(crate) fn scope_for_installed_match(
    entry: &AppEntry,
    matched: &MatchedUninstall,
) -> MatchScope {
    if entry.distinct_instance {
        return MatchScope::None;
    }
    let mut files = Vec::new();
    push_local_path_variants(entry.effective_target_path(), &mut files);
    let mut dirs = Vec::new();
    if let Some(loc) = &matched.install_location {
        let mut loc_variants = Vec::new();
        push_local_path_variants(loc, &mut loc_variants);
        // Re-verify canonicalized variants so a symlinked `InstallLocation` can never widen scope
        // to `C:\Program Files`, `C:\Program Files\Common Files`, `C:\Windows\*`, etc., while
        // preserving dedicated app folders like `C:\Program Files\7-Zip` or `C:\Program Files (x86)\App`.
        loc_variants.retain(|v| !is_disallowed_install_location(v));
        let exe_inside_loc = files.iter().any(|f| {
            loc_variants
                .iter()
                .any(|d| path_is_strictly_inside_dir(f, d))
        });
        if exe_inside_loc {
            dirs = loc_variants;
        }
    }
    if dirs.is_empty() && files.is_empty() {
        MatchScope::None
    } else if dirs.is_empty() {
        MatchScope::ExactFiles(files)
    } else {
        MatchScope::DirectoryAndFiles { dirs, files }
    }
}

/// Resolves `(MatchScope, restart_manager_probe_files)` for any [`AppEntry`].
///
/// For `SourceKind::Portable`, mirrors `uninstall_or_trash_with_options` by requiring
/// `resolve_verified_portable_trash_target` (rejecting symlinks/junctions, missing targets,
/// canonical escapes, and self-protected Sling paths) so pre-flight & close NEVER act on
/// processes outside a verified portable package.
fn resolve_scope_and_rm_files(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
) -> (MatchScope, Vec<PathBuf>) {
    match entry.source {
        SourceKind::Command | SourceKind::Uwp => (MatchScope::None, Vec::new()),
        SourceKind::Portable => {
            let Ok(Some(trash_target)) =
                resolve_verified_portable_trash_target(&entry.target_path, portable_roots)
            else {
                return (MatchScope::None, Vec::new());
            };
            let is_dir = trash_target.is_dir();
            let scope = scope_for_portable_target(entry, &trash_target, is_dir);
            let mut rm_files = vec![entry.effective_target_path().to_path_buf()];
            if !is_dir {
                rm_files.push(trash_target);
            }
            (scope, rm_files)
        }
        SourceKind::Scoop => {
            let live_roots = collect_scoop_roots_with_scope();
            let Some((pkg_dir, _pkg, _is_global)) =
                extract_scoop_target_with_roots(&entry.target_path, &live_roots)
            else {
                return (MatchScope::None, Vec::new());
            };
            let scope = scope_for_scoop_package(entry, pkg_dir.as_deref());
            let rm_files = vec![entry.effective_target_path().to_path_buf()];
            (scope, rm_files)
        }
        SourceKind::Installed => {
            let Some(matched) = find_installed_uninstall_match(entry) else {
                return (MatchScope::None, Vec::new());
            };
            let scope = scope_for_installed_match(entry, &matched);
            let rm_files = if scope.is_none() {
                Vec::new()
            } else {
                vec![entry.effective_target_path().to_path_buf()]
            };
            (scope, rm_files)
        }
    }
}

fn merge_matched_processes(
    live: Vec<LiveProcess>,
    rm_locks: Vec<RunningProcessInfo>,
) -> Vec<RunningProcessInfo> {
    let mut seen: HashSet<(u32, u64)> = HashSet::new();
    let mut matched = Vec::new();

    for proc in live {
        if seen.insert((proc.pid, proc.creation_time)) {
            matched.push(RunningProcessInfo {
                pid: proc.pid,
                creation_time: proc.creation_time,
                image_name: proc.image_name,
                exe_path: proc.exe_path,
                has_visible_window: proc.has_visible_window,
                can_terminate: proc.can_terminate,
                is_external_lock: false,
            });
        }
    }

    for lock in rm_locks {
        if seen.insert((lock.pid, lock.creation_time)) {
            matched.push(lock);
        }
    }

    matched.sort_by(|a, b| {
        a.can_terminate
            .cmp(&b.can_terminate)
            .then_with(|| a.is_external_lock.cmp(&b.is_external_lock))
            .then_with(|| b.has_visible_window.cmp(&a.has_visible_window))
            .then_with(|| {
                a.image_name
                    .to_lowercase()
                    .cmp(&b.image_name.to_lowercase())
            })
            .then_with(|| a.pid.cmp(&b.pid))
    });
    matched
}

fn inspect_with_scope(
    scope: &MatchScope,
    rm_files: &[PathBuf],
) -> SlingResult<Vec<RunningProcessInfo>> {
    if scope.is_none() {
        return Ok(Vec::new());
    }
    let live = enumerate_live_processes_matching(|exe| scope.matches_path(exe))?;
    let rm_locks = query_restart_manager_locks(rm_files)?;
    Ok(merge_matched_processes(live, rm_locks))
}

/// Inspects running processes occupying or belonging to `entry`'s uninstall scope.
pub fn inspect_running_processes(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
) -> SlingResult<Vec<RunningProcessInfo>> {
    let (scope, rm_files) = resolve_scope_and_rm_files(entry, portable_roots);
    inspect_with_scope(&scope, &rm_files)
}

/// Dedicated TOCTOU check executed right before `SHFileOperationW` on a verified portable target.
pub(super) fn inspect_portable_target_running(
    entry: &AppEntry,
    trash_target: &Path,
) -> SlingResult<Vec<RunningProcessInfo>> {
    let is_dir = trash_target.is_dir();
    let scope = scope_for_portable_target(entry, trash_target, is_dir);
    let mut rm_files = vec![entry.effective_target_path().to_path_buf()];
    if !is_dir {
        rm_files.push(trash_target.to_path_buf());
    }
    inspect_with_scope(&scope, &rm_files)
}

/// Dedicated TOCTOU check executed right before launching a Scoop uninstall terminal.
pub(super) fn inspect_scoop_target_running(
    entry: &AppEntry,
    package_dir: Option<&Path>,
) -> SlingResult<Vec<RunningProcessInfo>> {
    let scope = scope_for_scoop_package(entry, package_dir);
    let rm_files = vec![entry.effective_target_path().to_path_buf()];
    inspect_with_scope(&scope, &rm_files)
}

/// Dedicated TOCTOU check executed right before launching an official Installed uninstaller.
pub(super) fn inspect_installed_target_running(
    entry: &AppEntry,
    matched: &MatchedUninstall,
) -> SlingResult<Vec<RunningProcessInfo>> {
    let scope = scope_for_installed_match(entry, matched);
    let rm_files = if scope.is_none() {
        Vec::new()
    } else {
        vec![entry.effective_target_path().to_path_buf()]
    };
    inspect_with_scope(&scope, &rm_files)
}

pub(crate) fn compute_remaining_privilege_blocked(
    remaining: &[RunningProcessInfo],
    access_denied_pids: &HashSet<u32>,
) -> bool {
    remaining
        .iter()
        .any(|p| !p.can_terminate || access_denied_pids.contains(&p.pid))
}

/// Attempts graceful `WM_CLOSE` or verified `TerminateProcess` for the supplied target processes,
/// waiting briefly for clean exit and returning the refreshed list of any remaining processes.
pub fn close_running_processes(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
    processes: &[RunningProcessInfo],
    mode: ProcessCloseMode,
) -> SlingResult<CloseProcessOutcome> {
    let (scope, rm_files) = resolve_scope_and_rm_files(entry, portable_roots);
    if scope.is_none() {
        return Ok(CloseProcessOutcome::default());
    }

    let (signaled, access_denied_pids) = match mode {
        ProcessCloseMode::Graceful => send_graceful_close(processes, |p| scope.matches_path(p)),
        ProcessCloseMode::Force => force_terminate_verified(processes, |p| scope.matches_path(p)),
    };

    let wait_budget = match (mode, signaled) {
        (_, 0) => Duration::ZERO,
        (ProcessCloseMode::Graceful, _) => Duration::from_millis(3500),
        (ProcessCloseMode::Force, _) => Duration::from_millis(1200),
    };

    let deadline = Instant::now() + wait_budget;
    let mut remaining = inspect_with_scope(&scope, &rm_files)?;
    while !remaining.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        remaining = inspect_with_scope(&scope, &rm_files)?;
    }

    let privilege_blocked = compute_remaining_privilege_blocked(&remaining, &access_denied_pids);

    Ok(CloseProcessOutcome {
        signaled,
        remaining,
        privilege_blocked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sling_core::AppId;

    fn mk_entry(source: SourceKind, target: &str, distinct: bool) -> AppEntry {
        AppEntry {
            id: AppId::new("test::app"),
            source,
            name: "TestApp".into(),
            subtitle: String::new(),
            description: String::new(),
            target_path: PathBuf::from(target),
            working_dir: PathBuf::new(),
            version: None,
            aliases: Vec::new(),
            category: None,
            tags: Vec::new(),
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: None,
            distinct_instance: distinct,
        }
    }

    #[test]
    fn portable_folder_scope_matches_nested_children_only_never_siblings() {
        let entry = mk_entry(
            SourceKind::Portable,
            r"D:\Portable\FSViewer77\bin\FSViewer.exe",
            false,
        );
        let scope = scope_for_portable_target(&entry, Path::new(r"D:\Portable\FSViewer77"), true);

        assert!(scope.matches_normalized(r"d:\portable\fsviewer77\bin\fsviewer.exe"));
        assert!(scope.matches_normalized(r"d:\portable\fsviewer77\helper\worker.exe"));
        assert!(!scope.matches_normalized(r"d:\portable\fsviewer77_backup\fsviewer.exe"));
        assert!(!scope.matches_normalized(r"d:\portable\other\app.exe"));
    }

    #[test]
    fn portable_single_file_scope_matches_exact_exe_only() {
        let entry = mk_entry(SourceKind::Portable, r"D:\Portable\WizTree64.exe", false);
        let scope =
            scope_for_portable_target(&entry, Path::new(r"D:\Portable\WizTree64.exe"), false);

        assert!(scope.matches_normalized(r"d:\portable\wiztree64.exe"));
        assert!(!scope.matches_normalized(r"d:\portable\everything.exe"));
    }

    #[test]
    fn unicode_paths_fold_case_consistently_with_ntfs() {
        let entry = mk_entry(SourceKind::Portable, r"D:\Übungen\App\Tool.exe", false);
        let scope = scope_for_portable_target(&entry, Path::new(r"D:\Übungen\App"), true);
        assert!(scope.matches_path(Path::new(r"d:\übungen\app\tool.exe")));
    }

    #[test]
    fn scoop_scope_covers_both_current_junction_and_versioned_subfolders() {
        let entry = mk_entry(
            SourceKind::Scoop,
            r"C:\Users\Alice\scoop\apps\ripgrep\current\rg.exe",
            false,
        );
        let scope = scope_for_scoop_package(
            &entry,
            Some(Path::new(r"C:\Users\Alice\scoop\apps\ripgrep")),
        );

        assert!(scope.matches_normalized(r"c:\users\alice\scoop\apps\ripgrep\current\rg.exe"));
        assert!(scope.matches_normalized(r"c:\users\alice\scoop\apps\ripgrep\14.1.0\rg.exe"));
        assert!(
            !scope.matches_normalized(r"c:\users\alice\scoop\apps\ripgrep-all\current\rga.exe")
        );
    }

    #[test]
    fn installed_distinct_instance_never_blocks_shared_host_browser() {
        let mut pwa = mk_entry(
            SourceKind::Installed,
            r"C:\StartMenu\Web Apps\Bilibili.lnk",
            true,
        );
        pwa.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        ));
        let matched = MatchedUninstall {
            command: r#""C:\Program Files\Mozilla Firefox\firefox.exe" --uninstall"#.into(),
            install_location: Some(PathBuf::from(r"C:\Program Files\Mozilla Firefox")),
        };
        assert_eq!(scope_for_installed_match(&pwa, &matched), MatchScope::None);
    }

    #[test]
    fn installed_scope_uses_dedicated_install_location_under_program_files_and_rejects_generic_or_os_trees()
     {
        // Dedicated app folders under `Program Files`, `Program Files (x86)`, and `ProgramData`
        // MUST retain directory scope so sibling helpers/services are detected.
        for (exe, loc, sibling, unrelated) in [
            (
                r"C:\Program Files\7-Zip\7zFM.exe",
                r"C:\Program Files\7-Zip",
                r"c:\program files\7-zip\7zg.exe",
                r"c:\program files\7-zip2\other.exe",
            ),
            (
                r"C:\Program Files (x86)\Netease\CloudMusic\cloudmusic.exe",
                r"C:\Program Files (x86)\Netease\CloudMusic",
                r"c:\program files (x86)\netease\cloudmusic\cloudmusic_service.exe",
                r"c:\program files (x86)\netease\other\other.exe",
            ),
            (
                r"C:\ProgramData\MyTool\tool.exe",
                r"C:\ProgramData\MyTool",
                r"c:\programdata\mytool\helper.exe",
                r"c:\programdata\other\other.exe",
            ),
        ] {
            let entry = mk_entry(SourceKind::Installed, exe, false);
            let matched = MatchedUninstall {
                command: format!(r#""{loc}\uninst.exe""#),
                install_location: Some(PathBuf::from(loc)),
            };
            let scope = scope_for_installed_match(&entry, &matched);
            assert!(
                scope.matches_normalized(sibling),
                "dedicated InstallLocation {loc} must match sibling process {sibling}"
            );
            assert!(
                !scope.matches_normalized(unrelated),
                "dedicated InstallLocation {loc} must not match {unrelated}"
            );
        }

        // Generic parent folders and OS-core trees (`\Windows\*`) are stripped to exact exe only.
        for (exe, bad_loc, sibling) in [
            (
                r"C:\Program Files\SoloApp\solo.exe",
                r"C:\Program Files",
                r"c:\program files\otherapp\other.exe",
            ),
            (
                r"C:\Program Files\Common Files\Tool\tool.exe",
                r"C:\Program Files\Common Files",
                r"c:\program files\common files\other\other.exe",
            ),
            (
                r"C:\Windows\SysWOW64\custom.exe",
                r"C:\Windows\SysWOW64",
                r"c:\windows\syswow64\other.exe",
            ),
        ] {
            let entry = mk_entry(SourceKind::Installed, exe, false);
            let matched = MatchedUninstall {
                command: r#""C:\uninst.exe""#.into(),
                install_location: Some(PathBuf::from(bad_loc)),
            };
            let scope = scope_for_installed_match(&entry, &matched);
            assert!(scope.matches_normalized(&normalize_win_path(Path::new(exe))));
            assert!(
                !scope.matches_normalized(sibling),
                "disallowed InstallLocation {bad_loc} must not widen scope to {sibling}"
            );
        }
    }

    #[test]
    fn portable_dir_scope_filters_out_external_target_paths() {
        // Even if `entry.resolved_target` points outside the portable directory (e.g. via an
        // internal symlink or stale target), directory scope must not include external paths.
        let mut entry = mk_entry(SourceKind::Portable, r"D:\Portable\MyApp\MyApp.exe", false);
        entry.resolved_target = Some(PathBuf::from(r"D:\OutsideApp\real.exe"));
        let scope = scope_for_portable_target(&entry, Path::new(r"D:\Portable\MyApp"), true);
        assert!(scope.matches_normalized(r"d:\portable\myapp\myapp.exe"));
        assert!(!scope.matches_normalized(r"d:\outsideapp\real.exe"));
    }

    #[test]
    fn merge_matched_processes_dedups_and_keeps_external_lock_flag_distinct_from_elevated() {
        let live = vec![LiveProcess {
            pid: 42,
            creation_time: 9001,
            image_name: "Tool.exe".into(),
            exe_path: PathBuf::from(r"D:\Portable\Tool.exe"),
            has_visible_window: true,
            can_terminate: true,
        }];
        let rm_locks = vec![
            // Duplicate of live PID 42 -> must NOT overwrite `can_terminate = true`.
            RunningProcessInfo {
                pid: 42,
                creation_time: 9001,
                image_name: "Tool.exe".into(),
                exe_path: PathBuf::from(r"D:\Portable\Tool.exe"),
                has_visible_window: false,
                can_terminate: false,
                is_external_lock: true,
            },
            // Distinct external locker discovered by Restart Manager -> preserved as external lock.
            RunningProcessInfo {
                pid: 777,
                creation_time: 5555,
                image_name: "BackupAgent.exe".into(),
                exe_path: PathBuf::from(r"C:\Program Files\Backup\BackupAgent.exe"),
                has_visible_window: false,
                can_terminate: false,
                is_external_lock: true,
            },
        ];

        let out = merge_matched_processes(live, rm_locks);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].pid, 777);
        assert!(!out[0].can_terminate);
        assert!(out[0].is_external_lock);
        assert_eq!(out[1].pid, 42);
        assert!(out[1].can_terminate);
        assert!(!out[1].is_external_lock);
    }

    #[test]
    fn stale_privilege_blocked_clears_once_elevated_pid_exits() {
        let mut denied = HashSet::new();
        denied.insert(8888); // Elevated PID that already exited during graceful wait.

        let remaining_user = vec![RunningProcessInfo {
            pid: 4242,
            creation_time: 1000,
            image_name: "App.exe".into(),
            exe_path: PathBuf::from(r"D:\Portable\App\App.exe"),
            has_visible_window: false,
            can_terminate: true,
            is_external_lock: false,
        }];
        assert!(!compute_remaining_privilege_blocked(
            &remaining_user,
            &denied
        ));

        // If the remaining user PID itself had ERROR_ACCESS_DENIED (UIPI), stay privilege-blocked.
        denied.insert(4242);
        assert!(compute_remaining_privilege_blocked(
            &remaining_user,
            &denied
        ));
    }

    #[test]
    fn live_windows_inspection_detects_portable_and_scoop_processes_and_refuses_junctions() {
        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let src_ping = Path::new(r"C:\Windows\System32\ping.exe");
        if !src_ping.is_file() {
            return;
        }

        let tmp = tempfile::tempdir().expect("tempdir");
        let portable_root = tmp.path().join("Portable");
        let app_dir = portable_root.join("FakePortableApp");
        fs::create_dir_all(&app_dir).expect("create app_dir");
        let test_exe = app_dir.join("fake_app.exe");
        fs::copy(src_ping, &test_exe).expect("copy ping.exe to temp portable dir");

        let mut child = ChildGuard(
            std::process::Command::new(&test_exe)
                .args(["-n", "20", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn temp portable exe"),
        );
        let child_pid = child.0.id();

        let root = PortableRoot {
            root_id: "tmp".into(),
            label: "Tmp".into(),
            path: portable_root.clone(),
            volume_serial: None,
            max_depth: 3,
            enabled: true,
        };
        let entry = mk_entry(SourceKind::Portable, &test_exe.to_string_lossy(), false);

        let detected = inspect_running_processes(&entry, std::slice::from_ref(&root))
            .expect("inspect running processes");
        assert!(
            detected.iter().any(|p| p.pid == child_pid),
            "expected live inspection to detect spawned child PID {child_pid}, got {detected:?}"
        );

        // Backend hard safety invariant: uninstall_or_trash MUST refuse while running!
        let blocked = crate::uninstall::uninstall_or_trash(&entry, std::slice::from_ref(&root))
            .expect("blocked outcome");
        assert!(
            blocked.is_blocked_running(),
            "running portable app must be blocked from Recycle Bin rename, got {blocked:?}"
        );
        assert!(test_exe.is_file());

        // Symlink / directory junction pointing outside portable root must NOT surface or kill
        // external processes (P1-1 guardrail parity with `verify_disk_target_before_trash`).
        let outside_dir = tmp.path().join("OutsideSuite");
        fs::create_dir_all(&outside_dir).expect("create outside_dir");
        let outside_exe = outside_dir.join("outside_app.exe");
        fs::copy(src_ping, &outside_exe).expect("copy ping.exe outside");
        let _outside_child = ChildGuard(
            std::process::Command::new(&outside_exe)
                .args(["-n", "20", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn outside exe"),
        );
        let junction_dir = portable_root.join("LinkedOutside");
        let mklink_ok = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_dir.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if mklink_ok {
            let junction_entry = mk_entry(
                SourceKind::Portable,
                &junction_dir.join("outside_app.exe").to_string_lossy(),
                false,
            );
            let junction_procs =
                inspect_running_processes(&junction_entry, std::slice::from_ref(&root))
                    .expect("junction inspect succeeds with empty scope");
            assert!(
                junction_procs.is_empty(),
                "directory junction outside portable root must return empty scope, got {junction_procs:?}"
            );
            let junction_err =
                crate::uninstall::uninstall_or_trash(&junction_entry, std::slice::from_ref(&root))
                    .unwrap_err()
                    .to_string();
            assert!(
                junction_err.contains("symlink or directory junction"),
                "expected junction guardrail error, got: {junction_err}"
            );
        }

        // Verified force close terminates ONLY the spawned portable temp process.
        let closed = close_running_processes(&entry, &[root], &detected, ProcessCloseMode::Force)
            .expect("force close running child");
        let _ = child.0.wait();
        assert!(closed.signaled >= 1);
        assert!(closed.remaining.is_empty());

        // Scoop live-process guard: running `<tmp>\scoop\apps\fakepkg\1.0\fake.exe` must block.
        let scoop_pkg_ver = tmp
            .path()
            .join("scoop")
            .join("apps")
            .join("fakepkg")
            .join("1.0");
        fs::create_dir_all(&scoop_pkg_ver).expect("create scoop pkg dir");
        let scoop_exe = scoop_pkg_ver.join("fake_scoop.exe");
        fs::copy(src_ping, &scoop_exe).expect("copy scoop exe");
        let _scoop_child = ChildGuard(
            std::process::Command::new(&scoop_exe)
                .args(["-n", "20", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn scoop exe"),
        );
        let scoop_entry = mk_entry(SourceKind::Scoop, &scoop_exe.to_string_lossy(), false);
        let scoop_blocked =
            crate::uninstall::uninstall_or_trash(&scoop_entry, &[]).expect("scoop blocked");
        assert!(
            scoop_blocked.is_blocked_running(),
            "running Scoop app must be blocked from uninstall terminal, got {scoop_blocked:?}"
        );
    }
}

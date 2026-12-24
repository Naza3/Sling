mod portable;
mod process_guard;
mod process_win32;
mod registry;
mod restart_manager;

use std::env;
use std::path::{Path, PathBuf};

use sling_core::{
    AppEntry, PortableRoot, SlingError, SlingResult, SourceKind, UninstallOptions, UninstallOutcome,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use self::portable::{
    normalize_win_path, resolve_verified_portable_trash_target, send_to_recycle_bin,
};
pub use self::process_guard::{close_running_processes, inspect_running_processes};
use self::process_guard::{
    inspect_installed_target_running, inspect_portable_target_running, inspect_scoop_target_running,
};
pub(crate) use self::registry::{expand_env_vars, split_command_line};
use self::registry::{find_installed_uninstall_match, launch_uninstall_command};

/// Safely uninstalls an installed/UWP/Scoop app or sends a portable package to Windows Recycle Bin
/// (with native confirmation UI, running-process guards, and strict deletion guardrails).
pub fn uninstall_or_trash(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
) -> SlingResult<UninstallOutcome> {
    uninstall_or_trash_with_options(entry, portable_roots, UninstallOptions::default())
}

/// Safely uninstalls an app or trashes a portable package with explicit running-process options.
///
/// Running-process safety is **always** enforced for `Portable` and `Scoop` packages (preventing
/// NTFS same-volume Recycle Bin rename corruption of live binaries or broken Scoop shims).
/// `options.allow_running_installed_uninstaller` is honored strictly for `SourceKind::Installed`
/// when delegating to an official external uninstaller (e.g. apps hosting background services).
pub fn uninstall_or_trash_with_options(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
    options: UninstallOptions,
) -> SlingResult<UninstallOutcome> {
    match entry.source {
        SourceKind::Command => Err(SlingError::Platform(
            "built-in system commands cannot be uninstalled".into(),
        )),
        SourceKind::Portable => {
            let Some(trash_target) =
                resolve_verified_portable_trash_target(&entry.target_path, portable_roots)?
            else {
                return Err(SlingError::Platform(
                    "safety guardrail blocked deletion outside configured portable subfolders"
                        .into(),
                ));
            };
            // Hard TOCTOU invariant right before `SHFileOperationW`: never rename a live portable
            // executable or folder into `$Recycle.Bin` while processes inside it are running.
            let running = inspect_portable_target_running(entry, &trash_target)?;
            if !running.is_empty() {
                return Ok(UninstallOutcome::blocked_running(
                    &entry.name,
                    running,
                    false,
                ));
            }
            let deleted = send_to_recycle_bin(&trash_target)?;
            if deleted {
                let label = trash_target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&entry.name);
                Ok(UninstallOutcome::portable_trashed(label))
            } else {
                Ok(UninstallOutcome::cancelled_by_user())
            }
        }
        SourceKind::Installed => {
            if let Some(matched) = find_installed_uninstall_match(entry) {
                if !options.allow_running_installed_uninstaller {
                    let running = inspect_installed_target_running(entry, &matched)?;
                    if !running.is_empty() {
                        return Ok(UninstallOutcome::blocked_running(
                            &entry.name,
                            running,
                            true,
                        ));
                    }
                }
                if launch_uninstall_command(&matched.command).is_ok() {
                    return Ok(UninstallOutcome::installer_launched(&entry.name));
                }
            }
            open_windows_apps_settings()?;
            Ok(UninstallOutcome::apps_settings_opened(&entry.name))
        }
        SourceKind::Uwp => {
            open_windows_apps_settings()?;
            Ok(UninstallOutcome::apps_settings_opened(&entry.name))
        }
        SourceKind::Scoop => {
            let live_roots = collect_scoop_roots_with_scope();
            if let Some((pkg_dir, pkg, is_global)) =
                extract_scoop_target_with_roots(&entry.target_path, &live_roots)
            {
                let running = inspect_scoop_target_running(entry, pkg_dir.as_deref())?;
                if !running.is_empty() {
                    return Ok(UninstallOutcome::blocked_running(
                        &entry.name,
                        running,
                        false,
                    ));
                }
                launch_scoop_uninstall(&pkg, is_global)?;
                Ok(UninstallOutcome::scoop_terminal_opened(pkg, is_global))
            } else {
                open_windows_apps_settings()?;
                Ok(UninstallOutcome::scoop_fallback_settings())
            }
        }
    }
}

pub(super) fn system32_dir() -> PathBuf {
    env::var_os("SystemRoot")
        .or_else(|| env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("System32")
}

pub(crate) fn resolve_system_binary(exe: &str) -> String {
    if exe.contains(['\\', '/', ':']) {
        return exe.to_string();
    }
    let low = exe.to_ascii_lowercase();
    let mapped = match low.as_str() {
        "cmd" | "cmd.exe" => Some("cmd.exe"),
        "msiexec" | "msiexec.exe" => Some("msiexec.exe"),
        "rundll32" | "rundll32.exe" => Some("rundll32.exe"),
        _ => None,
    };
    if let Some(bin) = mapped {
        system32_dir().join(bin).to_string_lossy().into_owned()
    } else {
        exe.to_string()
    }
}

fn open_windows_apps_settings() -> SlingResult<()> {
    shell_open("ms-settings:appsfeatures", None, None)
}

pub(super) fn collect_scoop_roots_with_scope() -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    let global_env = env::var("SCOOP_GLOBAL").ok().map(PathBuf::from);
    for root in crate::scoop::scoop_roots() {
        let is_global = global_env
            .as_ref()
            .is_some_and(|g| normalize_win_path(g) == normalize_win_path(&root));
        out.push((root, is_global));
    }
    out
}

pub(crate) fn extract_scoop_target_with_roots(
    target: &Path,
    roots: &[(PathBuf, bool)],
) -> Option<(Option<PathBuf>, String, bool)> {
    let target_norm = normalize_win_path(target);
    for (root, is_global) in roots {
        let apps_prefix = format!("{}\\apps\\", normalize_win_path(root));
        if let Some(rest) = target_norm.strip_prefix(&apps_prefix)
            && let Some(pkg) = rest.split('\\').next()
            && is_safe_scoop_package_name(pkg)
        {
            let pkg_dir = root.join("apps").join(pkg);
            return Some((Some(pkg_dir), pkg.to_string(), *is_global));
        }
    }

    // Fallback when running on synthetic paths without live `$SCOOP` directories on disk.
    let mut prefix = PathBuf::new();
    let comps: Vec<std::path::Component<'_>> = target.components().collect();
    for i in 0..comps.len() {
        prefix.push(comps[i].as_os_str());
        if i + 2 < comps.len()
            && let (
                std::path::Component::Normal(c0),
                std::path::Component::Normal(c1),
                std::path::Component::Normal(c2),
            ) = (comps[i], comps[i + 1], comps[i + 2])
            && c0.to_string_lossy().eq_ignore_ascii_case("scoop")
            && c1.to_string_lossy().eq_ignore_ascii_case("apps")
        {
            let pkg = c2.to_string_lossy().into_owned();
            if is_safe_scoop_package_name(&pkg) {
                let pkg_dir = prefix.join(c1).join(c2);
                return Some((Some(pkg_dir), pkg, false));
            }
        }
    }
    None
}

fn is_safe_scoop_package_name(pkg: &str) -> bool {
    !pkg.is_empty()
        && pkg.len() <= 64
        && pkg.as_bytes()[0].is_ascii_alphanumeric()
        && pkg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn launch_scoop_uninstall(pkg: &str, is_global: bool) -> SlingResult<()> {
    let cmd_exe = resolve_system_binary("cmd.exe");
    let flag = if is_global { " -g" } else { "" };
    // Keep the cmd.exe prompt pure ASCII with no nested quotes so it renders cleanly across all
    // Windows OEM codepages and never splits ambiguously.
    let args = format!(
        "/K \"echo Uninstall Scoop package: {pkg} & choice /M Confirm & if not errorlevel 2 scoop uninstall{flag} {pkg}\""
    );
    shell_open(&cmd_exe, Some(&args), Some(&system32_dir()))
}

pub(super) fn shell_open(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&Path>,
) -> SlingResult<()> {
    let _com = crate::start_menu::ComApartmentGuard::enter();
    let verb = HSTRING::from("open");
    let file = HSTRING::from(target);
    let params = args.map(HSTRING::from);
    let dir = working_dir.map(|d| HSTRING::from(d.as_os_str()));
    // SAFETY: Standard Win32 `ShellExecuteW` with valid NUL-terminated `HSTRING` arguments
    // and STA COM apartment initialized via `ComApartmentGuard`.
    let res = unsafe {
        ShellExecuteW(
            None,
            &verb,
            &file,
            params
                .as_ref()
                .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(SlingError::Platform(format!(
            "ShellExecuteW failed to launch ({target})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::registry::{is_generic_install_parent, rewrite_msiexec_args, split_command_line};
    use super::*;

    #[test]
    fn splits_real_uninstall_command_lines_safely() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\App\unins000.exe" /SILENT"#),
            Some((
                r"C:\Program Files\App\unins000.exe".into(),
                "/SILENT".into()
            ))
        );
        assert_eq!(
            split_command_line("MsiExec.exe /I{1234-5678} LOG=C:\\a.exe.log"),
            Some((
                "MsiExec.exe".into(),
                "/I{1234-5678} LOG=C:\\a.exe.log".into()
            ))
        );
        assert_eq!(
            rewrite_msiexec_args("MsiExec.exe", "/I{1234-5678}"),
            "/X{1234-5678}"
        );
        assert_eq!(
            split_command_line(r#"cmd /c "C:\Foo\uninst.exe" /S"#),
            Some(("cmd".into(), r#"/c "C:\Foo\uninst.exe" /S"#.into()))
        );
        assert_eq!(
            split_command_line(r"C:\Program Files\App.exe.dir\unins000.exe /S"),
            Some((
                r"C:\Program Files\App.exe.dir\unins000.exe".into(),
                "/S".into()
            ))
        );
        assert_eq!(
            split_command_line(r"C:\Program Files\My App\uninstall.bat /q"),
            Some((r"C:\Program Files\My App\uninstall.bat".into(), "/q".into()))
        );
    }

    #[test]
    fn extracts_safe_scoop_package_and_global_scope_only() {
        let roots = vec![
            (PathBuf::from(r"D:\CustomScoop"), false),
            (PathBuf::from(r"C:\ProgramData\scoop"), true),
        ];
        assert_eq!(
            extract_scoop_target_with_roots(
                Path::new(r"D:\CustomScoop\apps\ripgrep\current\rg.exe"),
                &roots,
            ),
            Some((
                Some(PathBuf::from(r"D:\CustomScoop\apps\ripgrep")),
                "ripgrep".into(),
                false
            ))
        );
        assert_eq!(
            extract_scoop_target_with_roots(
                Path::new(r"C:\ProgramData\scoop\apps\fd\current\fd.exe"),
                &roots,
            ),
            Some((
                Some(PathBuf::from(r"C:\ProgramData\scoop\apps\fd")),
                "fd".into(),
                true
            ))
        );
        // Leading `-` flag injection and command metacharacters are rejected.
        assert_eq!(
            extract_scoop_target_with_roots(
                Path::new(r"D:\CustomScoop\apps\-p\current\a.exe"),
                &roots,
            ),
            None
        );
        assert_eq!(
            extract_scoop_target_with_roots(
                Path::new(r"C:\Users\Alice\scoop\apps\bad&calc\current\a.exe"),
                &roots,
            ),
            None
        );
    }

    #[test]
    fn rejects_generic_install_locations_for_registry_fallback() {
        assert!(is_generic_install_parent(r"c:\program files"));
        assert!(is_generic_install_parent(r"c:\program files\common files"));
        assert!(is_generic_install_parent(
            r"c:\users\alice\appdata\local\programs"
        ));
        assert!(!is_generic_install_parent(r"c:\program files\7-zip"));
    }
}

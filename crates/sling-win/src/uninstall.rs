use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use sling_core::{AppEntry, PortableRoot, SlingError, SlingResult, SourceKind};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

const UNINSTALL_SUBKEYS: &[&str] = &[
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
];

/// Safely uninstalls an installed/UWP/Scoop app or sends a portable package to Windows Recycle Bin
/// (with native confirmation UI and strict guardrails against deleting portable roots or system dirs).
pub fn uninstall_or_trash(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
) -> SlingResult<String> {
    match entry.source {
        SourceKind::Command => Err(SlingError::Platform("内置系统命令不支持卸载".into())),
        SourceKind::Portable => {
            let Some(trash_target) =
                resolve_safe_portable_trash_target(&entry.target_path, portable_roots)
            else {
                return Err(SlingError::Platform(
                    "安全拦截：目标不在已配置的便携子目录内，已拒绝删除".into(),
                ));
            };
            let deleted = send_to_recycle_bin(&trash_target)?;
            if deleted {
                Ok(format!(
                    "已将 {} 移入系统回收站",
                    trash_target
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&entry.name)
                ))
            } else {
                Ok("已取消删除操作".into())
            }
        }
        SourceKind::Installed => {
            if let Some(cmd) = find_installed_uninstall_command(entry)
                && launch_uninstall_command(&cmd).is_ok()
            {
                return Ok(format!("已启动 {} 的官方卸载程序", entry.name));
            }
            open_windows_apps_settings()?;
            Ok(format!("已打开系统「已安装的应用」以卸载 {}", entry.name))
        }
        SourceKind::Uwp => {
            open_windows_apps_settings()?;
            Ok(format!("已打开系统「已安装的应用」以卸载 {}", entry.name))
        }
        SourceKind::Scoop => {
            if let Some(pkg) = extract_scoop_package_name(&entry.target_path) {
                launch_scoop_uninstall(&pkg)?;
                Ok(format!("已打开终端执行 scoop uninstall {pkg}"))
            } else {
                open_windows_apps_settings()?;
                Ok("未能识别 Scoop 包名，已打开系统应用设置".into())
            }
        }
    }
}

/// Resolves the safe Recycle Bin target for a portable app:
/// - If `<root>\<AppDir>\...\app.exe`, returns `<root>\<AppDir>` (the top-level app folder).
/// - If `<root>\single.exe` (directly under root with no subfolder), returns ONLY `<root>\single.exe`.
/// - Never returns a portable root itself, a drive root, or any path outside configured `portable_roots`.
pub(crate) fn resolve_safe_portable_trash_target(
    target_path: &Path,
    portable_roots: &[PortableRoot],
) -> Option<PathBuf> {
    let target_norm = normalize_win_path(target_path);
    if target_norm.is_empty() || is_protected_system_path(&target_norm) {
        return None;
    }

    for root in portable_roots {
        let root_norm = normalize_win_path(&root.path);
        if root_norm.is_empty() || root_norm.len() <= 3 {
            continue;
        }
        let Some(rel) = target_norm
            .strip_prefix(&root_norm)
            .and_then(|s| s.strip_prefix('\\'))
        else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let mut parts = rel.split('\\').filter(|p| !p.is_empty());
        let first = parts.next()?;
        if first == "." || first == ".." {
            return None;
        }
        // Extract exact original-case first segment from `target_path` by stripping prefix depth.
        let root_depth = root.path.components().count();
        let first_seg = target_path
            .components()
            .nth(root_depth)
            .and_then(|c| match c {
                Component::Normal(os) => Some(os.to_os_string()),
                _ => None,
            })?;
        let candidate = root.path.join(first_seg);
        let cand_norm = normalize_win_path(&candidate);
        if cand_norm == root_norm || is_protected_system_path(&cand_norm) {
            return None;
        }
        return Some(candidate);
    }
    None
}

fn send_to_recycle_bin(path: &Path) -> SlingResult<bool> {
    if !path.exists() {
        return Err(SlingError::Platform(format!(
            "目标路径不存在: {}",
            path.display()
        )));
    }
    // SHFileOperationW requires a double-NUL-terminated UTF-16 path list.
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: FOF_ALLOWUNDO.0 as u16,
        ..Default::default()
    };

    // SAFETY: `wide` stays pinned and double-NUL-terminated for the entire synchronous
    // `SHFileOperationW` call; `FOF_ALLOWUNDO` displays Windows' native confirmation UI
    // and moves the target safely to the Recycle Bin.
    let code = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        return Ok(false);
    }
    if code != 0 {
        return Err(SlingError::Platform(format!(
            "移入回收站失败 (SHFileOperationW 错误码 {code})"
        )));
    }
    Ok(true)
}

fn find_installed_uninstall_command(entry: &AppEntry) -> Option<String> {
    let target_lower = normalize_win_path(&entry.target_path);
    let name_lower = entry.name.trim().to_ascii_lowercase();

    let hives = [
        RegKey::predef(HKEY_CURRENT_USER),
        RegKey::predef(HKEY_LOCAL_MACHINE),
    ];
    for hive in hives {
        for subkey in UNINSTALL_SUBKEYS {
            let Ok(root) = hive.open_subkey_with_flags(subkey, KEY_READ) else {
                continue;
            };
            for key_name in root.enum_keys().flatten() {
                let Ok(app_key) = root.open_subkey_with_flags(&key_name, KEY_READ) else {
                    continue;
                };
                let uninstall: String = app_key.get_value("UninstallString").unwrap_or_default();
                let uninstall = uninstall.trim();
                if uninstall.is_empty() {
                    continue;
                }

                let display_name: String = app_key.get_value("DisplayName").unwrap_or_default();
                let install_loc: String = app_key.get_value("InstallLocation").unwrap_or_default();

                let name_matches = !name_lower.is_empty()
                    && display_name.trim().to_ascii_lowercase() == name_lower;
                let loc_norm = normalize_win_path(Path::new(install_loc.trim()));
                let loc_matches = loc_norm.len() > 3
                    && target_lower
                        .strip_prefix(&loc_norm)
                        .is_some_and(|rest| rest.starts_with('\\'));

                if name_matches || loc_matches {
                    return Some(uninstall.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn split_command_line(cmd: &str) -> Option<(String, String)> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim().to_string();
        let args = rest[end + 1..].trim().to_string();
        (!exe.is_empty()).then_some((exe, args))
    } else if let Some(idx) = trimmed.to_ascii_lowercase().find(".exe") {
        let split_at = idx + 4;
        let exe = trimmed[..split_at].trim().to_string();
        let args = trimmed[split_at..].trim().to_string();
        (!exe.is_empty()).then_some((exe, args))
    } else {
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let exe = parts.next()?.trim().to_string();
        let args = parts.next().unwrap_or_default().trim().to_string();
        (!exe.is_empty()).then_some((exe, args))
    }
}

fn launch_uninstall_command(cmd: &str) -> SlingResult<()> {
    let (exe, args) =
        split_command_line(cmd).ok_or_else(|| SlingError::Platform("无法解析卸载命令".into()))?;
    shell_open(&exe, (!args.is_empty()).then_some(args.as_str()))
}

fn open_windows_apps_settings() -> SlingResult<()> {
    shell_open("ms-settings:appsfeatures", None)
}

pub(crate) fn extract_scoop_package_name(target: &Path) -> Option<String> {
    let comps: Vec<String> = target
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    for pair in comps.windows(3) {
        if pair[0].eq_ignore_ascii_case("scoop") && pair[1].eq_ignore_ascii_case("apps") {
            let pkg = &pair[2];
            if !pkg.is_empty()
                && pkg.len() <= 64
                && pkg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            {
                return Some(pkg.clone());
            }
        }
    }
    None
}

fn launch_scoop_uninstall(pkg: &str) -> SlingResult<()> {
    let args = format!("/K scoop uninstall {pkg}");
    shell_open("cmd.exe", Some(&args))
}

fn shell_open(target: &str, args: Option<&str>) -> SlingResult<()> {
    let verb = HSTRING::from("open");
    let file = HSTRING::from(target);
    let params = args.map(HSTRING::from);
    // SAFETY: Standard Win32 `ShellExecuteW` with valid NUL-terminated `HSTRING` arguments.
    let res = unsafe {
        ShellExecuteW(
            None,
            &verb,
            &file,
            params
                .as_ref()
                .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(SlingError::Platform(format!(
            "ShellExecuteW 启动失败 ({target})"
        )));
    }
    Ok(())
}

fn normalize_win_path(path: &Path) -> String {
    path.to_string_lossy()
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn is_protected_system_path(norm_lower: &str) -> bool {
    if norm_lower.len() <= 3 {
        return true;
    }
    const BLOCKED_SEGMENTS: &[&str] = &[
        "\\windows",
        "\\program files",
        "\\program files (x86)",
        "\\programdata",
        "\\users",
    ];
    BLOCKED_SEGMENTS.iter().any(|seg| {
        norm_lower.ends_with(seg)
            || norm_lower
                .strip_prefix("c:")
                .is_some_and(|rest| rest == *seg)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_trash_resolves_app_subfolder_and_never_deletes_root_or_outside_paths() {
        let roots = vec![PortableRoot {
            root_id: "r1".into(),
            label: "Portable".into(),
            path: PathBuf::from(r"D:\Portable"),
            volume_serial: None,
            max_depth: 3,
            enabled: true,
        }];

        // Nested portable app -> deletes top-level app folder `D:\Portable\FSViewer77`
        assert_eq!(
            resolve_safe_portable_trash_target(
                Path::new(r"D:\Portable\FSViewer77\bin\FSViewer.exe"),
                &roots
            ),
            Some(PathBuf::from(r"D:\Portable\FSViewer77"))
        );

        // Single standalone exe directly under portable root -> deletes ONLY the exe, never the root!
        assert_eq!(
            resolve_safe_portable_trash_target(Path::new(r"D:\Portable\SingleTool.exe"), &roots),
            Some(PathBuf::from(r"D:\Portable\SingleTool.exe"))
        );

        // Outside configured portable roots -> rejected!
        assert_eq!(
            resolve_safe_portable_trash_target(
                Path::new(r"C:\Windows\System32\notepad.exe"),
                &roots
            ),
            None
        );
        assert_eq!(
            resolve_safe_portable_trash_target(Path::new(r"D:\PortableExtra\App\app.exe"), &roots),
            None
        );
    }

    #[test]
    fn splits_quoted_and_msiexec_uninstall_command_lines() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\App\unins000.exe" /SILENT"#),
            Some((
                r"C:\Program Files\App\unins000.exe".into(),
                "/SILENT".into()
            ))
        );
        assert_eq!(
            split_command_line("MsiExec.exe /X{1234-5678}"),
            Some(("MsiExec.exe".into(), "/X{1234-5678}".into()))
        );
    }

    #[test]
    fn extracts_safe_scoop_package_name_only() {
        assert_eq!(
            extract_scoop_package_name(Path::new(
                r"C:\Users\Alice\scoop\apps\ripgrep\current\rg.exe"
            )),
            Some("ripgrep".into())
        );
        assert_eq!(
            extract_scoop_package_name(Path::new(
                r"C:\Users\Alice\scoop\apps\bad&calc\current\a.exe"
            )),
            None
        );
    }
}

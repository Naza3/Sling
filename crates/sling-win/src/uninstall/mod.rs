mod portable;

use std::env;
use std::path::{Path, PathBuf};

use sling_core::{AppEntry, PortableRoot, SlingError, SlingResult, SourceKind, UninstallOutcome};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

use portable::{normalize_win_path, resolve_and_trash_portable};

const UNINSTALL_SUBKEYS: &[&str] = &[
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
];

/// Safely uninstalls an installed/UWP/Scoop app or sends a portable package to Windows Recycle Bin
/// (with native confirmation UI and strict guardrails against deleting portable roots or system dirs).
pub fn uninstall_or_trash(
    entry: &AppEntry,
    portable_roots: &[PortableRoot],
) -> SlingResult<UninstallOutcome> {
    match entry.source {
        SourceKind::Command => Err(SlingError::Platform("内置系统命令不支持卸载".into())),
        SourceKind::Portable => {
            let Some((trash_target, deleted)) =
                resolve_and_trash_portable(&entry.target_path, portable_roots)?
            else {
                return Err(SlingError::Platform(
                    "安全拦截：目标不在已配置的便携子目录内，已拒绝删除".into(),
                ));
            };
            if deleted {
                let label = trash_target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&entry.name);
                Ok(UninstallOutcome::removed(format!(
                    "已将 {label} 移入系统回收站"
                )))
            } else {
                Ok(UninstallOutcome::cancelled("已取消删除操作"))
            }
        }
        SourceKind::Installed => {
            if let Some(cmd) = find_installed_uninstall_command(entry)
                && launch_uninstall_command(&cmd).is_ok()
            {
                return Ok(UninstallOutcome::launched(format!(
                    "已启动 {} 的官方卸载程序",
                    entry.name
                )));
            }
            open_windows_apps_settings()?;
            Ok(UninstallOutcome::launched(format!(
                "已打开系统「已安装的应用」以卸载 {}",
                entry.name
            )))
        }
        SourceKind::Uwp => {
            open_windows_apps_settings()?;
            Ok(UninstallOutcome::launched(format!(
                "已打开系统「已安装的应用」以卸载 {}",
                entry.name
            )))
        }
        SourceKind::Scoop => {
            let live_roots = collect_scoop_roots_with_scope();
            if let Some((pkg, is_global)) =
                extract_scoop_target_with_roots(&entry.target_path, &live_roots)
            {
                launch_scoop_uninstall(&pkg, is_global)?;
                let flag = if is_global { " -g" } else { "" };
                Ok(UninstallOutcome::launched(format!(
                    "已打开终端确认卸载 scoop uninstall{flag} {pkg}"
                )))
            } else {
                open_windows_apps_settings()?;
                Ok(UninstallOutcome::launched(
                    "未能识别 Scoop 包名，已打开系统应用设置",
                ))
            }
        }
    }
}

fn find_installed_uninstall_command(entry: &AppEntry) -> Option<String> {
    let target_lower = normalize_win_path(&entry.target_path);
    let name_lower = entry.name.trim().to_ascii_lowercase();

    let hives = [
        RegKey::predef(HKEY_CURRENT_USER),
        RegKey::predef(HKEY_LOCAL_MACHINE),
    ];
    let mut best_fallback: Option<((bool, usize), String)> = None;

    for hive in hives {
        for subkey in UNINSTALL_SUBKEYS {
            let Ok(root) = hive.open_subkey_with_flags(subkey, KEY_READ) else {
                continue;
            };
            for key_name in root.enum_keys().flatten() {
                let Ok(app_key) = root.open_subkey_with_flags(&key_name, KEY_READ) else {
                    continue;
                };
                if app_key.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
                    || app_key.get_value::<u32, _>("NoRemove").unwrap_or(0) == 1
                {
                    continue;
                }
                let uninstall: String = app_key.get_value("UninstallString").unwrap_or_default();
                let uninstall = uninstall.trim();
                if uninstall.is_empty() {
                    continue;
                }

                let display_name: String = app_key.get_value("DisplayName").unwrap_or_default();
                if !name_lower.is_empty() && display_name.trim().to_ascii_lowercase() == name_lower
                {
                    return Some(uninstall.to_string());
                }

                let install_loc: String = app_key.get_value("InstallLocation").unwrap_or_default();
                let loc_clean = install_loc.trim().trim_matches('"');
                let loc_norm = normalize_win_path(Path::new(loc_clean));
                let display_icon: String = app_key.get_value("DisplayIcon").unwrap_or_default();
                let icon_exe = display_icon
                    .trim()
                    .trim_matches('"')
                    .split(',')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .trim_matches('"');
                let icon_matches =
                    !icon_exe.is_empty() && normalize_win_path(Path::new(icon_exe)) == target_lower;

                let loc_matches = !is_generic_install_parent(&loc_norm)
                    && target_lower
                        .strip_prefix(&loc_norm)
                        .is_some_and(|rest| rest.starts_with('\\'));

                if icon_matches || loc_matches {
                    let rank = (icon_matches, loc_norm.len());
                    if best_fallback
                        .as_ref()
                        .is_none_or(|(best_rank, _)| rank > *best_rank)
                    {
                        best_fallback = Some((rank, uninstall.to_string()));
                    }
                }
            }
        }
    }
    best_fallback.map(|(_, cmd)| cmd)
}

pub(crate) fn is_generic_install_parent(loc_norm: &str) -> bool {
    if loc_norm.len() <= 3 || loc_norm.starts_with(r"\\") {
        return true;
    }
    let Some(rest) = loc_norm.get(2..) else {
        return true;
    };
    if matches!(
        rest,
        "\\windows"
            | "\\windows\\system32"
            | "\\program files"
            | "\\program files (x86)"
            | "\\program files\\common files"
            | "\\program files (x86)\\common files"
            | "\\programdata"
            | "\\users"
    ) {
        return true;
    }
    if let Some(after_users) = rest.strip_prefix("\\users\\")
        && !after_users.contains('\\')
    {
        return true;
    }
    rest.ends_with("\\appdata\\local")
        || rest.ends_with("\\appdata\\local\\programs")
        || rest.ends_with("\\appdata\\roaming")
}

/// Expands `%VAR%` environment placeholders cleanly using live process environment variables.
pub(crate) fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty()
                && !var_name.contains(char::is_whitespace)
                && let Some(val) = env::var_os(var_name)
            {
                out.push_str(&val.to_string_lossy());
                rest = &after_start[end + 1..];
                continue;
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn split_command_line(cmd: &str) -> Option<(String, String)> {
    let expanded = expand_env_vars(cmd);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim().to_string();
        let args = rest[end + 1..].trim().to_string();
        return (!exe.is_empty()).then_some((exe, args));
    }

    // If the first whitespace-delimited token is a known shell/installer host (e.g. `cmd /c ...`,
    // `msiexec /X ...`, `rundll32 ...`), split immediately after it so `.exe` inside args never hijacks.
    if let Some((first, tail)) = split_first_token(trimmed) {
        let first_low = first.to_ascii_lowercase();
        if matches!(
            first_low.as_str(),
            "cmd"
                | "cmd.exe"
                | "msiexec"
                | "msiexec.exe"
                | "rundll32"
                | "rundll32.exe"
                | "powershell"
                | "powershell.exe"
                | "pwsh"
                | "pwsh.exe"
                | "wscript"
                | "wscript.exe"
                | "cscript"
                | "cscript.exe"
        ) {
            return Some((first.to_string(), tail.to_string()));
        }
    }

    // Otherwise scan for an executable extension strictly at a whitespace or end-of-string boundary
    // before any quote begins, supporting unquoted paths with spaces (`C:\Program Files\...\unins.exe`).
    let scan_end = trimmed.find('"').unwrap_or(trimmed.len());
    let head = &trimmed[..scan_end];
    let lower = head.to_ascii_lowercase();
    const EXTS: &[&str] = &[".exe", ".bat", ".cmd", ".msi", ".msc"];
    let mut best_split: Option<usize> = None;
    for &ext in EXTS {
        let mut offset = 0;
        while let Some(rel) = lower[offset..].find(ext) {
            let split_at = offset + rel + ext.len();
            let boundary_ok = split_at == trimmed.len()
                || trimmed[split_at..]
                    .chars()
                    .next()
                    .is_some_and(char::is_whitespace);
            if boundary_ok && best_split.is_none_or(|cur| split_at < cur) {
                best_split = Some(split_at);
                break;
            }
            offset = split_at;
        }
    }
    if let Some(split_at) = best_split {
        let exe = trimmed[..split_at].trim().to_string();
        let args = trimmed[split_at..].trim().to_string();
        return (!exe.is_empty()).then_some((exe, args));
    }

    let (first, tail) = split_first_token(trimmed)?;
    Some((first.to_string(), tail.to_string()))
}

fn split_first_token(s: &str) -> Option<(&str, &str)> {
    let idx = s.find(char::is_whitespace);
    match idx {
        Some(i) => {
            let head = s[..i].trim();
            let tail = s[i..].trim();
            (!head.is_empty()).then_some((head, tail))
        }
        None => (!s.is_empty()).then_some((s, "")),
    }
}

pub(crate) fn rewrite_msiexec_args(exe: &str, args: &str) -> String {
    let fname = Path::new(exe)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(exe);
    if !fname.eq_ignore_ascii_case("msiexec") && !fname.eq_ignore_ascii_case("msiexec.exe") {
        return args.to_string();
    }
    let upper = args.to_ascii_uppercase();
    if upper.contains("/X") {
        return args.to_string();
    }
    let bytes = args.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1].eq_ignore_ascii_case(&b'I') {
            let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
            let next_ok =
                i + 2 == bytes.len() || bytes[i + 2].is_ascii_whitespace() || bytes[i + 2] == b'{';
            if prev_ok && next_ok {
                let mut fixed = args.to_string();
                // SAFETY-FREE ASCII byte replacement at verified `/I` switch offset.
                fixed.replace_range(i..i + 2, "/X");
                return fixed;
            }
        }
        i += 1;
    }
    args.to_string()
}

fn system32_dir() -> PathBuf {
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

fn launch_uninstall_command(cmd: &str) -> SlingResult<()> {
    let (raw_exe, raw_args) =
        split_command_line(cmd).ok_or_else(|| SlingError::Platform("无法解析卸载命令".into()))?;
    let exe = resolve_system_binary(&raw_exe);
    let args = rewrite_msiexec_args(&exe, &raw_args);
    let cwd = Path::new(&exe)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(system32_dir);
    shell_open(
        &exe,
        (!args.is_empty()).then_some(args.as_str()),
        Some(&cwd),
    )
}

fn open_windows_apps_settings() -> SlingResult<()> {
    shell_open("ms-settings:appsfeatures", None, None)
}

fn collect_scoop_roots_with_scope() -> Vec<(PathBuf, bool)> {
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
) -> Option<(String, bool)> {
    let target_norm = normalize_win_path(target);
    for (root, is_global) in roots {
        let apps_prefix = format!("{}\\apps\\", normalize_win_path(root));
        if let Some(rest) = target_norm.strip_prefix(&apps_prefix)
            && let Some(pkg) = rest.split('\\').next()
            && is_safe_scoop_package_name(pkg)
        {
            return Some((pkg.to_string(), *is_global));
        }
    }

    // Fallback when running on synthetic paths without live `$SCOOP` directories on disk.
    let comps: Vec<String> = target
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    for pair in comps.windows(3) {
        if pair[0].eq_ignore_ascii_case("scoop") && pair[1].eq_ignore_ascii_case("apps") {
            let pkg = &pair[2];
            if is_safe_scoop_package_name(pkg) {
                return Some((pkg.clone(), false));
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
    let args = format!(
        "/K \"echo 即将卸载 Scoop 软件包: {pkg} & choice /M 确认卸载 & if not errorlevel 2 scoop uninstall{flag} {pkg}\""
    );
    shell_open(&cmd_exe, Some(&args), Some(&system32_dir()))
}

fn shell_open(target: &str, args: Option<&str>, working_dir: Option<&Path>) -> SlingResult<()> {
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
            "ShellExecuteW 启动失败 ({target})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
            Some(("ripgrep".into(), false))
        );
        assert_eq!(
            extract_scoop_target_with_roots(
                Path::new(r"C:\ProgramData\scoop\apps\fd\current\fd.exe"),
                &roots,
            ),
            Some(("fd".into(), true))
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

use std::env;
use std::path::{Path, PathBuf};

use sling_core::{AppEntry, SlingError, SlingResult};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

use super::portable::normalize_win_path;
use super::{resolve_system_binary, shell_open, system32_dir};

const UNINSTALL_SUBKEYS: &[&str] = &[
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
];

pub(super) fn find_installed_uninstall_command(entry: &AppEntry) -> Option<String> {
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

pub(super) fn launch_uninstall_command(cmd: &str) -> SlingResult<()> {
    let (raw_exe, raw_args) = split_command_line(cmd)
        .ok_or_else(|| SlingError::Platform("failed to parse uninstall command line".into()))?;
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

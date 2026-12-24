use std::env;
use std::path::{Path, PathBuf};

use sling_core::{AppEntry, SlingError, SlingResult, normalize_windows_path};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use super::portable::clean_local_drive_path;
use super::{resolve_system_binary, shell_open, system32_dir};
use crate::uninstall_discovery::extract_display_icon_exe;

const UNINSTALL_HIVES: &[(winreg::HKEY, &str, u32)] = &[
    (
        HKEY_CURRENT_USER,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
    ),
    (
        HKEY_CURRENT_USER,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
    ),
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ | KEY_WOW64_64KEY,
    ),
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MatchedUninstall {
    pub command: String,
    pub install_location: Option<PathBuf>,
}

struct UninstallKeyCandidate {
    display_name: String,
    display_icon: String,
    install_loc: String,
    uninstall_cmd: String,
}

pub(super) fn find_installed_uninstall_match(entry: &AppEntry) -> Option<MatchedUninstall> {
    let mut candidates = Vec::new();
    for &(hive, subkey, flags) in UNINSTALL_HIVES {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(subkey, flags) else {
            continue;
        };
        for key_name in root.enum_keys().flatten() {
            let Ok(app_key) = root.open_subkey_with_flags(&key_name, KEY_READ) else {
                continue;
            };
            if app_key.get_value::<u32, _>("SystemComponent").unwrap_or(0) != 0
                || app_key.get_value::<u32, _>("NoRemove").unwrap_or(0) != 0
            {
                continue;
            }
            let uninstall: String = app_key.get_value("UninstallString").unwrap_or_default();
            let uninstall = uninstall.trim();
            if uninstall.is_empty() {
                continue;
            }
            candidates.push(UninstallKeyCandidate {
                display_name: app_key.get_value("DisplayName").unwrap_or_default(),
                display_icon: app_key.get_value("DisplayIcon").unwrap_or_default(),
                install_loc: app_key.get_value("InstallLocation").unwrap_or_default(),
                uninstall_cmd: uninstall.to_string(),
            });
        }
    }
    select_uninstall_match(entry, &candidates)
}

fn validated_install_location(raw: &str) -> Option<PathBuf> {
    let expanded = expand_env_vars(raw);
    let cleaned_str = expanded.trim().trim_matches('"');
    let local = clean_local_drive_path(Path::new(cleaned_str))?;
    let norm = normalize_windows_path(&local);
    (!is_disallowed_install_location(&norm)).then_some(local)
}

fn select_uninstall_match(
    entry: &AppEntry,
    candidates: &[UninstallKeyCandidate],
) -> Option<MatchedUninstall> {
    let target_lower = normalize_windows_path(entry.effective_target_path());
    let name_lower = entry.name.trim().to_lowercase();
    let mut best_fallback: Option<((bool, usize), MatchedUninstall)> = None;

    for cand in candidates {
        let uninstall = cand.uninstall_cmd.trim();
        if uninstall.is_empty() {
            continue;
        }
        if !name_lower.is_empty() && cand.display_name.trim().to_lowercase() == name_lower {
            return Some(MatchedUninstall {
                command: uninstall.to_string(),
                install_location: validated_install_location(&cand.install_loc),
            });
        }
        // Distinct parameterized instances (browser Web Apps / PWAs / profiles / script wrappers)
        // share a host binary like `firefox.exe` or `python.exe`: allow exact `DisplayName`
        // matching above (for PWAs with dedicated Uninstall keys), but NEVER fall back to
        // matching the shared host executable or install folder lest right-click Uninstall wipe
        // the host browser/runtime itself.
        if entry.distinct_instance {
            continue;
        }
        if let Some(rank) =
            match_uninstall_fallback_rank(&target_lower, &cand.display_icon, &cand.install_loc)
            && best_fallback
                .as_ref()
                .is_none_or(|(best_rank, _)| rank > *best_rank)
        {
            best_fallback = Some((
                rank,
                MatchedUninstall {
                    command: uninstall.to_string(),
                    install_location: validated_install_location(&cand.install_loc),
                },
            ));
        }
    }
    best_fallback.map(|(_, m)| m)
}

pub(crate) fn match_uninstall_fallback_rank(
    target_norm: &str,
    display_icon: &str,
    install_loc: &str,
) -> Option<(bool, usize)> {
    let icon_matches = extract_display_icon_exe(display_icon)
        .is_some_and(|icon_exe| normalize_windows_path(&icon_exe) == target_norm);

    let loc_expanded = expand_env_vars(install_loc);
    let loc_clean = loc_expanded.trim().trim_matches('"');
    let loc_norm = normalize_windows_path(Path::new(loc_clean));
    let loc_matches = !is_generic_install_parent(&loc_norm)
        && target_norm
            .strip_prefix(&loc_norm)
            .is_some_and(|rest| rest.starts_with('\\'));

    (icon_matches || loc_matches)
        .then_some((icon_matches, if loc_matches { loc_norm.len() } else { 0 }))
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

/// Validates an installed app's `InstallLocation` for directory-scoped process detection:
/// blocks generic parent folders (`C:\Program Files`, `Common Files`, `ProgramData`, `AppData\Local`)
/// and OS-core trees (`\Windows`, `\$Recycle.Bin`, `\System Volume Information` + all subpaths),
/// while allowing dedicated app subfolders like `C:\Program Files\7-Zip` or `C:\Program Files (x86)\App`.
pub(crate) fn is_disallowed_install_location(loc_norm: &str) -> bool {
    if is_generic_install_parent(loc_norm) {
        return true;
    }
    let clean = loc_norm.strip_prefix(r"\\?\").unwrap_or(loc_norm);
    let bytes = clean.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return true;
    }
    let rest = &clean[2..];
    const OS_CORE_TREES: &[&str] = &["\\windows", "\\$recycle.bin", "\\system volume information"];
    OS_CORE_TREES
        .iter()
        .any(|tree| rest == *tree || rest.starts_with(&format!("{tree}\\")))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn select_uninstall_command(
        entry: &AppEntry,
        candidates: &[UninstallKeyCandidate],
    ) -> Option<String> {
        select_uninstall_match(entry, candidates).map(|m| m.command)
    }

    #[test]
    fn matches_display_icon_with_env_vars_and_comma_dirs_for_cleaned_uninstall_entries() {
        let local_app =
            env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Test\AppData\Local".into());
        let target = normalize_windows_path(Path::new(&format!(
            r"{local_app}\Programs\PI-Desktop\PI-Desktop.exe"
        )));
        assert_eq!(
            match_uninstall_fallback_rank(
                &target,
                r#"%LOCALAPPDATA%\Programs\PI-Desktop\PI-Desktop.exe,0"#,
                "",
            ),
            Some((true, 0))
        );

        let comma_target = normalize_windows_path(Path::new(r"C:\Dir, Inc\app.exe"));
        assert_eq!(
            match_uninstall_fallback_rank(&comma_target, r#""C:\Dir, Inc\app.exe,0""#, ""),
            Some((true, 0))
        );
        // Non-matching InstallLocation must contribute 0 (not its raw length) to the tie-breaker.
        assert_eq!(
            match_uninstall_fallback_rank(
                &comma_target,
                r#""C:\Dir, Inc\app.exe,0""#,
                r"C:\Completely\Unrelated\Very\Long\InstallLocation"
            ),
            Some((true, 0))
        );
    }

    #[test]
    fn distinct_instance_never_falls_back_to_host_browser_uninstaller() {
        use sling_core::{AppId, SourceKind};

        let host_browser = UninstallKeyCandidate {
            display_name: "Mozilla Firefox (x64 zh-CN)".into(),
            display_icon: r"C:\Program Files\Mozilla Firefox\firefox.exe,0".into(),
            install_loc: r"C:\Program Files\Mozilla Firefox".into(),
            uninstall_cmd: r#""C:\Program Files\Mozilla Firefox\uninstall\helper.exe""#.into(),
        };
        let dedicated_pwa = UninstallKeyCandidate {
            display_name: "YouTube Music".into(),
            display_icon: r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe,0".into(),
            install_loc: r"C:\Program Files\Google\Chrome\Application".into(),
            uninstall_cmd:
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --uninstall-app-id=ytm"#
                    .into(),
        };

        let mut web_app = AppEntry {
            id: AppId::new("lnk::webapp"),
            source: SourceKind::Installed,
            name: "Bilibili".into(),
            subtitle: String::new(),
            description: String::new(),
            target_path: PathBuf::from(r"C:\StartMenu\Web Apps\Bilibili.lnk"),
            working_dir: PathBuf::from(r"C:\Program Files\Mozilla Firefox"),
            version: None,
            aliases: Vec::new(),
            category: None,
            tags: Vec::new(),
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: Some(PathBuf::from(
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
            )),
            distinct_instance: true,
        };

        // Distinct Web App without its own Uninstall key must NOT match host Firefox's uninstaller.
        assert_eq!(
            select_uninstall_command(&web_app, &[host_browser, dedicated_pwa]),
            None
        );

        // Distinct PWA WITH its own exact DisplayName Uninstall key still resolves cleanly.
        web_app.name = "YouTube Music".into();
        web_app.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe",
        ));
        let dedicated_pwa_again = UninstallKeyCandidate {
            display_name: "YouTube Music".into(),
            display_icon: r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe,0".into(),
            install_loc: r"C:\Program Files\Google\Chrome\Application".into(),
            uninstall_cmd:
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --uninstall-app-id=ytm"#
                    .into(),
        };
        assert_eq!(
            select_uninstall_command(&web_app, &[dedicated_pwa_again]).as_deref(),
            Some(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --uninstall-app-id=ytm"#
            )
        );

        // Non-distinct primary browser entry still resolves via DisplayIcon/InstallLocation fallback.
        web_app.name = "Firefox".into();
        web_app.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        ));
        web_app.distinct_instance = false;
        let host_browser_again = UninstallKeyCandidate {
            display_name: "Mozilla Firefox (x64 zh-CN)".into(),
            display_icon: r"C:\Program Files\Mozilla Firefox\firefox.exe,0".into(),
            install_loc: r"C:\Program Files\Mozilla Firefox".into(),
            uninstall_cmd: r#""C:\Program Files\Mozilla Firefox\uninstall\helper.exe""#.into(),
        };
        assert_eq!(
            select_uninstall_command(&web_app, &[host_browser_again]).as_deref(),
            Some(r#""C:\Program Files\Mozilla Firefox\uninstall\helper.exe""#)
        );
    }
}

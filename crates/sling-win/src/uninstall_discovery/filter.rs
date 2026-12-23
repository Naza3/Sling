use std::path::{Component, Path, PathBuf, Prefix};

use crate::start_menu::is_noise_shortcut;
use crate::uninstall::{expand_env_vars, split_command_line};

const BLOCKED_PATH_SEGMENTS: &[&str] = &[
    r"\package cache\",
    r"\installshield installation information\",
    r"\windows\installer\",
    r"\microsoft\installer\",
    r"\difx\",
    r"\windows\system32\",
    r"\windows\syswow64\",
    r"\windows\temp\",
    r"\appdata\local\temp\",
    r"\windowsapps\",
    r"\common files\",
];

const NOISE_STEM_SUBSTRINGS: &[&str] = &[
    "unins",
    "setup",
    "install",
    "update",
    "helper",
    "service",
    "daemon",
    "webview",
    "framework",
    "coapp",
    "vcredist",
    "crashpad",
    "elevate",
    "bugreport",
    "repair",
    "msiexec",
    "rundll32",
    "rtlupd",
    "igxpin",
    "oalinst",
    "点我安装",
];

const NOISE_NAME_WORDS: &[&str] = &[
    "redistributable",
    "runtime",
    "driver",
    "drivers",
    "sdk",
    "framework",
    "webview",
    "webview2",
    "service",
    "daemon",
    "maintenance",
    "updater",
    "hotfix",
    "coapp",
    "component",
    "components",
    "provider",
];

const NOISE_NAME_PHRASES: &[&str] = &[
    "security update",
    "language pack",
    "execution manager",
    "驱动",
    "语言包",
    "运行库",
    "组件",
];

/// Extracts an absolute local-drive `.exe` path from a Windows Registry `DisplayIcon` value,
/// supporting env vars (`%LOCALAPPDATA%`), quoted paths (`"C:\App\app.exe",0` and
/// `"C:\App\app.exe,0"`), comma-containing folder names, and rejecting UNC / device / relative
/// paths so discovery never stalls on offline SMB shares or resolves against process CWD.
pub(crate) fn extract_display_icon_exe(raw: &str) -> Option<PathBuf> {
    let expanded = expand_env_vars(raw);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unquoted = if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            rest[..end].trim()
        } else {
            rest.trim()
        }
    } else {
        trimmed
    };
    let cleaned = strip_trailing_icon_index(unquoted)
        .trim()
        .trim_matches('"')
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let path = PathBuf::from(cleaned);
    if !is_absolute_local_drive_path(&path) {
        return None;
    }
    let is_exe = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    is_exe.then_some(path)
}

pub(super) fn is_absolute_local_drive_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return false;
    }
    let mut comps = path.components();
    matches!(
        (comps.next(), comps.next()),
        (Some(Component::Prefix(p)), Some(Component::RootDir))
            if matches!(p.kind(), Prefix::Disk(_))
    )
}

pub(super) fn extract_uninstaller_exe(cmd: &str) -> Option<PathBuf> {
    let (exe, args) = split_command_line(cmd)?;
    let exe_name = Path::new(&exe)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&exe);
    if exe_name.eq_ignore_ascii_case("cmd") || exe_name.eq_ignore_ascii_case("cmd.exe") {
        let mut rest = args.trim_start();
        // Skip leading `cmd.exe` option switches before `/c` or `/k` (e.g. `cmd /d /q /c ...`).
        loop {
            rest = rest.trim_start();
            let Some(token_end) = rest.find(char::is_whitespace) else {
                break;
            };
            let tok = &rest[..token_end];
            if is_cmd_pre_switch(tok) {
                rest = &rest[token_end..];
                continue;
            }
            break;
        }
        let after_switch = rest
            .strip_prefix("/c")
            .or_else(|| rest.strip_prefix("/C"))
            .or_else(|| rest.strip_prefix("/k"))
            .or_else(|| rest.strip_prefix("/K"))
            .filter(|tail| {
                tail.is_empty() || tail.starts_with(char::is_whitespace) || tail.starts_with('"')
            });
        if let Some(mut inner) = after_switch.map(str::trim).filter(|s| !s.is_empty()) {
            // Unwrap Windows `cmd /c` outer command quotes:
            // - `""C:\Program Files\App\maint.exe" /remove"` (outer pair wrapping quoted path + args)
            // - `"C:\Program Files\App\maint.exe /remove"` (single outer pair with no inner quotes)
            let strip_outer =
                (inner.len() >= 3 && inner.starts_with("\"\"") && inner.ends_with('"'))
                    || (inner.len() >= 2
                        && inner.starts_with('"')
                        && inner.ends_with('"')
                        && !inner[1..inner.len() - 1].contains('"'));
            if strip_outer {
                inner = inner[1..inner.len() - 1].trim();
            }
            if let Some((inner_exe, _)) = split_command_line(inner) {
                return Some(PathBuf::from(inner_exe));
            }
        }
    }
    Some(PathBuf::from(exe))
}

fn is_cmd_pre_switch(tok: &str) -> bool {
    tok.eq_ignore_ascii_case("/d")
        || tok.eq_ignore_ascii_case("/q")
        || tok.eq_ignore_ascii_case("/s")
        || tok.eq_ignore_ascii_case("/a")
        || tok.eq_ignore_ascii_case("/u")
        || tok.eq_ignore_ascii_case("/e:on")
        || tok.eq_ignore_ascii_case("/e:off")
        || tok.eq_ignore_ascii_case("/f:on")
        || tok.eq_ignore_ascii_case("/f:off")
        || tok.eq_ignore_ascii_case("/v:on")
        || tok.eq_ignore_ascii_case("/v:off")
}

pub(super) fn is_blocked_path(norm_path: &str) -> bool {
    BLOCKED_PATH_SEGMENTS
        .iter()
        .any(|seg| norm_path.contains(seg))
}

fn strip_trailing_icon_index(input: &str) -> &str {
    if let Some((head, tail)) = input.rsplit_once(',') {
        let idx = tail.trim();
        let digits = idx.strip_prefix('-').unwrap_or(idx);
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return head.trim();
        }
    }
    input
}

pub(super) fn is_noise_exe_stem(stem: &str) -> bool {
    let low = stem.to_ascii_lowercase();
    is_noise_shortcut(&low) || NOISE_STEM_SUBSTRINGS.iter().any(|sub| low.contains(sub))
}

pub(super) fn is_noise_display_name(name: &str) -> bool {
    let low = name.to_lowercase();
    if is_noise_shortcut(&low) {
        return true;
    }
    if NOISE_NAME_PHRASES.iter().any(|phrase| low.contains(phrase)) {
        return true;
    }
    low.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .any(|tok| NOISE_NAME_WORDS.contains(&tok))
}

fn strip_trailing_arch_or_locale_parens(name: &str) -> Option<String> {
    let open = name.rfind('(')?;
    if !name.ends_with(')') {
        return None;
    }
    let inner = name[open + 1..name.len() - 1].trim().to_ascii_lowercase();
    let tokens: Vec<&str> = inner
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let all_arch_or_locale = tokens.iter().all(|&t| {
        matches!(
            t,
            "x64"
                | "x86"
                | "x32"
                | "arm64"
                | "64-bit"
                | "32-bit"
                | "64bit"
                | "32bit"
                | "zh-cn"
                | "en-us"
                | "zh-tw"
        )
    });
    if !all_arch_or_locale {
        return None;
    }
    let candidate = name[..open].trim_end();
    (candidate.chars().count() >= 2).then(|| candidate.to_string())
}

/// Trims redundant trailing patch-version and architecture/locale parenthetical noise from
/// Windows Uninstall `DisplayName` values (e.g. `PI-Desktop 0.18.0` -> `PI-Desktop`,
/// `Mozilla Firefox 151.0.2 (x64 zh-CN)` -> `Mozilla Firefox`) while preserving meaningful
/// edition/year names like `Visual Studio Community 2026` or `Python 3.12`.
pub(crate) fn clean_uninstall_display_name(
    raw_name: &str,
    display_version: Option<&str>,
) -> String {
    let mut name = raw_name.trim().to_string();

    if let Some(stripped) = strip_trailing_arch_or_locale_parens(&name) {
        name = stripped;
    }

    if let Some(ver) = display_version
        .map(str::trim)
        .filter(|v| v.len() >= 3 && v.chars().filter(|&c| c == '.').count() >= 2)
    {
        let lower = name.to_ascii_lowercase();
        let ver_lower = ver.to_ascii_lowercase();
        for pat in [
            format!(" version {ver_lower}"),
            format!(" v{ver_lower}"),
            format!(" {ver_lower}"),
        ] {
            if lower.ends_with(&pat) {
                let candidate = name[..name.len() - pat.len()].trim_end();
                if candidate.chars().count() >= 2 {
                    name = candidate.to_string();
                    break;
                }
            }
        }
    }

    if let Some(stripped) = strip_trailing_arch_or_locale_parens(&name) {
        name = stripped;
    }

    name
}

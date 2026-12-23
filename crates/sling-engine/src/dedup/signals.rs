use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sling_core::AppEntry;

use super::synonyms::{GENERIC_NAMES, GENERIC_STEMS, canonical_synonym_id};

/// Side-by-side channel and explicit release version guards preventing false merges such as
/// `VS Code` vs `VS Code Insiders`, `Chrome` vs `Chrome Canary`, or `Python 3.11` vs `Python 3.12`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct EditionQualifiers {
    pub channel: Option<&'static str>,
    pub explicit_version: Option<String>,
    pub metadata_version: Option<String>,
}

impl EditionQualifiers {
    pub fn compatible_with(&self, other: &Self) -> bool {
        if self.channel != other.channel {
            return false;
        }
        match (&self.explicit_version, &other.explicit_version) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        }
    }

    pub fn merge_from(&mut self, other: &Self) {
        if self.channel.is_none() {
            self.channel = other.channel;
        }
        if self.explicit_version.is_none() {
            self.explicit_version = other.explicit_version.clone();
        }
        if self.metadata_version.is_none() {
            self.metadata_version = other.metadata_version.clone();
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct AppSignals {
    pub physical_key: Option<String>,
    pub exe_stem: Option<String>,
    pub norm_name: Option<String>,
    pub canonical_app: Option<&'static str>,
    pub qualifiers: EditionQualifiers,
}

pub(super) fn extract_signals(
    entry: &AppEntry,
    canon_cache: &mut HashMap<PathBuf, PathBuf>,
) -> AppSignals {
    let eff_path = entry.effective_target_path();
    let physical_key = normalize_physical_path(eff_path, canon_cache);
    let raw_stem = if physical_key.is_some() {
        eff_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim()
    } else {
        ""
    };

    let qualifiers = extract_qualifiers(&entry.name, raw_stem, entry.version.as_deref());
    let exe_stem = canonical_exe_stem(raw_stem);
    let norm_name = normalize_display_name(&entry.name);
    let canonical_app = canonical_synonym_id(exe_stem.as_deref(), norm_name.as_deref());

    AppSignals {
        physical_key,
        exe_stem,
        norm_name,
        canonical_app,
        qualifiers,
    }
}

/// Normalizes a filesystem path into a canonical lowercase Windows comparison key.
/// Resolves existing junctions/symlinks/8.3 names via `fs::canonicalize` (cached per refresh),
/// while gracefully falling back to pure lexical normalization for offline paths/tests.
pub(super) fn normalize_physical_path(
    path: &Path,
    canon_cache: &mut HashMap<PathBuf, PathBuf>,
) -> Option<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower_head = trimmed.to_ascii_lowercase();
    if lower_head.starts_with("shell:")
        || lower_head.starts_with("ms-settings:")
        || lower_head.starts_with("sling:")
    {
        return None;
    }

    let resolved = if let Some(cached) = canon_cache.get(path) {
        cached.clone()
    } else {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        canon_cache.insert(path.to_path_buf(), canon.clone());
        canon
    };

    let mut s = resolved.to_string_lossy().replace('/', "\\");
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{unc}");
    } else if let Some(verbatim) = s.strip_prefix(r"\\?\") {
        s = verbatim.to_string();
    }
    let is_unc = s.starts_with(r"\\");
    let mut parts: Vec<&str> = Vec::new();
    for seg in s.split('\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." && !parts.is_empty() && !parts.last().is_some_and(|p| p.ends_with(':')) {
            parts.pop();
            continue;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    let joined = if is_unc {
        format!(r"\\{}", parts.join(r"\"))
    } else {
        parts.join(r"\")
    };
    Some(joined.to_lowercase())
}

pub(super) fn canonical_exe_stem(raw_stem: &str) -> Option<String> {
    let mut s = raw_stem.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    // Strip trailing `-4.5p` / `_24.08` release-version suffixes after qualifiers captured them.
    s = strip_trailing_version_from_stem(&s);

    const SUFFIXES: &[&str] = &[
        "_aarch64",
        "-aarch64",
        "aarch64",
        "_arm64",
        "-arm64",
        "arm64",
        "_amd64",
        "-amd64",
        "amd64",
        "_x86_64",
        "-x86_64",
        "x86_64",
        "_x86_32",
        "-x86_32",
        "x86_32",
        "_win64",
        "-win64",
        "win64",
        "_win32",
        "-win32",
        "win32",
        "_x64",
        "-x64",
        "x64",
        "_x86",
        "-x86",
        "x86",
        "_x32",
        "-x32",
        "x32",
        "_i686",
        "-i686",
        "i686",
        "_i386",
        "-i386",
        "i386",
        "_ia32",
        "-ia32",
        "ia32",
        "_64bit",
        "-64bit",
        "64bit",
        "_32bit",
        "-32bit",
        "32bit",
        "_portable",
        "-portable",
        "portable",
        "_mini",
        "-mini",
        "mini",
        "_64a",
        "-64a",
        "64a",
        "_64",
        "-64",
        "64",
        "_32",
        "-32",
        "32",
    ];
    for _ in 0..3 {
        let mut changed = false;
        for &suf in SUFFIXES {
            if let Some(stripped) = s.strip_suffix(suf) {
                let trimmed = stripped.trim_end_matches(['_', '-', ' ', '.']);
                if trimmed.chars().count() >= 2 {
                    s = trimmed.to_string();
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }

    let cleaned = s.trim_matches(['_', '-', ' ', '.']).to_string();
    if cleaned.chars().count() < 2 || GENERIC_STEMS.contains(&cleaned.as_str()) {
        return None;
    }
    Some(cleaned)
}

pub(super) fn normalize_display_name(raw_name: &str) -> Option<String> {
    let mut s = raw_name.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    // Strip common parenthetical packaging / architecture qualifiers.
    const PAREN_NOISE: &[&str] = &[
        "(x64)",
        "(x86)",
        "(x32)",
        "(i386)",
        "(i686)",
        "(ia32)",
        "(x86_32)",
        "(64-bit)",
        "(32-bit)",
        "(64bit)",
        "(32bit)",
        "(arm64)",
        "(aarch64)",
        "(portable)",
        "(scoop)",
        "(user)",
        "(system)",
        "(installed)",
        "(desktop)",
        "(桌面版)",
        "(便携版)",
        "(绿色版)",
        "(免安装版)",
        "(单文件版)",
        "(64位)",
        "(32位)",
        "（x64）",
        "（x86）",
        "（x32）",
        "（桌面版）",
        "（便携版）",
        "（绿色版）",
        "（免安装版）",
        "（单文件版）",
        "（64位）",
        "（32位）",
    ];
    for noise in PAREN_NOISE {
        s = s.replace(noise, " ");
    }

    // Collapse hyphen/underscore compound arch qualifiers before `_`/`-` -> space splitting.
    for (compound, canonical) in [
        ("x86_32", "x32"),
        ("x86-32", "x32"),
        ("64-bit", "64bit"),
        ("32-bit", "32bit"),
    ] {
        s = s.replace(compound, canonical);
    }

    // Normalize `_` and `-` into spaces while preserving `+` (e.g. `notepad++`, `dism++`).
    let normalized: String = s
        .chars()
        .map(|c| if matches!(c, '_' | '-') { ' ' } else { c })
        .collect();
    let mut tokens: Vec<&str> = normalized.split_whitespace().collect();

    const TRAILING_NOISE: &[&str] = &[
        "portable",
        "scoop",
        "x64",
        "x86",
        "x32",
        "i386",
        "i686",
        "ia32",
        "64bit",
        "32bit",
        "arm64",
        "aarch64",
        "便携版",
        "绿色版",
        "免安装版",
        "单文件版",
        "桌面版",
    ];
    while tokens.len() > 1 {
        let last = *tokens.last().unwrap_or(&"");
        if TRAILING_NOISE.contains(&last) || parse_version_token(last).is_some() {
            tokens.pop();
        } else {
            break;
        }
    }

    let out = tokens.join(" ");
    let char_count = out.chars().count();
    if char_count < 2 || GENERIC_NAMES.contains(&out.as_str()) {
        return None;
    }
    Some(out)
}

pub(crate) fn is_boilerplate_desc(desc: &str) -> bool {
    let trimmed = desc.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("Start Menu application")
        || trimmed.eq_ignore_ascii_case("Windows Start Menu application")
        || trimmed.eq_ignore_ascii_case("Windows App Paths registered executable")
        || trimmed.starts_with("Registered in Windows App Paths")
        || trimmed.starts_with("Installed application registered in Windows Uninstall")
        || trimmed.starts_with("Registered Windows tool")
        || trimmed.eq_ignore_ascii_case("Scoop managed application")
        || trimmed.eq_ignore_ascii_case("Scoop command shim")
        || trimmed.starts_with("Scoop package")
        || trimmed.eq_ignore_ascii_case("Microsoft Store / UWP Application")
        || trimmed.starts_with("Windows Store / MSIX packaged app")
        || trimmed.starts_with("Portable app ")
        || trimmed.starts_with("Portable executable in ")
}

fn extract_qualifiers(
    name: &str,
    raw_stem: &str,
    entry_version: Option<&str>,
) -> EditionQualifiers {
    let channel = find_channel(name).or_else(|| find_channel(raw_stem));
    let explicit_version = find_explicit_version(name).or_else(|| find_explicit_version(raw_stem));
    let metadata_version = entry_version.and_then(find_explicit_version);
    EditionQualifiers {
        channel,
        explicit_version,
        metadata_version,
    }
}

fn find_channel(input: &str) -> Option<&'static str> {
    let lower = input.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for pair in tokens.windows(2) {
        if pair == ["developer", "edition"] {
            return Some("dev");
        }
    }
    for tok in tokens {
        match tok {
            "insiders" | "insider" => return Some("insiders"),
            "canary" => return Some("canary"),
            "beta" => return Some("beta"),
            "dev" => return Some("dev"),
            "nightly" => return Some("nightly"),
            "preview" => return Some("preview"),
            "ltsc" => return Some("ltsc"),
            "esr" => return Some("esr"),
            "ptb" => return Some("ptb"),
            "alpha" => return Some("alpha"),
            _ => {}
        }
    }
    None
}

fn find_explicit_version(input: &str) -> Option<String> {
    let lower = input.to_lowercase();
    for tok in lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')) {
        if let Some(ver) = parse_version_token(tok) {
            return Some(ver);
        }
    }
    None
}

fn parse_version_token(tok: &str) -> Option<String> {
    let trimmed = tok.trim_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let body = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let body = body.trim_end_matches(['p', 'a', 'b']);
    if body.contains('.') {
        let mut segs = body.split('.');
        let major = segs.next()?;
        let minor = segs.next()?;
        if !major.is_empty()
            && !minor.is_empty()
            && major.len() <= 4
            && minor.len() <= 4
            && major.chars().all(|c| c.is_ascii_digit())
            && minor.chars().all(|c| c.is_ascii_digit())
            && segs.all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(format!("{major}.{minor}"));
        }
        return None;
    }
    if body.len() == 4
        && body.chars().all(|c| c.is_ascii_digit())
        && let Ok(year) = body.parse::<u16>()
        && (2000..=2099).contains(&year)
    {
        return Some(body.to_string());
    }
    None
}

fn strip_trailing_version_from_stem(stem: &str) -> String {
    if let Some((prefix, tail)) = stem.rsplit_once(['-', '_'])
        && prefix.chars().count() >= 2
        && parse_version_token(tail).is_some()
    {
        return prefix.to_string();
    }
    stem.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_verbatim_unc_and_slashes() {
        let mut cache = HashMap::new();
        assert_eq!(
            normalize_physical_path(
                Path::new(r"\\?\D:\Portable/App\..\App\Tool.EXE"),
                &mut cache
            )
            .as_deref(),
            Some(r"d:\portable\app\tool.exe")
        );
        assert_eq!(
            normalize_physical_path(Path::new(r"\\?\UNC\Server\Share\App.exe"), &mut cache)
                .as_deref(),
            Some(r"\\server\share\app.exe")
        );
        assert_eq!(
            normalize_physical_path(
                Path::new(r"shell:AppsFolder\Tencent.WeChat!App"),
                &mut cache
            ),
            None
        );
    }

    #[test]
    fn canonical_stem_and_name_strip_arch_portable_and_reject_generics() {
        assert_eq!(
            canonical_exe_stem("PotPlayerMini64").as_deref(),
            Some("potplayer")
        );
        assert_eq!(canonical_exe_stem("rufus-4.5p").as_deref(), Some("rufus"));
        assert_eq!(
            canonical_exe_stem("WizTree_x64").as_deref(),
            Some("wiztree")
        );
        assert_eq!(canonical_exe_stem("launcher"), None);
        assert_eq!(canonical_exe_stem("app"), None);

        assert_eq!(
            normalize_display_name("PotPlayer (64-bit) Portable").as_deref(),
            Some("potplayer")
        );
        assert_eq!(
            normalize_display_name("Rufus 4.5 (便携版)").as_deref(),
            Some("rufus")
        );
        assert_eq!(normalize_display_name("Player"), None);
    }

    #[test]
    fn qualifiers_separate_channels_and_conflicting_versions_while_allowing_omitted_version() {
        let stable = extract_qualifiers("Visual Studio Code", "Code", None);
        let insiders = extract_qualifiers("Visual Studio Code - Insiders", "Code - Insiders", None);
        assert!(!stable.compatible_with(&insiders));

        let py311 = extract_qualifiers("Python 3.11 (64-bit)", "python", None);
        let py312 = extract_qualifiers("Python 3.12 (64-bit)", "python", Some("3.12.4"));
        assert!(!py311.compatible_with(&py312));
        assert_eq!(py312.metadata_version.as_deref(), Some("3.12"));

        let rufus_plain = extract_qualifiers("Rufus", "rufus", None);
        let rufus_ver = extract_qualifiers("Rufus 4.5", "rufus-4.5p", None);
        assert!(rufus_plain.compatible_with(&rufus_ver));

        // Ensure standalone word boundaries prevent matching `dev` inside `DevToys`.
        assert_eq!(extract_qualifiers("DevToys", "DevToys", None).channel, None);
        assert_eq!(
            extract_qualifiers("Microsoft Edge Dev", "msedge", None).channel,
            Some("dev")
        );
    }

    #[test]
    fn canonical_synonyms_bridge_bilingual_and_hyphenated_stems_without_cross_app_collisions() {
        assert_eq!(canonical_synonym_id(None, Some("微信")), Some("wechat"));
        assert_eq!(canonical_synonym_id(Some("wechat"), None), Some("wechat"));
        assert_eq!(
            canonical_synonym_id(Some("clash-verge"), None),
            Some("clash-verge")
        );
        assert_eq!(canonical_synonym_id(Some("7-zip"), None), Some("7zip"));
        assert_eq!(canonical_synonym_id(Some("cpu-z"), None), Some("cpuz"));
        assert_ne!(
            canonical_synonym_id(Some("wechat"), None),
            canonical_synonym_id(Some("qq"), None)
        );
        assert_ne!(
            canonical_synonym_id(Some("fsviewer"), None),
            canonical_synonym_id(Some("fscapture"), None)
        );
        assert_ne!(
            canonical_synonym_id(None, Some("notepad")),
            canonical_synonym_id(None, Some("notepad++"))
        );
        assert_eq!(
            canonical_synonym_id(Some("qrcodegen"), Some("qr code generator")),
            None
        );
        assert!(is_boilerplate_desc(
            "Registered in Windows App Paths (WeChat.exe)"
        ));
        assert!(is_boilerplate_desc(
            "Windows Store / MSIX packaged app (Tencent.WeChat_8wekyb3d8bbwe!App)"
        ));
        assert!(!is_boilerplate_desc("Fast NTFS local file search tool"));
    }
}

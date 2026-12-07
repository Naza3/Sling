mod entries_desktop;
mod entries_dev;

/// Offline built-in curated catalog entry for zero-network auto-classification,
/// concise Chinese summaries, and functional search keywords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub patterns: &'static [&'static str],
    pub category: &'static str,
    pub summary: &'static str,
    pub keywords: &'static [&'static str],
}

fn catalog_iter() -> impl Iterator<Item = &'static CatalogEntry> {
    entries_desktop::DESKTOP_ENTRIES
        .iter()
        .chain(entries_dev::DEV_AND_WEB_ENTRIES.iter())
}

/// High-ambiguity common English words that must match ONLY the executable stem or an exact
/// display name (never as substrings inside unrelated titles like "QR Code Generator" or "My Files").
fn is_stem_only_pattern(pat: &str) -> bool {
    matches!(
        pat,
        "code" | "files" | "fork" | "arc" | "zen" | "idea" | "geek" | "git"
    )
}

fn strip_catalog_arch_suffix(stem: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        "_aarch64", "-aarch64", "aarch64", "_arm64", "-arm64", "arm64", "_amd64", "-amd64",
        "amd64", "_x86_64", "-x86_64", "x86_64", "_win64", "-win64", "win64", "_win32", "-win32",
        "win32", "_x64", "-x64", "x64", "_x86", "-x86", "x86", "portable", "_64a", "-64a", "64a",
        "_64", "-64", "64", "_32", "-32", "32",
    ];
    let mut cur = stem;
    for _ in 0..2 {
        let mut changed = false;
        for &suf in SUFFIXES {
            if let Some(stripped) = cur.strip_suffix(suf) {
                let trimmed = stripped.trim_end_matches(['_', '-', ' ', '.']);
                if trimmed.len() >= 2 {
                    cur = trimmed;
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    cur
}

fn normalize_separators(input: &str) -> String {
    input
        .chars()
        .map(|c| if matches!(c, '_' | '-') { ' ' } else { c })
        .collect()
}

/// Matches an app name and executable stem against the zero-network offline catalog.
/// Uses exact or token-boundary matching so unrelated utilities never get misclassified.
pub fn lookup_offline_catalog(app_name: &str, exe_stem: &str) -> Option<&'static CatalogEntry> {
    let name_norm = app_name.trim().to_lowercase();
    let name_spaced = normalize_separators(&name_norm);
    let stem_norm = exe_stem.trim().to_lowercase();
    let stem_stripped = strip_catalog_arch_suffix(&stem_norm);

    for entry in catalog_iter() {
        for &pat in entry.patterns {
            if matches_pattern(&stem_norm, pat) || matches_pattern(stem_stripped, pat) {
                return Some(entry);
            }
            if is_stem_only_pattern(pat) {
                if name_norm == pat {
                    return Some(entry);
                }
            } else if matches_pattern(&name_norm, pat)
                || (pat.contains(' ') && matches_pattern(&name_spaced, pat))
            {
                return Some(entry);
            }
        }
    }
    None
}

fn matches_pattern(candidate: &str, pat: &str) -> bool {
    if candidate.is_empty() || pat.is_empty() {
        return false;
    }
    if candidate == pat {
        return true;
    }
    // Short patterns (<= 3 ASCII chars like "wt", "qq", "git", "idm") require exact match
    // or clean word-boundary match to avoid false positives like "newt" or "digital".
    if pat.len() <= 3 && pat.is_ascii() {
        return candidate
            .split(|c: char| !c.is_alphanumeric())
            .any(|tok| tok == pat);
    }
    for (pos, _) in candidate.match_indices(pat) {
        let before_ok = pos == 0
            || !candidate[..pos]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let end = pos + pat.len();
        let tail = &candidate[end..];
        let after_ok = tail.is_empty()
            || !tail.chars().next().is_some_and(char::is_alphanumeric)
            || tail.starts_with("64")
            || tail.starts_with("32")
            || tail.starts_with("mini")
            || tail.starts_with("portable")
            || (pat.len() >= 6 && tail.chars().all(|c| c.is_ascii_digit()));
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_popular_portable_and_installed_apps() {
        let wiz = lookup_offline_catalog("WizTree", "WizTree_x64").unwrap();
        assert_eq!(wiz.category, "磁盘清理");
        assert!(wiz.keywords.contains(&"查大文件"));

        let pot = lookup_offline_catalog("PotPlayer Portable", "PotPlayerMini64").unwrap();
        assert_eq!(pot.category, "影音媒体");

        let snip = lookup_offline_catalog("Snipaste", "Snipaste").unwrap();
        assert_eq!(snip.category, "截图设计");

        let rufus = lookup_offline_catalog("Rufus 4.5", "rufus-4.5p").unwrap();
        assert_eq!(rufus.category, "系统工具");

        let vsc = lookup_offline_catalog("Visual Studio Code", "Code").unwrap();
        assert_eq!(vsc.category, "开发编程");

        let fs_viewer = lookup_offline_catalog("FastStone Image Viewer", "FSViewer").unwrap();
        assert_eq!(fs_viewer.category, "图像查看");
        let fs_viewer_ver = lookup_offline_catalog("FSViewer78", "FSViewer78").unwrap();
        assert_eq!(fs_viewer_ver.category, "图像查看");
        let fs_viewer_sep = lookup_offline_catalog("FastStone_Image_Viewer", "app").unwrap();
        assert_eq!(fs_viewer_sep.category, "图像查看");

        let fs_cap = lookup_offline_catalog("FastStone Capture", "FSCapture").unwrap();
        assert_eq!(fs_cap.category, "截图设计");
        let fs_cap_ver = lookup_offline_catalog("FSCapture97", "FSCapture97").unwrap();
        assert_eq!(fs_cap_ver.category, "截图设计");
        let fs_cap_nospace = lookup_offline_catalog("FastStoneCapture", "app").unwrap();
        assert_eq!(fs_cap_nospace.category, "截图设计");
    }

    #[test]
    fn ambiguous_and_short_patterns_do_not_false_positive() {
        assert!(lookup_offline_catalog("DigitalClock", "digitalclock").is_none());
        assert!(lookup_offline_catalog("NewTask", "newtask").is_none());
        assert!(lookup_offline_catalog("QR Code Generator", "qrcodegen").is_none());
        assert!(lookup_offline_catalog("My Files Backup", "myfilesbackup").is_none());
        assert!(lookup_offline_catalog("Windows Terminal", "wt").is_some());
    }
}

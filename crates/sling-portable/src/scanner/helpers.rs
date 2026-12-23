use std::fs;
use std::path::{Component, Path, PathBuf};

use sling_core::{
    AppEntry, AppId, PortableRoot, ScoreBreakdown, SourceKind, normalize_windows_path,
    path_has_prefix_normalized, push_normalized_path_variants,
};

use crate::pe::PeMetadata;

pub(super) fn build_entry(
    root: &PortableRoot,
    full_path: &Path,
    rel_path: &Path,
    stem: &str,
    pe: &PeMetadata,
    score: ScoreBreakdown,
) -> AppEntry {
    let rel_str = rel_path.to_string_lossy().replace('\\', "/");
    let display_name = pe
        .version
        .preferred_display_name()
        .map(str::to_string)
        .unwrap_or_else(|| prettify_stem(stem));

    let working_dir = full_path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.path.clone());

    let description = pe
        .version
        .file_description
        .clone()
        .filter(|d| !d.eq_ignore_ascii_case(&display_name))
        .unwrap_or_else(|| format!("Portable app discovered in {}", root.label));

    let mut aliases = vec![stem.to_ascii_lowercase()];
    if let Some(folder) = first_component(rel_path) {
        let f_lower = folder.to_ascii_lowercase();
        if !aliases.contains(&f_lower) {
            aliases.push(f_lower);
        }
    }

    let mut tags = vec!["portable".into()];
    if let Some(arch_tag) = pe.arch.tag() {
        tags.push(arch_tag.into());
    }

    AppEntry {
        id: AppId::portable(&root.root_id, &rel_str),
        source: SourceKind::Portable,
        name: display_name,
        subtitle: full_path.display().to_string(),
        description,
        target_path: full_path.to_path_buf(),
        working_dir,
        version: pe.version.file_version.clone(),
        aliases,
        category: Some(root.label.clone()),
        tags,
        icon_key: None,
        score: Some(score),
        usb_relative: root.volume_serial.is_some(),
        resolved_target: None,
        distinct_instance: false,
    }
}

/// Normalizes an executable's stem & relative sub-folders by stripping common architecture
/// markers (`64`, `32`, `x64`, `x86`, `arm64`, `win64`, `win32`, `amd64`) so 32-bit and
/// 64-bit siblings of the same tool collapse cleanly to the host-matching architecture.
pub(crate) fn canonical_sibling_key(stem: &str, rel_path: &Path) -> String {
    let norm_stem = strip_arch_suffix(&stem.to_ascii_lowercase());
    // Include non-architecture intermediate subfolders so distinct sub-tools stay separate,
    // while `x86/foo.exe` and `x64/foo.exe` collapse to the exact same key.
    let mut parts: Vec<String> = Vec::new();
    if let Some(parent) = rel_path.parent() {
        for (idx, comp) in parent.components().enumerate() {
            if idx == 0 {
                // Top-level app folder is already the outer group key.
                continue;
            }
            if let Component::Normal(seg) = comp {
                let s = seg.to_string_lossy().to_ascii_lowercase();
                if !is_arch_dir_segment(&s) {
                    parts.push(s);
                }
            }
        }
    }
    parts.push(norm_stem);
    parts.join("/")
}

fn is_arch_dir_segment(seg: &str) -> bool {
    matches!(
        seg,
        "x86"
            | "x32"
            | "x64"
            | "x86_32"
            | "x86_64"
            | "win32"
            | "win64"
            | "win-x86"
            | "win-x64"
            | "win-arm64"
            | "amd64"
            | "arm64"
            | "aarch64"
            | "bin32"
            | "bin64"
            | "32"
            | "64"
            | "32bit"
            | "64bit"
            | "i386"
            | "i686"
            | "ia32"
    )
}

fn strip_arch_suffix(lower_stem: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "_aarch64", "-aarch64", "aarch64", "_arm64", "-arm64", "arm64", "_amd64", "-amd64",
        "amd64", "_win64", "-win64", "win64", "_win32", "-win32", "win32", "_x86_64", "-x86_64",
        "x86_64", "_x86_32", "-x86_32", "x86_32", "_x64", "-x64", "x64", "_x86", "-x86", "x86",
        "_x32", "-x32", "x32", "_i686", "-i686", "i686", "_i386", "-i386", "i386", "_ia32",
        "-ia32", "ia32", "_64bit", "-64bit", "64bit", "_32bit", "-32bit", "32bit", "_64a", "-64a",
        "64a", "_64", "-64", "64", "_32", "-32", "32",
    ];
    for suf in SUFFIXES {
        if let Some(stripped) = lower_stem.strip_suffix(suf) {
            let trimmed = stripped.trim_end_matches(['_', '-', ' ', '.']);
            if trimmed.len() >= 2 {
                return trimmed.to_string();
            }
        }
    }
    lower_stem.to_string()
}

pub(super) fn is_exe(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

pub(super) fn first_component(rel: &Path) -> Option<String> {
    let mut comps = rel.components();
    let first = comps.next()?;
    // Only treat the first component as a folder if there is at least one more segment after it.
    comps.next()?;
    match first {
        Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn prettify_stem(stem: &str) -> String {
    stem.replace(['_', '-'], " ").trim().to_string()
}

pub(super) fn build_excluded_prefixes(live_root: &Path, excluded_paths: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for p in excluded_paths {
        push_normalized_path_variants(&mut out, p);
    }
    let raw_root = normalize_windows_path(live_root);
    if raw_root.is_empty() {
        return out;
    }
    if let Ok(canon) = fs::canonicalize(live_root) {
        let canon_root = normalize_windows_path(&canon);
        if !canon_root.is_empty() && canon_root != raw_root {
            if out
                .iter()
                .any(|pref| path_has_prefix_normalized(&canon_root, pref))
                && !out.contains(&raw_root)
            {
                out.push(raw_root.clone());
            }
            let projected: Vec<String> = out
                .iter()
                .filter_map(|pref| {
                    pref.strip_prefix(&canon_root)
                        .and_then(|rest| rest.strip_prefix('\\'))
                        .map(|rel| format!("{raw_root}\\{rel}"))
                })
                .filter(|p| !out.contains(p))
                .collect();
            out.extend(projected);
        }
    }
    out
}

pub(super) fn is_under_excluded_prefix(path: &Path, excluded_prefixes: &[String]) -> bool {
    if excluded_prefixes.is_empty() {
        return false;
    }
    let norm = normalize_windows_path(path);
    excluded_prefixes
        .iter()
        .any(|pref| path_has_prefix_normalized(&norm, pref))
}

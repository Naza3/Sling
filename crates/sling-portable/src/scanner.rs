use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use sling_core::{
    AppEntry, AppId, PortableRoot, ScoreBreakdown, SourceKind, normalize_windows_path,
    path_has_prefix_normalized, push_normalized_path_variants,
};
use walkdir::WalkDir;

use crate::metadata::read_declared_apps;
use crate::pe::{HostArch, PeMetadata, PeSubsystem, inspect_pe_file};
use crate::scorer::{PASS_THRESHOLD, SECONDARY_SUITE_THRESHOLD, ScoringInput, score_candidate};
use crate::volume::{VolumeMount, resolve_root_path};

struct Candidate {
    entry: AppEntry,
    score: ScoreBreakdown,
    is_gui: bool,
    arch_rank: u8,
    sibling_key: String,
}

pub fn scan_portable_root(
    root: &PortableRoot,
    mounts: &[VolumeMount],
    host_arch: HostArch,
    excluded_paths: &[PathBuf],
    is_ignored_dir: &dyn Fn(&str) -> bool,
    is_blacklisted_file: &dyn Fn(&str) -> bool,
) -> Vec<AppEntry> {
    if !root.enabled {
        return Vec::new();
    }
    let live_root = resolve_root_path(root, mounts);
    if !live_root.is_dir() {
        return Vec::new();
    }
    let excluded_prefixes = build_excluded_prefixes(&live_root, excluded_paths);
    if is_under_excluded_prefix(&live_root, &excluded_prefixes) {
        return Vec::new();
    }

    // Group candidates by top-level app folder inside the portable root so each
    // portable package cleanly elects its primary executable (+ high-scoring suite tools).
    let mut by_app_group: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    let mut declared_targets: HashSet<String> = HashSet::new();

    // 1) Check direct child app folders + root itself for explicit portable metadata
    //    (`.sling.toml`, PortableApps `appinfo.ini`, Scoop `manifest.json`).
    let mut spec_dirs = vec![live_root.clone()];
    if let Ok(read_dir) = fs::read_dir(&live_root) {
        for dir in read_dir.flatten() {
            let p = dir.path();
            if p.is_dir() {
                if is_under_excluded_prefix(&p, &excluded_prefixes) {
                    continue;
                }
                let name = dir.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') && !is_ignored_dir(&name) {
                    spec_dirs.push(p);
                }
            }
        }
    }

    for app_dir in spec_dirs {
        for decl in read_declared_apps(&app_dir) {
            if is_under_excluded_prefix(&decl.exe_path, &excluded_prefixes) {
                continue;
            }
            let Ok(rel_path) = decl.exe_path.strip_prefix(&live_root) else {
                continue;
            };
            let rel_str = rel_path.to_string_lossy().replace('\\', "/");
            declared_targets.insert(decl.exe_path.to_string_lossy().to_ascii_lowercase());

            let (arch_rank, arch_tag) = if let Some(pe) = inspect_pe_file(&decl.exe_path) {
                let Some(rank) = pe.arch.compatibility_rank(host_arch) else {
                    continue;
                };
                (rank, pe.arch.tag())
            } else {
                (50, None)
            };

            let score = ScoreBreakdown {
                metadata_override_points: 100,
                ..Default::default()
            };
            let group_key =
                first_component(rel_path).unwrap_or_else(|| decl.name.to_ascii_lowercase());
            let stem = decl
                .exe_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&decl.name);
            let sibling_key = canonical_sibling_key(stem, rel_path);
            let mut tags = vec!["portable".into(), decl.spec_source.into()];
            if let Some(t) = arch_tag {
                tags.push(t.into());
            }
            let entry = AppEntry {
                id: AppId::portable(&root.root_id, &rel_str),
                source: SourceKind::Portable,
                name: decl.name,
                subtitle: decl.exe_path.display().to_string(),
                description: decl.description.unwrap_or_else(|| {
                    format!(
                        "Portable app declared via {} in {}",
                        decl.spec_source, root.label
                    )
                }),
                target_path: decl.exe_path,
                working_dir: decl.working_dir,
                version: decl.version,
                aliases: decl.aliases,
                category: decl.category.or_else(|| Some(root.label.clone())),
                tags,
                icon_key: None,
                score: Some(score.clone()),
                usb_relative: root.volume_serial.is_some(),
                resolved_target: None,
                distinct_instance: false,
            };
            by_app_group.entry(group_key).or_default().push(Candidate {
                entry,
                score,
                is_gui: true,
                arch_rank,
                sibling_key,
            });
        }
    }

    let walker = WalkDir::new(&live_root)
        .max_depth(root.max_depth.saturating_add(1))
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if is_under_excluded_prefix(entry.path(), &excluded_prefixes) {
                return false;
            }
            if entry.file_type().is_dir() {
                let name = entry.file_name().to_string_lossy();
                return !name.starts_with('.') && !is_ignored_dir(&name);
            }
            true
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !is_exe(path) {
            continue;
        }
        if declared_targets.contains(&path.to_string_lossy().to_ascii_lowercase()) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_blacklisted_file(stem) {
            continue;
        }

        let Some(pe) = inspect_pe_file(path) else {
            continue;
        };
        // Hard-filter binaries whose PE architecture cannot run on the host OS.
        let Some(arch_rank) = pe.arch.compatibility_rank(host_arch) else {
            continue;
        };

        let rel_path = match path.strip_prefix(&live_root) {
            Ok(rel) => rel,
            Err(_) => continue,
        };
        let app_folder = first_component(rel_path);
        let parent_folder = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str());

        let score = score_candidate(&ScoringInput {
            file_stem: stem,
            parent_folder,
            app_folder: app_folder.as_deref(),
            depth_in_root: entry.depth(),
            pe: &pe,
            metadata_declared: false,
        });

        if score.total() < PASS_THRESHOLD {
            continue;
        }

        let group_key = app_folder
            .clone()
            .unwrap_or_else(|| stem.to_ascii_lowercase());
        let sibling_key = canonical_sibling_key(stem, rel_path);
        let app_entry = build_entry(root, path, rel_path, stem, &pe, score.clone());
        by_app_group.entry(group_key).or_default().push(Candidate {
            entry: app_entry,
            score,
            is_gui: pe.subsystem == PeSubsystem::WindowsGui,
            arch_rank,
            sibling_key,
        });
    }

    let mut selected = Vec::new();
    for candidates in by_app_group.into_values() {
        // Step B: Collapse multi-arch siblings of the SAME executable (e.g. `App.exe` x86 vs
        // `App64.exe` x64, or `x86/App.exe` vs `x64/App.exe`), keeping only the best host-matching arch.
        let mut best_by_sibling: HashMap<String, Candidate> = HashMap::new();
        for cand in candidates {
            let replace = match best_by_sibling.get(&cand.sibling_key) {
                None => true,
                Some(cur) => {
                    (
                        cand.arch_rank,
                        cand.score.metadata_override_points,
                        cand.score.total(),
                    ) > (
                        cur.arch_rank,
                        cur.score.metadata_override_points,
                        cur.score.total(),
                    )
                }
            };
            if replace {
                best_by_sibling.insert(cand.sibling_key.clone(), cand);
            }
        }

        let mut deduped: Vec<Candidate> = best_by_sibling.into_values().collect();
        deduped.sort_by(|a, b| {
            b.score
                .total()
                .cmp(&a.score.total())
                .then_with(|| b.arch_rank.cmp(&a.arch_rank))
                .then_with(|| a.entry.name.cmp(&b.entry.name))
        });

        for (idx, cand) in deduped.into_iter().enumerate() {
            if idx == 0 || (cand.is_gui && cand.score.total() >= SECONDARY_SUITE_THRESHOLD) {
                selected.push(cand.entry);
            }
        }
    }

    selected
}

fn build_entry(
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
            | "x64"
            | "win32"
            | "win64"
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
            | "ia32"
    )
}

fn strip_arch_suffix(lower_stem: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "_aarch64", "-aarch64", "aarch64", "_arm64", "-arm64", "arm64", "_amd64", "-amd64",
        "amd64", "_win64", "-win64", "win64", "_win32", "-win32", "win32", "_x86_64", "-x86_64",
        "x86_64", "_x64", "-x64", "x64", "_x86", "-x86", "x86", "_64bit", "-64bit", "64bit",
        "_32bit", "-32bit", "32bit", "_64a", "-64a", "64a", "_64", "-64", "64", "_32", "-32", "32",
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

fn is_exe(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

fn first_component(rel: &Path) -> Option<String> {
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

fn build_excluded_prefixes(live_root: &Path, excluded_paths: &[PathBuf]) -> Vec<String> {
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

fn is_under_excluded_prefix(path: &Path, excluded_prefixes: &[String]) -> bool {
    if excluded_prefixes.is_empty() {
        return false;
    }
    let norm = normalize_windows_path(path);
    excluded_prefixes
        .iter()
        .any(|pref| path_has_prefix_normalized(&norm, pref))
}

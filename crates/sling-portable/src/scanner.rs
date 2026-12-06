use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use sling_core::{AppEntry, AppId, PortableRoot, ScoreBreakdown, SourceKind};
use walkdir::WalkDir;

use crate::metadata::read_declared_apps;
use crate::pe::{PeMetadata, PeSubsystem, inspect_pe_file};
use crate::scorer::{PASS_THRESHOLD, SECONDARY_SUITE_THRESHOLD, ScoringInput, score_candidate};
use crate::volume::{VolumeMount, resolve_root_path};

struct Candidate {
    entry: AppEntry,
    score: ScoreBreakdown,
    is_gui: bool,
}

pub fn scan_portable_root(
    root: &PortableRoot,
    mounts: &[VolumeMount],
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
                let name = dir.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') && !is_ignored_dir(&name) {
                    spec_dirs.push(p);
                }
            }
        }
    }

    for app_dir in spec_dirs {
        for decl in read_declared_apps(&app_dir) {
            let Ok(rel_path) = decl.exe_path.strip_prefix(&live_root) else {
                continue;
            };
            let rel_str = rel_path.to_string_lossy().replace('\\', "/");
            declared_targets.insert(decl.exe_path.to_string_lossy().to_ascii_lowercase());

            let score = ScoreBreakdown {
                metadata_override_points: 100,
                ..Default::default()
            };
            let group_key =
                first_component(rel_path).unwrap_or_else(|| decl.name.to_ascii_lowercase());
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
                tags: vec!["portable".into(), decl.spec_source.into()],
                icon_key: None,
                score: Some(score.clone()),
                usb_relative: root.volume_serial.is_some(),
            };
            by_app_group.entry(group_key).or_default().push(Candidate {
                entry,
                score,
                is_gui: true,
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
        let app_entry = build_entry(root, path, rel_path, stem, &pe, score.clone());
        by_app_group.entry(group_key).or_default().push(Candidate {
            entry: app_entry,
            score,
            is_gui: pe.subsystem == PeSubsystem::WindowsGui,
        });
    }

    let mut selected = Vec::new();
    for mut candidates in by_app_group.into_values() {
        candidates.sort_by(|a, b| {
            b.score
                .total()
                .cmp(&a.score.total())
                .then_with(|| a.entry.name.cmp(&b.entry.name))
        });

        for (idx, cand) in candidates.into_iter().enumerate() {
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
        tags: vec!["portable".into()],
        icon_key: None,
        score: Some(score),
        usb_relative: root.volume_serial.is_some(),
    }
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

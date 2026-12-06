use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use sling_core::{AppEntry, AppId, PortableRoot, ScoreBreakdown, SourceKind};
use walkdir::WalkDir;

use crate::pe::{PeMetadata, PeSubsystem, inspect_pe_file};
use crate::scorer::{PASS_THRESHOLD, SECONDARY_SUITE_THRESHOLD, ScoringInput, score_candidate};

struct Candidate {
    entry: AppEntry,
    score: ScoreBreakdown,
    is_gui: bool,
}

pub fn scan_portable_root(
    root: &PortableRoot,
    is_ignored_dir: &dyn Fn(&str) -> bool,
    is_blacklisted_file: &dyn Fn(&str) -> bool,
) -> Vec<AppEntry> {
    if !root.enabled || !root.path.is_dir() {
        return Vec::new();
    }

    // Group candidates by top-level app folder inside the portable root so each
    // portable package cleanly elects its primary executable (+ high-scoring suite tools).
    let mut by_app_group: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();

    let walker = WalkDir::new(&root.path)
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
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_blacklisted_file(stem) {
            continue;
        }

        let Some(pe) = inspect_pe_file(path) else {
            continue;
        };

        let rel_path = match path.strip_prefix(&root.path) {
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

mod helpers;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};

use sling_core::{
    AppEntry, AppId, PortableRoot, ScoreBreakdown, SourceKind, normalize_windows_path,
};
use walkdir::WalkDir;

pub(crate) use self::helpers::canonical_sibling_key;
use self::helpers::{
    build_entry, build_excluded_prefixes, first_component, is_exe, is_under_excluded_prefix,
};
use crate::metadata::read_declared_apps;
use crate::pe::{HostArch, PeMetadata, PeSubsystem, inspect_pe_file};
use crate::pe_cache::PeScanCache;
use crate::scorer::{PASS_THRESHOLD, SECONDARY_SUITE_THRESHOLD, ScoringInput, score_candidate};
use crate::volume::{VolumeMount, resolve_root_path};

struct Candidate {
    entry: AppEntry,
    score: ScoreBreakdown,
    is_gui: bool,
    arch_rank: u8,
    sibling_key: String,
}

fn inspect_pe_cached(
    path: &Path,
    known_meta: Option<&Metadata>,
    pe_cache: Option<&mut PeScanCache>,
) -> Option<PeMetadata> {
    if let Some(cache) = pe_cache {
        cache.inspect_or_fetch(path, known_meta)
    } else {
        inspect_pe_file(path)
    }
}

pub fn scan_portable_root(
    root: &PortableRoot,
    mounts: &[VolumeMount],
    host_arch: HostArch,
    excluded_paths: &[PathBuf],
    is_ignored_dir: &dyn Fn(&str) -> bool,
    is_blacklisted_file: &dyn Fn(&str) -> bool,
) -> Vec<AppEntry> {
    scan_portable_root_with_cache(
        root,
        mounts,
        host_arch,
        excluded_paths,
        is_ignored_dir,
        is_blacklisted_file,
        None,
    )
    .0
}

/// Scans a single portable root using an optional incremental [`PeScanCache`] and returns
/// `(discovered_entries, online_root_prefix)` so callers can safely prune deleted cache entries
/// only under roots that were online during this pass.
pub fn scan_portable_root_with_cache(
    root: &PortableRoot,
    mounts: &[VolumeMount],
    host_arch: HostArch,
    excluded_paths: &[PathBuf],
    is_ignored_dir: &dyn Fn(&str) -> bool,
    is_blacklisted_file: &dyn Fn(&str) -> bool,
    mut pe_cache: Option<&mut PeScanCache>,
) -> (Vec<AppEntry>, Option<String>) {
    if !root.enabled {
        return (Vec::new(), None);
    }
    let live_root = resolve_root_path(root, mounts);
    if !live_root.is_dir() {
        return (Vec::new(), None);
    }
    let excluded_prefixes = build_excluded_prefixes(&live_root, excluded_paths);
    if is_under_excluded_prefix(&live_root, &excluded_prefixes) {
        return (Vec::new(), None);
    }
    let online_prefix = normalize_windows_path(&live_root);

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

            let (arch_rank, arch_tag) = if let Some(pe) =
                inspect_pe_cached(&decl.exe_path, None, pe_cache.as_deref_mut())
            {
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

        // Reuse Windows `FindNextFileW` directory-entry metadata directly without opening the file.
        let dir_meta = entry.metadata().ok();
        let Some(pe) = inspect_pe_cached(path, dir_meta.as_ref(), pe_cache.as_deref_mut()) else {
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

    (
        selected,
        (!online_prefix.is_empty()).then_some(online_prefix),
    )
}

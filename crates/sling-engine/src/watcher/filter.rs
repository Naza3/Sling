use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};
use notify::{Event, EventKind};
use parking_lot::RwLock;
use sling_core::{
    normalize_windows_path, path_has_prefix_normalized, push_normalized_path_variants,
};

/// Extensions of runtime data/config/log/cache files that cannot represent an app folder
/// when `RemoveKind::Any` / `RenameMode::From` fallback runs without extended Win32 file attributes.
const KNOWN_NON_APP_EXTS: &[&str] = &[
    "json",
    "log",
    "txt",
    "md",
    "db",
    "db-wal",
    "db-shm",
    "db-journal",
    "sqlite",
    "sqlite3",
    "sqlite-wal",
    "sqlite-shm",
    "sqlite3-wal",
    "sqlite3-shm",
    "journal",
    "wal",
    "shm",
    "tmp",
    "temp",
    "bak",
    "old",
    "ini",
    "cfg",
    "conf",
    "toml",
    "yaml",
    "yml",
    "xml",
    "csv",
    "dat",
    "bin",
    "cache",
    "lock",
    "lck",
    "pid",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "ico",
    "svg",
    "bmp",
    "pdf",
    "zip",
    "7z",
    "rar",
    "tar",
    "gz",
    "dll",
    "pdb",
    "pak",
    "ldb",
    "sst",
    "dmp",
    "etl",
    "reg",
    "part",
    "crdownload",
    "download",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchedRoot {
    raw_norm: String,
    canon_norm: Option<String>,
    apply_ignored_dirs: bool,
}

#[derive(Clone, Copy)]
enum PathAction {
    Create(CreateKind),
    Remove(RemoveKind),
    RenameFrom,
    RenameTo,
    RenameAny,
    DataModify,
}

/// Path and event filter preventing self-triggering feedback loops (when Sling's own `data/`
/// lives inside a watched portable root, including via junctions/`subst`/8.3 aliases) and
/// ignoring runtime noise (`.db-wal`, `.log`, `settings.json`, browser extension manifests,
/// app caches/temps) from running portable apps.
#[derive(Clone, Debug, Default)]
pub struct WatchFilter {
    excluded_prefixes: Vec<String>,
    ignored_dirs: HashSet<String>,
    watched_roots: Arc<RwLock<Vec<WatchedRoot>>>,
}

impl WatchFilter {
    pub fn new(excluded_dirs: &[PathBuf], ignored_dirs: &[String]) -> Self {
        let mut excluded_prefixes = Vec::new();
        for dir in excluded_dirs {
            push_normalized_path_variants(&mut excluded_prefixes, dir);
        }
        let ignored_set = ignored_dirs
            .iter()
            .map(|d| d.trim().to_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
        Self {
            excluded_prefixes,
            ignored_dirs: ignored_set,
            watched_roots: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub fn add_watched_root(&self, dir: &Path, apply_ignored_dirs: bool) {
        let raw_norm = normalize_windows_path(dir);
        if raw_norm.is_empty() {
            return;
        }
        let canon_norm = fs::canonicalize(dir)
            .ok()
            .map(|c| normalize_windows_path(&c))
            .filter(|c| !c.is_empty() && c != &raw_norm);
        self.add_watched_root_normalized(raw_norm, canon_norm, apply_ignored_dirs);
    }

    pub(super) fn add_watched_root_normalized(
        &self,
        raw_norm: String,
        canon_norm: Option<String>,
        apply_ignored_dirs: bool,
    ) {
        let mut guard = self.watched_roots.write();
        if let Some(existing) = guard.iter_mut().find(|r| r.raw_norm == raw_norm) {
            existing.canon_norm = existing.canon_norm.take().or(canon_norm);
            // If a directory is both a system root and portable root, never hide system entries.
            existing.apply_ignored_dirs &= apply_ignored_dirs;
            return;
        }
        guard.push(WatchedRoot {
            raw_norm,
            canon_norm,
            apply_ignored_dirs,
        });
    }

    pub fn is_excluded(&self, path: &Path) -> bool {
        let norm = normalize_windows_path(path);
        if self.is_norm_excluded(&norm) {
            return true;
        }
        if let Ok(canon) = fs::canonicalize(path) {
            let canon_norm = normalize_windows_path(&canon);
            if self.is_norm_excluded(&canon_norm) {
                return true;
            }
        }
        false
    }

    fn is_norm_excluded(&self, norm: &str) -> bool {
        self.excluded_prefixes
            .iter()
            .any(|pref| path_has_prefix_normalized(norm, pref))
    }

    /// Returns `true` strictly when `event` could affect discovered launch targets or metadata.
    pub fn is_relevant_event(&self, event: &Event) -> bool {
        // OS ReadDirectoryChangesW 64 KiB buffer overflow signals `Flag::Rescan` with empty paths.
        if event.need_rescan() {
            return true;
        }
        if event.paths.is_empty() {
            return false;
        }

        // Snapshot watched roots briefly so the read lock is NEVER held across any `path.is_dir()`.
        let roots = self.watched_roots.read().clone();

        match event.kind {
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                event.paths.iter().enumerate().any(|(idx, p)| {
                    let act = if idx == 0 {
                        PathAction::RenameFrom
                    } else {
                        PathAction::RenameTo
                    };
                    self.is_relevant_path(p, act, &roots)
                })
            }
            _ => {
                let Some(action) = classify_event_kind(event.kind) else {
                    return false;
                };
                event
                    .paths
                    .iter()
                    .any(|p| self.is_relevant_path(p, action, &roots))
            }
        }
    }

    fn is_relevant_path(&self, path: &Path, action: PathAction, roots: &[WatchedRoot]) -> bool {
        let norm = normalize_windows_path(path);
        if norm.is_empty() || self.is_norm_excluded(&norm) {
            return false;
        }

        let matched = longest_matching_root(&norm, roots);
        let (apply_ignored_dirs, rel_segments) = match matched {
            Some((root, matched_prefix)) => {
                let Some(rest) = norm
                    .strip_prefix(matched_prefix)
                    .and_then(|s| s.strip_prefix('\\'))
                else {
                    // Event is on the watched root itself (e.g. root deleted or moved).
                    return matches!(
                        action,
                        PathAction::Remove(_) | PathAction::RenameFrom | PathAction::RenameAny
                    );
                };
                // Alias-safe self-exclusion (junction / `subst` / 8.3 short-path root): translate
                // into `canon_norm` purely in memory with zero per-event filesystem syscalls.
                if let Some(canon) = root.canon_norm.as_deref()
                    && matched_prefix == root.raw_norm
                {
                    let translated = format!("{canon}\\{rest}");
                    if self.is_norm_excluded(&translated) {
                        return false;
                    }
                }
                let segs: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
                (root.apply_ignored_dirs, segs)
            }
            None => {
                let segs: Vec<&str> = norm.split('\\').filter(|s| !s.is_empty()).collect();
                (true, segs)
            }
        };

        let Some(&file_name) = rel_segments.last() else {
            return false;
        };
        let ancestors = &rel_segments[..rel_segments.len() - 1];
        if (file_name.starts_with('.') && file_name != ".sling.toml")
            || ancestors.iter().any(|seg| {
                seg.starts_with('.') || (apply_ignored_dirs && self.ignored_dirs.contains(*seg))
            })
        {
            return false;
        }

        let rel_depth = rel_segments.len();
        let parent_dir = ancestors.last().copied();
        let in_matched_root = matched.is_some();

        // 1) Launchable targets & depth-scoped explicit portable/Scoop metadata files.
        if is_discoverable_file(file_name, parent_dir, rel_depth, in_matched_root) {
            return true;
        }

        // 2) Content edits and kernel-classified file create/remove for non-discoverable files
        //    never alter the application index (zero `path.is_dir()` syscalls).
        if matches!(
            action,
            PathAction::DataModify
                | PathAction::Create(CreateKind::File)
                | PathAction::Remove(RemoveKind::File)
        ) || !in_matched_root
            || (apply_ignored_dirs && self.ignored_dirs.contains(file_name))
        {
            return false;
        }

        // 3) Structural directory changes (creating, moving, renaming, or removing app folders).
        match action {
            PathAction::Create(CreateKind::Folder) | PathAction::Remove(RemoveKind::Folder) => {
                rel_depth <= 3
            }
            PathAction::Create(CreateKind::Any) | PathAction::RenameTo => {
                rel_depth <= 3 && path.is_dir()
            }
            PathAction::Remove(RemoveKind::Any)
            | PathAction::RenameFrom
            | PathAction::RenameAny => rel_depth == 1 && !has_known_non_app_extension(file_name),
            _ => false,
        }
    }
}

fn classify_event_kind(kind: EventKind) -> Option<PathAction> {
    match kind {
        EventKind::Create(ck) => Some(PathAction::Create(ck)),
        EventKind::Remove(rk) => Some(PathAction::Remove(rk)),
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => Some(PathAction::RenameFrom),
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => Some(PathAction::RenameTo),
        EventKind::Modify(ModifyKind::Name(RenameMode::Any)) => Some(PathAction::RenameAny),
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => Some(PathAction::DataModify),
        EventKind::Access(_)
        | EventKind::Other
        | EventKind::Any
        | EventKind::Modify(ModifyKind::Metadata(_) | ModifyKind::Other | ModifyKind::Name(_)) => {
            None
        }
    }
}

fn is_discoverable_file(
    lower_name: &str,
    parent_dir: Option<&str>,
    rel_depth: usize,
    in_matched_root: bool,
) -> bool {
    if lower_name.ends_with(".exe") || lower_name.ends_with(".lnk") || lower_name.ends_with(".shim")
    {
        return true;
    }
    match lower_name {
        ".sling.toml" | "manifest.json" => !in_matched_root || rel_depth <= 2,
        "appinfo.ini" => !in_matched_root || (rel_depth <= 4 && parent_dir == Some("appinfo")),
        _ => false,
    }
}

fn has_known_non_app_extension(lower_name: &str) -> bool {
    let Some((_, ext)) = lower_name.rsplit_once('.') else {
        return false;
    };
    KNOWN_NON_APP_EXTS.contains(&ext)
}

fn longest_matching_root<'a>(
    norm_path: &str,
    roots: &'a [WatchedRoot],
) -> Option<(&'a WatchedRoot, &'a str)> {
    let mut best: Option<(&WatchedRoot, &str)> = None;
    for root in roots {
        for cand in std::iter::once(root.raw_norm.as_str()).chain(root.canon_norm.as_deref()) {
            if path_has_prefix_normalized(norm_path, cand)
                && best.is_none_or(|(_, cur)| cand.len() > cur.len())
            {
                best = Some((root, cand));
            }
        }
    }
    best
}

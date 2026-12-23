use std::path::{Path, PathBuf};

use serde::Serialize;
use sling_core::{
    AiConfidence, AiConfig, AppId, CategoryDef, SourceKind, normalize_category_id,
    normalize_windows_path, path_has_prefix_normalized,
};
use sling_portable::PeScanCache;

use super::local_cues::{
    is_shared_or_root_dir, read_local_package_cues, read_short_readme_hint, sanitize_description,
    sanitize_short_field,
};
use crate::store::IndexedApp;

const AI_MAX_INCREMENTAL_PER_RUN: usize = 120;
const AI_MAX_REORGANIZE_PER_RUN: usize = 500;

/// Controls which applications are eligible for an AI enrichment pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiEnrichScope {
    /// Only apps that have no AI or offline-catalog summary yet.
    #[default]
    UnenrichedOnly,
    /// Unenriched apps PLUS apps previously classified with `Low` confidence or invalid/missing category.
    IncludeLowConfidence,
    /// Re-classify all non-hidden apps according to the user's current category groups
    /// (manual `user_overrides.category` always stays untouched!).
    ReorganizeAll,
}

/// Privacy-safe outbound metadata item: strictly stripped of local paths, usernames,
/// usage history, personal aliases, and internal IDs, while carrying rich local cues.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SanitizedCandidate {
    pub idx: usize,
    pub name: String,
    pub exe: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub product: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub desc: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub readme: String,
    pub source: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub web_hint: String,
}

/// Builds a strictly redacted list of `(AppId, SanitizedCandidate)` pairs ready for AI
/// classification while honoring hidden status, excluded roots (both raw & resolved targets),
/// excluded app IDs, and scope.
pub fn build_sanitized_candidates(
    apps: &[IndexedApp],
    cfg: &AiConfig,
    categories: &[CategoryDef],
    portable_roots: &[PathBuf],
    scope: AiEnrichScope,
    mut pe_cache: Option<&mut PeScanCache>,
) -> Vec<(AppId, SanitizedCandidate)> {
    let excluded_roots: Vec<String> = cfg
        .excluded_roots
        .iter()
        .map(|r| normalize_windows_path(Path::new(r)))
        .filter(|r| !r.is_empty())
        .collect();
    let max_per_run = match scope {
        AiEnrichScope::ReorganizeAll => AI_MAX_REORGANIZE_PER_RUN,
        _ => AI_MAX_INCREMENTAL_PER_RUN,
    };

    let mut out = Vec::new();
    for app in apps {
        if app.hidden || app.entry.source == SourceKind::Command {
            continue;
        }
        if !is_eligible_for_scope(app, scope, categories) {
            continue;
        }
        if cfg
            .excluded_app_ids
            .iter()
            .any(|id| id == app.entry.id.as_str())
        {
            continue;
        }
        if is_excluded_by_roots(app, &excluded_roots) {
            continue;
        }

        let target = app.entry.effective_target_path();
        let mut exe = String::new();
        let mut product = String::new();
        let mut publisher = String::new();
        let mut desc = sanitize_description(&app.entry.description);
        let mut folder = String::new();
        let mut homepage = String::new();
        let mut readme = String::new();

        // Distinct parameterized instances (browser Web Apps / PWAs / profiles / script wrappers)
        // share a host binary like `firefox.exe` or `cmd.exe`: omit host binary PE/folder/package
        // cues so the LLM classifies the shortcut by its own name and description.
        if !app.entry.distinct_instance {
            exe = target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect::<String>();

            // Read PE VS_VERSION_INFO via incremental cache (honoring cached negative hits without
            // re-opening known non-PE binaries from disk).
            if target
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                let pe_meta = match pe_cache.as_deref_mut() {
                    Some(cache) => cache.inspect_or_fetch(target, None),
                    None => sling_portable::pe::inspect_pe_file(target),
                };
                if let Some(pe) = pe_meta {
                    if let Some(p) = pe.version.product_name.as_deref() {
                        product = sanitize_short_field(p, 60);
                    }
                    if let Some(c) = pe.version.company_name.as_deref() {
                        publisher = sanitize_short_field(c, 48);
                    }
                    if desc.is_empty()
                        && let Some(d) = pe.version.file_description.as_deref()
                    {
                        desc = sanitize_description(d);
                    }
                }
            }

            folder = extract_safe_app_folder(target, portable_roots);
            if let Some(parent) = target.parent()
                && parent.is_dir()
                && !is_shared_or_root_dir(parent, portable_roots)
            {
                let cues = read_local_package_cues(parent);
                if desc.is_empty() && !cues.description.is_empty() {
                    desc = cues.description;
                }
                if publisher.is_empty() && !cues.publisher.is_empty() {
                    publisher = cues.publisher;
                }
                homepage = cues.homepage;
                if desc.is_empty() && homepage.is_empty() {
                    readme = read_short_readme_hint(parent);
                }
            }
        }

        let idx = out.len();
        out.push((
            app.entry.id.clone(),
            SanitizedCandidate {
                idx,
                name: app.entry.name.chars().take(60).collect(),
                exe,
                folder,
                product,
                publisher,
                desc,
                homepage,
                readme,
                source: source_tag(app.entry.source),
                web_hint: String::new(),
            },
        ));
        if out.len() >= max_per_run {
            break;
        }
    }
    out
}

fn is_excluded_by_roots(app: &IndexedApp, excluded_roots: &[String]) -> bool {
    if excluded_roots.is_empty() {
        return false;
    }
    let paths_to_check = [
        Some(app.entry.target_path.as_path()),
        app.entry.resolved_target.as_deref(),
        (!app.entry.working_dir.as_os_str().is_empty()).then_some(app.entry.working_dir.as_path()),
    ];
    for path in paths_to_check.into_iter().flatten() {
        let norm = normalize_windows_path(path);
        if !norm.is_empty()
            && excluded_roots
                .iter()
                .any(|root| path_has_prefix_normalized(&norm, root))
        {
            return true;
        }
    }
    false
}

fn is_eligible_for_scope(
    app: &IndexedApp,
    scope: AiEnrichScope,
    categories: &[CategoryDef],
) -> bool {
    let has_summary = app.ai_summary.as_deref().is_some_and(|s| !s.is_empty());
    match scope {
        AiEnrichScope::UnenrichedOnly => !has_summary,
        AiEnrichScope::IncludeLowConfidence => {
            if !has_summary || app.ai_confidence == Some(AiConfidence::Low) {
                return true;
            }
            let has_manual = app
                .custom_category
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
            if has_manual {
                return false;
            }
            app.ai_category
                .as_deref()
                .is_none_or(|c| normalize_category_id(c, categories).is_none())
        }
        AiEnrichScope::ReorganizeAll => true,
    }
}

fn source_tag(source: SourceKind) -> &'static str {
    match source {
        SourceKind::Portable => "portable",
        SourceKind::Installed => "installed",
        SourceKind::Scoop => "scoop",
        SourceKind::Uwp => "uwp",
        SourceKind::Command => "command",
    }
}

fn is_generic_folder_name(lower: &str) -> bool {
    const GENERIC: &[&str] = &[
        "",
        "bin",
        "app",
        "apps",
        "x64",
        "x86",
        "win64",
        "win32",
        "arm64",
        "current",
        "release",
        "dist",
        "program files",
        "program files (x86)",
        "start menu",
        "windows",
        "system32",
        "syswow64",
        "users",
        "appdata",
        "roaming",
        "local",
        "programs",
        "desktop",
        "downloads",
        "documents",
        "onedrive",
        "scoop",
        "windowsapps",
        "portable",
        "portableprogram",
        "portableprograms",
        "portableapps",
        "tools",
        "software",
        "shims",
    ];
    GENERIC.contains(&lower)
}

/// Extracts only the single immediate meaningful app folder name, stopping strictly before
/// `Users\<username>`, `%USERPROFILE%`, shared folders, configured portable roots, or drive roots.
fn extract_safe_app_folder(target: &Path, portable_roots: &[PathBuf]) -> String {
    let mut cur = target.parent();
    for _ in 0..3 {
        let Some(dir) = cur else { break };
        if is_shared_or_root_dir(dir, portable_roots) {
            // Never ascend past user profile / shared folder / portable root (would expose usernames!).
            return String::new();
        }
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            break;
        };
        let trimmed = name.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !trimmed.is_empty()
            && !trimmed.contains(':')
            && !is_generic_folder_name(&lower)
            && !lower.starts_with("app-")
        {
            return trimmed.chars().take(48).collect();
        }
        cur = dir.parent();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use sling_core::{AiConfig, AppEntry, AppId, SourceKind, default_categories};

    use super::*;

    #[test]
    fn distinct_instance_omits_host_binary_exe_and_folder_cues_from_ai_candidates() {
        let app = IndexedApp {
            entry: AppEntry {
                id: AppId::new("lnk::webapp-ai"),
                source: SourceKind::Installed,
                name: "Bilibili".into(),
                subtitle: String::new(),
                description: "Video site shortcut".into(),
                target_path: PathBuf::from(r"C:\StartMenu\Web Apps\Bilibili.lnk"),
                working_dir: PathBuf::from(r"C:\Program Files\Mozilla Firefox"),
                version: None,
                aliases: Vec::new(),
                category: Some("Installed".into()),
                tags: vec!["installed".into(), "start-menu".into()],
                icon_key: None,
                score: None,
                usb_relative: false,
                resolved_target: Some(PathBuf::from(
                    r"C:\Program Files\Mozilla Firefox\firefox.exe",
                )),
                distinct_instance: true,
            },
            custom_name: None,
            custom_aliases: Vec::new(),
            custom_category: None,
            custom_cwd: None,
            ai_category: None,
            ai_summary: None,
            ai_keywords: Vec::new(),
            ai_source_model: None,
            ai_confidence: None,
            pinned: false,
            hidden: false,
            launch_count: 0,
            last_launched_at: None,
            frecency_score: 0.0,
        };
        let cfg = AiConfig::default();
        let cats = default_categories();
        let candidates = build_sanitized_candidates(
            &[app],
            &cfg,
            &cats,
            &[],
            AiEnrichScope::UnenrichedOnly,
            None,
        );
        assert_eq!(candidates.len(), 1);
        let (_, cand) = &candidates[0];
        assert_eq!(cand.name, "Bilibili");
        assert_eq!(cand.desc, "Video site shortcut");
        assert!(
            cand.exe.is_empty(),
            "distinct Web App must not leak host exe"
        );
        assert!(
            cand.folder.is_empty(),
            "distinct Web App must not leak host folder"
        );
        assert!(cand.product.is_empty());
        assert!(cand.publisher.is_empty());
    }
}

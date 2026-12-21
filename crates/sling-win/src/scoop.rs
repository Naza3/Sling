use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sling_core::{AppEntry, AppId, SourceKind};

/// Resolves user/global Scoop roots (`$SCOOP`, `%USERPROFILE%\scoop`, `$SCOOP_GLOBAL`).
pub fn scoop_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(scoop) = env::var("SCOOP") {
        let p = PathBuf::from(scoop);
        if p.is_dir() {
            roots.push(p);
        }
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("scoop");
        if p.is_dir() && !roots.contains(&p) {
            roots.push(p);
        }
    }
    if let Ok(global) = env::var("SCOOP_GLOBAL") {
        let p = PathBuf::from(global);
        if p.is_dir() && !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

pub fn discover_scoop_apps() -> Vec<AppEntry> {
    let mut all = Vec::new();
    for root in scoop_roots() {
        all.extend(discover_scoop_in_root(&root));
    }
    all
}

pub fn discover_scoop_in_root(scoop_root: &Path) -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen_bins: HashSet<String> = HashSet::new();

    let apps_dir = scoop_root.join("apps");
    if let Ok(read_dir) = fs::read_dir(&apps_dir) {
        for app_entry in read_dir.flatten() {
            let app_dir = app_entry.path();
            if !app_dir.is_dir() {
                continue;
            }
            let Some(app_name) = app_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if app_name.eq_ignore_ascii_case("scoop") {
                continue;
            }

            let current_dir = app_dir.join("current");
            let manifest_path = current_dir.join("manifest.json");
            let Ok(raw) = fs::read_to_string(&manifest_path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };

            let version = manifest
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_string);
            let description = manifest
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Scoop managed application")
                .to_string();

            // 1) Prefer GUI shortcuts declared in manifest.json (`shortcuts: [[target, name, ...]]`)
            let mut added_for_app = false;
            if let Some(shortcuts) = manifest.get("shortcuts").and_then(Value::as_array) {
                for sc in shortcuts {
                    let Some(arr) = sc.as_array() else { continue };
                    let Some(rel_target) = arr.first().and_then(Value::as_str) else {
                        continue;
                    };
                    let display = arr
                        .get(1)
                        .and_then(Value::as_str)
                        .unwrap_or(app_name)
                        .to_string();
                    let target_path = current_dir.join(rel_target);
                    if !target_path.is_file() {
                        continue;
                    }
                    let bin_key = target_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(app_name)
                        .to_ascii_lowercase();
                    seen_bins.insert(bin_key.clone());
                    let working_dir = target_path
                        .parent()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| current_dir.clone());

                    entries.push(AppEntry {
                        id: AppId::new(format!(
                            "scoop::{}::{}",
                            app_name.to_ascii_lowercase(),
                            bin_key
                        )),
                        source: SourceKind::Scoop,
                        name: display,
                        subtitle: format!("Scoop · {}", target_path.display()),
                        description: description.clone(),
                        target_path,
                        working_dir,
                        version: version.clone(),
                        aliases: vec![app_name.to_ascii_lowercase()],
                        category: Some("Scoop".into()),
                        tags: vec!["scoop".into()],
                        icon_key: None,
                        score: None,
                        usb_relative: false,
                        resolved_target: None,
                        distinct_instance: false,
                    });
                    added_for_app = true;
                }
            }

            // 2) Fallback to `bin` entries declared in manifest.json
            if !added_for_app && let Some(bins) = manifest.get("bin") {
                for rel_bin in extract_bin_targets(bins) {
                    let target_path = current_dir.join(&rel_bin);
                    if !target_path.is_file() {
                        continue;
                    }
                    let bin_name = target_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(app_name)
                        .to_ascii_lowercase();
                    seen_bins.insert(bin_name.clone());
                    let working_dir = target_path
                        .parent()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| current_dir.clone());

                    entries.push(AppEntry {
                        id: AppId::new(format!(
                            "scoop::{}::{}",
                            app_name.to_ascii_lowercase(),
                            bin_name
                        )),
                        source: SourceKind::Scoop,
                        name: format!("{app_name} (Scoop)"),
                        subtitle: format!("Scoop · {}", target_path.display()),
                        description: description.clone(),
                        target_path,
                        working_dir,
                        version: version.clone(),
                        aliases: vec![
                            app_name.to_ascii_lowercase(),
                            bin_name.trim_end_matches(".exe").to_string(),
                        ],
                        category: Some("Scoop".into()),
                        tags: vec!["scoop".into(), "cli".into()],
                        icon_key: None,
                        score: None,
                        usb_relative: false,
                        resolved_target: None,
                        distinct_instance: false,
                    });
                }
            }
        }
    }

    // 3) Pick up any remaining `.exe` shims not already covered by `apps/*/current/manifest.json`
    let shims_dir = scoop_root.join("shims");
    if let Ok(read_dir) = fs::read_dir(&shims_dir) {
        for shim in read_dir.flatten() {
            let path = shim.path();
            if !path.is_file() {
                continue;
            }
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = file_name.to_ascii_lowercase();
            if seen_bins.contains(&lower) {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&lower);
            let (resolved_target, distinct_instance) = parse_scoop_shim_meta(&path);
            entries.push(AppEntry {
                id: AppId::new(format!("scoop::shim::{}", stem.to_ascii_lowercase())),
                source: SourceKind::Scoop,
                name: format!("{stem} (Scoop)"),
                subtitle: format!("Scoop shim · {}", path.display()),
                description: "Scoop command shim".into(),
                target_path: path.clone(),
                working_dir: shims_dir.clone(),
                version: None,
                aliases: vec![stem.to_ascii_lowercase()],
                category: Some("Scoop".into()),
                tags: vec!["scoop".into(), "shim".into()],
                icon_key: None,
                score: None,
                usb_relative: false,
                resolved_target,
                distinct_instance,
            });
        }
    }

    entries
}

/// Parses a sibling `<name>.shim` file (`path = "..."`, `args = ...`) next to a Scoop shim `.exe`.
/// Returns `(resolved_target, distinct_instance)`: when `args` is non-empty (e.g. a Python/Java
/// script wrapper shim), `distinct_instance` is `true` so Tier 1 dedup never collapses separate
/// parameterized shims into their host interpreter.
pub(crate) fn parse_scoop_shim_meta(shim_exe_path: &Path) -> (Option<PathBuf>, bool) {
    let shim_file = shim_exe_path.with_extension("shim");
    let Ok(raw) = fs::read_to_string(&shim_file) else {
        return (None, false);
    };
    let mut target: Option<PathBuf> = None;
    let mut has_args = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let key_trimmed = key.trim();
        let cleaned = val.trim().trim_matches('"').trim();
        if key_trimmed.eq_ignore_ascii_case("path") && !cleaned.is_empty() && target.is_none() {
            let candidate = PathBuf::from(cleaned);
            target = if candidate.is_absolute() {
                Some(candidate)
            } else {
                shim_exe_path.parent().map(|p| p.join(candidate))
            };
        } else if key_trimmed.eq_ignore_ascii_case("args") && !cleaned.is_empty() {
            has_args = true;
        }
    }
    let distinct = target.is_some() && has_args;
    (target, distinct)
}

fn extract_bin_targets(val: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => {
            for item in items {
                match item {
                    Value::String(s) => out.push(s.clone()),
                    Value::Array(pair) => {
                        if let Some(first) = pair.first().and_then(Value::as_str) {
                            out.push(first.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_scoop_shortcuts_bins_and_shims() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // App with shortcuts
        let ev_cur = root.join("apps").join("everything").join("current");
        fs::create_dir_all(&ev_cur).unwrap();
        fs::write(ev_cur.join("Everything.exe"), b"").unwrap();
        fs::write(
            ev_cur.join("manifest.json"),
            r#"{"version":"1.4.1","description":"Search files","shortcuts":[["Everything.exe","Everything"]]}"#,
        )
        .unwrap();

        // App with bin array
        let lg_cur = root.join("apps").join("lazygit").join("current");
        fs::create_dir_all(&lg_cur).unwrap();
        fs::write(lg_cur.join("lazygit.exe"), b"").unwrap();
        fs::write(
            lg_cur.join("manifest.json"),
            r#"{"version":"0.45","description":"Git TUI","bin":["lazygit.exe"]}"#,
        )
        .unwrap();

        // Extra shim not in apps/
        let shims = root.join("shims");
        fs::create_dir_all(&shims).unwrap();
        fs::write(shims.join("lazygit.exe"), b"").unwrap(); // duplicate of bin -> skipped
        let rg_shim_exe = shims.join("rg.exe");
        fs::write(&rg_shim_exe, b"").unwrap(); // unique shim -> discovered
        fs::write(
            shims.join("rg.shim"),
            "path = \"D:\\Tools\\ripgrep\\rg.exe\"\nargs = \n",
        )
        .unwrap();
        let pytool_shim_exe = shims.join("pytool.exe");
        fs::write(&pytool_shim_exe, b"").unwrap();
        fs::write(
            shims.join("pytool.shim"),
            "path = \"C:\\Python312\\python.exe\"\nargs = \"C:\\Tools\\pytool.py\"\n",
        )
        .unwrap();

        let found = discover_scoop_in_root(root);
        let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.len(), 4, "found: {names:?}");
        assert!(names.contains(&"Everything"));
        assert!(names.contains(&"lazygit (Scoop)"));
        assert!(names.contains(&"rg (Scoop)"));
        assert!(names.contains(&"pytool (Scoop)"));
        let rg = found.iter().find(|e| e.name == "rg (Scoop)").unwrap();
        assert_eq!(
            rg.resolved_target.as_deref(),
            Some(Path::new(r"D:\Tools\ripgrep\rg.exe"))
        );
        assert!(!rg.distinct_instance);
        let pytool = found.iter().find(|e| e.name == "pytool (Scoop)").unwrap();
        assert_eq!(
            pytool.resolved_target.as_deref(),
            Some(Path::new(r"C:\Python312\python.exe"))
        );
        assert!(pytool.distinct_instance);
    }

    #[test]
    fn repo_scoop_manifest_is_valid_and_matches_crate_version() {
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("packaging")
            .join("scoop")
            .join("sling.json");
        let raw = fs::read_to_string(&manifest_path).expect("read packaging/scoop/sling.json");
        let json: Value = serde_json::from_str(&raw).expect("valid Scoop JSON manifest");

        assert_eq!(
            json.get("version").and_then(Value::as_str),
            Some(env!("CARGO_PKG_VERSION")),
            "Scoop manifest version must match Cargo workspace version"
        );
        assert_eq!(json.get("bin").and_then(Value::as_str), Some("sling.exe"));
        assert_eq!(json.get("persist").and_then(Value::as_str), Some("data"));
        assert_eq!(
            json.pointer("/license/identifier").and_then(Value::as_str),
            Some("MITNC-1.0")
        );
        assert!(
            json.pointer("/license/url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.ends_with("/blob/main/LICENSE")),
            "Scoop manifest license.url must point to the repository LICENSE file"
        );
        assert!(
            json.pointer("/architecture/64bit/url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.ends_with("-windows-x64-portable.zip")),
            "Scoop manifest must point to the self-portable Windows x64 archive"
        );
    }
}

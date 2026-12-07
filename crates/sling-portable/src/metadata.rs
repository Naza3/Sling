use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

/// Safely resolves a relative path declared in a portable metadata file so it cannot
/// escape `app_dir` via `..`, absolute paths, drive prefixes, or symlinks/junctions.
fn resolve_safe_subpath(app_dir: &Path, raw_rel: &str) -> Option<PathBuf> {
    let trimmed = raw_rel.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Check raw path AND backslash-normalized path to block `C:\...`, `\...`, `../...`
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    let normalized = trimmed.replace('\\', "/");
    let rel = Path::new(&normalized);
    if rel.is_absolute() {
        return None;
    }
    for comp in Path::new(trimmed).components().chain(rel.components()) {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    let candidate = app_dir.join(rel);
    let canon_root = fs::canonicalize(app_dir).ok()?;
    let canon_target = fs::canonicalize(&candidate).ok()?;
    if !canon_target.starts_with(&canon_root) {
        return None;
    }
    Some(candidate)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredApp {
    pub name: String,
    pub exe_path: PathBuf,
    pub working_dir: PathBuf,
    pub version: Option<String>,
    pub description: Option<String>,
    pub aliases: Vec<String>,
    pub category: Option<String>,
    pub spec_source: &'static str,
}

#[derive(Debug, Deserialize)]
struct SlingTomlFile {
    #[serde(default)]
    app: Vec<SlingTomlEntry>,
}

#[derive(Debug, Deserialize)]
struct SlingTomlEntry {
    name: String,
    exe: String,
    working_dir: Option<String>,
    version: Option<String>,
    description: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    category: Option<String>,
}

/// Scans an app folder for explicit portable metadata specs in priority order:
/// 1. `.sling.toml`
/// 2. PortableApps `App/AppInfo/appinfo.ini` or `AppInfo/appinfo.ini`
/// 3. Scoop `manifest.json`
pub fn read_declared_apps(app_dir: &Path) -> Vec<DeclaredApp> {
    let sling_toml = app_dir.join(".sling.toml");
    if sling_toml.is_file() {
        let parsed = parse_sling_toml(app_dir, &sling_toml);
        if !parsed.is_empty() {
            return parsed;
        }
    }

    for rel in ["App/AppInfo/appinfo.ini", "AppInfo/appinfo.ini"] {
        let ini_path = app_dir.join(rel);
        if ini_path.is_file()
            && let Some(app) = parse_portableapps_ini(app_dir, &ini_path)
        {
            return vec![app];
        }
    }

    let manifest_path = app_dir.join("manifest.json");
    if manifest_path.is_file() {
        let parsed = parse_scoop_manifest(app_dir, &manifest_path);
        if !parsed.is_empty() {
            return parsed;
        }
    }

    Vec::new()
}

fn parse_sling_toml(app_dir: &Path, path: &Path) -> Vec<DeclaredApp> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(doc) = toml::from_str::<SlingTomlFile>(&raw) else {
        return Vec::new();
    };

    doc.app
        .into_iter()
        .filter_map(|item| {
            let exe_path = resolve_safe_subpath(app_dir, &item.exe)?;
            if !exe_path.is_file() {
                return None;
            }
            let working_dir = match item.working_dir {
                Some(ref w) => {
                    let safe_wd = resolve_safe_subpath(app_dir, w)?;
                    if !safe_wd.is_dir() {
                        return None;
                    }
                    safe_wd
                }
                None => exe_path
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| app_dir.to_path_buf()),
            };
            Some(DeclaredApp {
                name: item.name,
                exe_path,
                working_dir,
                version: item.version,
                description: item.description,
                aliases: item.aliases,
                category: item.category,
                spec_source: ".sling.toml",
            })
        })
        .collect()
}

fn parse_portableapps_ini(app_dir: &Path, ini_path: &Path) -> Option<DeclaredApp> {
    let raw = fs::read_to_string(ini_path).ok()?;
    let mut section = String::new();
    let mut name: Option<String> = None;
    let mut description: Option<String> = None;
    let mut version: Option<String> = None;
    let mut start_exe: Option<String> = None;
    let mut category: Option<String> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        match (section.as_str(), key.as_str()) {
            ("details", "name") => name = Some(val.to_string()),
            ("details", "description") => description = Some(val.to_string()),
            ("details", "category") => category = Some(val.to_string()),
            ("version", "displayversion") => version = Some(val.to_string()),
            ("control", "start") => start_exe = Some(val.to_string()),
            _ => {}
        }
    }

    let start = start_exe?;
    let exe_path = resolve_safe_subpath(app_dir, &start)?;
    if !exe_path.is_file() {
        return None;
    }
    let display_name = name.unwrap_or_else(|| {
        exe_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Portable App")
            .to_string()
    });
    let working_dir = exe_path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| app_dir.to_path_buf());

    Some(DeclaredApp {
        name: display_name,
        exe_path,
        working_dir,
        version,
        description,
        aliases: Vec::new(),
        category,
        spec_source: "appinfo.ini",
    })
}

fn parse_scoop_manifest(app_dir: &Path, manifest_path: &Path) -> Vec<DeclaredApp> {
    let Ok(raw) = fs::read_to_string(manifest_path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };

    let version = val
        .get("version")
        .and_then(Value::as_str)
        .map(str::to_string);
    let description = val
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut out = Vec::new();
    if let Some(shortcuts) = val.get("shortcuts").and_then(Value::as_array) {
        for sc in shortcuts {
            let Some(arr) = sc.as_array() else { continue };
            let Some(rel) = arr.first().and_then(Value::as_str) else {
                continue;
            };
            let Some(exe_path) = resolve_safe_subpath(app_dir, rel) else {
                continue;
            };
            if !exe_path.is_file() {
                continue;
            }
            let name = arr
                .get(1)
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    exe_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string()
                });
            let working_dir = exe_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| app_dir.to_path_buf());
            out.push(DeclaredApp {
                name,
                exe_path,
                working_dir,
                version: version.clone(),
                description: description.clone(),
                aliases: Vec::new(),
                category: None,
                spec_source: "manifest.json",
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sling_toml_declaration() {
        let tmp = tempfile::tempdir().unwrap();
        let bin_dir = tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::write(bin_dir.join("tool.exe"), b"").unwrap();
        fs::write(
            tmp.path().join(".sling.toml"),
            r#"
[[app]]
name = "My Custom Tool"
exe = "bin/tool.exe"
aliases = ["mct", "工具"]
category = "DevTools"
"#,
        )
        .unwrap();

        let apps = read_declared_apps(tmp.path());
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "My Custom Tool");
        assert_eq!(apps[0].category.as_deref(), Some("DevTools"));
        assert_eq!(apps[0].aliases, vec!["mct", "工具"]);
    }

    #[test]
    fn parses_portableapps_appinfo_ini() {
        let tmp = tempfile::tempdir().unwrap();
        let info_dir = tmp.path().join("App").join("AppInfo");
        fs::create_dir_all(&info_dir).unwrap();
        fs::write(tmp.path().join("KeePassXCPortable.exe"), b"").unwrap();
        fs::write(
            info_dir.join("appinfo.ini"),
            "[Details]\nName=KeePassXC Portable\nCategory=Security\nDescription=Password manager\n[Version]\nDisplayVersion=2.7.9\n[Control]\nStart=KeePassXCPortable.exe\n",
        )
        .unwrap();

        let apps = read_declared_apps(tmp.path());
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "KeePassXC Portable");
        assert_eq!(apps[0].version.as_deref(), Some("2.7.9"));
        assert_eq!(apps[0].category.as_deref(), Some("Security"));
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths_in_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let outside_exe = tmp.path().join("outside.exe");
        fs::write(&outside_exe, b"MZ").unwrap();

        let app_dir = tmp.path().join("UntrustedApp");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("safe.exe"), b"MZ").unwrap();

        let abs_escaped = outside_exe.to_string_lossy().replace('\\', "\\\\");
        fs::write(
            app_dir.join(".sling.toml"),
            format!(
                r#"
[[app]]
name = "Traversal"
exe = "../outside.exe"

[[app]]
name = "Absolute"
exe = "{abs_escaped}"

[[app]]
name = "EscapingCwd"
exe = "safe.exe"
working_dir = ".."
"#
            ),
        )
        .unwrap();

        let apps = read_declared_apps(&app_dir);
        assert!(
            apps.is_empty(),
            "all traversal and escaping working_dir entries must be rejected, got: {apps:?}"
        );
    }
}

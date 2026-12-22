use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use sling_core::normalize_windows_path;

use super::lookup::{is_safe_github_owner, is_safe_slug};

const MAX_LOCAL_META_BYTES: usize = 32 * 1024;
const MAX_LOCAL_META_FILE_SIZE: u64 = 256 * 1024;
const MAX_README_BYTES: usize = 4 * 1024;
const MAX_README_FILE_SIZE: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub(super) struct LocalPackageCues {
    pub description: String,
    pub publisher: String,
    pub homepage: String,
}

/// Returns `true` if `s` contains a Windows drive path (`C:\`, `C:/`) or UNC prefix (`\\`, `//`).
pub(super) fn contains_local_path(s: &str) -> bool {
    if s.contains(":\\") || s.contains("\\\\") {
        return true;
    }
    let bytes = s.as_bytes();
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (i == 0 || (bytes[i - 1] != b':' && !bytes[i - 1].is_ascii_alphanumeric()))
        {
            return true;
        }
        if i + 2 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && bytes[i + 2] == b'/'
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && bytes.get(i + 3) != Some(&b'/')
        {
            return true;
        }
    }
    false
}

/// Strips filesystem paths and Sling's own boilerplate placeholders from descriptions before AI egress.
pub(super) fn sanitize_description(desc: &str) -> String {
    let trimmed = desc.trim();
    if contains_local_path(trimmed) || crate::dedup::is_boilerplate_desc(trimmed) {
        return String::new();
    }
    trimmed.chars().take(100).collect()
}

pub(super) fn sanitize_short_field(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || contains_local_path(trimmed)
        || trimmed.eq_ignore_ascii_case("TODO")
        || trimmed.starts_with("TODO:")
    {
        return String::new();
    }
    trimmed.chars().take(max_chars).collect()
}

/// Redacts a homepage/repository URL down to `github.com/owner/repo` or bare `host.tld` (no query/auth).
pub(super) fn sanitize_homepage_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("git+");
    let rest = if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else {
        return String::new();
    };
    let clean = rest.split(['?', '#']).next().unwrap_or_default();
    if clean.contains('@') {
        return String::new();
    }
    let mut parts = clean.split('/').filter(|s| !s.is_empty());
    let Some(host) = parts.next() else {
        return String::new();
    };
    let host_lower = host.to_ascii_lowercase();
    if !host_lower.contains('.') || host_lower.starts_with("localhost") {
        return String::new();
    }
    if (host_lower == "github.com" || host_lower == "www.github.com")
        && let (Some(owner), Some(repo)) = (parts.next(), parts.next())
    {
        let repo = repo.trim_end_matches(".git");
        if is_safe_github_owner(owner) && is_safe_slug(repo) {
            return format!("github.com/{owner}/{repo}")
                .chars()
                .take(72)
                .collect();
        }
    }
    host_lower.chars().take(48).collect()
}

/// Returns `true` if `dir` is a shared user/system/root folder where sibling `README.md` or
/// `package.json` could belong to unrelated personal documents rather than a dedicated app package.
pub(super) fn is_shared_or_root_dir(dir: &Path, portable_roots: &[PathBuf]) -> bool {
    // Drive root (`C:\`) or missing file name.
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    let lower = name.trim().to_ascii_lowercase();
    const SHARED: &[&str] = &[
        "desktop",
        "downloads",
        "documents",
        "users",
        "public",
        "onedrive",
        "windows",
        "system32",
        "syswow64",
        "program files",
        "program files (x86)",
        "programdata",
        "appdata",
        "roaming",
        "local",
        "temp",
        "tmp",
        "shims",
        "scoop",
        "windowsapps",
        "start menu",
        "programs",
    ];
    if SHARED.contains(&lower.as_str()) {
        return true;
    }
    // Direct child of `Users` (i.e. `C:\Users\<username>`).
    if dir
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|p| p.eq_ignore_ascii_case("users"))
    {
        return true;
    }
    let norm_dir = normalize_windows_path(dir);
    if let Ok(profile) = std::env::var("USERPROFILE")
        && !profile.is_empty()
        && normalize_windows_path(Path::new(&profile)) == norm_dir
    {
        return true;
    }
    portable_roots
        .iter()
        .any(|r| normalize_windows_path(r) == norm_dir)
}

/// Safely reads at most `max_read` bytes from `candidate` strictly contained inside `root_dir`,
/// rejecting symlinks/reparse points on both the leaf and any intermediate directories.
pub(super) fn read_safe_contained_utf8(
    root_dir: &Path,
    candidate: &Path,
    max_read: usize,
    max_file_size: u64,
) -> Option<String> {
    let rel = candidate.strip_prefix(root_dir).ok()?;
    let mut cur = root_dir.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        let meta = fs::symlink_metadata(&cur).ok()?;
        if meta.file_type().is_symlink() {
            return None;
        }
    }
    let leaf_meta = fs::symlink_metadata(candidate).ok()?;
    if !leaf_meta.file_type().is_file() || leaf_meta.len() > max_file_size {
        return None;
    }
    let canon_root = fs::canonicalize(root_dir).ok()?;
    let canon_file = fs::canonicalize(candidate).ok()?;
    if !canon_file.starts_with(&canon_root) {
        return None;
    }
    let file = File::open(&canon_file).ok()?;
    let mut buf = Vec::with_capacity(max_read.min(4096));
    file.take(max_read as u64).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub(super) fn read_local_package_cues(dir: &Path) -> LocalPackageCues {
    let mut cues = LocalPackageCues::default();
    for path in [
        dir.join("manifest.json"),
        dir.join("package.json"),
        dir.join("resources").join("app").join("package.json"),
    ] {
        let Some(raw) =
            read_safe_contained_utf8(dir, &path, MAX_LOCAL_META_BYTES, MAX_LOCAL_META_FILE_SIZE)
        else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if cues.description.is_empty()
            && let Some(d) = val.get("description").and_then(|v| v.as_str())
        {
            cues.description = sanitize_description(d);
        }
        if cues.homepage.is_empty() {
            let url = val
                .get("homepage")
                .and_then(|v| v.as_str())
                .or_else(|| val.get("repository").and_then(|v| v.as_str()))
                .or_else(|| val.pointer("/repository/url").and_then(|v| v.as_str()));
            if let Some(u) = url {
                cues.homepage = sanitize_homepage_url(u);
            }
        }
        if !cues.description.is_empty() && !cues.homepage.is_empty() {
            return cues;
        }
    }
    for ini_path in [
        dir.join("App").join("AppInfo").join("appinfo.ini"),
        dir.join("appinfo.ini"),
    ] {
        let Some(raw) = read_safe_contained_utf8(
            dir,
            &ini_path,
            MAX_LOCAL_META_BYTES,
            MAX_LOCAL_META_FILE_SIZE,
        ) else {
            continue;
        };
        for (k, v) in raw.lines().filter_map(|l| l.split_once('=')) {
            match k.trim().to_ascii_lowercase().as_str() {
                "description" if cues.description.is_empty() => {
                    cues.description = sanitize_description(v);
                }
                "publisher" if cues.publisher.is_empty() => {
                    cues.publisher = sanitize_short_field(v, 48);
                }
                "homepage" if cues.homepage.is_empty() => {
                    cues.homepage = sanitize_homepage_url(v);
                }
                _ => {}
            }
        }
    }
    cues
}

pub(super) fn read_short_readme_hint(dir: &Path) -> String {
    let Ok(entries) = fs::read_dir(dir) else {
        return String::new();
    };
    let readme_path = entries.flatten().map(|e| e.path()).find(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            let lower = n.to_ascii_lowercase();
            lower == "readme.md" || lower == "readme.txt" || lower == "readme"
        })
    });
    let Some(path) = readme_path else {
        return String::new();
    };
    let Some(raw) = read_safe_contained_utf8(dir, &path, MAX_README_BYTES, MAX_README_FILE_SIZE)
    else {
        return String::new();
    };

    let mut summary = String::new();
    for line in raw.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim();
        if cleaned.is_empty()
            || cleaned.starts_with("![")
            || cleaned.starts_with("[![")
            || cleaned.starts_with("<img")
            || cleaned.starts_with("<p")
            || cleaned.starts_with("```")
            || contains_local_path(cleaned)
        {
            continue;
        }
        if !summary.is_empty() {
            summary.push(' ');
        }
        summary.push_str(cleaned);
        if summary.chars().count() >= 120 {
            break;
        }
    }
    summary.chars().take(120).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_local_path_catches_backslash_forward_slash_and_unc() {
        assert!(contains_local_path(r"C:\Users\Alice\app.exe"));
        assert!(contains_local_path("C:/Users/Alice/app.exe"));
        assert!(contains_local_path(r"\\fileserver\share\app.exe"));
        assert!(contains_local_path("//fileserver/share/app.exe"));
        assert!(contains_local_path("See //fileserver/share/app.exe now"));
        assert!(!contains_local_path("https://github.com/owner/repo"));
        assert!(!contains_local_path("Fast lightweight < 2MB viewer"));
        assert!(sanitize_description("Registered in Windows App Paths").is_empty());
        assert!(sanitize_description("Scoop managed application").is_empty());
        assert!(sanitize_description("Scoop command shim").is_empty());
        assert!(sanitize_description("Windows Store / MSIX packaged app (App!Id)").is_empty());
    }

    #[test]
    fn shared_and_root_dirs_block_user_personal_and_portable_root_folders() {
        let roots = vec![PathBuf::from(r"D:\PortableApps")];
        assert!(is_shared_or_root_dir(
            Path::new(r"C:\Users\Alice\Desktop"),
            &roots
        ));
        assert!(is_shared_or_root_dir(
            Path::new(r"C:\Users\Alice\Downloads"),
            &roots
        ));
        assert!(is_shared_or_root_dir(Path::new(r"C:\Users\Alice"), &roots));
        assert!(is_shared_or_root_dir(
            Path::new(r"C:\Windows\System32"),
            &roots
        ));
        assert!(is_shared_or_root_dir(Path::new(r"D:\PortableApps"), &roots));
        assert!(is_shared_or_root_dir(Path::new(r"D:\"), &roots));
        assert!(!is_shared_or_root_dir(
            Path::new(r"D:\PortableApps\HexTool"),
            &roots
        ));
    }

    #[test]
    fn read_safe_contained_utf8_blocks_parent_escape_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let app_dir = tmp.path().join("MyApp");
        let outside_file = tmp.path().join("secret.txt");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(&outside_file, "TOP_SECRET_DATA").unwrap();
        let legit = app_dir.join("README.md");
        fs::write(&legit, "# MyApp\nSafe portable tool").unwrap();

        assert!(
            read_safe_contained_utf8(&app_dir, &legit, 1024, 8192)
                .is_some_and(|s| s.contains("Safe portable tool"))
        );
        // Escape via `..` outside root_dir must fail containment check.
        assert!(
            read_safe_contained_utf8(&app_dir, &app_dir.join("..").join("secret.txt"), 1024, 8192)
                .is_none()
        );

        #[cfg(windows)]
        {
            let link_path = app_dir.join("package.json");
            if std::os::windows::fs::symlink_file(&outside_file, &link_path).is_ok() {
                assert!(
                    read_safe_contained_utf8(&app_dir, &link_path, 1024, 8192).is_none(),
                    "symlink escaping app directory must be rejected"
                );
            }
        }
    }
}

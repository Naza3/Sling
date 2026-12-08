use std::path::{Component, Path, PathBuf};

use crate::{GITHUB_RELEASES_PAGE_URL, SemVer, is_safe_web_url};

const TRUSTED_DOWNLOAD_PREFIX: &str = "https://github.com/Naza3/Sling/releases/download/";

/// Official GitHub release object-storage hosts permitted as HTTPS redirect targets when
/// downloading verified Sling release assets.
const TRUSTED_GITHUB_CDN_HOSTS: &[&str] = &[
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// Windows system directory names (first path segment) that `--apply-update` must never target.
const PROTECTED_SYSTEM_ROOT_SEGMENTS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
];

/// External Windows package manager owning the current `sling.exe` installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManagerKind {
    Scoop,
    WinGet,
}

impl PackageManagerKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Scoop => "Scoop",
            Self::WinGet => "WinGet",
        }
    }

    pub fn upgrade_command(self) -> &'static str {
        match self {
            Self::Scoop => "scoop update sling",
            Self::WinGet => "winget upgrade Sling.Sling",
        }
    }
}

/// Verified, extracted `sling.exe` staged locally and ready for atomic exit-to-install replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedUpdate {
    /// Normalized SemVer string without leading `v` (e.g. `"0.2.0"`).
    pub version: String,
    /// Absolute path to the staged `sling.exe` binary under Sling's `updates/` folder.
    pub staged_exe: PathBuf,
    /// Lowercase 64-character hex SHA-256 digest of the staged `sling.exe` binary.
    pub sha256_hex: String,
}

/// Detects whether `exe_path` resides under a Scoop or WinGet (user or machine scope) managed
/// directory so Sling never overwrites a package-manager-tracked executable in place.
pub fn detect_package_manager_for_exe(exe_path: &Path) -> Option<PackageManagerKind> {
    let normalized = exe_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.contains("/scoop/apps/sling/") || normalized.contains("/scoop/shims/") {
        return Some(PackageManagerKind::Scoop);
    }
    if normalized.contains("/winget/packages/") || normalized.contains("/winget/links/") {
        return Some(PackageManagerKind::WinGet);
    }
    None
}

/// Returns the canonical Windows x64 release ZIP filename for `version` and storage mode.
pub fn release_asset_filename(version: &str, portable_mode: bool) -> Option<String> {
    let ver = SemVer::parse(version)?;
    let suffix = if portable_mode { "-portable" } else { "" };
    Some(format!("sling-v{ver}-windows-x64{suffix}.zip"))
}

/// Returns the canonical GitHub Releases download URL for the matching Windows x64 ZIP archive.
pub fn release_asset_download_url(version: &str, portable_mode: bool) -> Option<String> {
    let ver = SemVer::parse(version)?;
    let filename = release_asset_filename(version, portable_mode)?;
    Some(format!(
        "{GITHUB_RELEASES_PAGE_URL}/download/v{ver}/{filename}"
    ))
}

/// Returns the canonical GitHub Releases download URL for `SHA256SUMS.txt`.
pub fn release_checksums_url(version: &str) -> Option<String> {
    let ver = SemVer::parse(version)?;
    Some(format!(
        "{GITHUB_RELEASES_PAGE_URL}/download/v{ver}/SHA256SUMS.txt"
    ))
}

/// Strictly allowlists canonical Sling GitHub Release asset download URLs:
/// `https://github.com/Naza3/Sling/releases/download/v<safe-tag>/<safe-filename>`.
pub fn is_trusted_release_asset_url(raw: &str) -> bool {
    if !is_safe_web_url(raw) || raw.contains('%') || raw.contains('\\') {
        return false;
    }
    let Some(rest) = raw
        .get(..TRUSTED_DOWNLOAD_PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(TRUSTED_DOWNLOAD_PREFIX))
        .map(|_| &raw[TRUSTED_DOWNLOAD_PREFIX.len()..])
    else {
        return false;
    };
    let Some((tag, filename)) = rest.split_once('/') else {
        return false;
    };
    if filename.contains('/') {
        return false;
    }
    is_safe_path_segment(tag) && is_safe_path_segment(filename)
}

/// Strictly allowlists official GitHub release object-storage HTTPS redirect destinations.
pub fn is_trusted_github_cdn_url(raw: &str) -> bool {
    if !is_safe_web_url(raw) || raw.contains('\\') {
        return false;
    }
    let Some(rest) = raw
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("https://"))
        .map(|_| &raw[8..])
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return false;
    }
    let lower_host = authority.to_ascii_lowercase();
    TRUSTED_GITHUB_CDN_HOSTS.contains(&lower_host.as_str())
}

/// Parses a standard `SHA256SUMS.txt` file (tolerating an optional UTF-8 BOM) and returns the
/// unique lowercase 64-hex SHA-256 digest matching `asset_filename`.
pub fn parse_sha256sums_for_asset(sums_text: &str, asset_filename: &str) -> Option<String> {
    let target = asset_filename.trim();
    if target.is_empty() {
        return None;
    }
    let cleaned_text = sums_text.strip_prefix('\u{feff}').unwrap_or(sums_text);
    let mut found: Option<String> = None;
    for raw_line in cleaned_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        if parts.next().is_some() || !is_valid_sha256_hex(hash_raw) {
            continue;
        }
        let without_star = name_raw.strip_prefix('*').unwrap_or(name_raw);
        let normalized_name = without_star.strip_prefix("./").unwrap_or(without_star);
        if normalized_name.eq_ignore_ascii_case(target) {
            let lower_hash = hash_raw.to_ascii_lowercase();
            match &found {
                Some(prev) if prev != &lower_hash => return None,
                Some(_) => {}
                None => found = Some(lower_hash),
            }
        }
    }
    found
}

/// Validates a 64-character ASCII hexadecimal SHA-256 string.
pub fn is_valid_sha256_hex(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates that a `--target` path passed to the `--apply-update` helper is a safe, local
/// drive-letter `sling.exe` path (rejects UNC shares, Win32 device namespaces, traversal,
/// drive-root files, Windows system trees, and Scoop/WinGet package directories).
pub fn is_safe_apply_update_target(path: &Path) -> bool {
    let Some(raw) = path.to_str() else {
        return false;
    };
    if raw.contains('\0') || raw.contains('*') {
        return false;
    }

    // Permit canonical `\\?\C:\...` verbatim local drive prefix, but reject UNC / device paths.
    let stripped = if let Some(after) = raw.strip_prefix(r"\\?\") {
        if after.len() < 3
            || !after.as_bytes()[0].is_ascii_alphabetic()
            || after.as_bytes()[1] != b':'
            || after.as_bytes()[2] != b'\\'
        {
            return false;
        }
        after
    } else if raw.starts_with(r"\\") || raw.starts_with("//") {
        return false;
    } else {
        raw
    };

    if stripped.contains('?') {
        return false;
    }
    let bytes = stripped.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }

    let clean_path = Path::new(stripped);
    let mut normal_segments: Vec<String> = Vec::new();
    for comp in clean_path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {}
            Component::CurDir | Component::ParentDir => return false,
            Component::Normal(seg) => {
                let Some(s) = seg.to_str() else {
                    return false;
                };
                normal_segments.push(s.to_ascii_lowercase());
            }
        }
    }
    // Reject repeated separators (`C:\\sling.exe`, `C://Windows/...`) and drive-root files (`C:\sling.exe`).
    let tail_after_drive = &stripped[3..];
    if tail_after_drive.contains(r"\\")
        || tail_after_drive.contains("//")
        || tail_after_drive.contains(r"\/")
        || tail_after_drive.contains(r"/\")
        || tail_after_drive.starts_with(['\\', '/'])
    {
        return false;
    }
    if normal_segments.len() < 2 {
        return false;
    }
    if normal_segments.last().map(String::as_str) != Some("sling.exe") {
        return false;
    }
    if PROTECTED_SYSTEM_ROOT_SEGMENTS.contains(&normal_segments[0].as_str()) {
        return false;
    }

    detect_package_manager_for_exe(clean_path).is_none()
}

fn is_safe_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && !seg.contains("..")
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_scoop_and_winget_user_and_machine_install_paths() {
        assert_eq!(
            detect_package_manager_for_exe(Path::new(
                r"C:\Users\Naza\scoop\apps\sling\current\sling.exe"
            )),
            Some(PackageManagerKind::Scoop)
        );
        assert_eq!(
            detect_package_manager_for_exe(Path::new(
                r"C:\Users\Naza\AppData\Local\Microsoft\WinGet\Packages\Sling.Sling_Microsoft.Winget.Source_8wekyb3d8bbwe\sling.exe"
            )),
            Some(PackageManagerKind::WinGet)
        );
        assert_eq!(
            detect_package_manager_for_exe(Path::new(
                r"C:\Program Files\WinGet\Packages\Sling.Sling\sling.exe"
            )),
            Some(PackageManagerKind::WinGet)
        );
        assert_eq!(
            detect_package_manager_for_exe(Path::new(r"D:\Portable\Sling\sling.exe")),
            None
        );
    }

    #[test]
    fn allowlists_canonical_download_and_github_cdn_urls_strictly() {
        let port_url = release_asset_download_url("0.2.0", true).unwrap();
        assert_eq!(
            port_url,
            "https://github.com/Naza3/Sling/releases/download/v0.2.0/sling-v0.2.0-windows-x64-portable.zip"
        );
        assert!(is_trusted_release_asset_url(&port_url));
        assert!(is_trusted_release_asset_url(
            &release_checksums_url("0.2.0").unwrap()
        ));

        for bad in [
            "http://github.com/Naza3/Sling/releases/download/v0.2.0/sling.zip",
            "https://github.com/Naza3/Sling/releases/download/%2e%2e/evil.zip",
            "https://github.com/Naza3/Sling/releases/download/v0.2.0/a/b.zip",
            "https://github.com/evil/Sling/releases/download/v0.2.0/sling.zip",
            "https://github.com/Naza3/Sling/releases/download/v0.2.0/sling.zip?x=1",
        ] {
            assert!(
                !is_trusted_release_asset_url(bad),
                "bad asset URL must be rejected: {bad}"
            );
        }

        assert!(is_trusted_github_cdn_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/123?sig=abc"
        ));
        assert!(is_trusted_github_cdn_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/file"
        ));
        for bad_cdn in [
            "http://objects.githubusercontent.com/file",
            "https://objects.githubusercontent.com.evil.com/file",
            "https://evil-objects.githubusercontent.com/file",
            "https://user@objects.githubusercontent.com/file",
            "https://objects.githubusercontent.com:8443/file",
        ] {
            assert!(
                !is_trusted_github_cdn_url(bad_cdn),
                "bad CDN URL must be rejected: {bad_cdn}"
            );
        }
    }

    #[test]
    fn parses_sha256sums_with_bom_and_rejects_malformed_or_conflicting_entries() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let sums = format!(
            "\u{feff}{h1}  sling-v0.2.0-windows-x64.zip\n{h2} *sling-v0.2.0-windows-x64-portable.zip\n"
        );
        assert_eq!(
            parse_sha256sums_for_asset(&sums, "sling-v0.2.0-windows-x64-portable.zip").as_deref(),
            Some(h2.as_str())
        );
        assert_eq!(
            parse_sha256sums_for_asset(&sums, "SLING-V0.2.0-WINDOWS-X64.ZIP").as_deref(),
            Some(h1.as_str())
        );
        assert!(parse_sha256sums_for_asset(&sums, "missing.zip").is_none());

        let conflicting = format!(
            "{h1}  sling-v0.2.0-windows-x64-portable.zip\n{h2}  sling-v0.2.0-windows-x64-portable.zip\n"
        );
        assert!(
            parse_sha256sums_for_asset(&conflicting, "sling-v0.2.0-windows-x64-portable.zip")
                .is_none()
        );
    }

    #[test]
    fn validates_apply_update_target_path_blocking_unc_device_and_system_trees() {
        assert!(is_safe_apply_update_target(Path::new(
            r"D:\Portable\Sling\sling.exe"
        )));
        assert!(is_safe_apply_update_target(Path::new(
            r"\\?\D:\Portable\Sling\sling.exe"
        )));

        for rejected in [
            "sling.exe",
            r"D:\sling.exe",
            r"C:\.\sling.exe",
            r"C:\\sling.exe",
            r"C:\.\Windows\System32\sling.exe",
            r"C:\\Windows\System32\sling.exe",
            r"D:\Portable\Sling\other.exe",
            r"D:\Portable\..\Sling\sling.exe",
            r"\\attacker\share\sling.exe",
            r"//attacker/share/sling.exe",
            r"\\?\UNC\attacker\share\sling.exe",
            r"\\.\C:\Portable\sling.exe",
            r"C:\Windows\System32\sling.exe",
            r"C:\Program Files\Sling\sling.exe",
            r"C:\Program Files (x86)\Sling\sling.exe",
            r"C:\ProgramData\Sling\sling.exe",
            r"C:\Users\Naza\scoop\apps\sling\current\sling.exe",
            r"C:\Program Files\WinGet\Packages\Sling\sling.exe",
        ] {
            assert!(
                !is_safe_apply_update_target(Path::new(rejected)),
                "disallowed target must be rejected: {rejected}"
            );
        }
    }
}

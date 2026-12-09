use std::fs;
use std::path::{Path, PathBuf};

use crate::{SlingError, SlingResult};

/// Whether Sling stores all config, SQLite DB, and icon caches alongside the executable
/// (Direction 5A) or under the OS local app data directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageMode {
    Portable,
    Standard,
}

impl StorageMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Standard => "standard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoragePaths {
    pub mode: StorageMode,
    pub root_dir: PathBuf,
    pub config_file: PathBuf,
    pub database_file: PathBuf,
    pub icon_cache_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl StoragePaths {
    /// Detects runtime storage paths using the current executable directory and OS local data dir.
    pub fn detect() -> SlingResult<Self> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .ok_or(SlingError::StorageUnavailable)?;
        Self::detect_for_dir(&exe_dir)
    }

    /// Detects runtime storage paths for an explicit installation directory (preserving 5A portable
    /// detection when called from a staged helper living under `<root>/updates/<version>/`).
    pub fn detect_for_dir(exe_dir: &Path) -> SlingResult<Self> {
        if exe_dir.join("portable").exists() || exe_dir.join("data").is_dir() {
            return Ok(Self::from_root(StorageMode::Portable, exe_dir.join("data")));
        }
        let fallback_local_data = dirs::data_local_dir().ok_or(SlingError::StorageUnavailable)?;
        Ok(Self::detect_from(exe_dir, &fallback_local_data))
    }

    /// Pure, deterministic storage mode resolver (easy to unit-test without touching OS paths).
    ///
    /// Portable mode activates if either `<exe_dir>/portable` (file) or `<exe_dir>/data` (dir) exists.
    pub fn detect_from(exe_dir: &Path, fallback_local_data: &Path) -> Self {
        let portable_marker = exe_dir.join("portable");
        let local_data_dir = exe_dir.join("data");
        let is_portable = portable_marker.exists() || local_data_dir.is_dir();

        let (mode, root_dir) = if is_portable {
            (StorageMode::Portable, local_data_dir)
        } else {
            (StorageMode::Standard, fallback_local_data.join("Sling"))
        };

        Self::from_root(mode, root_dir)
    }

    pub fn from_root(mode: StorageMode, root_dir: PathBuf) -> Self {
        let config_file = root_dir.join("config.toml");
        let database_file = root_dir.join("sling.db");
        let icon_cache_dir = root_dir.join("cache").join("icons");
        let logs_dir = root_dir.join("logs");
        Self {
            mode,
            root_dir,
            config_file,
            database_file,
            icon_cache_dir,
            logs_dir,
        }
    }

    /// Primary rolling log file path (`<root_dir>/logs/sling.log`).
    pub fn log_file(&self) -> PathBuf {
        self.logs_dir.join("sling.log")
    }

    /// Directory used to stage verified update executables prior to exit-to-install (`<root_dir>/updates`).
    pub fn updates_dir(&self) -> PathBuf {
        self.root_dir.join("updates")
    }

    /// Ensures the root data, icon cache, and log directories exist on disk.
    pub fn ensure_dirs(&self) -> SlingResult<()> {
        for dir in [&self.root_dir, &self.icon_cache_dir, &self.logs_dir] {
            fs::create_dir_all(dir).map_err(|source| SlingError::IoPath {
                path: dir.clone(),
                source,
            })?;
        }
        Ok(())
    }
}

/// Normalizes a Windows path lexically for case-insensitive prefix comparisons:
/// converts `/` to `\`, handles verbatim (`\\?\`, `\\.\`) and verbatim UNC (`\\?\UNC\`)
/// prefixes case-insensitively, collapses `.` / `..` / duplicate `\`, trims trailing `\`,
/// and applies Unicode `.to_lowercase()` matching NTFS case folding.
pub fn normalize_windows_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let lower_bytes = raw.as_bytes();

    let (is_unc, rest) = if lower_bytes.len() >= 8
        && (lower_bytes[..8].eq_ignore_ascii_case(br"\\?\unc\")
            || lower_bytes[..8].eq_ignore_ascii_case(br"\\.\unc\"))
    {
        (true, &raw[8..])
    } else if raw.starts_with(r"\\?\") || raw.starts_with(r"\\.\") {
        (false, &raw[4..])
    } else if let Some(stripped) = raw.strip_prefix(r"\\") {
        (true, stripped)
    } else {
        (false, raw.as_str())
    };

    let mut parts: Vec<&str> = Vec::new();
    let mut min_len = if is_unc { 2usize } else { 0usize };
    let mut saw_first = false;

    for seg in rest.split('\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if !saw_first {
            saw_first = true;
            if !is_unc
                && seg.len() == 2
                && seg.as_bytes()[0].is_ascii_alphabetic()
                && seg.as_bytes()[1] == b':'
            {
                min_len = 1;
            }
        }
        if seg == ".." {
            if parts.len() > min_len && parts.last() != Some(&"..") {
                parts.pop();
            } else if !is_unc && min_len == 0 {
                parts.push(seg);
            }
        } else {
            parts.push(seg);
        }
    }

    let joined = if is_unc {
        if parts.is_empty() {
            String::new()
        } else {
            format!("\\\\{}", parts.join("\\"))
        }
    } else {
        parts.join("\\")
    };
    joined.to_lowercase()
}

/// Returns `true` iff `norm_path` equals `norm_prefix` or lies strictly beneath it on a
/// `\` component boundary (both inputs must come from [`normalize_windows_path`]).
pub fn path_has_prefix_normalized(norm_path: &str, norm_prefix: &str) -> bool {
    if norm_prefix.is_empty() {
        return false;
    }
    norm_path == norm_prefix
        || norm_path
            .strip_prefix(norm_prefix)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Appends the normalized raw path and (when resolvable and distinct) canonicalized path to `out`.
pub fn push_normalized_path_variants(out: &mut Vec<String>, path: &Path) {
    let norm = normalize_windows_path(path);
    if !norm.is_empty() && !out.contains(&norm) {
        out.push(norm);
    }
    if let Ok(canon) = fs::canonicalize(path) {
        let canon_norm = normalize_windows_path(&canon);
        if !canon_norm.is_empty() && !out.contains(&canon_norm) {
            out.push(canon_norm);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_standard_mode_by_default() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("bin");
        let local_app_data = tmp.path().join("local");
        fs::create_dir_all(&exe_dir).unwrap();

        let paths = StoragePaths::detect_from(&exe_dir, &local_app_data);
        assert_eq!(paths.mode, StorageMode::Standard);
        assert_eq!(paths.root_dir, local_app_data.join("Sling"));
        assert_eq!(
            paths.config_file,
            local_app_data.join("Sling").join("config.toml")
        );
        assert_eq!(
            paths.database_file,
            local_app_data.join("Sling").join("sling.db")
        );
    }

    #[test]
    fn detects_portable_mode_with_marker_file() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("usb");
        let local_app_data = tmp.path().join("local");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::write(exe_dir.join("portable"), b"").unwrap();

        let paths = StoragePaths::detect_from(&exe_dir, &local_app_data);
        assert_eq!(paths.mode, StorageMode::Portable);
        assert_eq!(paths.root_dir, exe_dir.join("data"));
    }

    #[test]
    fn detects_portable_mode_with_data_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("usb");
        let local_app_data = tmp.path().join("local");
        fs::create_dir_all(exe_dir.join("data")).unwrap();

        let paths = StoragePaths::detect_from(&exe_dir, &local_app_data);
        assert_eq!(paths.mode, StorageMode::Portable);
        assert_eq!(
            paths.icon_cache_dir,
            exe_dir.join("data").join("cache").join("icons")
        );
        assert_eq!(paths.logs_dir, exe_dir.join("data").join("logs"));
        assert_eq!(
            paths.log_file(),
            exe_dir.join("data").join("logs").join("sling.log")
        );

        paths.ensure_dirs().unwrap();
        assert!(paths.icon_cache_dir.is_dir());
        assert!(paths.logs_dir.is_dir());
    }

    #[test]
    fn normalizes_verbatim_unc_dots_mixed_slashes_and_unicode_case() {
        assert_eq!(
            normalize_windows_path(Path::new(r"\\?\UNC\MyServer\Share\Portable\.\Sling\data\")),
            r"\\myserver\share\portable\sling\data"
        );
        assert_eq!(
            normalize_windows_path(Path::new(r"\\MyServer\Share\Portable\A\..\Sling\data")),
            r"\\myserver\share\portable\sling\data"
        );
        assert_eq!(
            normalize_windows_path(Path::new(r"//?\D:/Portable//.\Sub/../Sling/Data/")),
            r"d:\portable\sling\data"
        );
        assert_eq!(
            normalize_windows_path(Path::new(r"D:\Übungen\Sling\Data")),
            normalize_windows_path(Path::new(r"d:\übungen\sling\data"))
        );
        assert!(path_has_prefix_normalized(
            r"d:\portable\sling\data\sling.db",
            r"d:\portable\sling\data"
        ));
        assert!(!path_has_prefix_normalized(
            r"d:\portable\sling\data2\tool.exe",
            r"d:\portable\sling\data"
        ));
        assert!(path_has_prefix_normalized(r"d:\foo.exe", r"d:"));
        assert_eq!(
            normalize_windows_path(Path::new(r"\\?\UNC\Srv\Sh\..\..\..\Escape")),
            r"\\srv\sh\escape"
        );
        assert_eq!(
            normalize_windows_path(Path::new(r"..\..\a\b\..\c")),
            r"..\..\a\c"
        );
    }
}

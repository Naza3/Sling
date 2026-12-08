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
}

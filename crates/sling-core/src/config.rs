use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{PortableRoot, SlingError, SlingResult, ViewMode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlingConfig {
    pub hotkey: String,
    pub theme: ThemePreference,
    pub default_view: ViewMode,
    pub show_inspector: bool,
    pub launch_at_startup: bool,
    pub max_scan_depth: usize,
    pub portable_roots: Vec<PortableRoot>,
    pub ignored_dirs: Vec<String>,
    pub ignored_file_patterns: Vec<String>,
}

impl Default for SlingConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".to_string(),
            theme: ThemePreference::Dark,
            default_view: ViewMode::SearchList,
            show_inspector: true,
            launch_at_startup: false,
            max_scan_depth: 3,
            portable_roots: Vec::new(),
            ignored_dirs: vec![
                "node_modules".into(),
                "locales".into(),
                "jre".into(),
                "resources".into(),
                "__pycache__".into(),
                "cache".into(),
                "temp".into(),
                "redist".into(),
                "drivers".into(),
            ],
            ignored_file_patterns: vec![
                "unins*".into(),
                "*setup*".into(),
                "*update*".into(),
                "*updater*".into(),
                "*helper*".into(),
                "crashpad*".into(),
                "vc_redist*".into(),
                "elevate*".into(),
                "bugreport*".into(),
            ],
        }
    }
}

impl SlingConfig {
    /// Loads `config.toml`, falling back cleanly to defaults if the file is missing OR
    /// corrupted (backing up a corrupt file to `config.toml.corrupt` so Sling never crashes on boot).
    pub fn load_or_default(path: &Path) -> SlingResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path).map_err(|source| SlingError::IoPath {
            path: path.to_path_buf(),
            source,
        })?;
        match toml::from_str(&raw) {
            Ok(cfg) => Ok(cfg),
            Err(_) => {
                let backup = path.with_extension("toml.corrupt");
                let _ = fs::rename(path, backup);
                Ok(Self::default())
            }
        }
    }

    pub fn save(&self, path: &Path) -> SlingResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| SlingError::IoPath {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let encoded = toml::to_string_pretty(self)?;
        fs::write(path, encoded).map_err(|source| SlingError::IoPath {
            path: path.to_path_buf(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn config_roundtrip_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("config.toml");

        let mut cfg = SlingConfig {
            hotkey: "Ctrl+Space".into(),
            ..SlingConfig::default()
        };
        cfg.portable_roots.push(PortableRoot {
            root_id: "d-portable".into(),
            label: "D Portable".into(),
            path: PathBuf::from(r"D:\Portable"),
            volume_serial: Some("A1B2-C3D4".into()),
            max_depth: 3,
            enabled: true,
        });

        cfg.save(&cfg_path).unwrap();
        let loaded = SlingConfig::load_or_default(&cfg_path).unwrap();
        assert_eq!(cfg, loaded);
    }

    #[test]
    fn missing_config_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        let loaded = SlingConfig::load_or_default(&tmp.path().join("missing.toml")).unwrap();
        assert_eq!(loaded, SlingConfig::default());
    }

    #[test]
    fn corrupt_config_backs_up_and_recovers_with_default() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        fs::write(&cfg_path, "this is = [not valid toml").unwrap();

        let loaded = SlingConfig::load_or_default(&cfg_path).unwrap();
        assert_eq!(loaded, SlingConfig::default());
        assert!(tmp.path().join("config.toml.corrupt").is_file());
    }
}

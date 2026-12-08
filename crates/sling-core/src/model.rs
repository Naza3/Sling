use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Stable cross-rescan identifier for an indexed item.
///
/// Format examples:
/// - `portable::<root_id>::<normalized_rel_path>`
/// - `lnk::<canonical_path_hash>`
/// - `uwp::<aumid>`
/// - `scoop::<app>::<bin>`
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AppId(pub String);

impl AppId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn portable(root_id: &str, rel_path: &str) -> Self {
        let normalized = rel_path.replace('\\', "/").to_ascii_lowercase();
        Self(format!("portable::{root_id}::{normalized}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Portable,
    Installed,
    Scoop,
    Uwp,
    Command,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Portable => "Portable",
            Self::Installed => "Installed",
            Self::Scoop => "Scoop",
            Self::Uwp => "UWP",
            Self::Command => "Command",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Portable => "便携包",
            Self::Installed => "已安装",
            Self::Scoop => "Scoop",
            Self::Uwp => "商店应用",
            Self::Command => "快捷命令",
        }
    }

    pub fn label_for(self, lang: crate::UiLanguage) -> &'static str {
        match lang {
            crate::UiLanguage::ZhCn => self.label_zh(),
            crate::UiLanguage::EnUs => self.label(),
        }
    }
}

/// Content-addressed icon cache identifier (typically `hash(path + mtime)`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IconKey(pub String);

/// Explainable PE heuristic breakdown for portable `.exe` scoring.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub pe_gui_points: i32,
    pub icon_points: i32,
    pub version_info_points: i32,
    pub name_affinity_points: i32,
    pub depth_points: i32,
    pub metadata_override_points: i32,
}

impl ScoreBreakdown {
    pub fn total(&self) -> i32 {
        self.pe_gui_points
            + self.icon_points
            + self.version_info_points
            + self.name_affinity_points
            + self.depth_points
            + self.metadata_override_points
    }
}

/// How an application or command is executed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub target_path: PathBuf,
    pub working_dir: Option<PathBuf>,
    pub args: Vec<String>,
    pub run_as_admin: bool,
}

impl LaunchSpec {
    /// Portable-safe working directory: explicit override or target executable parent directory.
    pub fn effective_working_dir(&self) -> Option<PathBuf> {
        self.working_dir
            .clone()
            .or_else(|| self.target_path.parent().map(PathBuf::from))
    }
}

/// Configured portable root directory monitored by Sling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableRoot {
    pub root_id: String,
    pub label: String,
    pub path: PathBuf,
    pub volume_serial: Option<String>,
    pub max_depth: usize,
    pub enabled: bool,
}

/// Discovered entry produced by `sling-portable` or `sling-win` before user overrides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: AppId,
    pub source: SourceKind,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub target_path: PathBuf,
    pub working_dir: PathBuf,
    pub version: Option<String>,
    pub aliases: Vec<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub icon_key: Option<IconKey>,
    pub score: Option<ScoreBreakdown>,
    pub usb_relative: bool,
    /// Optional resolved executable path used for cross-source deduplication when `target_path`
    /// is a launcher wrapper (e.g. a parameterized `.lnk` or Scoop `.shim`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_target: Option<PathBuf>,
    /// Marks a parameterized shortcut as a standalone instance (e.g. Chrome/Edge PWA
    /// `--app-id=...`, custom browser profile, or script launcher) exempt from cross-entry merge.
    #[serde(default)]
    pub distinct_instance: bool,
}

impl AppEntry {
    /// Returns the resolved underlying executable path when known, otherwise `target_path`.
    pub fn effective_target_path(&self) -> &Path {
        self.resolved_target.as_deref().unwrap_or(&self.target_path)
    }
}

/// User-authored persistent overrides separated from automatic rescans.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserOverride {
    pub app_id: AppId,
    pub custom_name: Option<String>,
    pub aliases: Vec<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub custom_args: Option<Vec<String>>,
    pub custom_cwd: Option<PathBuf>,
    pub pinned: bool,
    pub hidden: bool,
}

/// Dual-mode UI view state (Direction 2B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    SearchList,
    CategoryGrid,
}

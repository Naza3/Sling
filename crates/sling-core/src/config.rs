use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::{
    AiConfig, CategoryDef, EverythingConfig, PortableRoot, SlingError, SlingResult, UpdateConfig,
    ViewMode, WebShortcut, default_categories, default_web_shortcuts,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

/// Active resolved UI language (always concrete: Simplified Chinese or English).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiLanguage {
    #[default]
    ZhCn,
    EnUs,
}

impl UiLanguage {
    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }
}

/// User-configured UI language preference (`Auto` follows OS locale).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePreference {
    #[default]
    Auto,
    ZhCn,
    EnUs,
}

impl LanguagePreference {
    pub const ALL: [Self; 3] = [Self::Auto, Self::ZhCn, Self::EnUs];

    /// Resolves `Auto` against a BCP-47 locale tag (e.g. `"zh-CN"`, `"zh-Hans"`, `"en-US"`).
    pub fn resolve(self, system_locale: &str) -> UiLanguage {
        match self {
            Self::ZhCn => UiLanguage::ZhCn,
            Self::EnUs => UiLanguage::EnUs,
            Self::Auto => {
                let lower = system_locale.trim().to_ascii_lowercase();
                if lower.starts_with("zh") {
                    UiLanguage::ZhCn
                } else {
                    UiLanguage::EnUs
                }
            }
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match (self, lang) {
            (Self::Auto, UiLanguage::ZhCn) => "跟随系统",
            (Self::Auto, UiLanguage::EnUs) => "Auto (System)",
            (Self::ZhCn, _) => "简体中文",
            (Self::EnUs, _) => "English",
        }
    }
}

/// Window backdrop material (Win11 Acrylic default; Win10 falls back gracefully to Blur).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropStyle {
    #[default]
    Acrylic,
    Mica,
    MicaAlt,
    Blur,
    Solid,
}

impl BackdropStyle {
    pub const ALL: [Self; 5] = [
        Self::Acrylic,
        Self::Mica,
        Self::MicaAlt,
        Self::Blur,
        Self::Solid,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Acrylic => "Acrylic 毛玻璃",
            Self::Mica => "Mica 云母",
            Self::MicaAlt => "MicaAlt 深云母",
            Self::Blur => "经典模糊",
            Self::Solid => "纯实色",
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::ZhCn => self.label_zh(),
            UiLanguage::EnUs => match self {
                Self::Acrylic => "Acrylic",
                Self::Mica => "Mica",
                Self::MicaAlt => "Mica Alt",
                Self::Blur => "Classic Blur",
                Self::Solid => "Solid",
            },
        }
    }
}

/// User-session residency mode (Direction ADR-08; live-switchable with zero service install).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResidencyMode {
    #[default]
    Tray,
    BackgroundSilent,
    OnDemand,
}

impl ResidencyMode {
    pub const ALL: [Self; 3] = [Self::Tray, Self::BackgroundSilent, Self::OnDemand];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Tray => "系统托盘常驻",
            Self::BackgroundSilent => "无托盘静默常驻",
            Self::OnDemand => "按需退出（不常驻）",
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::ZhCn => self.label_zh(),
            UiLanguage::EnUs => match self {
                Self::Tray => "System Tray",
                Self::BackgroundSilent => "Silent Resident",
                Self::OnDemand => "On-Demand (Exit)",
            },
        }
    }

    pub fn shows_tray(self) -> bool {
        matches!(self, Self::Tray)
    }

    pub fn stays_resident(self) -> bool {
        !matches!(self, Self::OnDemand)
    }
}

/// Launcher default presentation mode:
/// - `Standard`: floating detail view showing pinned + recently used apps immediately on open.
/// - `Compact`: Raycast-style single floating search bar that expands downward on query input.
/// - `Fullscreen`: macOS Launchpad-style edge-to-edge blurred app gallery covering the taskbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherLayoutMode {
    #[default]
    Standard,
    Compact,
    Fullscreen,
}

impl LauncherLayoutMode {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Compact, Self::Fullscreen];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Standard => "悬浮详情",
            Self::Compact => "悬浮极简",
            Self::Fullscreen => "全屏启动台",
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::ZhCn => self.label_zh(),
            UiLanguage::EnUs => match self {
                Self::Standard => "Floating",
                Self::Compact => "Compact",
                Self::Fullscreen => "Fullscreen",
            },
        }
    }

    pub fn is_fullscreen(self) -> bool {
        matches!(self, Self::Fullscreen)
    }
}

/// Cross-source duplicate application collapsing policy.
///
/// Physical duplicates pointing to the same canonical executable are always merged; this policy
/// controls how distinct copies of the same logical app (e.g. Start Menu installed vs. Portable
/// package) are collapsed and which source wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeduplicationPolicy {
    /// Smart cross-source dedup preferring `Portable > Scoop > StartMenu > UWP > Registry`.
    #[default]
    PortableFirst,
    /// Smart cross-source dedup preferring `StartMenu > UWP > Scoop > Portable > Registry`.
    InstalledFirst,
    /// Only merge entries targeting the exact same canonical executable file; keep separate
    /// installed and portable copies side by side.
    ExactPathOnly,
}

impl DeduplicationPolicy {
    pub const ALL: [Self; 3] = [
        Self::PortableFirst,
        Self::InstalledFirst,
        Self::ExactPathOnly,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::PortableFirst => "便携优先（推荐）",
            Self::InstalledFirst => "安装版优先",
            Self::ExactPathOnly => "仅同路径去重",
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::ZhCn => self.label_zh(),
            UiLanguage::EnUs => match self {
                Self::PortableFirst => "Portable First",
                Self::InstalledFirst => "Installed First",
                Self::ExactPathOnly => "Same Path Only",
            },
        }
    }
}

/// Persisted geometry for the standalone resizable Settings window (`[settings_window]` in `config.toml`).
///
/// Stores physical screen-space coordinates on Windows (restored & clamped against online monitors'
/// work areas so disconnecting a display never strands the window off-screen).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsWindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

impl SettingsWindowBounds {
    pub const DEFAULT_WIDTH: u32 = 860;
    pub const DEFAULT_HEIGHT: u32 = 620;
    pub const MIN_WIDTH: u32 = 680;
    pub const MIN_HEIGHT: u32 = 500;

    /// Returns a sanity-clamped copy (`width >= MIN_WIDTH`, `height >= MIN_HEIGHT`, bounded against
    /// absurd values from corrupt TOML).
    pub fn sanitized(self) -> Self {
        Self {
            x: self.x.clamp(-32_000, 32_000),
            y: self.y.clamp(-32_000, 32_000),
            width: self.width.clamp(Self::MIN_WIDTH, 7_680),
            height: self.height.clamp(Self::MIN_HEIGHT, 4_320),
            maximized: self.maximized,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlingConfig {
    pub hotkey: String,
    pub language: LanguagePreference,
    pub theme: ThemePreference,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub backdrop: BackdropStyle,
    pub window_opacity_percent: u8,
    pub always_on_top: bool,
    pub residency_mode: ResidencyMode,
    pub layout_mode: LauncherLayoutMode,
    pub deduplication_policy: DeduplicationPolicy,
    pub default_view: ViewMode,
    pub show_inspector: bool,
    pub launch_at_startup: bool,
    pub max_scan_depth: usize,
    pub portable_roots: Vec<PortableRoot>,
    pub ignored_dirs: Vec<String>,
    pub ignored_file_patterns: Vec<String>,
    pub web_shortcuts_enabled: bool,
    pub web_shortcuts: Vec<WebShortcut>,
    pub everything: EverythingConfig,
    pub categories: Vec<CategoryDef>,
    pub ai: AiConfig,
    pub update: UpdateConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_window: Option<SettingsWindowBounds>,
}

impl Default for SlingConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".to_string(),
            language: LanguagePreference::Auto,
            theme: ThemePreference::Dark,
            ui_scale_percent: 100,
            font_size_px: 16,
            backdrop: BackdropStyle::Acrylic,
            window_opacity_percent: 76,
            always_on_top: true,
            residency_mode: ResidencyMode::Tray,
            layout_mode: LauncherLayoutMode::Standard,
            deduplication_policy: DeduplicationPolicy::PortableFirst,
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
            web_shortcuts_enabled: true,
            web_shortcuts: default_web_shortcuts(),
            everything: EverythingConfig::default(),
            categories: default_categories(),
            ai: AiConfig::default(),
            update: UpdateConfig::default(),
            settings_window: None,
        }
    }
}

impl SlingConfig {
    pub const MIN_SCALE_PERCENT: u16 = 75;
    pub const MAX_SCALE_PERCENT: u16 = 150;
    pub const DEFAULT_FONT_SIZE_PX: u8 = 16;
    pub const MIN_FONT_SIZE_PX: u8 = 12;
    pub const MAX_FONT_SIZE_PX: u8 = 22;
    pub const MIN_OPACITY_PERCENT: u8 = 10;
    pub const MAX_OPACITY_PERCENT: u8 = 100;

    pub fn ui_scale(&self) -> f32 {
        f32::from(
            self.ui_scale_percent
                .clamp(Self::MIN_SCALE_PERCENT, Self::MAX_SCALE_PERCENT),
        ) / 100.0
    }

    pub fn font_size_px_clamped(&self) -> f32 {
        f32::from(
            self.font_size_px
                .clamp(Self::MIN_FONT_SIZE_PX, Self::MAX_FONT_SIZE_PX),
        )
    }

    pub fn window_opacity(&self) -> f32 {
        f32::from(
            self.window_opacity_percent
                .clamp(Self::MIN_OPACITY_PERCENT, Self::MAX_OPACITY_PERCENT),
        ) / 100.0
    }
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
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml");
        let tmp_path = path.with_file_name(format!("{file_name}.{}.{seq}.tmp", std::process::id()));
        fs::write(&tmp_path, encoded).map_err(|source| SlingError::IoPath {
            path: tmp_path.clone(),
            source,
        })?;
        if let Err(source) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(SlingError::IoPath {
                path: path.to_path_buf(),
                source,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{AiReasoningEffort, AiWebLookupMode};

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

        // Atomic overwrite replaces existing file cleanly without leaving `.tmp` siblings behind.
        cfg.font_size_px = 20;
        cfg.save(&cfg_path).unwrap();
        assert_eq!(SlingConfig::load_or_default(&cfg_path).unwrap(), cfg);
        let leftover_tmps: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmps.is_empty());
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

    #[test]
    fn language_preference_resolves_system_locale() {
        assert_eq!(LanguagePreference::Auto.resolve("zh-CN"), UiLanguage::ZhCn);
        assert_eq!(
            LanguagePreference::Auto.resolve("ZH-Hans-SG"),
            UiLanguage::ZhCn
        );
        assert_eq!(LanguagePreference::Auto.resolve("en-US"), UiLanguage::EnUs);
        assert_eq!(LanguagePreference::Auto.resolve("ja-JP"), UiLanguage::EnUs);
        assert_eq!(LanguagePreference::Auto.resolve(""), UiLanguage::EnUs);
        assert_eq!(LanguagePreference::ZhCn.resolve("en-US"), UiLanguage::ZhCn);
        assert_eq!(LanguagePreference::EnUs.resolve("zh-CN"), UiLanguage::EnUs);
    }

    #[test]
    fn deduplication_policy_defaults_and_roundtrips_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("legacy.toml");
        fs::write(&cfg_path, "hotkey = \"Alt+Space\"\n").unwrap();
        let legacy = SlingConfig::load_or_default(&cfg_path).unwrap();
        assert_eq!(
            legacy.deduplication_policy,
            DeduplicationPolicy::PortableFirst
        );

        let mut cfg = legacy;
        cfg.deduplication_policy = DeduplicationPolicy::InstalledFirst;
        cfg.save(&cfg_path).unwrap();
        assert_eq!(
            SlingConfig::load_or_default(&cfg_path)
                .unwrap()
                .deduplication_policy,
            DeduplicationPolicy::InstalledFirst
        );
    }

    #[test]
    fn m6_config_fields_default_on_legacy_toml_and_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("legacy-m6.toml");
        // Verify legacy configs containing the retired `double_tap_modifier` key still deserialize cleanly.
        fs::write(
            &cfg_path,
            "hotkey = \"Alt+Space\"\ndouble_tap_modifier = \"ctrl\"\n",
        )
        .unwrap();
        let mut cfg = SlingConfig::load_or_default(&cfg_path).unwrap();
        assert!(cfg.web_shortcuts_enabled);
        assert!(!cfg.web_shortcuts.is_empty());
        assert!(cfg.everything.enabled);
        assert_eq!(cfg.everything.prefix, "f");
        assert!(cfg.update.auto_check_enabled);
        assert_eq!(cfg.update.last_checked_epoch_secs, 0);
        assert!(cfg.update.last_seen_version.is_none());
        assert_eq!(cfg.categories.len(), 12);
        assert_eq!(cfg.ai.reasoning_effort, AiReasoningEffort::Auto);
        assert_eq!(cfg.ai.web_lookup, AiWebLookupMode::Off);
        assert_eq!(cfg.ai.timeout_secs, 60);
        assert!(cfg.settings_window.is_none());

        cfg.everything.prefix = "file".into();
        cfg.everything.max_results = 20;
        cfg.update.auto_check_enabled = false;
        cfg.update.last_checked_epoch_secs = 1_765_000_000;
        cfg.update.last_seen_version = Some("0.2.0".into());
        cfg.update.last_seen_release_url =
            Some("https://github.com/Naza3/Sling/releases/tag/v0.2.0".into());
        cfg.update.last_seen_published_date = Some("2026-12-08".into());
        cfg.update.skipped_version = Some("0.2.0".into());
        cfg.ai.reasoning_effort = AiReasoningEffort::Low;
        cfg.ai.web_lookup = AiWebLookupMode::BingThenGitHub;
        cfg.ai.timeout_secs = 120;
        cfg.layout_mode = LauncherLayoutMode::Fullscreen;
        cfg.settings_window = Some(SettingsWindowBounds {
            x: 180,
            y: 96,
            width: 920,
            height: 680,
            maximized: true,
        });
        let custom = CategoryDef::new_custom("AI Workbench", "LLM proxies", &cfg.categories)
            .expect("custom category");
        cfg.categories.push(custom);
        cfg.web_shortcuts.push(WebShortcut {
            keyword: "mdn".into(),
            name: "MDN".into(),
            url_template: "https://developer.mozilla.org/search?q={query}".into(),
            enabled: true,
        });
        cfg.save(&cfg_path).unwrap();
        assert_eq!(SlingConfig::load_or_default(&cfg_path).unwrap(), cfg);
    }

    #[test]
    fn settings_window_bounds_sanitized_clamps_extreme_values() {
        let min_extreme = SettingsWindowBounds {
            x: i32::MIN,
            y: i32::MIN,
            width: 0,
            height: 120,
            maximized: false,
        }
        .sanitized();
        assert_eq!(min_extreme.x, -32_000);
        assert_eq!(min_extreme.y, -32_000);
        assert_eq!(min_extreme.width, SettingsWindowBounds::MIN_WIDTH);
        assert_eq!(min_extreme.height, SettingsWindowBounds::MIN_HEIGHT);
        assert!(!min_extreme.maximized);

        let max_extreme = SettingsWindowBounds {
            x: i32::MAX,
            y: i32::MAX,
            width: u32::MAX,
            height: 99_999,
            maximized: true,
        }
        .sanitized();
        assert_eq!(max_extreme.x, 32_000);
        assert_eq!(max_extreme.y, 32_000);
        assert_eq!(max_extreme.width, 7_680);
        assert_eq!(max_extreme.height, 4_320);
        assert!(max_extreme.maximized);
    }
}

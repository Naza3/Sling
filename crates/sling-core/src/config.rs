use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

pub use crate::config_types::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, ResidencyMode,
    SettingsWindowBounds, ThemePreference, UiLanguage,
};
use crate::{
    AiConfig, CategoryDef, EverythingConfig, PortableRoot, SlingError, SlingResult, UpdateConfig,
    ViewMode, WebShortcut, default_categories, default_web_shortcuts,
};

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
    /// Whether first-run Welcome Studio onboarding has been completed or skipped.
    /// Brand-new installs start at `false`; legacy pre-onboarding `config.toml` files
    /// without this key are migrated to `true` on load so upgrades never interrupt users.
    #[serde(default)]
    pub onboarding_completed: bool,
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
            onboarding_completed: false,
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
        match toml::from_str::<toml::Table>(&raw) {
            Ok(table) => {
                let has_onboarding_key = table.contains_key("onboarding_completed");
                match table.try_into::<Self>() {
                    Ok(mut cfg) => {
                        if !has_onboarding_key {
                            cfg.onboarding_completed = true;
                        }
                        Ok(cfg)
                    }
                    Err(_) => {
                        let backup = path.with_extension("toml.corrupt");
                        let _ = fs::rename(path, backup);
                        Ok(Self::default())
                    }
                }
            }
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
        assert!(
            cfg.onboarding_completed,
            "legacy config.toml without onboarding_completed must not ambush existing users"
        );
        assert!(cfg.settings_window.is_none());

        cfg.onboarding_completed = false;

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

use serde::{Deserialize, Serialize};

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

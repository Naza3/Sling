use serde::{Deserialize, Serialize};

use crate::UiLanguage;

/// Confidence level assigned by AI classification (drives optional L3 web lookup & UI review badges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiConfidence {
    #[default]
    High,
    Medium,
    Low,
}

impl AiConfidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Self::Low,
            "medium" | "med" => Self::Medium,
            _ => Self::High,
        }
    }
}

/// Reasoning effort hint passed to OpenAI-compatible reasoning models (e.g. DeepSeek/Magpie/o3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiReasoningEffort {
    /// Auto-select fastest (`none`/`low`) when probed model capabilities advertise reasoning,
    /// otherwise omit the parameter for maximum gateway compatibility.
    #[default]
    Auto,
    None,
    Low,
    Medium,
    High,
}

impl AiReasoningEffort {
    pub const ALL: [Self; 5] = [Self::Auto, Self::None, Self::Low, Self::Medium, Self::High];

    pub fn as_api_str(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::None => Some("none"),
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match (self, lang) {
            (Self::Auto, UiLanguage::ZhCn) => "自动",
            (Self::Auto, UiLanguage::EnUs) => "Auto",
            (Self::None, UiLanguage::ZhCn) => "关闭",
            (Self::None, UiLanguage::EnUs) => "Off",
            (Self::Low, UiLanguage::ZhCn) => "低",
            (Self::Low, UiLanguage::EnUs) => "Low",
            (Self::Medium, UiLanguage::ZhCn) => "中",
            (Self::Medium, UiLanguage::EnUs) => "Medium",
            (Self::High, UiLanguage::ZhCn) => "高",
            (Self::High, UiLanguage::EnUs) => "High",
        }
    }
}

/// Optional L3 web-lookup fallback for rare apps that AI marks `low` confidence.
/// Disabled by default and strictly controlled by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiWebLookupMode {
    #[default]
    Off,
    GitHubOnly,
    BingOnly,
    GitHubThenBing,
    BingThenGitHub,
}

impl AiWebLookupMode {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::GitHubOnly,
        Self::BingOnly,
        Self::GitHubThenBing,
        Self::BingThenGitHub,
    ];

    pub fn uses_network(self) -> bool {
        !matches!(self, Self::Off)
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match (self, lang) {
            (Self::Off, UiLanguage::ZhCn) => "关闭",
            (Self::Off, UiLanguage::EnUs) => "Off",
            (Self::GitHubOnly, UiLanguage::ZhCn) => "仅 GitHub",
            (Self::GitHubOnly, UiLanguage::EnUs) => "GitHub",
            (Self::BingOnly, UiLanguage::ZhCn) => "仅 Bing",
            (Self::BingOnly, UiLanguage::EnUs) => "Bing",
            (Self::GitHubThenBing, UiLanguage::ZhCn) => "GitHub → Bing",
            (Self::GitHubThenBing, UiLanguage::EnUs) => "GitHub → Bing",
            (Self::BingThenGitHub, UiLanguage::ZhCn) => "Bing → GitHub",
            (Self::BingThenGitHub, UiLanguage::EnUs) => "Bing → GitHub",
        }
    }
}

/// One-click local/cloud gateway preset shown in AI settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiGatewayPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub is_local: bool,
}

pub const AI_GATEWAY_PRESETS: &[AiGatewayPreset] = &[
    AiGatewayPreset {
        id: "magpie",
        label: "Magpie",
        base_url: "http://127.0.0.1:3425/v1",
        default_model: "",
        is_local: true,
    },
    AiGatewayPreset {
        id: "ollama",
        label: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "qwen2.5:3b",
        is_local: true,
    },
    AiGatewayPreset {
        id: "lmstudio",
        label: "LM Studio",
        base_url: "http://127.0.0.1:1234/v1",
        default_model: "",
        is_local: true,
    },
    AiGatewayPreset {
        id: "deepseek",
        label: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        default_model: "deepseek-chat",
        is_local: false,
    },
    AiGatewayPreset {
        id: "openai",
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        default_model: "gpt-4o-mini",
        is_local: false,
    },
];

fn default_ai_timeout_secs() -> u16 {
    60
}

/// Privacy-first AI enrichment configuration (API key is NEVER stored in plaintext config.toml).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    pub local_only: bool,
    pub base_url: String,
    pub model: String,
    pub reasoning_effort: AiReasoningEffort,
    pub web_lookup: AiWebLookupMode,
    pub timeout_secs: u16,
    pub excluded_roots: Vec<String>,
    pub excluded_app_ids: Vec<String>,
}

impl AiConfig {
    pub fn effective_timeout_ms(&self) -> u32 {
        u32::from(self.timeout_secs.clamp(10, 180)) * 1_000
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            local_only: true,
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            model: "qwen2.5:3b".to_string(),
            reasoning_effort: AiReasoningEffort::Auto,
            web_lookup: AiWebLookupMode::Off,
            timeout_secs: default_ai_timeout_secs(),
            excluded_roots: Vec::new(),
            excluded_app_ids: Vec::new(),
        }
    }
}

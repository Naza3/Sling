use std::path::PathBuf;

use gpui_kit::assets::IconName;
use sling_core::{AppId, ScoreBreakdown, SourceKind};
use sling_engine::{
    CMD_EMPTY_RECYCLE_ID, CMD_GRID_ID, CMD_LOCK_ID, CMD_RESCAN_ID, CMD_SETTINGS_ID, CMD_SLEEP_ID,
    IndexedApp, SlingEngine,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Portable,
    Installed,
    Scoop,
}

impl FilterTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Portable, Self::Installed, Self::Scoop];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Portable => "便携包",
            Self::Installed => "已安装",
            Self::Scoop => "Scoop / 命令",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Portable,
            Self::Portable => Self::Installed,
            Self::Installed => Self::Scoop,
            Self::Scoop => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Scoop,
            Self::Portable => Self::All,
            Self::Installed => Self::Portable,
            Self::Scoop => Self::Installed,
        }
    }

    pub fn matches(self, kind: SourceKind) -> bool {
        match self {
            Self::All => true,
            Self::Portable => kind == SourceKind::Portable,
            Self::Installed => matches!(kind, SourceKind::Installed | SourceKind::Uwp),
            Self::Scoop => matches!(kind, SourceKind::Scoop | SourceKind::Command),
        }
    }
}

#[derive(Clone, Debug)]
pub struct UiItem {
    pub id: AppId,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub source: SourceKind,
    pub executable: String,
    pub target_path: PathBuf,
    pub working_dir: String,
    pub working_dir_path: PathBuf,
    pub version: String,
    pub category: String,
    pub arch_badge: Option<&'static str>,
    pub ai_keywords: Vec<String>,
    pub ai_source_label: Option<&'static str>,
    pub custom_aliases: Vec<String>,
    pub aliases_display: String,
    pub icon: IconName,
    pub icon_path: Option<PathBuf>,
    pub gradient: (u32, u32),
    pub pinned: bool,
    pub launches: u32,
    pub last_launched_at: Option<i64>,
    pub last_used: String,
    pub usb_relative: bool,
    pub score: Option<ScoreBreakdown>,
    pub hidden: bool,
}

impl UiItem {
    pub fn from_indexed(app: &IndexedApp, engine: &SlingEngine) -> Self {
        let name = app.display_name().to_string();
        let executable = app
            .entry
            .target_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| app.entry.target_path.display().to_string());
        let working_dir_path = app.effective_working_dir().to_path_buf();
        let working_dir = if working_dir_path.as_os_str().is_empty() {
            "—".to_string()
        } else {
            working_dir_path.display().to_string()
        };

        let mut aliases = app.entry.aliases.clone();
        for a in &app.custom_aliases {
            if !aliases.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                aliases.push(a.clone());
            }
        }
        let aliases_display = if aliases.is_empty() {
            "—".to_string()
        } else {
            aliases.join(", ")
        };

        let (icon, gradient) =
            visual_for(app.entry.id.as_str(), app.entry.source, &name, &executable);
        // Pure in-memory lookup only (Guardrail #3: never touch disk on the GPUI UI thread).
        let icon_path = engine.memory_cached_icon_path(&app.entry);
        let last_used = format_last_used(app.last_launched_at);
        let arch_badge = app.entry.tags.iter().find_map(|t| match t.as_str() {
            "x64" => Some("x64"),
            "arm64" => Some("ARM64"),
            "x86" => Some("x86"),
            _ => None,
        });
        let ai_source_label = app.ai_source_model.as_deref().and_then(|m| {
            if m.is_empty() {
                None
            } else if m == "offline-catalog" {
                Some("内置词典")
            } else {
                Some("AI 补全")
            }
        });
        let category = app
            .effective_category()
            .unwrap_or(app.entry.source.label_zh())
            .to_string();
        let description = app.effective_summary().to_string();
        let subtitle = match app.ai_summary.as_deref().filter(|s| !s.is_empty()) {
            Some(summary) => format!("{category} · {summary}"),
            None => app.entry.subtitle.clone(),
        };

        Self {
            id: app.entry.id.clone(),
            name,
            subtitle,
            description,
            source: app.entry.source,
            executable,
            target_path: app.entry.target_path.clone(),
            working_dir,
            working_dir_path,
            version: app.entry.version.clone().unwrap_or_else(|| "—".to_string()),
            category,
            arch_badge,
            ai_keywords: app.ai_keywords.clone(),
            ai_source_label,
            custom_aliases: app.custom_aliases.clone(),
            aliases_display,
            icon,
            icon_path,
            gradient,
            pinned: app.pinned,
            launches: app.launch_count,
            last_launched_at: app.last_launched_at,
            last_used,
            usb_relative: app.entry.usb_relative,
            score: app.entry.score.clone(),
            hidden: app.hidden,
        }
    }
}

fn format_last_used(ts: Option<i64>) -> String {
    let Some(ts) = ts else {
        return "尚未启动".to_string();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(ts);
    let age = (now - ts).max(0);
    if age < 300 {
        "刚刚使用".to_string()
    } else if age < 3_600 {
        "1 小时内".to_string()
    } else if age < 86_400 {
        "今天使用".to_string()
    } else if age < 7 * 86_400 {
        "本周使用".to_string()
    } else {
        "近期使用".to_string()
    }
}

fn visual_for(id: &str, source: SourceKind, name: &str, exe: &str) -> (IconName, (u32, u32)) {
    match id {
        CMD_LOCK_ID => return (IconName::Lock, (0x6366F1FF, 0x4338CAFF)),
        CMD_SLEEP_ID => return (IconName::Power, (0x0EA5E9FF, 0x0369A1FF)),
        CMD_EMPTY_RECYCLE_ID => return (IconName::Trash, (0xEF4444FF, 0xB91C1CFF)),
        CMD_GRID_ID => return (IconName::LayoutGrid, (0x10B981FF, 0x047857FF)),
        CMD_SETTINGS_ID => return (IconName::Settings, (0x64748BFF, 0x334155FF)),
        CMD_RESCAN_ID => return (IconName::Zap, (0xA855F7FF, 0x7E22CEFF)),
        _ => {}
    }
    let key = format!("{} {}", name.to_ascii_lowercase(), exe.to_ascii_lowercase());
    if key.contains("code") || key.contains("studio") || key.contains("vim") || key.contains("idea")
    {
        return (IconName::CodeXml, (0x3B82F6FF, 0x1D4ED8FF));
    }
    if key.contains("terminal")
        || key.contains("powershell")
        || key.contains("cmd")
        || key.contains("wt.exe")
    {
        return (IconName::Terminal, (0x475569FF, 0x1E293BFF));
    }
    if key.contains("chrome")
        || key.contains("edge")
        || key.contains("firefox")
        || key.contains("browser")
    {
        return (IconName::Globe, (0x6366F1FF, 0x4338CAFF));
    }
    if key.contains("git") {
        return (IconName::GitBranch, (0xF97316FF, 0xEA580CFF));
    }
    if key.contains("music")
        || key.contains("spotify")
        || key.contains("audio")
        || key.contains("音乐")
    {
        return (IconName::Music, (0xEF4444FF, 0xB91C1CFF));
    }
    if key.contains("video") || key.contains("player") || key.contains("vlc") || key.contains("mpv")
    {
        return (IconName::Video, (0xF59E0BFF, 0xD97706FF));
    }
    if key.contains("7z") || key.contains("zip") || key.contains("rar") {
        return (IconName::Archive, (0x10B981FF, 0x047857FF));
    }
    if key.contains("calc") || key.contains("计算器") {
        return (IconName::Calculator, (0x0EA5E9FF, 0x0369A1FF));
    }
    if key.contains("snip")
        || key.contains("photo")
        || key.contains("image")
        || key.contains("paint")
    {
        return (IconName::Image, (0x06B6D4FF, 0x0284C7FF));
    }
    if key.contains("keepass") || key.contains("pass") || key.contains("vault") {
        return (IconName::KeyRound, (0x22C55EFF, 0x15803DFF));
    }

    match source {
        SourceKind::Portable => (IconName::Usb, (0x10B981FF, 0x047857FF)),
        SourceKind::Installed => (IconName::Rocket, (0x6366F1FF, 0x4338CAFF)),
        SourceKind::Scoop => (IconName::FileCode, (0xEAB308FF, 0xCA8A04FF)),
        SourceKind::Uwp => (IconName::Sparkles, (0x0EA5E9FF, 0x0284C7FF)),
        SourceKind::Command => (IconName::Zap, (0xA855F7FF, 0x7E22CEFF)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppActionKind {
    Open,
    RunAsAdmin,
    OpenFolder,
    CopyPath,
    TogglePin,
    EditMetadata,
    HideFromIndex,
    UninstallOrTrash,
}

#[derive(Clone, Debug)]
pub struct ActionEntry {
    pub kind: AppActionKind,
    pub label: String,
    pub shortcut: &'static str,
    pub icon: IconName,
    pub destructive: bool,
}

pub fn actions_for(item: &UiItem) -> Vec<ActionEntry> {
    let is_cmd = item.source == SourceKind::Command;
    let mut actions = vec![ActionEntry {
        kind: AppActionKind::Open,
        label: if is_cmd {
            "执行命令".to_string()
        } else {
            "启动程序".to_string()
        },
        shortcut: "Enter",
        icon: IconName::Play,
        destructive: false,
    }];

    if !is_cmd {
        actions.push(ActionEntry {
            kind: AppActionKind::RunAsAdmin,
            label: "以管理员身份运行".to_string(),
            shortcut: "Ctrl+Shift+↵",
            icon: IconName::Shield,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::OpenFolder,
            label: "打开所在目录".to_string(),
            shortcut: "Ctrl+O",
            icon: IconName::FolderOpen,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::CopyPath,
            label: "复制程序路径".to_string(),
            shortcut: "Ctrl+Shift+C",
            icon: IconName::Copy,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::TogglePin,
            label: if item.pinned {
                "取消置顶".to_string()
            } else {
                "置顶到常用".to_string()
            },
            shortcut: "Ctrl+P",
            icon: IconName::Pin,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::EditMetadata,
            label: "编辑别名与分类".to_string(),
            shortcut: "Ctrl+E",
            icon: IconName::Pencil,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::HideFromIndex,
            label: "从索引中隐藏".to_string(),
            shortcut: "Ctrl+H",
            icon: IconName::EyeOff,
            destructive: true,
        });
        let uninstall_label = match item.source {
            SourceKind::Portable => "移至回收站（删除软件）".to_string(),
            _ => "卸载此应用".to_string(),
        };
        actions.push(ActionEntry {
            kind: AppActionKind::UninstallOrTrash,
            label: uninstall_label,
            shortcut: "Ctrl+Shift+Del",
            icon: IconName::Trash,
            destructive: true,
        });
    }

    actions
}

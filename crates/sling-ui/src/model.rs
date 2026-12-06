use std::path::PathBuf;

use gpui_kit::assets::IconName;
use sling_core::{AppId, ScoreBreakdown, SourceKind};
use sling_engine::IndexedApp;

pub const RESCAN_COMMAND_ID: &str = "cmd::rescan";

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
    pub version: String,
    pub aliases_display: String,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    pub icon: IconName,
    pub gradient: (u32, u32),
    pub pinned: bool,
    pub launches: u32,
    pub last_used: String,
    pub usb_relative: bool,
    pub score: Option<ScoreBreakdown>,
    pub hidden: bool,
}

impl UiItem {
    pub fn from_indexed(app: &IndexedApp) -> Self {
        let name = app.display_name().to_string();
        let executable = app
            .entry
            .target_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| app.entry.target_path.display().to_string());
        let working_dir = app.effective_working_dir().display().to_string();

        let mut aliases = app.entry.aliases.clone();
        for a in &app.custom_aliases {
            if !aliases.contains(a) {
                aliases.push(a.clone());
            }
        }
        let aliases_display = if aliases.is_empty() {
            "—".to_string()
        } else {
            aliases.join(", ")
        };

        let (icon, gradient) = visual_for(app.entry.source, &name, &executable);
        let last_used = match app.last_launched_at {
            Some(_) => "近期使用".to_string(),
            None => "尚未启动".to_string(),
        };

        Self {
            id: app.entry.id.clone(),
            name,
            subtitle: app.entry.subtitle.clone(),
            description: app.entry.description.clone(),
            source: app.entry.source,
            executable,
            target_path: app.entry.target_path.clone(),
            working_dir,
            version: app.entry.version.clone().unwrap_or_else(|| "—".to_string()),
            aliases_display,
            aliases,
            tags: app.entry.tags.clone(),
            icon,
            gradient,
            pinned: app.pinned,
            launches: app.launch_count,
            last_used,
            usb_relative: app.entry.usb_relative,
            score: app.entry.score.clone(),
            hidden: app.hidden,
        }
    }

    pub fn rescan_command(root_count: usize) -> Self {
        Self {
            id: AppId::new(RESCAN_COMMAND_ID),
            name: "Rescan Applications & Portable Roots".into(),
            subtitle: format!(
                "Sling Command · 刷新开始菜单 / UWP / Scoop 与 {root_count} 个便携目录"
            ),
            description:
                "立即在后台重新扫描全部已配置目录并刷新 SQLite 缓存（保留全部置顶与隐藏设置）。"
                    .into(),
            source: SourceKind::Command,
            executable: "sling://rescan".into(),
            target_path: PathBuf::from("sling://rescan"),
            working_dir: "—".into(),
            version: "Built-in".into(),
            aliases_display: "rescan, scan, refresh, 扫描, 刷新".into(),
            aliases: vec![
                "rescan".into(),
                "scan".into(),
                "refresh".into(),
                "sx".into(),
                "扫描".into(),
                "刷新".into(),
            ],
            tags: vec!["command".into(), "index".into()],
            icon: IconName::Zap,
            gradient: (0xA855F7FF, 0x7E22CEFF),
            pinned: false,
            launches: 0,
            last_used: "随时可用".into(),
            usb_relative: false,
            score: None,
            hidden: false,
        }
    }

    pub fn match_score(&self, query: &str) -> Option<i32> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            let pin_bonus = if self.pinned { 500 } else { 0 };
            return Some(pin_bonus + self.launches as i32);
        }

        let name_l = self.name.to_lowercase();
        let sub_l = self.subtitle.to_lowercase();
        let exe_l = self.executable.to_lowercase();

        let best = if name_l == q {
            Some(1000)
        } else if name_l.starts_with(&q) {
            Some(860 - (name_l.len() as i32 - q.len() as i32).min(80))
        } else if self
            .aliases
            .iter()
            .any(|a| a.to_lowercase().starts_with(&q))
        {
            Some(820)
        } else if let Some(pos) = name_l.find(&q) {
            Some(740 - (pos as i32 * 4).min(120))
        } else if exe_l.contains(&q) {
            Some(660)
        } else if self.aliases.iter().any(|a| a.to_lowercase().contains(&q)) {
            Some(640)
        } else if self.tags.iter().any(|t| t.to_lowercase().contains(&q)) {
            Some(600)
        } else if sub_l.contains(&q) || self.description.to_lowercase().contains(&q) {
            Some(520)
        } else if is_subsequence(&q, &name_l) {
            Some(460)
        } else {
            None
        };

        best.map(|s| s + (self.launches as i32).min(120) + if self.pinned { 40 } else { 0 })
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut h_chars = haystack.chars();
    for nc in needle.chars() {
        if !h_chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

fn visual_for(source: SourceKind, name: &str, exe: &str) -> (IconName, (u32, u32)) {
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
    HideFromIndex,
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
            kind: AppActionKind::HideFromIndex,
            label: "从索引中隐藏".to_string(),
            shortcut: "Ctrl+H",
            icon: IconName::EyeOff,
            destructive: true,
        });
    }

    actions
}

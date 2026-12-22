use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat, SharedString, assets::IconName};
use sling_core::{
    AiConfidence, AppId, CategoryDef, ScoreBreakdown, SourceKind, UiLanguage, resolve_category,
};
use sling_engine::{
    CMD_EMPTY_RECYCLE_ID, CMD_GRID_ID, CMD_LOCK_ID, CMD_RESCAN_ID, CMD_SETTINGS_ID, CMD_SLEEP_ID,
    IndexedApp, SlingEngine,
};

use crate::i18n::{format_last_used, localized_command_meta, strings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Portable,
    Installed,
    Scoop,
}

impl FilterTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Portable, Self::Installed, Self::Scoop];

    pub fn label(self, lang: UiLanguage) -> &'static str {
        let t = strings(lang);
        match self {
            Self::All => t.filter_all,
            Self::Portable => t.filter_portable,
            Self::Installed => t.filter_installed,
            Self::Scoop => t.filter_scoop,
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
    pub name: SharedString,
    pub subtitle: SharedString,
    pub description: SharedString,
    pub source: SourceKind,
    pub executable: SharedString,
    pub target_path: PathBuf,
    pub working_dir: SharedString,
    pub working_dir_path: PathBuf,
    pub version: SharedString,
    pub category_id: SharedString,
    pub category: SharedString,
    pub has_manual_category: bool,
    pub ai_summary_short: Option<SharedString>,
    pub ai_low_confidence: bool,
    pub arch_badge: Option<&'static str>,
    pub ai_keywords: Vec<String>,
    pub ai_source_label: Option<&'static str>,
    pub custom_aliases: Vec<String>,
    pub aliases_display: SharedString,
    pub icon: IconName,
    pub icon_image: Option<Arc<Image>>,
    pub icon_path: Option<PathBuf>,
    pub gradient: (u32, u32),
    pub pinned: bool,
    pub launches: u32,
    pub last_launched_at: Option<i64>,
    pub last_used: SharedString,
    pub usb_relative: bool,
    pub score: Option<ScoreBreakdown>,
    pub hidden: bool,
}

impl UiItem {
    pub fn from_indexed(
        app: &IndexedApp,
        engine: &SlingEngine,
        categories: &[CategoryDef],
        lang: UiLanguage,
    ) -> Self {
        let t = strings(lang);
        let cmd_meta = (app.entry.source == SourceKind::Command)
            .then(|| localized_command_meta(app.entry.id.as_str(), lang))
            .flatten();
        let name = if let Some(custom) = app.custom_name.as_deref().filter(|s| !s.is_empty()) {
            custom.to_string()
        } else if let Some((cmd_name, _, _, _)) = cmd_meta {
            cmd_name.to_string()
        } else {
            app.display_name().to_string()
        };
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
        let icon_image = engine
            .memory_cached_icon_png(&app.entry)
            .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())));
        let icon_path = engine.memory_cached_icon_path(&app.entry);
        let last_used = format_last_used(app.last_launched_at, lang);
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
                Some(t.ai_badge_catalog)
            } else {
                Some(t.ai_badge_model)
            }
        });
        let has_manual_category = app
            .custom_category
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let (category_id, category) = if let Some((_, _, _, cmd_cat)) = cmd_meta {
            ("command".to_string(), cmd_cat.to_string())
        } else if has_manual_category {
            resolve_category(app.custom_category.as_deref(), categories, lang, true)
        } else if app
            .ai_category
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            resolve_category(app.ai_category.as_deref(), categories, lang, false)
        } else {
            resolve_category(app.entry.category.as_deref(), categories, lang, false)
        };
        let ai_summary_short = app
            .ai_summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| SharedString::from(s.to_string()));
        let ai_low_confidence =
            !has_manual_category && app.ai_confidence == Some(AiConfidence::Low);
        let description = if let Some((_, _, cmd_desc, _)) = cmd_meta {
            cmd_desc.to_string()
        } else {
            app.effective_summary().to_string()
        };
        let subtitle = if let Some((_, cmd_sub, _, _)) = cmd_meta {
            cmd_sub.to_string()
        } else {
            match app.ai_summary.as_deref().filter(|s| !s.is_empty()) {
                Some(summary) => format!("{category} · {summary}"),
                None => app.entry.subtitle.clone(),
            }
        };

        let version: SharedString = app
            .entry
            .version
            .as_deref()
            .map(|v| SharedString::from(v.to_string()))
            .unwrap_or_else(|| SharedString::new_static("—"));

        Self {
            id: app.entry.id.clone(),
            name: name.into(),
            subtitle: subtitle.into(),
            description: description.into(),
            source: app.entry.source,
            executable: executable.into(),
            target_path: app.entry.target_path.clone(),
            working_dir: if working_dir == "—" {
                SharedString::new_static("—")
            } else {
                working_dir.into()
            },
            working_dir_path,
            version,
            category_id: category_id.into(),
            category: category.into(),
            has_manual_category,
            ai_summary_short,
            ai_low_confidence,
            arch_badge,
            ai_keywords: app.ai_keywords.clone(),
            ai_source_label,
            custom_aliases: app.custom_aliases.clone(),
            aliases_display: if aliases_display == "—" {
                SharedString::new_static("—")
            } else {
                aliases_display.into()
            },
            icon,
            icon_image,
            icon_path,
            gradient,
            pinned: app.pinned,
            launches: app.launch_count,
            last_launched_at: app.last_launched_at,
            last_used: last_used.into(),
            usb_relative: app.entry.usb_relative,
            score: app.entry.score.clone(),
            hidden: app.hidden,
        }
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

pub fn actions_for(item: &UiItem, lang: UiLanguage) -> Vec<ActionEntry> {
    let t = strings(lang);
    let is_cmd = item.source == SourceKind::Command;
    let mut actions = vec![ActionEntry {
        kind: AppActionKind::Open,
        label: if is_cmd {
            t.act_run_cmd.to_string()
        } else {
            t.act_launch_app.to_string()
        },
        shortcut: "Enter",
        icon: IconName::Play,
        destructive: false,
    }];

    if !is_cmd {
        actions.push(ActionEntry {
            kind: AppActionKind::RunAsAdmin,
            label: t.act_run_admin.to_string(),
            shortcut: "Ctrl+Shift+↵",
            icon: IconName::Shield,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::OpenFolder,
            label: t.act_open_folder.to_string(),
            shortcut: "Ctrl+O",
            icon: IconName::FolderOpen,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::CopyPath,
            label: t.act_copy_path.to_string(),
            shortcut: "Ctrl+Shift+C",
            icon: IconName::Copy,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::TogglePin,
            label: if item.pinned {
                t.act_unpin.to_string()
            } else {
                t.act_pin.to_string()
            },
            shortcut: "Ctrl+P",
            icon: IconName::Pin,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::EditMetadata,
            label: t.act_edit_meta.to_string(),
            shortcut: "Ctrl+E",
            icon: IconName::Pencil,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::HideFromIndex,
            label: t.act_hide.to_string(),
            shortcut: "Ctrl+H",
            icon: IconName::EyeOff,
            destructive: true,
        });
        let uninstall_label = match item.source {
            SourceKind::Portable => t.act_trash_portable.to_string(),
            _ => t.act_uninstall.to_string(),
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

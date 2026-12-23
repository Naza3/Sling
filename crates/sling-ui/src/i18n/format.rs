use gpui_kit::SharedString;
use sling_core::{ScoreBreakdown, SlingConfig, StorageMode, UiLanguage};

use super::strings;

pub fn format_root_summary(cfg: &SlingConfig, lang: UiLanguage) -> SharedString {
    let root_count = cfg.portable_roots.iter().filter(|r| r.enabled).count();
    match (lang, root_count) {
        (UiLanguage::ZhCn, 0) => "StartMenu · UWP · Scoop (Ctrl+, 或拖入便携目录)".into(),
        (UiLanguage::ZhCn, n) => format!("{n} 个便携根目录 · StartMenu · UWP · Scoop").into(),
        (UiLanguage::EnUs, 0) => "StartMenu · UWP · Scoop (Ctrl+, or drop portable folders)".into(),
        (UiLanguage::EnUs, 1) => "1 portable root · StartMenu · UWP · Scoop".into(),
        (UiLanguage::EnUs, n) => format!("{n} portable roots · StartMenu · UWP · Scoop").into(),
    }
}

pub fn format_footer_status(
    scanning: bool,
    mode_tag: &str,
    scan_ms: u64,
    total_matched: usize,
    lang: UiLanguage,
) -> String {
    match lang {
        UiLanguage::ZhCn => {
            if scanning {
                format!("Sling · {mode_tag} · 正在同步扫描...")
            } else if scan_ms > 0 {
                format!("Sling · {mode_tag} · {total_matched} 项就绪 ({scan_ms}ms)")
            } else {
                format!("Sling · {mode_tag} · {total_matched} 项就绪")
            }
        }
        UiLanguage::EnUs => {
            if scanning {
                format!("Sling · {mode_tag} · Scanning...")
            } else if scan_ms > 0 {
                format!("Sling · {mode_tag} · {total_matched} ready ({scan_ms}ms)")
            } else {
                format!("Sling · {mode_tag} · {total_matched} ready")
            }
        }
    }
}

pub fn format_last_used(ts: Option<i64>, lang: UiLanguage) -> String {
    let Some(ts) = ts else {
        return match lang {
            UiLanguage::ZhCn => "尚未启动".to_string(),
            UiLanguage::EnUs => "Never".to_string(),
        };
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(ts);
    let age = (now - ts).max(0);
    match lang {
        UiLanguage::ZhCn => {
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
        UiLanguage::EnUs => {
            if age < 300 {
                "Just now".to_string()
            } else if age < 3_600 {
                "Within 1h".to_string()
            } else if age < 86_400 {
                "Today".to_string()
            } else if age < 7 * 86_400 {
                "This week".to_string()
            } else {
                "Recently".to_string()
            }
        }
    }
}

pub fn format_pe_summary(sc: &ScoreBreakdown, lang: UiLanguage) -> String {
    match lang {
        UiLanguage::ZhCn => format!(
            "PE 启发式得分 {} (GUI {:+} · 图标 {:+} · 命名 {:+} · 层级 {:+})",
            sc.total(),
            sc.pe_gui_points,
            sc.icon_points,
            sc.name_affinity_points,
            sc.depth_points
        ),
        UiLanguage::EnUs => format!(
            "PE Heuristic Score {} (GUI {:+} · Icon {:+} · Name {:+} · Depth {:+})",
            sc.total(),
            sc.pe_gui_points,
            sc.icon_points,
            sc.name_affinity_points,
            sc.depth_points
        ),
    }
}

pub fn format_usage_line(launches: u32, last_used: &str, lang: UiLanguage) -> String {
    match lang {
        UiLanguage::ZhCn => format!("{launches} 次 · {last_used}"),
        UiLanguage::EnUs => format!("{launches} runs · {last_used}"),
    }
}

pub fn storage_mode_label(mode: StorageMode, lang: UiLanguage) -> &'static str {
    let t = strings(lang);
    match mode {
        StorageMode::Portable => t.storage_portable,
        StorageMode::Standard => t.storage_standard,
    }
}

/// Translates engine-level AI errors cleanly for both Simplified Chinese and English UIs
/// so raw Chinese messages never leak into English mode and English codes read naturally in Chinese.
pub fn format_ai_error(err: &sling_core::SlingError, lang: UiLanguage) -> String {
    match err {
        sling_core::SlingError::Platform(msg) => format_ai_error_text(msg, lang),
        other => format_ai_error_text(&other.to_string(), lang),
    }
}

pub fn format_ai_error_text(raw: &str, lang: UiLanguage) -> String {
    let clean = raw.strip_prefix("platform error: ").unwrap_or(raw).trim();
    match (lang, clean) {
        (UiLanguage::ZhCn, "AI enrichment is disabled in settings") => {
            "AI 智能分类尚未开启，请先在设置中启用 AI 补全".into()
        }
        (UiLanguage::ZhCn, "AI Base URL is empty") => "请先填写 AI 接口 Base URL".into(),
        (UiLanguage::ZhCn, "AI model name is empty") => {
            "请先填写模型名称（或点击「检测并获取模型」自动选择）".into()
        }
        (UiLanguage::ZhCn, "Local-only LLM lock blocked non-loopback endpoint") => {
            "AI 接口仅本机锁已开启：已拦截非 127.0.0.1 / localhost 连接".into()
        }
        (UiLanguage::ZhCn, "Endpoint responded, but /models JSON format was unrecognized") => {
            "接口已响应，但 /models 返回格式无法解析".into()
        }
        (UiLanguage::ZhCn, "AI did not return valid JSON classification items") => {
            "AI 未返回合法的 JSON 分类结果，请检查模型是否支持结构化输出".into()
        }
        (UiLanguage::ZhCn, s) if s.starts_with("Invalid AI response envelope JSON:") => {
            format!(
                "无法解析 AI 响应 JSON: {}",
                s.trim_start_matches("Invalid AI response envelope JSON:")
                    .trim()
            )
        }
        _ => clean.to_string(),
    }
}

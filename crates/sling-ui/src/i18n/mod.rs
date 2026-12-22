mod commands;
mod en;
mod zh;

use gpui_kit::SharedString;
use sling_core::{ScoreBreakdown, SlingConfig, StorageMode, UiLanguage};

pub use commands::{format_uninstall_outcome, localized_command_meta};

/// Compile-time typed bilingual UI string table (Simplified Chinese & English).
pub struct Strings {
    pub search_placeholder: &'static str,
    pub filter_all: &'static str,
    pub filter_portable: &'static str,
    pub filter_installed: &'static str,
    pub filter_scoop: &'static str,

    pub group_results: &'static str,
    pub group_pinned: &'static str,
    pub group_recent: &'static str,
    pub group_portable: &'static str,
    pub group_installed: &'static str,
    pub group_scoop_cmd: &'static str,

    pub empty_scanning: &'static str,
    pub empty_no_results: &'static str,
    pub empty_hint: &'static str,
    pub calc_header_prefix: &'static str,
    pub calc_copy_kbd: &'static str,
    pub provider_open_kbd: &'static str,
    pub file_search_heading: &'static str,
    pub file_search_searching: &'static str,
    pub file_search_unavailable_title: &'static str,
    pub file_search_unavailable_hint: &'static str,
    pub file_search_no_matches: &'static str,
    pub file_search_folder_badge: &'static str,
    pub file_search_file_badge: &'static str,
    pub onboarding_banner_text: &'static str,
    pub onboarding_banner_cta: &'static str,

    pub grid_empty_title: &'static str,
    pub grid_empty_hint: &'static str,
    pub launchpad_empty_hint: &'static str,
    pub grid_drop_tip: &'static str,
    pub grid_nav_pinned: &'static str,
    pub grid_nav_all: &'static str,
    pub grid_nav_review: &'static str,
    pub grid_review_cta: &'static str,

    pub footer_select: &'static str,
    pub footer_filter: &'static str,
    pub footer_list: &'static str,
    pub footer_grid: &'static str,
    pub footer_floating: &'static str,
    pub footer_launch: &'static str,
    pub footer_more_actions: &'static str,
    pub footer_close: &'static str,

    pub insp_empty: &'static str,
    pub insp_source_cat: &'static str,
    pub insp_executable: &'static str,
    pub insp_working_dir: &'static str,
    pub insp_aliases: &'static str,
    pub insp_frecency: &'static str,
    pub insp_flag_pe: &'static str,
    pub insp_flag_usb_rel: &'static str,
    pub insp_flag_auto_cwd: &'static str,
    pub insp_btn_run: &'static str,
    pub insp_btn_launch: &'static str,
    pub insp_btn_pinned: &'static str,
    pub insp_btn_pin: &'static str,
    pub insp_btn_folder: &'static str,
    pub ai_badge_catalog: &'static str,
    pub ai_badge_model: &'static str,
    pub ai_badge_manual: &'static str,
    pub ai_badge_low_conf: &'static str,
    pub act_quick_category: &'static str,
    pub act_reset_category: &'static str,

    pub actions_header_prefix: &'static str,
    pub act_run_cmd: &'static str,
    pub act_launch_app: &'static str,
    pub act_run_admin: &'static str,
    pub act_open_folder: &'static str,
    pub act_copy_path: &'static str,
    pub act_unpin: &'static str,
    pub act_pin: &'static str,
    pub act_edit_meta: &'static str,
    pub act_hide: &'static str,
    pub act_trash_portable: &'static str,
    pub act_uninstall: &'static str,

    pub meta_title_prefix: &'static str,
    pub meta_aliases_label: &'static str,
    pub meta_aliases_placeholder: &'static str,
    pub meta_category_label: &'static str,
    pub meta_category_placeholder: &'static str,
    pub meta_category_quick_pick: &'static str,
    pub meta_category_reset: &'static str,
    pub meta_cancel: &'static str,
    pub meta_save: &'static str,

    pub settings_title: &'static str,
    pub settings_tab_general: &'static str,
    pub settings_tab_appearance: &'static str,
    pub settings_tab_sources: &'static str,
    pub settings_tab_categories: &'static str,
    pub settings_tab_extensions: &'static str,
    pub settings_tab_ai: &'static str,
    pub settings_tab_about: &'static str,
    pub settings_done: &'static str,
    pub settings_general_desc: &'static str,
    pub settings_appearance_desc: &'static str,
    pub settings_sources_desc: &'static str,
    pub settings_categories_desc: &'static str,
    pub settings_extensions_desc: &'static str,
    pub settings_ai_desc: &'static str,
    pub settings_about_desc: &'static str,
    pub settings_theme_heading: &'static str,
    pub settings_preview_heading: &'static str,
    pub settings_preview_query: &'static str,
    pub settings_preview_item_sub: &'static str,
    pub settings_hotkey: &'static str,
    pub settings_hotkey_prompt: &'static str,
    pub settings_hotkey_recording: &'static str,
    pub settings_hotkey_click_to_bind: &'static str,
    pub settings_hotkey_needs_mod: &'static str,
    pub settings_theme_dark: &'static str,
    pub settings_theme_light: &'static str,
    pub settings_autostart_on: &'static str,
    pub settings_autostart_off: &'static str,
    pub storage_portable: &'static str,
    pub storage_standard: &'static str,

    pub app_layout_heading: &'static str,
    pub app_layout_standard_hint: &'static str,
    pub app_layout_compact_hint: &'static str,
    pub app_layout_fullscreen_hint: &'static str,
    pub app_scale_suffix: &'static str,
    pub app_font_label: &'static str,
    pub app_font_reset: &'static str,
    pub app_font_a11y: &'static str,
    pub app_backdrop_heading: &'static str,
    pub app_opacity_label: &'static str,
    pub app_opacity_a11y: &'static str,
    pub app_behavior_heading: &'static str,
    pub app_topmost_on: &'static str,
    pub app_topmost_off: &'static str,
    pub app_residency_tray_hint: &'static str,
    pub app_residency_silent_hint: &'static str,
    pub app_residency_ondemand_hint: &'static str,
    pub app_language_heading: &'static str,
    pub app_language_hint: &'static str,
    pub app_dedup_heading: &'static str,
    pub app_dedup_portable_hint: &'static str,
    pub app_dedup_installed_hint: &'static str,
    pub app_dedup_exact_hint: &'static str,
    pub dedup_merges_empty: &'static str,
    pub dedup_merges_scanning: &'static str,

    pub ext_everything_heading: &'static str,
    pub ext_everything_on: &'static str,
    pub ext_everything_off: &'static str,
    pub ext_everything_prefix_label: &'static str,
    pub ext_everything_prefix_placeholder: &'static str,
    pub ext_everything_save_prefix: &'static str,
    pub ext_everything_hint: &'static str,
    pub ext_web_heading: &'static str,
    pub ext_web_on: &'static str,
    pub ext_web_off: &'static str,
    pub ext_web_reset: &'static str,
    pub ext_web_empty: &'static str,
    pub ext_web_kw_placeholder: &'static str,
    pub ext_web_name_placeholder: &'static str,
    pub ext_web_url_placeholder: &'static str,
    pub ext_web_add: &'static str,
    pub ext_web_hint: &'static str,

    pub roots_heading: &'static str,
    pub roots_empty: &'static str,
    pub roots_disable: &'static str,
    pub roots_enable: &'static str,
    pub roots_add: &'static str,
    pub roots_path_placeholder: &'static str,
    pub roots_label_placeholder: &'static str,
    pub blacklist_empty: &'static str,
    pub blacklist_restore: &'static str,

    pub ai_heading: &'static str,
    pub ai_enabled_on: &'static str,
    pub ai_enabled_off: &'static str,
    pub ai_local_only_on: &'static str,
    pub ai_local_only_off: &'static str,
    pub ai_privacy_note: &'static str,
    pub ai_url_placeholder: &'static str,
    pub ai_model_placeholder: &'static str,
    pub ai_key_saved_placeholder: &'static str,
    pub ai_key_empty_placeholder: &'static str,
    pub ai_save: &'static str,
    pub ai_clear_key: &'static str,
    pub ai_probe_btn: &'static str,
    pub ai_probing: &'static str,
    pub ai_presets_label: &'static str,
    pub ai_discovered_models_label: &'static str,
    pub ai_reasoning_label: &'static str,
    pub ai_web_lookup_label: &'static str,
    pub ai_web_lookup_hint: &'static str,
    pub ai_web_lookup_local_warn: &'static str,
    pub ai_running: &'static str,
    pub ai_run_btn: &'static str,
    pub ai_reorganize_btn: &'static str,
    pub cat_heading: &'static str,
    pub cat_hint: &'static str,
    pub cat_name_placeholder: &'static str,
    pub cat_scope_placeholder: &'static str,
    pub cat_add: &'static str,
    pub cat_reset: &'static str,
    pub cat_edit_save: &'static str,
    pub cat_edit_cancel: &'static str,
    pub cat_go_ai: &'static str,
    pub cat_empty_hint: &'static str,

    pub about_subtitle: &'static str,
    pub about_update_heading: &'static str,
    pub about_update_auto_on: &'static str,
    pub about_update_auto_off: &'static str,
    pub about_update_check_btn: &'static str,
    pub about_update_checking: &'static str,
    pub about_update_open_releases: &'static str,
    pub about_update_download_btn: &'static str,
    pub about_update_stage_btn: &'static str,
    pub about_update_retry_btn: &'static str,
    pub about_update_install_btn: &'static str,
    pub about_update_downloading: &'static str,
    pub about_update_ready_hint: &'static str,
    pub about_update_download_failed: &'static str,
    pub about_update_skip_btn: &'static str,
    pub about_update_never: &'static str,
    pub about_update_no_release: &'static str,
    pub about_update_hint_portable: &'static str,
    pub about_update_hint_standard: &'static str,
    pub about_update_err_rate_limit: &'static str,
    pub about_update_err_network: &'static str,
    pub about_update_err_invalid: &'static str,
    pub about_storage_heading: &'static str,
    pub about_mode_label: &'static str,
    pub about_data_dir_label: &'static str,
    pub about_log_file_label: &'static str,
    pub about_index_label: &'static str,
    pub about_open_data_dir: &'static str,
    pub about_open_logs_dir: &'static str,
    pub about_copy_diag: &'static str,
    pub about_diag_note: &'static str,

    pub toast_rescanning: &'static str,
    pub toast_theme_dark: &'static str,
    pub toast_theme_light: &'static str,
    pub toast_topmost_on: &'static str,
    pub toast_topmost_off: &'static str,
    pub toast_root_removed: &'static str,
    pub toast_autostart_on: &'static str,
    pub toast_autostart_off: &'static str,
    pub toast_ai_on: &'static str,
    pub toast_ai_off: &'static str,
    pub toast_ai_local_on: &'static str,
    pub toast_ai_local_off: &'static str,
    pub toast_ai_saved: &'static str,
    pub toast_ai_saved_with_key: &'static str,
    pub toast_ai_key_cleared: &'static str,
    pub toast_ai_no_http: &'static str,
    pub toast_ai_enriching: &'static str,
    pub toast_ai_up_to_date: &'static str,
    pub toast_diag_copied: &'static str,
    pub toast_data_dir_opened: &'static str,
    pub toast_logs_dir_opened: &'static str,
    pub toast_update_up_to_date: &'static str,
    pub toast_update_opened: &'static str,
    pub toast_update_auto_on: &'static str,
    pub toast_update_auto_off: &'static str,
    pub toast_update_download_failed: &'static str,
}

pub fn strings(lang: UiLanguage) -> &'static Strings {
    match lang {
        UiLanguage::ZhCn => &zh::ZH,
        UiLanguage::EnUs => &en::EN,
    }
}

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

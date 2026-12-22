use std::sync::Arc;

use gpui_kit::{Context, Window};
use sling_core::{AppId, UiLanguage, WebShortcutError, validate_web_shortcut};

use super::SlingLauncher;
use crate::{
    actions_popover::render_actions_popover,
    editor_modal::render_metadata_editor,
    model::{ActionEntry, UiItem},
    settings_modal::{SettingsModalProps, SettingsModalState, render_settings_modal},
    theme::Palette,
};

impl SlingLauncher {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_actions_overlay(
        &self,
        active_item: Option<&UiItem>,
        active_categories: &[sling_core::CategoryDef],
        active_actions: &[ActionEntry],
        viewport: gpui_kit::Size<gpui_kit::Pixels>,
        rem_px: f32,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        let app_id = active_item.map(|i| i.id.clone());
        let is_cmd = active_item.is_some_and(|i| i.source == sling_core::SourceKind::Command);
        let cur_cat = active_item
            .map(|i| i.category_id.clone())
            .unwrap_or_else(|| gpui_kit::SharedString::new_static(""));
        let has_manual = active_item.is_some_and(|i| i.has_manual_category);
        let name = active_item
            .map(|i| i.name.clone())
            .unwrap_or_else(|| gpui_kit::SharedString::new_static("Sling"));
        render_actions_popover(
            app_id,
            name,
            is_cmd,
            cur_cat,
            has_manual,
            active_categories,
            active_actions,
            self.action_idx.min(active_actions.len() - 1),
            self.actions_anchor,
            viewport,
            rem_px,
            self.lang,
            p,
            cx,
        )
    }

    pub(super) fn render_metadata_overlay(
        &self,
        editor: &crate::editor_modal::MetadataEditorState,
        active_categories: &[sling_core::CategoryDef],
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        render_metadata_editor(
            editor,
            active_categories,
            &self.modal_focus_handle,
            self.lang,
            p,
            cx,
        )
    }

    pub(super) fn render_settings_overlay(
        &self,
        modal: &SettingsModalState,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let cfg = self.engine.config();
        let paths = self.engine.paths();
        let storage_root = paths.root_dir.display().to_string();
        let log_file_path = paths.log_file().display().to_string();
        let hidden_items: Vec<(AppId, String)> = self
            .items
            .iter()
            .filter(|i| i.hidden)
            .map(|i| (i.id.clone(), i.name.to_string()))
            .collect();
        let props = SettingsModalProps {
            config: &cfg,
            storage_mode: paths.mode,
            storage_root: &storage_root,
            log_file_path: &log_file_path,
            indexed_count: self.items.len(),
            is_scanning: self.is_scanning,
            hidden_items: &hidden_items,
            dedup_merges: &self.snapshot.dedup_merges,
            autostart_on: self.autostart_enabled,
            dark_mode: self.dark_mode,
            ui_scale_percent: self.ui_scale_percent,
            font_size_px: self.font_size_px,
            always_on_top: self.always_on_top,
            backdrop: self.backdrop,
            window_opacity_percent: self.window_opacity_percent,
            residency_mode: self.residency_mode,
            layout_mode: self.layout_mode,
            deduplication_policy: self.deduplication_policy,
            language_pref: self.language_pref,
            lang: self.lang,
            current_hotkey: &self.current_hotkey,
            has_ai_key: self.has_ai_key,
            ai_running: self.ai_running,
            ai_probe_state: &self.ai_probe_state,
            update_state: &self.update_state,
            has_update_badge: self.update_state.resolved_available(&cfg.update).is_some(),
        };
        render_settings_modal(modal, &self.modal_focus_handle, &props, p, cx)
    }

    pub fn toggle_everything_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().everything.enabled;
        self.persist_config_change(|cfg| cfg.everything.enabled = next, cx);
        let q = self.query(cx);
        self.sync_file_search_for_query(&q, cx);
        let msg = match (self.lang, next) {
            (UiLanguage::ZhCn, true) => "已启用 Everything 全盘文件检索",
            (UiLanguage::ZhCn, false) => "已关闭 Everything 文件检索",
            (UiLanguage::EnUs, true) => "Everything file search enabled",
            (UiLanguage::EnUs, false) => "Everything file search disabled",
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    pub fn save_everything_prefix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let raw = modal
            .everything_prefix_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if raw.is_empty()
            || raw.len() > 16
            || !raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            let msg = match self.lang {
                UiLanguage::ZhCn => "触发前缀需为 1–16 位英文字母、数字或连字符（如 f）",
                UiLanguage::EnUs => {
                    "Prefix must be 1-16 ASCII letters, digits, or hyphens (e.g. f)"
                }
            };
            self.status_toast = Some((msg.into(), false));
            cx.notify();
            return;
        }
        let collides_web = self
            .engine
            .config()
            .web_shortcuts
            .iter()
            .any(|s| s.enabled && s.keyword.eq_ignore_ascii_case(&raw));
        modal
            .everything_prefix_input
            .update(cx, |i, cx| i.set_value(raw.clone(), window, cx));
        let saved = raw.clone();
        self.persist_config_change(|cfg| cfg.everything.prefix = saved, cx);
        let q = self.query(cx);
        self.sync_file_search_for_query(&q, cx);
        let msg = match (self.lang, collides_web) {
            (UiLanguage::ZhCn, true) => {
                format!("Everything 前缀已设为「{raw} 」（注意：将优先于同名网页前缀）")
            }
            (UiLanguage::ZhCn, false) => format!("Everything 触发前缀已设为「{raw} 」"),
            (UiLanguage::EnUs, true) => {
                format!("Everything prefix set to '{raw} ' (takes priority over same web prefix)")
            }
            (UiLanguage::EnUs, false) => format!("Everything trigger prefix set to '{raw} '"),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    pub fn toggle_web_shortcuts_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().web_shortcuts_enabled;
        self.persist_config_change(|cfg| cfg.web_shortcuts_enabled = next, cx);
        let msg = match (self.lang, next) {
            (UiLanguage::ZhCn, true) => "已启用网页直达与自定义搜索前缀",
            (UiLanguage::ZhCn, false) => "已关闭网页搜索前缀",
            (UiLanguage::EnUs, true) => "Web search prefixes enabled",
            (UiLanguage::EnUs, false) => "Web search prefixes disabled",
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    pub fn add_web_shortcut_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let kw = modal.web_keyword_input.read(cx).value().to_string();
        let name = modal.web_name_input.read(cx).value().to_string();
        let url = modal.web_url_input.read(cx).value().to_string();

        if kw.trim().is_empty() && url.trim().is_empty() {
            return;
        }
        let shortcut = match validate_web_shortcut(&kw, &name, &url) {
            Ok(s) => s,
            Err(err) => {
                let msg = match (self.lang, err) {
                    (UiLanguage::ZhCn, WebShortcutError::InvalidKeyword) => {
                        "前缀需为 1–16 位英文字母、数字或连字符（如 mdn）"
                    }
                    (UiLanguage::ZhCn, WebShortcutError::InvalidUrlTemplate) => {
                        "URL 模板必须为有效的 http:// 或 https:// 网址"
                    }
                    (UiLanguage::EnUs, WebShortcutError::InvalidKeyword) => {
                        "Prefix must be 1-16 ASCII letters, digits, or hyphens (e.g. mdn)"
                    }
                    (UiLanguage::EnUs, WebShortcutError::InvalidUrlTemplate) => {
                        "URL template must be a valid http:// or https:// URL"
                    }
                };
                self.status_toast = Some((msg.into(), false));
                cx.notify();
                return;
            }
        };
        let ev_cfg = self.engine.config().everything;
        let collides_ev =
            ev_cfg.enabled && ev_cfg.prefix.trim().eq_ignore_ascii_case(&shortcut.keyword);

        modal
            .web_keyword_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        modal
            .web_name_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        modal
            .web_url_input
            .update(cx, |i, cx| i.set_value("", window, cx));

        let engine = Arc::clone(&self.engine);
        let label = format!("{} ({})", shortcut.name, shortcut.keyword);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.upsert_web_shortcut(shortcut) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(_) => {
                    let msg = match (view.lang, collides_ev) {
                        (UiLanguage::ZhCn, true) => {
                            format!("已保存网页前缀 {label}（提示：与当前 Everything 前缀同名，后者优先）")
                        }
                        (UiLanguage::ZhCn, false) => format!("已保存网页前缀: {label}"),
                        (UiLanguage::EnUs, true) => {
                            format!("Saved web shortcut {label} (shadowed by active Everything prefix)")
                        }
                        (UiLanguage::EnUs, false) => format!("Saved web shortcut: {label}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("保存网页前缀失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to save web shortcut: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_web_shortcut_by_keyword(&mut self, keyword: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let kw = keyword.to_string();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.toggle_web_shortcut(&kw) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if let Err(err) = res {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("更新网页前缀失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to update web shortcut: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn remove_web_shortcut_by_keyword(&mut self, keyword: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let kw = keyword.to_string();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.remove_web_shortcut(&kw) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.status_toast = Some(match (view.lang, res) {
                    (UiLanguage::ZhCn, Ok(_)) => ("已删除网页前缀".into(), true),
                    (UiLanguage::EnUs, Ok(_)) => ("Removed web shortcut".into(), true),
                    (UiLanguage::ZhCn, Err(e)) => (format!("删除网页前缀失败: {e}").into(), false),
                    (UiLanguage::EnUs, Err(e)) => {
                        (format!("Failed to remove web shortcut: {e}").into(), false)
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn reset_web_shortcuts_defaults(&mut self, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.reset_web_shortcuts() })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.status_toast = Some(match (view.lang, res) {
                    (UiLanguage::ZhCn, Ok(_)) => ("已恢复默认网页搜索前缀".into(), true),
                    (UiLanguage::EnUs, Ok(_)) => ("Restored default web shortcuts".into(), true),
                    (UiLanguage::ZhCn, Err(e)) => (format!("恢复默认前缀失败: {e}").into(), false),
                    (UiLanguage::EnUs, Err(e)) => (
                        format!("Failed to restore default shortcuts: {e}").into(),
                        false,
                    ),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

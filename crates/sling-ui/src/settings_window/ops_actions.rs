use gpui_kit::{AppContext as _, Context, Window, component::input::InputState};
use sling_core::{
    AiGatewayPreset, AiReasoningEffort, AiWebLookupMode, AppId, DeduplicationPolicy,
    PackageManagerKind,
};
use sling_engine::AiEnrichScope;

use super::{EditingCategoryState, SlingSettingsWindow};
use crate::i18n::strings;

impl SlingSettingsWindow {
    // ── Sources, Dedup & Hidden Items ──────────────────────────────────────────────────────

    pub(super) fn add_root_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_path = self.root_path_input.read(cx).value().trim().to_string();
        let label = self.root_label_input.read(cx).value().trim().to_string();
        if raw_path.is_empty() {
            return;
        }
        self.root_path_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.root_label_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.launcher
            .update(cx, |l, cx| l.add_portable_root_values(raw_path, label, cx));
    }

    pub(super) fn toggle_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.toggle_portable_root_by_id(root_id, cx));
    }

    pub(super) fn remove_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.remove_portable_root_by_id(root_id, cx));
    }

    pub(super) fn set_deduplication_policy(
        &mut self,
        policy: DeduplicationPolicy,
        cx: &mut Context<Self>,
    ) {
        self.launcher
            .update(cx, |l, cx| l.set_deduplication_policy(policy, cx));
    }

    pub(super) fn unhide_app_by_id(&mut self, app_id: AppId, name: String, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.unhide_app_by_id(app_id, name, cx));
    }

    // ── Categories: Add, Reorder, Inline Edit, Delete, Reset ───────────────────────────────

    pub(super) fn add_category_from_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.ai_cat_name_input.read(cx).value().trim().to_string();
        let hint = self.ai_cat_hint_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.ai_cat_name_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.ai_cat_hint_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.launcher
            .update(cx, |l, cx| l.add_category_values(name, hint, cx));
    }

    pub(super) fn start_edit_category(
        &mut self,
        category_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (lang, found) = {
            let l = self.launcher.read(cx);
            let cfg = l.engine_config();
            let lang = l.resolved_language();
            let def = cfg
                .categories
                .into_iter()
                .find(|c| c.id.eq_ignore_ascii_case(category_id));
            (lang, def)
        };
        let Some(def) = found else {
            return;
        };
        let t = strings(lang);
        let init_name = def.display_name(lang).to_string();
        let init_hint = def.hint.clone();
        let name_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t.cat_name_placeholder);
            st.set_value(init_name, window, cx);
            st
        });
        let hint_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t.cat_scope_placeholder);
            st.set_value(init_hint, window, cx);
            st
        });
        name_input.update(cx, |i, cx| i.focus(window, cx));
        self.editing_category = Some(EditingCategoryState {
            id: def.id,
            name_input,
            hint_input,
        });
        cx.notify();
    }

    pub(super) fn cancel_edit_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_category.take().is_some() {
            self.focus_container(window, cx);
            cx.notify();
        }
    }

    pub(super) fn save_edit_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editing_category.as_ref() else {
            return;
        };
        let category_id = ed.id.clone();
        let new_name = ed.name_input.read(cx).value().trim().to_string();
        let new_hint = ed.hint_input.read(cx).value().trim().to_string();
        let (valid, lang) = {
            let l = self.launcher.read(cx);
            let cfg = l.engine_config();
            (
                sling_core::CategoryDef::validate_update(
                    &category_id,
                    &new_name,
                    &new_hint,
                    &cfg.categories,
                )
                .is_some(),
                l.resolved_language(),
            )
        };
        if !valid {
            // Preserve the user's inline edit draft on typo/duplicate so they can correct it.
            let msg = match lang {
                sling_core::UiLanguage::ZhCn => "分类名无效或与其他分类重复",
                sling_core::UiLanguage::EnUs => {
                    "Category name is invalid or duplicates another group"
                }
            };
            self.launcher
                .update(cx, |l, cx| l.show_status_toast(msg, false, cx));
            cx.notify();
            return;
        }
        self.editing_category = None;
        self.focus_container(window, cx);
        self.launcher.update(cx, |l, cx| {
            l.update_category_values(category_id, new_name, new_hint, cx)
        });
        cx.notify();
    }

    pub(super) fn reorder_category(
        &mut self,
        from_idx: usize,
        to_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from_idx == to_idx {
            return;
        }
        if self.editing_category.take().is_some() {
            self.focus_container(window, cx);
        }
        self.launcher.update(cx, |l, cx| {
            l.reorder_category_by_index(from_idx, to_idx, cx)
        });
    }

    pub(super) fn delete_category_by_id(
        &mut self,
        category_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .editing_category
            .as_ref()
            .is_some_and(|ed| ed.id.eq_ignore_ascii_case(category_id))
        {
            self.editing_category = None;
            self.focus_container(window, cx);
        }
        self.launcher
            .update(cx, |l, cx| l.delete_category_by_id(category_id, cx));
    }

    pub(super) fn reset_default_categories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_category.take().is_some() {
            self.focus_container(window, cx);
        }
        self.launcher
            .update(cx, |l, cx| l.reset_default_categories(cx));
    }

    // ── Extensions: Everything & Web Shortcuts ─────────────────────────────────────────────

    pub(super) fn toggle_everything_enabled(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.toggle_everything_enabled(cx));
    }

    pub(super) fn save_everything_prefix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self
            .everything_prefix_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let normalized = self
            .launcher
            .update(cx, |l, cx| l.save_everything_prefix_value(raw, cx));
        if let Some(saved) = normalized {
            self.everything_prefix_input
                .update(cx, |i, cx| i.set_value(saved, window, cx));
        }
    }

    pub(super) fn toggle_web_shortcuts_enabled(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.toggle_web_shortcuts_enabled(cx));
    }

    pub(super) fn add_web_shortcut_from_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kw = self.web_keyword_input.read(cx).value().to_string();
        let name = self.web_name_input.read(cx).value().to_string();
        let url = self.web_url_input.read(cx).value().to_string();
        let accepted = self
            .launcher
            .update(cx, |l, cx| l.add_web_shortcut_values(kw, name, url, cx));
        if accepted {
            self.web_keyword_input
                .update(cx, |i, cx| i.set_value("", window, cx));
            self.web_name_input
                .update(cx, |i, cx| i.set_value("", window, cx));
            self.web_url_input
                .update(cx, |i, cx| i.set_value("", window, cx));
        }
    }

    pub(super) fn toggle_web_shortcut_by_keyword(&mut self, kw: &str, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.toggle_web_shortcut_by_keyword(kw, cx));
    }

    pub(super) fn remove_web_shortcut_by_keyword(&mut self, kw: &str, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.remove_web_shortcut_by_keyword(kw, cx));
    }

    pub(super) fn reset_web_shortcuts_defaults(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.reset_web_shortcuts_defaults(cx));
    }

    // ── AI Gateway & Privacy ───────────────────────────────────────────────────────────────

    pub(super) fn toggle_ai_enabled(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.toggle_ai_enabled(cx));
    }

    pub(super) fn toggle_ai_local_only(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.toggle_ai_local_only(cx));
    }

    pub(super) fn apply_ai_preset(
        &mut self,
        preset: AiGatewayPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ai_base_url_input
            .update(cx, |i, cx| i.set_value(preset.base_url, window, cx));
        self.ai_model_input
            .update(cx, |i, cx| i.set_value(preset.default_model, window, cx));
        self.launcher
            .update(cx, |l, cx| l.apply_ai_preset_values(preset, cx));
    }

    pub(super) fn select_probed_model(
        &mut self,
        model_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ai_model_input
            .update(cx, |i, cx| i.set_value(model_id.clone(), window, cx));
        self.launcher
            .update(cx, |l, cx| l.select_probed_model_value(model_id, cx));
    }

    pub(super) fn set_ai_reasoning_effort(
        &mut self,
        effort: AiReasoningEffort,
        cx: &mut Context<Self>,
    ) {
        self.launcher
            .update(cx, |l, cx| l.set_ai_reasoning_effort(effort, cx));
    }

    pub(super) fn set_ai_web_lookup(&mut self, mode: AiWebLookupMode, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.set_ai_web_lookup(mode, cx));
    }

    fn peek_ai_inputs(&self, cx: &Context<Self>) -> (String, String, Option<String>) {
        let base_url = self.ai_base_url_input.read(cx).value().trim().to_string();
        let model = self.ai_model_input.read(cx).value().trim().to_string();
        let raw_key = self.ai_api_key_input.read(cx).value().trim().to_string();
        (base_url, model, (!raw_key.is_empty()).then_some(raw_key))
    }

    fn clear_ai_api_key_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ai_api_key_input.read(cx).value().is_empty() {
            self.ai_api_key_input
                .update(cx, |i, cx| i.set_value("", window, cx));
        }
    }

    pub(super) fn probe_ai_endpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (base_url, model, pending_key) = self.peek_ai_inputs(cx);
        let accepted = self.launcher.update(cx, |l, cx| {
            l.probe_ai_endpoint_values(base_url, model, pending_key, cx)
        });
        if accepted {
            self.clear_ai_api_key_input(window, cx);
        }
    }

    pub(super) fn save_ai_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (base_url, model, pending_key) = self.peek_ai_inputs(cx);
        self.clear_ai_api_key_input(window, cx);
        self.launcher.update(cx, |l, cx| {
            l.save_ai_settings_values(base_url, model, pending_key, cx)
        });
    }

    pub(super) fn clear_ai_api_key(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.clear_ai_api_key_async(cx));
    }

    pub(super) fn trigger_ai_enrichment_scoped(
        &mut self,
        scope: AiEnrichScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (base_url, model, pending_key) = self.peek_ai_inputs(cx);
        let accepted = self.launcher.update(cx, |l, cx| {
            l.trigger_ai_enrichment_values(scope, base_url, model, pending_key, cx)
        });
        if accepted {
            self.clear_ai_api_key_input(window, cx);
        }
    }

    // ── About, Updates & Diagnostics ───────────────────────────────────────────────────────

    pub(super) fn open_data_folder(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.open_data_folder(cx));
    }

    pub(super) fn open_logs_folder(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.open_logs_folder(cx));
    }

    pub(super) fn copy_diagnostics_summary(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.copy_diagnostics_summary(cx));
    }

    pub(super) fn check_for_updates_manual(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.check_for_updates_manual(cx));
    }

    pub(super) fn cancel_update_check(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.cancel_update_check(cx));
    }

    pub(super) fn retry_update_check_direct(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.retry_update_check_direct(cx));
    }

    pub(super) fn toggle_auto_update_check(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.toggle_auto_update_check(cx));
    }

    pub(super) fn open_release_url(&mut self, url: String, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.open_release_url(url, cx));
    }

    pub(super) fn skip_available_update(&mut self, ver: String, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.skip_available_update(ver, cx));
    }

    pub(super) fn download_and_stage_update(&mut self, ver: String, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.download_and_stage_update(ver, cx));
    }

    pub(super) fn retry_update_download_direct(&mut self, ver: String, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.retry_update_download_direct(ver, cx));
    }

    pub(super) fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.cancel_update_download(cx));
    }

    pub(super) fn apply_staged_update_and_quit(&mut self, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.apply_staged_update_and_quit(cx));
    }

    pub(super) fn copy_package_manager_upgrade_cmd(
        &mut self,
        pm: PackageManagerKind,
        cx: &mut Context<Self>,
    ) {
        self.launcher
            .update(cx, |l, cx| l.copy_package_manager_upgrade_cmd(pm, cx));
    }
}

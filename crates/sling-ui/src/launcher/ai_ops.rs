use std::sync::Arc;

use gpui_kit::{Context, Window};
use sling_core::UiLanguage;

use super::SlingLauncher;
use crate::i18n::strings;

impl SlingLauncher {
    pub fn toggle_ai_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().ai.enabled;
        self.persist_config_change(|cfg| cfg.ai.enabled = next, cx);
        let t = strings(self.lang);
        self.status_toast = Some((
            if next { t.toast_ai_on } else { t.toast_ai_off }.into(),
            true,
        ));
        cx.notify();
    }

    pub fn toggle_ai_local_only(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().ai.local_only;
        self.persist_config_change(|cfg| cfg.ai.local_only = next, cx);
        let t = strings(self.lang);
        self.status_toast = Some((
            if next {
                t.toast_ai_local_on
            } else {
                t.toast_ai_local_off
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Reads and clears any pending AI inputs from the open Settings modal, persisting
    /// `base_url` and `model` immediately in memory (and flushing to disk off the UI thread).
    /// Returns any newly typed API key so callers can persist it sequentially before use.
    fn capture_ai_inputs_and_flush_config(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let modal = self.settings_modal.as_ref()?;
        let base_url = modal.ai_base_url_input.read(cx).value().trim().to_string();
        let model = modal.ai_model_input.read(cx).value().trim().to_string();
        let raw_key = modal.ai_api_key_input.read(cx).value().trim().to_string();
        if !raw_key.is_empty() {
            modal
                .ai_api_key_input
                .update(cx, |i, cx| i.set_value("", window, cx));
        }

        self.persist_config_change(
            |cfg| {
                if !base_url.is_empty() {
                    cfg.ai.base_url = base_url;
                }
                if !model.is_empty() {
                    cfg.ai.model = model;
                }
            },
            cx,
        );

        (!raw_key.is_empty()).then_some(raw_key)
    }

    /// Saves AI Base URL, Model, and optional API key (encrypted via DPAPI off UI thread).
    pub fn save_ai_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_modal.is_none() {
            return;
        }
        let Some(raw_key) = self.capture_ai_inputs_and_flush_config(window, cx) else {
            self.status_toast = Some((strings(self.lang).toast_ai_saved.into(), true));
            cx.notify();
            return;
        };

        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { (save_key)(&raw_key) })
                .await;
            let _ = this.update_in(cx, |view, window, cx| match res {
                Ok(()) => {
                    view.has_ai_key = true;
                    view.sync_ai_key_placeholder(window, cx);
                    view.status_toast =
                        Some((strings(view.lang).toast_ai_saved_with_key.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("保存加密密钥失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to save encrypted key: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn clear_ai_api_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { (save_key)("") })
                .await;
            let _ = this.update_in(cx, |view, window, cx| match res {
                Ok(()) => {
                    view.has_ai_key = false;
                    view.sync_ai_key_placeholder(window, cx);
                    view.status_toast =
                        Some((strings(view.lang).toast_ai_key_cleared.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("清除密钥失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to clear key: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Triggers privacy-sanitized AI classification & summary enrichment off the UI thread.
    /// Any newly typed API key is saved via DPAPI sequentially BEFORE calling the endpoint
    /// so concurrent write/read races never drop credentials.
    pub fn trigger_ai_enrichment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_running {
            return;
        }
        let pending_key = self.capture_ai_inputs_and_flush_config(window, cx);
        let Some(http) = self.callbacks.ai_http_client.clone() else {
            self.status_toast = Some((strings(self.lang).toast_ai_no_http.into(), false));
            cx.notify();
            return;
        };

        self.ai_running = true;
        self.status_toast = Some((strings(self.lang).toast_ai_enriching.into(), false));
        cx.notify();

        let engine = Arc::clone(&self.engine);
        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        let load_key = Arc::clone(&self.callbacks.load_ai_key);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let mut saved_new_key = false;
                    let effective_key = if let Some(new_key) = pending_key {
                        (save_key)(&new_key).map_err(sling_core::SlingError::Platform)?;
                        saved_new_key = true;
                        Some(new_key)
                    } else {
                        (load_key)()
                    };
                    let res = engine.enrich_with_ai(http.as_ref(), effective_key.as_deref())?;
                    Ok::<_, sling_core::SlingError>((saved_new_key, res))
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.ai_running = false;
                match outcome {
                    Ok((saved_new_key, (report, snap))) => {
                        if saved_new_key {
                            view.has_ai_key = true;
                            view.sync_ai_key_placeholder(window, cx);
                        }
                        view.apply_snapshot(snap, cx);
                        view.status_toast = Some(match report.partial_error {
                            Some(err) => (
                                match view.lang {
                                    UiLanguage::ZhCn => format!(
                                        "已保存 {} 个软件分类，后续批次中断: {err}",
                                        report.enriched_count
                                    ),
                                    UiLanguage::EnUs => format!(
                                        "Saved {} apps; later batch interrupted: {err}",
                                        report.enriched_count
                                    ),
                                }
                                .into(),
                                false,
                            ),
                            None if report.enriched_count > 0 => (
                                match view.lang {
                                    UiLanguage::ZhCn => format!(
                                        "AI 补全完成：新增 {} 个程序分类与功能简介 ({})",
                                        report.enriched_count, report.model_used
                                    ),
                                    UiLanguage::EnUs => format!(
                                        "AI enriched {} apps ({})",
                                        report.enriched_count, report.model_used
                                    ),
                                }
                                .into(),
                                true,
                            ),
                            None => (strings(view.lang).toast_ai_up_to_date.into(), true),
                        });
                    }
                    Err(err) => {
                        view.status_toast = Some((format!("{err}").into(), false));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

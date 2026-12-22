use std::sync::Arc;

use gpui_kit::{Context, SharedString, Window};
use sling_core::{AiGatewayPreset, AiReasoningEffort, AiWebLookupMode, UiLanguage};
use sling_engine::{AiEnrichScope, AiProbeResult};

use super::{
    SlingLauncher,
    ai_secret::{format_enrich_toast, resolve_effective_key, with_secret_ticket},
};
use crate::i18n::{format_ai_error, strings};

/// Transient UI state for the AI gateway `/models` connectivity & model-discovery probe.
#[derive(Clone, Debug, Default)]
pub enum AiProbeUiState {
    #[default]
    Idle,
    Probing,
    Ready(AiProbeResult),
    Failed(SharedString),
}

impl SlingLauncher {
    pub fn ai_probe_error_text(&self) -> Option<&str> {
        match &self.ai_probe_state {
            AiProbeUiState::Failed(msg) => Some(msg.as_ref()),
            _ => None,
        }
    }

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

    /// Queries persisted DPAPI key presence through [`AiSecretQueue`] so opening Settings can
    /// never race a subsequent Save / Clear Key action and revert `has_ai_key` to a stale value.
    pub(super) fn refresh_ai_key_status_async(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let check_ai_key = Arc::clone(&self.callbacks.has_ai_key);
        let (secret_ticket, secret_gate) = self.ai_secret_queue.issue();
        cx.spawn_in(window, async move |this, cx| {
            let has_key = cx
                .background_executor()
                .spawn(async move {
                    with_secret_ticket(&secret_gate, secret_ticket, || (check_ai_key)())
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                if view.ai_secret_queue.try_apply(secret_ticket) && view.has_ai_key != has_key {
                    view.has_ai_key = has_key;
                    view.sync_ai_key_placeholder(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_ai_local_only(&mut self, cx: &mut Context<Self>) {
        let cfg = self.engine.config();
        let next = !cfg.ai.local_only;
        let web_active = cfg.ai.web_lookup.uses_network();
        if matches!(self.ai_probe_state, AiProbeUiState::Probing) {
            self.ai_probe_gen = self.ai_probe_gen.wrapping_add(1);
            self.ai_probe_state = AiProbeUiState::Idle;
        }
        self.persist_config_change(|c| c.ai.local_only = next, cx);
        let t = strings(self.lang);
        let msg: SharedString = if next && web_active {
            match self.lang {
                UiLanguage::ZhCn => {
                    "AI 接口仅本机锁已开启（注意：低置信度联网补查仍处于开启状态）".into()
                }
                UiLanguage::EnUs => {
                    "LLM local-only enabled (note: low-confidence web lookup is still on)".into()
                }
            }
        } else if next {
            t.toast_ai_local_on.into()
        } else {
            t.toast_ai_local_off.into()
        };
        self.status_toast = Some((msg, true));
        cx.notify();
    }

    pub fn apply_ai_preset(
        &mut self,
        preset: AiGatewayPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &self.settings_modal {
            modal
                .ai_base_url_input
                .update(cx, |i, cx| i.set_value(preset.base_url, window, cx));
            // Always update model field (clearing stale models when switching to Magpie/LM Studio).
            modal
                .ai_model_input
                .update(cx, |i, cx| i.set_value(preset.default_model, window, cx));
        }
        self.ai_probe_gen = self.ai_probe_gen.wrapping_add(1);
        self.ai_probe_state = AiProbeUiState::Idle;
        self.persist_config_change(
            |cfg| {
                cfg.ai.base_url = preset.base_url.to_string();
                cfg.ai.model = preset.default_model.to_string();
                if !preset.is_local {
                    cfg.ai.local_only = false;
                }
            },
            cx,
        );
        let msg = match (self.lang, preset.is_local) {
            (UiLanguage::ZhCn, true) => format!(
                "已应用 {} 预设 ({})，可点击「检测并获取模型」",
                preset.label, preset.base_url
            ),
            (UiLanguage::ZhCn, false) => format!(
                "已应用 {} 云端预设（已自动放开本机锁），请填写 API Key",
                preset.label
            ),
            (UiLanguage::EnUs, true) => format!(
                "Applied {} preset ({}) — click Test & Fetch Models",
                preset.label, preset.base_url
            ),
            (UiLanguage::EnUs, false) => format!(
                "Applied {} cloud preset (local-only unlocked) — enter API Key",
                preset.label
            ),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    pub fn select_probed_model(
        &mut self,
        model_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &self.settings_modal {
            modal
                .ai_model_input
                .update(cx, |i, cx| i.set_value(model_id.clone(), window, cx));
        }
        let cloned = model_id.clone();
        self.persist_config_change(|cfg| cfg.ai.model = cloned, cx);
        let msg = match self.lang {
            UiLanguage::ZhCn => format!("已选择模型: {model_id}"),
            UiLanguage::EnUs => format!("Selected model: {model_id}"),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    pub fn set_ai_reasoning_effort(&mut self, effort: AiReasoningEffort, cx: &mut Context<Self>) {
        self.persist_config_change(|cfg| cfg.ai.reasoning_effort = effort, cx);
        cx.notify();
    }

    pub fn set_ai_web_lookup(&mut self, mode: AiWebLookupMode, cx: &mut Context<Self>) {
        self.persist_config_change(|cfg| cfg.ai.web_lookup = mode, cx);
        cx.notify();
    }

    /// Probes `{base_url}/models` off the UI thread, populating discovered models and latency.
    pub fn probe_ai_endpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.ai_probe_state, AiProbeUiState::Probing) {
            return;
        }
        let pending_key = self.capture_ai_inputs_and_flush_config(window, cx);
        let Some(http) = self.callbacks.ai_http_client.clone() else {
            self.ai_probe_state =
                AiProbeUiState::Failed(strings(self.lang).toast_ai_no_http.into());
            cx.notify();
            return;
        };

        let cfg = self.engine.config();
        let base_url = cfg.ai.base_url;
        let local_only = cfg.ai.local_only;
        let engine = Arc::clone(&self.engine);
        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        let load_key = Arc::clone(&self.callbacks.load_ai_key);
        self.ai_probe_gen = self.ai_probe_gen.wrapping_add(1);
        let probe_gen = self.ai_probe_gen;
        let (secret_ticket, secret_gate) = self.ai_secret_queue.issue();
        self.ai_probe_state = AiProbeUiState::Probing;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let (saved_new_key, outcome) = cx
                .background_executor()
                .spawn(async move {
                    match resolve_effective_key(
                        &secret_gate,
                        secret_ticket,
                        save_key.as_ref(),
                        load_key.as_ref(),
                        pending_key,
                    ) {
                        Ok((saved, key)) => (
                            saved,
                            engine.probe_ai_endpoint(
                                &base_url,
                                local_only,
                                http.as_ref(),
                                key.as_deref(),
                            ),
                        ),
                        Err(err) => (false, Err(err)),
                    }
                })
                .await;

            let _ = this.update_in(cx, |view, window, cx| {
                if saved_new_key && view.ai_secret_queue.try_apply(secret_ticket) {
                    view.has_ai_key = true;
                    view.sync_ai_key_placeholder(window, cx);
                }
                if view.ai_probe_gen != probe_gen {
                    cx.notify();
                    return;
                }
                match outcome {
                    Ok(probe_res) => {
                        if let Some(first) = probe_res.models.first() {
                            let cur_model = view.engine.config().ai.model;
                            let listed = probe_res
                                .models
                                .iter()
                                .any(|m| m.id.eq_ignore_ascii_case(&cur_model));
                            if cur_model.trim().is_empty() || !listed {
                                let picked = first.id.clone();
                                if let Some(modal) = &view.settings_modal {
                                    modal.ai_model_input.update(cx, |i, cx| {
                                        i.set_value(picked.clone(), window, cx)
                                    });
                                }
                                view.persist_config_change(|c| c.ai.model = picked, cx);
                            }
                        }
                        view.ai_probe_state = AiProbeUiState::Ready(probe_res);
                    }
                    Err(err) => {
                        let msg = format_ai_error(&err, view.lang);
                        view.ai_probe_state = AiProbeUiState::Failed(msg.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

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
                cfg.ai.model = model;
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
        self.ai_probe_gen = self.ai_probe_gen.wrapping_add(1);
        self.ai_probe_state = AiProbeUiState::Idle;
        let Some(raw_key) = self.capture_ai_inputs_and_flush_config(window, cx) else {
            self.status_toast = Some((strings(self.lang).toast_ai_saved.into(), true));
            cx.notify();
            return;
        };

        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        let (secret_ticket, secret_gate) = self.ai_secret_queue.issue();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    with_secret_ticket(&secret_gate, secret_ticket, || (save_key)(&raw_key))
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| match res {
                Ok(()) => {
                    if view.ai_secret_queue.try_apply(secret_ticket) {
                        view.has_ai_key = true;
                        view.sync_ai_key_placeholder(window, cx);
                    }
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
        self.ai_probe_gen = self.ai_probe_gen.wrapping_add(1);
        self.ai_probe_state = AiProbeUiState::Idle;
        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        let (secret_ticket, secret_gate) = self.ai_secret_queue.issue();
        cx.spawn_in(window, async move |this, cx| {
            let res =
                cx.background_executor()
                    .spawn(async move {
                        with_secret_ticket(&secret_gate, secret_ticket, || (save_key)(""))
                    })
                    .await;
            let _ = this.update_in(cx, |view, window, cx| match res {
                Ok(()) => {
                    if view.ai_secret_queue.try_apply(secret_ticket) {
                        view.has_ai_key = false;
                        view.sync_ai_key_placeholder(window, cx);
                    }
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

    pub fn trigger_ai_enrichment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trigger_ai_enrichment_scoped(AiEnrichScope::IncludeLowConfidence, window, cx);
    }

    /// Triggers privacy-sanitized AI classification & summary enrichment off the UI thread.
    pub fn trigger_ai_enrichment_scoped(
        &mut self,
        scope: AiEnrichScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let (secret_ticket, secret_gate) = self.ai_secret_queue.issue();
        cx.spawn_in(window, async move |this, cx| {
            let (saved_new_key, outcome) = cx
                .background_executor()
                .spawn(async move {
                    match resolve_effective_key(
                        &secret_gate,
                        secret_ticket,
                        save_key.as_ref(),
                        load_key.as_ref(),
                        pending_key,
                    ) {
                        Ok((saved, key)) => (
                            saved,
                            engine.enrich_with_ai_scoped(scope, http.as_ref(), key.as_deref()),
                        ),
                        Err(err) => (false, Err(err)),
                    }
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.ai_running = false;
                if saved_new_key && view.ai_secret_queue.try_apply(secret_ticket) {
                    view.has_ai_key = true;
                    view.sync_ai_key_placeholder(window, cx);
                }
                match outcome {
                    Ok((report, snap)) => {
                        view.apply_snapshot(snap, cx);
                        view.status_toast = Some(format_enrich_toast(&report, view.lang));
                    }
                    Err(err) => {
                        view.status_toast = Some((format_ai_error(&err, view.lang).into(), false));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

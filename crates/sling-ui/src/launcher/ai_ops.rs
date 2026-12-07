use std::sync::Arc;

use gpui_kit::{Context, Window};

use super::SlingLauncher;

impl SlingLauncher {
    pub fn toggle_ai_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().ai.enabled;
        self.persist_config_change(|cfg| cfg.ai.enabled = next, cx);
        self.status_toast = Some((
            if next {
                "已启用 AI 智能分类与简介补全"
            } else {
                "已关闭 AI 外部补全（内置离线词典仍生效）"
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    pub fn toggle_ai_local_only(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().ai.local_only;
        self.persist_config_change(|cfg| cfg.ai.local_only = next, cx);
        self.status_toast = Some((
            if next {
                "隐私锁已开启：仅允许访问本机 127.0.0.1 / localhost"
            } else {
                "隐私锁已放开：允许访问自定义云端 OpenAI 兼容接口"
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Saves AI Base URL, Model, and optional API key (encrypted via DPAPI off UI thread).
    pub fn save_ai_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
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

        if raw_key.is_empty() {
            self.status_toast = Some(("已保存 AI 接口与模型配置".into(), true));
            cx.notify();
            return;
        }

        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { (save_key)(&raw_key) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(()) => {
                    view.has_ai_key = true;
                    view.status_toast = Some(("AI 配置与 DPAPI 加密密钥已保存".into(), true));
                    cx.notify();
                }
                Err(err) => {
                    view.status_toast = Some((format!("保存加密密钥失败: {err}").into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn clear_ai_api_key(&mut self, cx: &mut Context<Self>) {
        let save_key = Arc::clone(&self.callbacks.save_ai_key);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { (save_key)("") })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(()) => {
                    view.has_ai_key = false;
                    view.status_toast = Some(("已清除本地 DPAPI 加密密钥".into(), true));
                    cx.notify();
                }
                Err(err) => {
                    view.status_toast = Some((format!("清除密钥失败: {err}").into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Triggers privacy-sanitized AI classification & summary enrichment off the UI thread.
    pub fn trigger_ai_enrichment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_running {
            return;
        }
        if self.settings_modal.is_some() {
            self.save_ai_settings(window, cx);
        }
        let Some(http) = self.callbacks.ai_http_client.clone() else {
            self.status_toast = Some(("当前运行环境未挂载 HTTP 传输层".into(), false));
            cx.notify();
            return;
        };

        self.ai_running = true;
        self.status_toast = Some((
            "正在脱敏批处理并调用 AI 生成分类与功能简介...".into(),
            false,
        ));
        cx.notify();

        let engine = Arc::clone(&self.engine);
        let load_key = Arc::clone(&self.callbacks.load_ai_key);
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let api_key = (load_key)();
                    engine.enrich_with_ai(http.as_ref(), api_key.as_deref())
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.ai_running = false;
                match outcome {
                    Ok((report, snap)) => {
                        view.apply_snapshot(snap, cx);
                        view.status_toast = Some((
                            if report.enriched_count > 0 {
                                format!(
                                    "AI 补全完成：新增 {} 个程序分类与功能简介 ({})",
                                    report.enriched_count, report.model_used
                                )
                            } else {
                                "所有未排除程序均已有分类与简介，无需重复调用".to_string()
                            }
                            .into(),
                            true,
                        ));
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

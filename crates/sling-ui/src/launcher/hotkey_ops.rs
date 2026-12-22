use std::sync::Arc;

use gpui_kit::Context;
use sling_core::UiLanguage;

use super::SlingLauncher;

impl SlingLauncher {
    pub(crate) fn set_hotkey_suspended(&self, suspended: bool) {
        (self.callbacks.on_hotkey_suspend)(suspended);
    }

    /// Persists a newly captured global hotkey off the UI thread and updates live UI status.
    pub(crate) fn bind_recorded_hotkey(&mut self, spec: String, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_hotkey_change = Arc::clone(&self.callbacks.on_hotkey_change);
        cx.spawn(async move |this, cx| {
            let ok = cx
                .background_executor()
                .spawn(async move {
                    if (on_hotkey_change)(&spec) {
                        let _ = engine.update_config(|cfg| cfg.hotkey = spec.clone());
                        Ok(spec)
                    } else {
                        Err(spec)
                    }
                })
                .await;
            let _ = this.update(cx, |view, cx| match ok {
                Ok(spec) => {
                    view.current_hotkey = spec.clone();
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("全局热键已绑定为 {spec}"),
                        UiLanguage::EnUs => format!("Global hotkey bound to {spec}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(spec) => {
                    (view.callbacks.on_hotkey_suspend)(false);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => {
                            format!("热键无效或被其他程序占用，已恢复原热键: {spec}")
                        }
                        UiLanguage::EnUs => {
                            format!("Hotkey invalid or already in use: {spec}")
                        }
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

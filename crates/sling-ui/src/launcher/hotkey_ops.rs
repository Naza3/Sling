use std::sync::Arc;

use gpui_kit::{Context, Window};
use sling_core::UiLanguage;

use super::SlingLauncher;
use crate::{
    hotkey_capture::{HotkeyCaptureResult, format_keystroke_as_hotkey},
    i18n::strings,
};

impl SlingLauncher {
    /// Starts or stops click-to-record global hotkey capture on mouse press.
    pub fn toggle_hotkey_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let already = self
            .settings_modal
            .as_ref()
            .is_some_and(|m| m.recording_hotkey);
        if already {
            self.cancel_hotkey_recording(cx);
            return;
        }
        let Some(modal) = &mut self.settings_modal else {
            return;
        };
        modal.recording_hotkey = true;
        modal.hotkey_hint = None;
        // Move focus away from any Settings text box so typing never leaks while recording.
        self.focus_modal_container(window, cx);
        (self.callbacks.on_hotkey_suspend)(true);

        let weak = cx.entity().downgrade();
        let sub = cx.intercept_keystrokes(move |event, _window, cx| {
            cx.stop_propagation();
            let result = format_keystroke_as_hotkey(&event.keystroke);
            let _ = weak.update(cx, |this, cx| {
                this.handle_recorded_hotkey(result, cx);
            });
        });
        self.hotkey_capture_sub = Some(sub);
        cx.notify();
    }

    pub fn cancel_hotkey_recording(&mut self, cx: &mut Context<Self>) {
        let was_recording = self.hotkey_capture_sub.take().is_some()
            || self
                .settings_modal
                .as_ref()
                .is_some_and(|m| m.recording_hotkey);
        if let Some(modal) = &mut self.settings_modal {
            modal.recording_hotkey = false;
            modal.hotkey_hint = None;
        }
        if was_recording {
            (self.callbacks.on_hotkey_suspend)(false);
            cx.notify();
        }
    }

    fn handle_recorded_hotkey(&mut self, result: HotkeyCaptureResult, cx: &mut Context<Self>) {
        match result {
            HotkeyCaptureResult::IgnoredModifierOnly => {}
            HotkeyCaptureResult::NeedsModifier => {
                if let Some(modal) = &mut self.settings_modal {
                    modal.hotkey_hint = Some(strings(self.lang).settings_hotkey_needs_mod.into());
                }
                cx.notify();
            }
            HotkeyCaptureResult::Cancelled => {
                self.cancel_hotkey_recording(cx);
            }
            HotkeyCaptureResult::Bound(spec) => {
                self.hotkey_capture_sub = None;
                if let Some(modal) = &mut self.settings_modal {
                    modal.recording_hotkey = false;
                    modal.hotkey_hint = None;
                }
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
                cx.notify();
            }
        }
    }
}

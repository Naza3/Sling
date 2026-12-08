use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, ScrollHandle, Window,
    component::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
};
use sling_core::{SlingConfig, UiLanguage};

use super::SlingLauncher;
use crate::{
    hotkey_capture::{HotkeyCaptureResult, format_keystroke_as_hotkey},
    i18n::{format_root_summary, strings},
    settings_modal::{SettingsModalState, SettingsTab},
};

impl SlingLauncher {
    pub fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.settings_modal
            && modal.active_tab != tab
        {
            modal.active_tab = tab;
            cx.notify();
        }
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(false, window, cx);
    }

    /// Opens Settings scrolled directly to the Portable App Roots section (used by the
    /// first-run onboarding banner and the filter bar portable summary shortcut).
    pub fn open_settings_at_roots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(true, window, cx);
    }

    pub(super) fn sync_ai_key_placeholder(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(modal) = &self.settings_modal {
            let t = strings(self.lang);
            let ph = if self.has_ai_key {
                t.ai_key_saved_placeholder
            } else {
                t.ai_key_empty_placeholder
            };
            modal
                .ai_api_key_input
                .update(cx, |i, cx| i.set_placeholder(ph, window, cx));
        }
    }

    fn open_settings_inner(
        &mut self,
        scroll_to_roots: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;
        let cfg = self.engine.config();
        self.current_hotkey = cfg.hotkey;
        let ai_base_url = cfg.ai.base_url;
        let ai_model = cfg.ai.model;
        let has_key_hint = self.has_ai_key;
        let t = strings(self.lang);
        let root_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_path_placeholder));
        let root_label_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_label_placeholder));
        let ai_base_url_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t.ai_url_placeholder);
            st.set_value(ai_base_url, window, cx);
            st
        });
        let ai_model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t.ai_model_placeholder);
            st.set_value(ai_model, window, cx);
            st
        });
        let ai_api_key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(if has_key_hint {
                t.ai_key_saved_placeholder
            } else {
                t.ai_key_empty_placeholder
            });
            st.set_masked(true, window, cx);
            st
        });
        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(SlingConfig::MIN_OPACITY_PERCENT))
                .max(f32::from(SlingConfig::MAX_OPACITY_PERCENT))
                .step(1.0)
                .default_value(f32::from(self.window_opacity_percent))
        });
        let font_size_slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(SlingConfig::MIN_FONT_SIZE_PX))
                .max(f32::from(SlingConfig::MAX_FONT_SIZE_PX))
                .step(1.0)
                .default_value(f32::from(self.font_size_px))
        });
        let opacity_sub = cx.subscribe_in(
            &opacity_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(val) => {
                    this.set_window_opacity_live(val.start().round() as u8, cx);
                }
                SliderEvent::Release(val) => {
                    this.set_window_opacity_percent(val.start().round() as u8, window, cx);
                }
            },
        );
        let font_sub = cx.subscribe_in(
            &font_size_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(val) => {
                    this.set_font_size_live(val.start().round() as u8, window, cx);
                }
                SliderEvent::Release(val) => {
                    this.set_font_size_px(val.start().round() as u8, window, cx);
                }
            },
        );
        self.settings_subscriptions = vec![opacity_sub, font_sub];

        let general_scroll_handle = ScrollHandle::new();
        if scroll_to_roots {
            // Child 2 in `settings-scroll-body` is `render_portable_roots_section`.
            general_scroll_handle.scroll_to_item(2);
        }
        root_path_input.update(cx, |i, cx| i.focus(window, cx));
        self.settings_modal = Some(SettingsModalState {
            active_tab: SettingsTab::General,
            general_scroll_handle,
            ai_scroll_handle: ScrollHandle::new(),
            about_scroll_handle: ScrollHandle::new(),
            recording_hotkey: false,
            hotkey_hint: None,
            root_path_input,
            root_label_input,
            ai_base_url_input,
            ai_model_input,
            ai_api_key_input,
            opacity_slider,
            font_size_slider,
        });
        self.sync_window_size(window, cx);

        let check_autostart = Arc::clone(&self.callbacks.is_autostart_enabled);
        let check_ai_key = Arc::clone(&self.callbacks.has_ai_key);
        cx.spawn_in(window, async move |this, cx| {
            let (enabled, has_key) = cx
                .background_executor()
                .spawn(async move { ((check_autostart)(), (check_ai_key)()) })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                let mut changed = false;
                if view.autostart_enabled != enabled {
                    view.autostart_enabled = enabled;
                    changed = true;
                }
                if view.has_ai_key != has_key {
                    view.has_ai_key = has_key;
                    view.sync_ai_key_placeholder(window, cx);
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();

        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_hotkey_recording(cx);
        self.flush_dirty_config_async(cx);
        if self.topmost_suspended_for_external {
            self.topmost_suspended_for_external = false;
            if self.always_on_top && self.native_dialog_count == 0 {
                (self.callbacks.on_always_on_top_change)(true);
            }
        }
        self.settings_modal = None;
        self.settings_subscriptions.clear();
        self.sync_window_size(window, cx);
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub fn add_root_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let raw_path = modal.root_path_input.read(cx).value().trim().to_string();
        let label = modal.root_label_input.read(cx).value().trim().to_string();
        if raw_path.is_empty() {
            return;
        }
        modal
            .root_path_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        modal
            .root_label_input
            .update(cx, |i, cx| i.set_value("", window, cx));

        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        enum AddRootError {
            NotAbsolute(String),
            NotFound(String),
            SaveFailed(String),
        }

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let path = PathBuf::from(&raw_path);
                    if !path.is_absolute() {
                        return Err(AddRootError::NotAbsolute(raw_path));
                    }
                    if !path.is_dir() {
                        return Err(AddRootError::NotFound(raw_path));
                    }
                    let serial = (resolve_serial)(&path);
                    let cfg = engine
                        .add_portable_root(label, path.clone(), serial)
                        .map_err(|e| AddRootError::SaveFailed(e.to_string()))?;
                    (on_watch_dir)(&path);
                    (on_rescan)();
                    Ok((cfg, raw_path))
                })
                .await;
            let _ = this.update(cx, |view, cx| match outcome {
                Ok((cfg, added_path)) => {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已添加便携根目录: {added_path}"),
                        UiLanguage::EnUs => format!("Added portable root: {added_path}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match (view.lang, err) {
                        (UiLanguage::ZhCn, AddRootError::NotAbsolute(p)) => {
                            format!("请输入本地盘绝对路径（例如 D:\\Portable）: {p}")
                        }
                        (UiLanguage::EnUs, AddRootError::NotAbsolute(p)) => {
                            format!("Enter an absolute local path (e.g. D:\\Portable): {p}")
                        }
                        (UiLanguage::ZhCn, AddRootError::NotFound(p)) => {
                            format!("目录不存在: {p}")
                        }
                        (UiLanguage::EnUs, AddRootError::NotFound(p)) => {
                            format!("Folder not found: {p}")
                        }
                        (UiLanguage::ZhCn, AddRootError::SaveFailed(e)) => {
                            format!("保存配置失败: {e}")
                        }
                        (UiLanguage::EnUs, AddRootError::SaveFailed(e)) => {
                            format!("Failed to save config: {e}")
                        }
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn remove_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.remove_portable_root(&id)?;
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    view.status_toast = Some((strings(view.lang).toast_root_removed.into(), true));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.toggle_portable_root(&id)?;
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    cx.notify();
                });
            }
        })
        .detach();
    }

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
        window.focus(&self.focus_handle, cx);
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

    pub fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let next = !self.autostart_enabled;
        let engine = Arc::clone(&self.engine);
        let set_autostart = Arc::clone(&self.callbacks.set_autostart_enabled);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    (set_autostart)(next)?;
                    let _ = engine.update_config(|cfg| cfg.launch_at_startup = next);
                    Ok::<bool, String>(next)
                })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(enabled) => {
                    view.autostart_enabled = enabled;
                    let t = strings(view.lang);
                    view.status_toast = Some((
                        if enabled {
                            t.toast_autostart_on
                        } else {
                            t.toast_autostart_off
                        }
                        .into(),
                        true,
                    ));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("设置开机自启失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to update startup setting: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_theme_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_theme(window, cx);
    }
}

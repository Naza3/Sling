use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, ExternalPaths, ScrollHandle, Window,
    component::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
};
use sling_core::{AppId, SlingConfig};

use super::{SlingLauncher, format_root_summary};
use crate::{
    hotkey_capture::{HotkeyCaptureResult, format_keystroke_as_hotkey},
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
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;
        let cfg = self.engine.config();
        self.current_hotkey = cfg.hotkey;
        let ai_base_url = cfg.ai.base_url;
        let ai_model = cfg.ai.model;
        let has_key_hint = self.has_ai_key;
        let root_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(r"例如: D:\Portable"));
        let root_label_input = cx.new(|cx| InputState::new(window, cx).placeholder("分组名称"));
        let ai_base_url_input = cx.new(|cx| {
            let mut st =
                InputState::new(window, cx).placeholder("Base URL (如 http://127.0.0.1:11434/v1)");
            st.set_value(ai_base_url, window, cx);
            st
        });
        let ai_model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("模型 (如 qwen2.5:3b)");
            st.set_value(ai_model, window, cx);
            st
        });
        let ai_api_key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(if has_key_hint {
                "API Key 已由 DPAPI 加密保存（留空则保持不变）"
            } else {
                "API Key（本机 Ollama 可留空；云端经 DPAPI 加密存储）"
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

        root_path_input.update(cx, |i, cx| i.focus(window, cx));
        self.settings_modal = Some(SettingsModalState {
            active_tab: SettingsTab::General,
            general_scroll_handle: ScrollHandle::new(),
            ai_scroll_handle: ScrollHandle::new(),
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
        cx.spawn(async move |this, cx| {
            let (enabled, has_key) = cx
                .background_executor()
                .spawn(async move { ((check_autostart)(), (check_ai_key)()) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let mut changed = false;
                if view.autostart_enabled != enabled {
                    view.autostart_enabled = enabled;
                    changed = true;
                }
                if view.has_ai_key != has_key {
                    view.has_ai_key = has_key;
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

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let path = PathBuf::from(&raw_path);
                    if !path.is_absolute() {
                        return Err(format!(
                            "请输入本地盘绝对路径（例如 D:\\Portable）: {raw_path}"
                        ));
                    }
                    if !path.is_dir() {
                        return Err(format!("目录不存在: {raw_path}"));
                    }
                    let serial = (resolve_serial)(&path);
                    let cfg = engine
                        .add_portable_root(label, path.clone(), serial)
                        .map_err(|e| format!("保存配置失败: {e}"))?;
                    (on_watch_dir)(&path);
                    (on_rescan)();
                    Ok((cfg, raw_path))
                })
                .await;
            let _ = this.update(cx, |view, cx| match outcome {
                Ok((cfg, added_path)) => {
                    view.portable_root_label = format_root_summary(&cfg);
                    view.status_toast =
                        Some((format!("已添加便携根目录: {added_path}").into(), true));
                    cx.notify();
                }
                Err(msg) => {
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
                    view.portable_root_label = format_root_summary(&cfg);
                    view.status_toast = Some(("已移除便携根目录并触发重扫".into(), true));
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
                    view.portable_root_label = format_root_summary(&cfg);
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
                    modal.hotkey_hint = Some("请按住 Ctrl / Alt / Shift / Win + 按键".into());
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
                            view.status_toast =
                                Some((format!("全局热键已绑定为 {spec}").into(), true));
                            cx.notify();
                        }
                        Err(spec) => {
                            (view.callbacks.on_hotkey_suspend)(false);
                            view.status_toast = Some((
                                format!("热键无效或被其他程序占用，已恢复原热键: {spec}").into(),
                                false,
                            ));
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
                    view.status_toast = Some((
                        if enabled {
                            "已开启开机自动启动"
                        } else {
                            "已关闭开机自动启动"
                        }
                        .into(),
                        true,
                    ));
                    cx.notify();
                }
                Err(err) => {
                    view.status_toast = Some((format!("设置开机自启失败: {err}").into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_theme_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_theme(window, cx);
    }

    pub fn unhide_app_by_id(&mut self, app_id: AppId, name: String, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.set_hidden(&app_id, false) })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |view, cx| {
                    view.status_toast = Some((format!("已从黑名单恢复 {name}").into(), true));
                    view.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();
    }

    /// Handles external folders or `.exe` files dropped onto the Sling window (off the UI thread).
    pub(super) fn handle_external_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let dropped: Vec<PathBuf> = paths.paths().to_vec();
        if dropped.is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let mut added = 0usize;
                    let mut last_cfg = None;
                    for raw in dropped {
                        let dir = if raw.is_dir() {
                            raw
                        } else if raw.is_file()
                            && raw
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                            && let Some(parent) = raw.parent()
                        {
                            parent.to_path_buf()
                        } else {
                            continue;
                        };
                        let label = dir
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Portable")
                            .to_string();
                        let serial = (resolve_serial)(&dir);
                        if let Ok(cfg) = engine.add_portable_root(label, dir.clone(), serial) {
                            (on_watch_dir)(&dir);
                            last_cfg = Some(cfg);
                            added += 1;
                        }
                    }
                    if added > 0 {
                        (on_rescan)();
                    }
                    (added, last_cfg)
                })
                .await;

            if outcome.0 > 0 {
                let _ = this.update(cx, |view, cx| {
                    if let Some(cfg) = outcome.1 {
                        view.portable_root_label = format_root_summary(&cfg);
                    }
                    view.status_toast = Some((
                        format!("已拖入收录 {} 个便携目录，正在后台扫描...", outcome.0).into(),
                        true,
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn close_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.metadata_editor = None;
        self.sync_window_size(window, cx);
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub fn save_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.metadata_editor.take() else {
            return;
        };
        let aliases_raw = editor.aliases_input.read(cx).value().to_string();
        let category_raw = editor.category_input.read(cx).value().to_string();
        let aliases: Vec<String> = aliases_raw
            .split([',', '，'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let category = {
            let trimmed = category_raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };

        let engine = Arc::clone(&self.engine);
        let app_id = editor.app_id;
        let app_name = editor.app_name;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    engine.update_alias_and_category(&app_id, &aliases, category.as_deref())
                })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |view, cx| {
                    view.status_toast =
                        Some((format!("已保存 {app_name} 的别名与分类").into(), true));
                    view.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();

        self.sync_window_size(window, cx);
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }
}

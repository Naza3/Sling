use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui_kit::{Context, ExternalPaths, Focusable as _, Window, WindowBounds};
use sling_core::SettingsWindowBounds;

use super::{SettingsTab, SlingSettingsWindow};
use crate::{
    hotkey_capture::{HotkeyCaptureResult, format_keystroke_as_hotkey},
    i18n::strings,
};

const BOUNDS_SAVE_DEBOUNCE_MS: u64 = 240;

impl SlingSettingsWindow {
    /// Switches the active Settings tab without touching `SlingLauncher` (safe to call from
    /// inside an existing `SlingLauncher` borrow). Returns `true` if hotkey recording was cancelled.
    pub(crate) fn switch_tab_local(
        &mut self,
        tab: SettingsTab,
        snapshot: Option<super::SettingsRenderSnapshot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if snapshot.is_some() {
            self.pending_snapshot = snapshot;
        }
        let was_recording = self.hotkey_capture_sub.take().is_some() || self.recording_hotkey;
        self.recording_hotkey = false;
        self.hotkey_hint = None;
        if self.active_tab != tab {
            self.active_tab = tab;
            self.editing_category = None;
        }
        match tab {
            SettingsTab::Sources => {
                self.root_path_input.update(cx, |i, cx| i.focus(window, cx));
            }
            SettingsTab::Ai => {
                self.ai_base_url_input
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            _ => {
                self.focus_container(window, cx);
            }
        }
        cx.notify();
        was_recording
    }

    pub fn set_active_tab(
        &mut self,
        tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab == tab {
            return;
        }
        let was_recording = self.switch_tab_local(tab, None, window, cx);
        if was_recording {
            self.launcher
                .update(cx, |l, _| l.set_hotkey_suspended(false));
        }
        if tab == SettingsTab::About {
            self.launcher
                .update(cx, |l, cx| l.maybe_auto_check_updates(cx));
        }
    }

    pub(super) fn has_focused_input(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.root_path_input.focus_handle(cx).is_focused(window)
            || self.root_label_input.focus_handle(cx).is_focused(window)
            || self
                .everything_prefix_input
                .focus_handle(cx)
                .is_focused(window)
            || self.web_keyword_input.focus_handle(cx).is_focused(window)
            || self.web_name_input.focus_handle(cx).is_focused(window)
            || self.web_url_input.focus_handle(cx).is_focused(window)
            || self.ai_base_url_input.focus_handle(cx).is_focused(window)
            || self.ai_model_input.focus_handle(cx).is_focused(window)
            || self.ai_api_key_input.focus_handle(cx).is_focused(window)
            || self.ai_cat_name_input.focus_handle(cx).is_focused(window)
            || self.ai_cat_hint_input.focus_handle(cx).is_focused(window)
            || self.editing_category.as_ref().is_some_and(|ed| {
                ed.name_input.focus_handle(cx).is_focused(window)
                    || ed.hint_input.focus_handle(cx).is_focused(window)
            })
    }

    pub(super) fn focus_container(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub(super) fn open_welcome_guide(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.open_welcome(lwin, cx);
            });
        });
    }

    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finalize_on_close(window, cx);
        window.remove_window();
    }

    /// Idempotently saves final window bounds, stops hotkey recording, flushes config, and clears
    /// host handles when the Settings window closes via `Esc`, `Done`, `Ctrl+,`, or OS `×`.
    pub(super) fn finalize_on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.bounds_save_gen.fetch_add(1, Ordering::SeqCst);
        self.cancel_hotkey_recording(cx);

        let bounds = self.read_current_bounds(window, cx);
        let closing_handle = window.window_handle();
        let launcher_win = self.launcher_window;
        self.launcher.update(cx, |l, cx| {
            if let Some(b) = bounds {
                l.save_settings_window_bounds(b, cx);
            }
            l.on_settings_window_closed(closing_handle, launcher_win, cx);
        });
    }

    fn read_current_bounds(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<SettingsWindowBounds> {
        let launcher_ref = self.launcher.read(cx);
        if launcher_ref.has_native_settings_bounds_reader() {
            return launcher_ref
                .read_native_settings_bounds()
                .map(SettingsWindowBounds::sanitized);
        }
        let (rect, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) => (b, true),
            WindowBounds::Fullscreen(b) => (b, true),
        };
        let w = f32::from(rect.size.width).round();
        let h = f32::from(rect.size.height).round();
        if w < 100.0 || h < 100.0 {
            return None;
        }
        Some(
            SettingsWindowBounds {
                x: f32::from(rect.origin.x).round() as i32,
                y: f32::from(rect.origin.y).round() as i32,
                width: w as u32,
                height: h as u32,
                maximized,
            }
            .sanitized(),
        )
    }

    pub(super) fn schedule_bounds_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        let gen_counter = Arc::clone(&self.bounds_save_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(BOUNDS_SAVE_DEBOUNCE_MS))
                .await;
            if gen_counter.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let _ = this.update_in(cx, |view, window, cx| {
                if view.closing || gen_counter.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                if let Some(bounds) = view.read_current_bounds(window, cx) {
                    view.launcher
                        .update(cx, |l, cx| l.save_settings_window_bounds(bounds, cx));
                }
            });
        })
        .detach();
    }

    pub(super) fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            self.cancel_hotkey_recording(cx);
            return;
        }
        if self.editing_category.is_some() {
            self.cancel_edit_category(window, cx);
            return;
        }
        self.close_window(window, cx);
    }

    pub(super) fn handle_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            return;
        }
        match self.active_tab {
            SettingsTab::Categories => {
                if let Some(ed) = &self.editing_category
                    && (ed.name_input.focus_handle(cx).is_focused(window)
                        || ed.hint_input.focus_handle(cx).is_focused(window))
                {
                    self.save_edit_category(window, cx);
                } else {
                    self.add_category_from_settings(window, cx);
                }
            }
            SettingsTab::Ai => {
                self.save_ai_settings(window, cx);
            }
            SettingsTab::Extensions => {
                if self
                    .everything_prefix_input
                    .focus_handle(cx)
                    .is_focused(window)
                {
                    self.save_everything_prefix(window, cx);
                } else {
                    self.add_web_shortcut_from_settings(window, cx);
                }
            }
            SettingsTab::Sources => {
                self.add_root_from_settings(window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn handle_external_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dropped = paths.clone();
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.handle_external_drop_with_focus(&dropped, false, lwin, cx);
                l.focus_settings_window(cx);
            });
        });
        window.activate_window();
        cx.notify();
    }

    pub(super) fn quit_app_cleanly(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.closing {
            self.closing = true;
            self.bounds_save_gen.fetch_add(1, Ordering::SeqCst);
            self.cancel_hotkey_recording(cx);
            let bounds = self.read_current_bounds(window, cx);
            self.launcher.update(cx, |l, cx| {
                if let Some(b) = bounds {
                    l.save_settings_window_bounds(b, cx);
                }
                l.clear_settings_window_for_quit();
                l.quit_app_cleanly(cx);
            });
        }
    }

    pub(super) fn toggle_hotkey_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            self.cancel_hotkey_recording(cx);
            return;
        }
        self.recording_hotkey = true;
        self.hotkey_hint = None;
        self.focus_container(window, cx);
        self.launcher
            .update(cx, |l, _| l.set_hotkey_suspended(true));

        let weak = cx.entity().downgrade();
        let sub = cx.intercept_keystrokes(move |event, _, cx| {
            cx.stop_propagation();
            let result = format_keystroke_as_hotkey(&event.keystroke);
            let _ = weak.update(cx, |this, cx| {
                this.handle_recorded_hotkey(result, cx);
            });
        });
        self.hotkey_capture_sub = Some(sub);
        cx.notify();
    }

    pub(super) fn cancel_hotkey_recording(&mut self, cx: &mut Context<Self>) {
        let was_recording = self.hotkey_capture_sub.take().is_some() || self.recording_hotkey;
        self.recording_hotkey = false;
        self.hotkey_hint = None;
        if was_recording {
            self.launcher
                .update(cx, |l, _| l.set_hotkey_suspended(false));
            cx.notify();
        }
    }

    fn handle_recorded_hotkey(&mut self, result: HotkeyCaptureResult, cx: &mut Context<Self>) {
        match result {
            HotkeyCaptureResult::IgnoredModifierOnly => {}
            HotkeyCaptureResult::NeedsModifier => {
                let lang = self.launcher.read(cx).resolved_language();
                self.hotkey_hint = Some(strings(lang).settings_hotkey_needs_mod.into());
                cx.notify();
            }
            HotkeyCaptureResult::Cancelled => {
                self.cancel_hotkey_recording(cx);
            }
            HotkeyCaptureResult::Bound(spec) => {
                self.hotkey_capture_sub = None;
                self.recording_hotkey = false;
                self.hotkey_hint = None;
                self.launcher
                    .update(cx, |l, cx| l.bind_recorded_hotkey(spec, cx));
                cx.notify();
            }
        }
    }
}

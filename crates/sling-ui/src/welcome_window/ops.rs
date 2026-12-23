use gpui_kit::{Context, ExternalPaths, Focusable as _, Window, point, px};
use sling_core::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, ResidencyMode,
};

use super::{SlingWelcomeWindow, WelcomeRenderSnapshot, WelcomeStep};
use crate::{
    hotkey_capture::{HotkeyCaptureResult, format_keystroke_as_hotkey},
    i18n::strings,
    theme::gpui_backdrop,
};

impl SlingWelcomeWindow {
    /// Refreshes the cached snapshot and cancels any in-flight hotkey recording without touching
    /// `SlingLauncher` (safe inside an active `SlingLauncher` borrow). Returns `true` if a
    /// recording session was active so the caller restores the OS global hotkey.
    pub(crate) fn refresh_snapshot_local(
        &mut self,
        snapshot: WelcomeRenderSnapshot,
        cx: &mut Context<Self>,
    ) -> bool {
        self.pending_snapshot = Some(snapshot);
        let was_recording = self.hotkey_capture_sub.take().is_some() || self.recording_hotkey;
        self.recording_hotkey = false;
        self.hotkey_hint = None;
        cx.notify();
        was_recording
    }

    pub fn go_to_step(&mut self, target: WelcomeStep, window: &mut Window, cx: &mut Context<Self>) {
        if self.step == target {
            return;
        }
        self.cancel_hotkey_recording(cx);
        self.step = target;
        self.stage_scroll.set_offset(point(px(0.0), px(0.0)));
        self.focus_container(window, cx);
        cx.notify();
    }

    pub fn next_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.step.next() {
            self.go_to_step(next, window, cx);
        } else {
            self.complete_and_launch(window, cx);
        }
    }

    pub fn prev_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.step.prev() {
            self.go_to_step(prev, window, cx);
        }
    }

    pub(super) fn has_focused_input(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.root_path_input.focus_handle(cx).is_focused(window)
            || self.root_label_input.focus_handle(cx).is_focused(window)
    }

    pub(super) fn focus_container(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub fn skip_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_after_close = false;
        self.reveal_launcher_after_close = true;
        self.finalize_on_close(window, cx);
        window.remove_window();
    }

    pub fn complete_and_launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_after_close = false;
        self.reveal_launcher_after_close = true;
        self.finalize_on_close(window, cx);
        window.remove_window();
    }

    pub fn complete_and_open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_after_close = true;
        self.reveal_launcher_after_close = false;
        self.finalize_on_close(window, cx);
        window.remove_window();
    }

    pub(crate) fn close_silently(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_after_close = false;
        self.reveal_launcher_after_close = false;
        self.finalize_on_close(window, cx);
        window.remove_window();
    }

    /// Idempotently marks onboarding complete, restores any suspended global hotkey, and hands
    /// control back to the Launcher (or Settings) when the Welcome window closes.
    pub(super) fn finalize_on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.cancel_hotkey_recording(cx);
        let closing_handle = window.window_handle();
        let launcher_win = self.launcher_window;
        let open_settings = self.open_settings_after_close;
        let reveal_launcher = self.reveal_launcher_after_close;
        self.launcher.update(cx, |l, cx| {
            l.mark_onboarding_completed(cx);
            l.on_welcome_window_closed(
                closing_handle,
                launcher_win,
                open_settings,
                reveal_launcher,
                cx,
            );
        });
    }

    pub(super) fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            self.cancel_hotkey_recording(cx);
            return;
        }
        self.skip_and_close(window, cx);
    }

    pub(super) fn handle_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            return;
        }
        if self.step == WelcomeStep::Portable && self.has_focused_input(window, cx) {
            let path_text = self.root_path_input.read(cx).value().trim().to_string();
            if !path_text.is_empty() {
                self.add_root_from_welcome(window, cx);
            }
            return;
        }
        self.next_step(window, cx);
    }

    pub(super) fn handle_nav_horizontal(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording_hotkey || self.has_focused_input(window, cx) {
            cx.propagate();
            return;
        }
        if forward {
            if let Some(next) = self.step.next() {
                self.go_to_step(next, window, cx);
            }
        } else {
            self.prev_step(window, cx);
        }
    }

    pub(super) fn quit_app_cleanly(&mut self, cx: &mut Context<Self>) {
        if !self.closing {
            self.closing = true;
            self.cancel_hotkey_recording(cx);
            self.launcher.update(cx, |l, cx| {
                l.clear_welcome_window_for_quit();
                l.quit_app_cleanly(cx);
            });
        }
    }

    pub(super) fn apply_language_preference(
        &mut self,
        pref: LanguagePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.set_language_preference(pref, lwin, cx);
            });
        });
        let lang = self.launcher.read(cx).resolved_language();
        let t = strings(lang);
        window.set_window_title(t.welcome_title);
        self.root_path_input.update(cx, |i, cx| {
            i.set_placeholder(t.roots_path_placeholder, window, cx)
        });
        self.root_label_input.update(cx, |i, cx| {
            i.set_placeholder(t.roots_label_placeholder, window, cx)
        });
        cx.notify();
    }

    pub(super) fn apply_dark_mode(
        &mut self,
        dark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur = self.launcher.read(cx).dark_mode();
        if cur != dark {
            self.apply_toggle_theme(window, cx);
        }
    }

    pub(super) fn apply_toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.toggle_theme(lwin, cx);
            });
        });
        let (font_px, scale) = {
            let l = self.launcher.read(cx);
            (l.font_size_px(), l.ui_scale_percent())
        };
        crate::launcher::apply_theme_font_size(font_px, scale, window, cx);
        cx.notify();
    }

    pub(super) fn apply_backdrop(
        &mut self,
        style: BackdropStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_gpui = gpui_backdrop(self.launcher.read(cx).backdrop());
        let next_gpui = gpui_backdrop(style);
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.set_backdrop(style, lwin, cx);
            });
        });
        if next_gpui != prev_gpui {
            window.set_background_appearance(next_gpui);
        }
        cx.notify();
    }

    pub(super) fn sync_welcome_backdrop_only(&self, cx: &mut Context<Self>) {
        let l = self.launcher.read(cx);
        l.schedule_welcome_backdrop_sync(l.backdrop(), l.dark_mode(), cx);
    }

    pub(super) fn apply_opacity_live(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.set_window_opacity_live(percent, cx));
        cx.notify();
    }

    pub(super) fn apply_opacity(
        &mut self,
        percent: u8,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.set_window_opacity_percent(percent, lwin, cx);
            });
        });
        cx.notify();
    }

    pub(super) fn apply_layout_mode(
        &mut self,
        mode: LauncherLayoutMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| {
                l.set_layout_mode(mode, lwin, cx);
            });
        });
        cx.notify();
    }

    pub(super) fn set_residency_mode(&mut self, mode: ResidencyMode, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.set_residency_mode(mode, cx));
        cx.notify();
    }

    pub(super) fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.toggle_autostart(cx));
        cx.notify();
    }

    pub(super) fn apply_dedup_policy(
        &mut self,
        policy: DeduplicationPolicy,
        cx: &mut Context<Self>,
    ) {
        self.launcher
            .update(cx, |l, cx| l.set_deduplication_policy(policy, cx));
        cx.notify();
    }

    pub(super) fn add_root_from_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_path = self.root_path_input.read(cx).value().trim().to_string();
        let raw_label = self.root_label_input.read(cx).value().trim().to_string();
        if raw_path.is_empty() {
            return;
        }
        self.root_path_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.root_label_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        self.launcher.update(cx, |l, cx| {
            l.add_portable_root_values(raw_path, raw_label, cx)
        });
        cx.notify();
    }

    pub(super) fn remove_root(&mut self, root_id: &str, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.remove_portable_root_by_id(root_id, cx));
        cx.notify();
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
                l.focus_welcome_window(cx);
            });
        });
        window.activate_window();
        cx.notify();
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

use gpui_kit::{
    Context, Window,
    component::{Theme, ThemeMode},
};
use sling_core::{
    BackdropStyle, LanguagePreference, LauncherLayoutMode, ResidencyMode, SlingConfig, UiLanguage,
};

use super::SlingSettingsWindow;
use crate::{
    i18n::strings,
    launcher::apply_theme_font_size,
    theme::{effective_settings_backdrop, gpui_backdrop},
};

impl SlingSettingsWindow {
    pub(super) fn sync_settings_backdrop_only(&self, cx: &Context<Self>) {
        let (style, dark) = {
            let l = self.launcher.read(cx);
            (l.backdrop(), l.dark_mode())
        };
        self.launcher
            .read(cx)
            .schedule_settings_backdrop_sync(style, dark, cx);
    }

    pub(super) fn sync_rem_both_windows(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (font_px, scale) = {
            let l = self.launcher.read(cx);
            (l.font_size_px(), l.ui_scale_percent())
        };
        apply_theme_font_size(font_px, scale, window, cx);
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            apply_theme_font_size(font_px, scale, lwin, cx);
        });
    }

    pub(super) fn apply_layout_mode(
        &mut self,
        mode: LauncherLayoutMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_layout_mode(mode, lwin, cx));
        });
        cx.notify();
    }

    pub(super) fn apply_toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_dark = !self.launcher.read(cx).dark_mode();
        self.apply_dark_mode(next_dark, window, cx);
    }

    pub(super) fn apply_dark_mode(
        &mut self,
        dark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.launcher.read(cx).dark_mode() == dark {
            return;
        }
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher.update(cx, |l, cx| l.toggle_theme(lwin, cx));
        });
        Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        self.sync_rem_both_windows(window, cx);
        cx.notify();
    }

    pub(super) fn apply_ui_scale(
        &mut self,
        percent: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_ui_scale_percent(percent, lwin, cx));
        });
        self.sync_rem_both_windows(window, cx);
        cx.notify();
    }

    pub(super) fn apply_zoom_step(
        &mut self,
        delta: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.zoom_by_step(delta, lwin, cx));
        });
        self.sync_rem_both_windows(window, cx);
        cx.notify();
    }

    pub(super) fn apply_font_size_live(
        &mut self,
        px_val: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_font_size_live(px_val, lwin, cx));
        });
        self.sync_rem_both_windows(window, cx);
        cx.notify();
    }

    pub(super) fn apply_font_size(
        &mut self,
        px_val: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = px_val.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        if (self.font_size_slider.read(cx).value().start().round() as u8) != clamped {
            self.font_size_slider
                .update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
        }
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_font_size_px(clamped, lwin, cx));
        });
        self.sync_rem_both_windows(window, cx);
        cx.notify();
    }

    pub(super) fn apply_backdrop(
        &mut self,
        style: BackdropStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (prev_style, glass_ok) = {
            let l = self.launcher.read(cx);
            (l.backdrop(), l.settings_glass_supported())
        };
        let prev_eff = effective_settings_backdrop(prev_style, glass_ok);
        let next_eff = effective_settings_backdrop(style, glass_ok);
        let prev_gpui = gpui_backdrop(prev_eff);
        let next_gpui = gpui_backdrop(next_eff);
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_backdrop(style, lwin, cx));
        });
        if next_gpui != prev_gpui {
            window.set_background_appearance(next_gpui);
        }
        if next_eff == BackdropStyle::Solid {
            self.focus_container(window, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_opacity_live(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.set_window_opacity_live(percent, cx));
        cx.notify();
    }

    pub(super) fn apply_opacity(
        &mut self,
        percent: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(
            SlingConfig::MIN_OPACITY_PERCENT,
            SlingConfig::MAX_OPACITY_PERCENT,
        );
        if (self.opacity_slider.read(cx).value().start().round() as u8) != clamped {
            self.opacity_slider
                .update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
        }
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_window_opacity_percent(clamped, lwin, cx));
        });
        cx.notify();
    }

    pub(super) fn apply_language_preference(
        &mut self,
        pref: LanguagePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let launcher_win = self.launcher_window;
        let _ = launcher_win.update(cx, |_, lwin, cx| {
            self.launcher
                .update(cx, |l, cx| l.set_language_preference(pref, lwin, cx));
        });
        let next_lang = self.launcher.read(cx).resolved_language();
        window.set_window_title(strings(next_lang).settings_title);
        self.sync_input_placeholders(next_lang, window, cx);
        cx.notify();
    }

    pub(super) fn sync_input_placeholders(
        &self,
        lang: UiLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = strings(lang);
        let has_key = self.launcher.read(cx).has_ai_key();
        self.root_path_input.update(cx, |i, cx| {
            i.set_placeholder(t.roots_path_placeholder, window, cx)
        });
        self.root_label_input.update(cx, |i, cx| {
            i.set_placeholder(t.roots_label_placeholder, window, cx)
        });
        self.everything_prefix_input.update(cx, |i, cx| {
            i.set_placeholder(t.ext_everything_prefix_placeholder, window, cx)
        });
        self.web_keyword_input.update(cx, |i, cx| {
            i.set_placeholder(t.ext_web_kw_placeholder, window, cx)
        });
        self.web_name_input.update(cx, |i, cx| {
            i.set_placeholder(t.ext_web_name_placeholder, window, cx)
        });
        self.web_url_input.update(cx, |i, cx| {
            i.set_placeholder(t.ext_web_url_placeholder, window, cx)
        });
        self.ai_base_url_input.update(cx, |i, cx| {
            i.set_placeholder(t.ai_url_placeholder, window, cx)
        });
        self.ai_model_input.update(cx, |i, cx| {
            i.set_placeholder(t.ai_model_placeholder, window, cx)
        });
        let key_ph = if has_key {
            t.ai_key_saved_placeholder
        } else {
            t.ai_key_empty_placeholder
        };
        self.ai_api_key_input
            .update(cx, |i, cx| i.set_placeholder(key_ph, window, cx));
        self.ai_cat_name_input.update(cx, |i, cx| {
            i.set_placeholder(t.cat_name_placeholder, window, cx)
        });
        self.ai_cat_hint_input.update(cx, |i, cx| {
            i.set_placeholder(t.cat_scope_placeholder, window, cx)
        });
    }

    pub fn sync_ai_key_placeholder(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (lang, has_key) = {
            let l = self.launcher.read(cx);
            (l.resolved_language(), l.has_ai_key())
        };
        let t = strings(lang);
        let ph = if has_key {
            t.ai_key_saved_placeholder
        } else {
            t.ai_key_empty_placeholder
        };
        self.ai_api_key_input
            .update(cx, |i, cx| i.set_placeholder(ph, window, cx));
    }

    pub fn sync_ai_model_input(&self, model: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_model_input
            .update(cx, |i, cx| i.set_value(model, window, cx));
    }

    pub(super) fn toggle_always_on_top(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.toggle_always_on_top(cx));
    }

    pub(super) fn set_residency_mode(&mut self, mode: ResidencyMode, cx: &mut Context<Self>) {
        self.launcher
            .update(cx, |l, cx| l.set_residency_mode(mode, cx));
    }

    pub(super) fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |l, cx| l.toggle_autostart(cx));
    }
}

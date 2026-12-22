use gpui_kit::{Context, Window};
use sling_core::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, ResidencyMode,
    SlingConfig, UiLanguage,
};

use super::{SlingLauncher, project_items};
use crate::{
    i18n::{format_root_summary, strings},
    theme::{UI_SCALE_PRESETS, gpui_backdrop},
};

impl SlingLauncher {
    pub fn ui_scale_percent(&self) -> u16 {
        self.ui_scale_percent
    }

    pub fn font_size_px(&self) -> u8 {
        self.font_size_px
    }

    pub fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    pub fn backdrop(&self) -> BackdropStyle {
        self.backdrop
    }

    pub fn window_opacity_percent(&self) -> u8 {
        self.window_opacity_percent
    }

    pub fn residency_mode(&self) -> ResidencyMode {
        self.residency_mode
    }

    pub fn layout_mode(&self) -> LauncherLayoutMode {
        self.layout_mode
    }

    pub fn deduplication_policy(&self) -> DeduplicationPolicy {
        self.deduplication_policy
    }

    pub fn language_preference(&self) -> LanguagePreference {
        self.language_pref
    }

    pub fn resolved_language(&self) -> UiLanguage {
        self.lang
    }

    pub fn current_hotkey(&self) -> &str {
        &self.current_hotkey
    }

    /// Applies proportional `rem` UI scaling and resizes the launcher frame cleanly.
    pub fn set_ui_scale_percent(
        &mut self,
        percent: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(
            SlingConfig::MIN_SCALE_PERCENT,
            SlingConfig::MAX_SCALE_PERCENT,
        );
        if self.ui_scale_percent == clamped {
            return;
        }
        self.ui_scale_percent = clamped;
        self.show_actions = false;
        self.actions_anchor = None;
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);

        self.persist_config_change(|cfg| cfg.ui_scale_percent = clamped, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("界面缩放已设为 {clamped}%"),
                UiLanguage::EnUs => format!("UI scale set to {clamped}%"),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Updates typography base size live (`12–22px`) during slider drag without disk flush spam.
    pub(super) fn set_font_size_live(
        &mut self,
        px_val: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = px_val.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        if self.font_size_px == clamped {
            return;
        }
        self.font_size_px = clamped;
        self.config_dirty = true;
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);
        self.engine
            .update_config_in_memory(|cfg| cfg.font_size_px = clamped);
        cx.notify();
    }

    /// Updates typography base size (`12–22px`), syncs `Theme::font_size`, and persists to disk.
    pub fn set_font_size_px(&mut self, px_val: u8, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = px_val.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        self.font_size_px = clamped;
        if let Some(modal) = &self.settings_modal {
            let slider = modal.font_size_slider.clone();
            if (slider.read(cx).value().start().round() as u8) != clamped {
                slider.update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
            }
        }
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);
        self.persist_config_change(|cfg| cfg.font_size_px = clamped, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("字体大小已设为 {clamped}px"),
                UiLanguage::EnUs => format!("Font size set to {clamped}px"),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Steps UI scale up (`+1`) or down (`-1`) across `UI_SCALE_PRESETS`.
    pub fn zoom_by_step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let next = if delta > 0 {
            UI_SCALE_PRESETS
                .iter()
                .copied()
                .find(|&p| p > self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.last().unwrap_or(&150))
        } else {
            UI_SCALE_PRESETS
                .iter()
                .rev()
                .copied()
                .find(|&p| p < self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.first().unwrap_or(&80))
        };
        self.set_ui_scale_percent(next, window, cx);
    }

    /// Switches Windows backdrop material live (GPUI + Win32 DWM/Composition) and persists to config.
    pub fn set_backdrop(
        &mut self,
        style: BackdropStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backdrop == style {
            return;
        }
        let prev_gpui = gpui_backdrop(self.backdrop);
        let next_gpui = gpui_backdrop(style);
        self.backdrop = style;
        // Only invoke GPUI's synchronous `set_background_appearance` when crossing between
        // transparent and opaque DirectX clear modes (`MicaBackdrop <-> Opaque`), preventing
        // redundant 1-frame Mica flashes when switching among Acrylic/Mica/MicaAlt/Blur.
        if next_gpui != prev_gpui {
            window.set_background_appearance(next_gpui);
        }
        self.schedule_backdrop_sync(cx);
        if style == BackdropStyle::Solid && self.settings_modal.is_some() {
            // Opacity slider becomes disabled in Solid mode; ensure focus does not dangle.
            self.reconcile_focus(window, cx);
        }

        self.persist_config_change(|cfg| cfg.backdrop = style, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("窗口材质已切换为 {}", style.label(self.lang)),
                UiLanguage::EnUs => format!("Window material set to {}", style.label(self.lang)),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Updates glass shell tint opacity (`10%–100%`) live during slider drag without disk flush spam.
    pub(super) fn set_window_opacity_live(&mut self, percent: u8, cx: &mut Context<Self>) {
        let clamped = percent.clamp(
            SlingConfig::MIN_OPACITY_PERCENT,
            SlingConfig::MAX_OPACITY_PERCENT,
        );
        if self.window_opacity_percent == clamped {
            return;
        }
        self.window_opacity_percent = clamped;
        self.config_dirty = true;
        self.engine
            .update_config_in_memory(|cfg| cfg.window_opacity_percent = clamped);
        cx.notify();
    }

    /// Updates glass shell tint opacity (`10%–100%`) live, syncs Settings slider, and persists.
    pub fn set_window_opacity_percent(
        &mut self,
        percent: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(
            SlingConfig::MIN_OPACITY_PERCENT,
            SlingConfig::MAX_OPACITY_PERCENT,
        );
        self.window_opacity_percent = clamped;
        if let Some(modal) = &self.settings_modal {
            let slider = modal.opacity_slider.clone();
            if (slider.read(cx).value().start().round() as u8) != clamped {
                slider.update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
            }
        }
        self.persist_config_change(|cfg| cfg.window_opacity_percent = clamped, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("背景不透明度已设为 {clamped}%"),
                UiLanguage::EnUs => format!("Backdrop opacity set to {clamped}%"),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Switches UI language (`Auto / 简体中文 / English`) live, syncing search/modal
    /// placeholders, item labels, and the native Windows system tray menu.
    pub fn set_language_preference(
        &mut self,
        pref: LanguagePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_pref == pref {
            return;
        }
        let next_lang = pref.resolve(&self.callbacks.system_locale);
        self.language_pref = pref;
        self.lang = next_lang;

        let t = strings(next_lang);
        self.search_input.update(cx, |i, cx| {
            i.set_placeholder(t.search_placeholder, window, cx)
        });
        if let Some(modal) = &self.settings_modal {
            modal.root_path_input.update(cx, |i, cx| {
                i.set_placeholder(t.roots_path_placeholder, window, cx)
            });
            modal.root_label_input.update(cx, |i, cx| {
                i.set_placeholder(t.roots_label_placeholder, window, cx)
            });
            modal.everything_prefix_input.update(cx, |i, cx| {
                i.set_placeholder(t.ext_everything_prefix_placeholder, window, cx)
            });
            modal.web_keyword_input.update(cx, |i, cx| {
                i.set_placeholder(t.ext_web_kw_placeholder, window, cx)
            });
            modal.web_name_input.update(cx, |i, cx| {
                i.set_placeholder(t.ext_web_name_placeholder, window, cx)
            });
            modal.web_url_input.update(cx, |i, cx| {
                i.set_placeholder(t.ext_web_url_placeholder, window, cx)
            });
            modal.ai_base_url_input.update(cx, |i, cx| {
                i.set_placeholder(t.ai_url_placeholder, window, cx)
            });
            modal.ai_model_input.update(cx, |i, cx| {
                i.set_placeholder(t.ai_model_placeholder, window, cx)
            });
            let key_ph = if self.has_ai_key {
                t.ai_key_saved_placeholder
            } else {
                t.ai_key_empty_placeholder
            };
            modal
                .ai_api_key_input
                .update(cx, |i, cx| i.set_placeholder(key_ph, window, cx));
            modal.ai_cat_name_input.update(cx, |i, cx| {
                i.set_placeholder(t.cat_name_placeholder, window, cx)
            });
            modal.ai_cat_hint_input.update(cx, |i, cx| {
                i.set_placeholder(t.cat_scope_placeholder, window, cx)
            });
        }

        let cfg = self.engine.config();
        let (items, id_to_idx) =
            project_items(&self.snapshot, &self.engine, &cfg.categories, next_lang);
        self.items = items;
        self.id_to_idx = id_to_idx;
        self.portable_root_label = format_root_summary(&cfg, next_lang);
        (self.callbacks.on_language_change)(next_lang);

        self.persist_config_change(|c| c.language = pref, cx);
        self.status_toast = Some((
            match next_lang {
                UiLanguage::ZhCn => format!("界面语言已切换为 {}", pref.label(next_lang)),
                UiLanguage::EnUs => format!("Language switched to {}", pref.label(next_lang)),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Switches cross-source duplicate collapsing policy, persists to config.toml,
    /// and triggers a background rescan so the live list updates immediately.
    pub fn set_deduplication_policy(
        &mut self,
        policy: DeduplicationPolicy,
        cx: &mut Context<Self>,
    ) {
        if self.deduplication_policy == policy {
            return;
        }
        self.deduplication_policy = policy;
        self.persist_config_change(|c| c.deduplication_policy = policy, cx);
        self.is_scanning = true;
        (self.callbacks.on_rescan)();
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => {
                    format!(
                        "重复程序去重已切换为 {}，正在重新索引...",
                        policy.label(self.lang)
                    )
                }
                UiLanguage::EnUs => {
                    format!(
                        "Deduplication set to {}, rescanning...",
                        policy.label(self.lang)
                    )
                }
            }
            .into(),
            true,
        ));
        cx.notify();
    }
}

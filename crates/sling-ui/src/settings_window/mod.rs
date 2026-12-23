mod about;
mod about_updates;
mod about_updates_card;
mod ai_controls;
mod ai_section;
mod appearance;
mod categories;
mod categories_row;
mod extensions;
mod general;
mod ops;
mod ops_actions;
mod ops_appearance;
mod shell;
mod sidebar;
mod sources;
mod update_progress;

pub(crate) use self::update_progress::{format_transfer_error, mini_progress_ring};

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable, ScrollHandle,
    SharedString, Subscription, Window,
    assets::IconName,
    component::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
};
use sling_core::{AppId, SlingConfig, StorageMode};

use crate::{i18n::strings, launcher::SlingLauncher};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Sources,
    Categories,
    Extensions,
    Ai,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Sources,
        Self::Categories,
        Self::Extensions,
        Self::Ai,
        Self::About,
    ];

    pub(super) fn dom_id(self) -> &'static str {
        match self {
            Self::General => "settings-tab-general",
            Self::Appearance => "settings-tab-appearance",
            Self::Sources => "settings-tab-sources",
            Self::Categories => "settings-tab-categories",
            Self::Extensions => "settings-tab-extensions",
            Self::Ai => "settings-tab-ai",
            Self::About => "settings-tab-about",
        }
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            Self::General => IconName::SlidersHorizontal,
            Self::Appearance => IconName::Palette,
            Self::Sources => IconName::FolderOpen,
            Self::Categories => IconName::Tag,
            Self::Extensions => IconName::Globe,
            Self::Ai => IconName::Sparkles,
            Self::About => IconName::Info,
        }
    }

    pub(super) fn label_and_desc(
        self,
        t: &'static crate::i18n::Strings,
    ) -> (&'static str, &'static str) {
        match self {
            Self::General => (t.settings_tab_general, t.settings_general_desc),
            Self::Appearance => (t.settings_tab_appearance, t.settings_appearance_desc),
            Self::Sources => (t.settings_tab_sources, t.settings_sources_desc),
            Self::Categories => (t.settings_tab_categories, t.settings_categories_desc),
            Self::Extensions => (t.settings_tab_extensions, t.settings_extensions_desc),
            Self::Ai => (t.settings_tab_ai, t.settings_ai_desc),
            Self::About => (t.settings_tab_about, t.settings_about_desc),
        }
    }
}

pub(crate) struct EditingCategoryState {
    pub id: String,
    pub name_input: Entity<InputState>,
    pub hint_input: Entity<InputState>,
}

pub struct SlingSettingsWindow {
    pub(super) launcher: Entity<SlingLauncher>,
    pub(super) launcher_window: AnyWindowHandle,
    pub(super) focus_handle: FocusHandle,
    pub(super) active_tab: SettingsTab,
    pub(super) pending_snapshot: Option<SettingsRenderSnapshot>,
    pub(super) general_scroll: ScrollHandle,
    pub(super) appearance_scroll: ScrollHandle,
    pub(super) sources_scroll: ScrollHandle,
    pub(super) categories_scroll: ScrollHandle,
    pub(super) extensions_scroll: ScrollHandle,
    pub(super) ai_scroll: ScrollHandle,
    pub(super) about_scroll: ScrollHandle,
    pub(super) recording_hotkey: bool,
    pub(super) hotkey_hint: Option<SharedString>,
    pub(super) hotkey_capture_sub: Option<Subscription>,
    pub(super) editing_category: Option<EditingCategoryState>,
    pub(super) root_path_input: Entity<InputState>,
    pub(super) root_label_input: Entity<InputState>,
    pub(super) everything_prefix_input: Entity<InputState>,
    pub(super) web_keyword_input: Entity<InputState>,
    pub(super) web_name_input: Entity<InputState>,
    pub(super) web_url_input: Entity<InputState>,
    pub(super) ai_base_url_input: Entity<InputState>,
    pub(super) ai_model_input: Entity<InputState>,
    pub(super) ai_api_key_input: Entity<InputState>,
    pub(super) ai_cat_name_input: Entity<InputState>,
    pub(super) ai_cat_hint_input: Entity<InputState>,
    pub(super) opacity_slider: Entity<SliderState>,
    pub(super) font_size_slider: Entity<SliderState>,
    pub(super) bounds_save_gen: Arc<AtomicU64>,
    pub(super) closing: bool,
    _subscriptions: Vec<Subscription>,
}

impl SlingSettingsWindow {
    pub(crate) fn new(
        launcher: Entity<SlingLauncher>,
        launcher_window: AnyWindowHandle,
        initial_tab: SettingsTab,
        initial_snapshot: SettingsRenderSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cfg = &initial_snapshot.config;
        let lang = initial_snapshot.lang;
        let has_key_hint = initial_snapshot.has_ai_key;
        let opacity_pct = initial_snapshot.window_opacity_percent;
        let font_px = initial_snapshot.font_size_px;
        let ui_scale = initial_snapshot.ui_scale_percent;
        crate::launcher::apply_theme_font_size(font_px, ui_scale, window, cx);
        let t = strings(lang);

        let root_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_path_placeholder));
        let root_label_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_label_placeholder));
        let ev_prefix = cfg.everything.prefix.clone();
        let everything_prefix_input = cx.new(|cx| {
            let mut st =
                InputState::new(window, cx).placeholder(t.ext_everything_prefix_placeholder);
            st.set_value(ev_prefix, window, cx);
            st
        });
        let web_keyword_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.ext_web_kw_placeholder));
        let web_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.ext_web_name_placeholder));
        let web_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.ext_web_url_placeholder));
        let ai_base_url = cfg.ai.base_url.clone();
        let ai_model = cfg.ai.model.clone();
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
        let ai_cat_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.cat_name_placeholder));
        let ai_cat_hint_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.cat_scope_placeholder));

        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(SlingConfig::MIN_OPACITY_PERCENT))
                .max(f32::from(SlingConfig::MAX_OPACITY_PERCENT))
                .step(1.0)
                .default_value(f32::from(opacity_pct))
        });
        let font_size_slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(SlingConfig::MIN_FONT_SIZE_PX))
                .max(f32::from(SlingConfig::MAX_FONT_SIZE_PX))
                .step(1.0)
                .default_value(f32::from(font_px))
        });

        let opacity_sub = cx.subscribe_in(
            &opacity_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(val) => {
                    this.apply_opacity_live(val.start().round() as u8, cx);
                }
                SliderEvent::Release(val) => {
                    this.apply_opacity(val.start().round() as u8, window, cx);
                }
            },
        );
        let font_sub = cx.subscribe_in(
            &font_size_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(val) => {
                    this.apply_font_size_live(val.start().round() as u8, window, cx);
                }
                SliderEvent::Release(val) => {
                    this.apply_font_size(val.start().round() as u8, window, cx);
                }
            },
        );
        let launcher_obs = cx.observe(&launcher, |_, _, cx| {
            cx.notify();
        });
        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            this.schedule_bounds_save(window, cx);
        });
        let appearance_sub = cx.observe_window_appearance(window, |this, _, cx| {
            this.sync_settings_backdrop_only(cx);
        });
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_hotkey_recording(cx);
            }
        });
        let focus_handle = cx.focus_handle();
        let blur_sub = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.cancel_hotkey_recording(cx);
        });

        let weak_self = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak_self.update(cx, |this, cx| {
                this.finalize_on_close(window, cx);
            });
            true
        });

        if initial_tab == SettingsTab::Sources {
            root_path_input.update(cx, |i, cx| i.focus(window, cx));
        } else if initial_tab == SettingsTab::Ai {
            ai_base_url_input.update(cx, |i, cx| i.focus(window, cx));
        } else {
            window.focus(&focus_handle, cx);
        }

        Self {
            launcher,
            launcher_window,
            focus_handle,
            active_tab: initial_tab,
            pending_snapshot: Some(initial_snapshot),
            general_scroll: ScrollHandle::new(),
            appearance_scroll: ScrollHandle::new(),
            sources_scroll: ScrollHandle::new(),
            categories_scroll: ScrollHandle::new(),
            extensions_scroll: ScrollHandle::new(),
            ai_scroll: ScrollHandle::new(),
            about_scroll: ScrollHandle::new(),
            recording_hotkey: false,
            hotkey_hint: None,
            hotkey_capture_sub: None,
            editing_category: None,
            root_path_input,
            root_label_input,
            everything_prefix_input,
            web_keyword_input,
            web_name_input,
            web_url_input,
            ai_base_url_input,
            ai_model_input,
            ai_api_key_input,
            ai_cat_name_input,
            ai_cat_hint_input,
            opacity_slider,
            font_size_slider,
            bounds_save_gen: Arc::new(AtomicU64::new(0)),
            closing: false,
            _subscriptions: vec![
                opacity_sub,
                font_sub,
                launcher_obs,
                bounds_sub,
                appearance_sub,
                activation_sub,
                blur_sub,
            ],
        }
    }
}

impl Focusable for SlingSettingsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Snapshot of launcher state read once per Settings window render frame.
pub(crate) struct SettingsRenderSnapshot {
    pub config: SlingConfig,
    pub storage_mode: StorageMode,
    pub storage_root: String,
    pub log_file_path: String,
    pub indexed_count: usize,
    pub is_scanning: bool,
    pub hidden_items: Vec<(AppId, String)>,
    pub dedup_merges: Vec<sling_engine::DedupMergeRecord>,
    pub category_counts: HashMap<String, usize>,
    pub autostart_on: bool,
    pub dark_mode: bool,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub always_on_top: bool,
    pub backdrop: sling_core::BackdropStyle,
    pub settings_glass_supported: bool,
    pub window_opacity_percent: u8,
    pub residency_mode: sling_core::ResidencyMode,
    pub layout_mode: sling_core::LauncherLayoutMode,
    pub deduplication_policy: sling_core::DeduplicationPolicy,
    pub language_pref: sling_core::LanguagePreference,
    pub lang: sling_core::UiLanguage,
    pub current_hotkey: String,
    pub has_ai_key: bool,
    pub ai_running: bool,
    pub ai_probe_state: crate::launcher::AiProbeUiState,
    pub update_state: crate::launcher::UpdateUiState,
    pub about_badge: crate::launcher::SidebarAboutBadge,
    pub status_toast: Option<(SharedString, bool)>,
}

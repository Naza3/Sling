mod about;
mod about_updates;
mod ai_controls;
mod ai_section;
mod appearance;
mod categories_section;
mod extensions;
mod footer;
mod roots;

use gpui_kit::{
    BoxShadow, Context, Entity, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{
        Icon, StyledExt as _, h_flex, input::InputState, scroll::Scrollbar, slider::SliderState,
        v_flex,
    },
    div, point, px, rgba,
};
use sling_core::{
    AppId, BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode,
    ResidencyMode, SlingConfig, StorageMode, UiLanguage,
};
use sling_engine::DedupMergeRecord;

use self::{
    about::render_about_section,
    ai_section::render_ai_section,
    appearance::render_appearance_section,
    categories_section::render_categories_section,
    extensions::render_extensions_section,
    footer::{render_hotkey_and_toggles_row, render_storage_footer_bar},
    roots::{
        render_deduplication_section, render_hidden_items_section, render_portable_roots_section,
    },
};
use crate::{
    i18n::strings,
    launcher::{AiProbeUiState, SlingLauncher, UpdateUiState},
    theme::{Palette, s},
    widgets::kbd_cap,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Extensions,
    Ai,
    About,
}

pub struct SettingsModalState {
    pub active_tab: SettingsTab,
    pub general_scroll_handle: ScrollHandle,
    pub extensions_scroll_handle: ScrollHandle,
    pub ai_scroll_handle: ScrollHandle,
    pub about_scroll_handle: ScrollHandle,
    pub recording_hotkey: bool,
    pub hotkey_hint: Option<SharedString>,
    pub root_path_input: Entity<InputState>,
    pub root_label_input: Entity<InputState>,
    pub everything_prefix_input: Entity<InputState>,
    pub web_keyword_input: Entity<InputState>,
    pub web_name_input: Entity<InputState>,
    pub web_url_input: Entity<InputState>,
    pub ai_base_url_input: Entity<InputState>,
    pub ai_model_input: Entity<InputState>,
    pub ai_api_key_input: Entity<InputState>,
    pub ai_cat_name_input: Entity<InputState>,
    pub ai_cat_hint_input: Entity<InputState>,
    pub opacity_slider: Entity<SliderState>,
    pub font_size_slider: Entity<SliderState>,
}

pub struct SettingsModalProps<'a> {
    pub config: &'a SlingConfig,
    pub storage_mode: StorageMode,
    pub storage_root: &'a str,
    pub log_file_path: &'a str,
    pub indexed_count: usize,
    pub is_scanning: bool,
    pub hidden_items: &'a [(AppId, String)],
    pub dedup_merges: &'a [DedupMergeRecord],
    pub autostart_on: bool,
    pub dark_mode: bool,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub always_on_top: bool,
    pub backdrop: BackdropStyle,
    pub window_opacity_percent: u8,
    pub residency_mode: ResidencyMode,
    pub layout_mode: LauncherLayoutMode,
    pub deduplication_policy: DeduplicationPolicy,
    pub language_pref: LanguagePreference,
    pub lang: UiLanguage,
    pub current_hotkey: &'a str,
    pub has_ai_key: bool,
    pub ai_running: bool,
    pub ai_probe_state: &'a AiProbeUiState,
    pub update_state: &'a UpdateUiState,
    pub has_update_badge: bool,
}

pub fn render_settings_modal(
    state: &SettingsModalState,
    modal_focus_handle: &FocusHandle,
    props: &SettingsModalProps<'_>,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let config = props.config;
    let autostart_on = props.autostart_on;
    let dark_mode = props.dark_mode;
    let storage_root = props.storage_root;
    let hidden_items = props.hidden_items;
    let shadow = BoxShadow {
        color: rgba(0x00000095).into(),
        offset: point(px(0.0), px(18.0)),
        blur_radius: px(40.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let lang = props.lang;
    let t = strings(lang);

    div()
        .id("settings-modal-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000072))
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left {
                this.close_settings(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
        }))
        .child(
            v_flex()
                .id("settings-modal-card")
                .test_support()
                .track_focus(modal_focus_handle)
                .w(s(560.0))
                .max_w(gpui_kit::relative(0.94))
                .h(s(504.0))
                .max_h(gpui_kit::relative(0.94))
                .rounded(s(12.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(s(14.0))
                .gap(s(9.0))
                .overflow_hidden()
                .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if event.button == MouseButton::Left {
                        this.cancel_hotkey_recording(cx);
                    }
                    if !window.default_prevented() {
                        this.focus_modal_container(window, cx);
                        window.prevent_default();
                    }
                    cx.stop_propagation();
                }))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap(s(8.0))
                        .flex_none()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(s(8.0))
                                .child(
                                    div().flex_none().child(
                                        Icon::new(IconName::Settings)
                                            .size(s(15.0))
                                            .text_color(p.accent_text),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(13.5))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(t.settings_title),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_none()
                                .items_center()
                                .gap(s(4.0))
                                .child(settings_tab_btn(
                                    "settings-tab-general",
                                    t.settings_tab_general,
                                    state.active_tab == SettingsTab::General,
                                    None,
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.set_settings_tab(SettingsTab::General, window, cx);
                                    }),
                                ))
                                .child(settings_tab_btn(
                                    "settings-tab-extensions",
                                    t.settings_tab_extensions,
                                    state.active_tab == SettingsTab::Extensions,
                                    None,
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.set_settings_tab(SettingsTab::Extensions, window, cx);
                                    }),
                                ))
                                .child(settings_tab_btn(
                                    "settings-tab-ai",
                                    t.settings_tab_ai,
                                    state.active_tab == SettingsTab::Ai,
                                    None,
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.set_settings_tab(SettingsTab::Ai, window, cx);
                                    }),
                                ))
                                .child(settings_tab_btn(
                                    "settings-tab-about",
                                    t.settings_tab_about,
                                    state.active_tab == SettingsTab::About,
                                    props.has_update_badge.then_some("settings-tab-about-badge"),
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.set_settings_tab(SettingsTab::About, window, cx);
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("settings-esc-kbd")
                                        .test_support()
                                        .flex_none()
                                        .child(kbd_cap("Esc", p)),
                                ),
                        ),
                )
                .child(div().h(px(1.0)).w_full().flex_none().bg(p.divider))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(match state.active_tab {
                            SettingsTab::General => v_flex()
                                .id("settings-scroll-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&state.general_scroll_handle)
                                .gap(s(10.0))
                                .pr(s(8.0))
                                .child(render_appearance_section(
                                    state,
                                    props.layout_mode,
                                    props.ui_scale_percent,
                                    props.font_size_px,
                                    props.always_on_top,
                                    props.backdrop,
                                    props.window_opacity_percent,
                                    props.residency_mode,
                                    props.language_pref,
                                    lang,
                                    p,
                                    cx,
                                ))
                                .child(div().h(px(1.0)).w_full().bg(p.divider))
                                .child(render_portable_roots_section(state, config, lang, p, cx))
                                .child(div().h(px(1.0)).w_full().bg(p.divider))
                                .child(render_deduplication_section(
                                    props.deduplication_policy,
                                    props.dedup_merges,
                                    props.is_scanning,
                                    lang,
                                    p,
                                    cx,
                                ))
                                .child(div().h(px(1.0)).w_full().bg(p.divider))
                                .child(render_hidden_items_section(hidden_items, lang, p, cx))
                                .into_any_element(),
                            SettingsTab::Extensions => v_flex()
                                .id("settings-extensions-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&state.extensions_scroll_handle)
                                .gap(s(10.0))
                                .pr(s(8.0))
                                .child(render_extensions_section(state, config, lang, p, cx))
                                .into_any_element(),
                            SettingsTab::Ai => v_flex()
                                .id("settings-ai-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&state.ai_scroll_handle)
                                .gap(s(10.0))
                                .pr(s(8.0))
                                .child(render_ai_section(
                                    state,
                                    &config.ai,
                                    props.has_ai_key,
                                    props.ai_running,
                                    props.ai_probe_state,
                                    lang,
                                    p,
                                    cx,
                                ))
                                .child(div().h(px(1.0)).w_full().bg(p.divider))
                                .child(render_categories_section(
                                    state,
                                    &config.categories,
                                    lang,
                                    p,
                                    cx,
                                ))
                                .into_any_element(),
                            SettingsTab::About => v_flex()
                                .id("settings-about-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&state.about_scroll_handle)
                                .gap(s(10.0))
                                .pr(s(8.0))
                                .child(render_about_section(
                                    props.storage_mode,
                                    storage_root,
                                    props.log_file_path,
                                    props.indexed_count,
                                    config.portable_roots.len(),
                                    &config.update,
                                    props.update_state,
                                    lang,
                                    p,
                                    cx,
                                ))
                                .into_any_element(),
                        })
                        .child(Scrollbar::vertical(match state.active_tab {
                            SettingsTab::General => &state.general_scroll_handle,
                            SettingsTab::Extensions => &state.extensions_scroll_handle,
                            SettingsTab::Ai => &state.ai_scroll_handle,
                            SettingsTab::About => &state.about_scroll_handle,
                        })),
                )
                .child(div().h(px(1.0)).w_full().flex_none().bg(p.divider))
                .child(render_hotkey_and_toggles_row(
                    state,
                    props.current_hotkey,
                    autostart_on,
                    dark_mode,
                    lang,
                    p,
                    cx,
                ))
                .child(render_storage_footer_bar(
                    props.storage_mode,
                    storage_root,
                    lang,
                    p,
                    cx,
                )),
        )
}

fn settings_tab_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    badge_id: Option<&'static str>,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    let accent = p.accent;
    let mut row = h_flex()
        .id(id)
        .test_support()
        .flex_none()
        .items_center()
        .gap(s(5.0))
        .whitespace_nowrap()
        .px(s(9.0))
        .py(s(3.0))
        .rounded(s(6.0))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.5))
        .bg(if active { p.accent_soft } else { p.card_bg })
        .border_color(if active {
            p.accent_border
        } else {
            p.card_border
        })
        .text_color(if active {
            p.accent_text
        } else {
            p.text_secondary
        })
        .hover(move |st| st.bg(if active { p.accent_soft } else { hover_bg }))
        .on_click(on_click)
        .child(label);
    if let Some(dot_id) = badge_id {
        row = row.child(
            div()
                .id(dot_id)
                .test_support()
                .flex_none()
                .w(s(6.0))
                .h(s(6.0))
                .rounded_full()
                .bg(accent),
        );
    }
    row
}

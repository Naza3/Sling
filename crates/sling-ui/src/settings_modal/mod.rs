mod about;
mod ai_section;
mod appearance;
mod roots;

use gpui_kit::{
    BoxShadow, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{
        Icon, StyledExt as _, h_flex, input::InputState, scroll::Scrollbar, slider::SliderState,
        v_flex,
    },
    div, point, px, rgba,
};
use sling_core::{
    AppId, BackdropStyle, LanguagePreference, LauncherLayoutMode, ResidencyMode, SlingConfig,
    StorageMode, UiLanguage,
};

use self::{
    about::render_about_section,
    ai_section::render_ai_section,
    appearance::render_appearance_section,
    roots::{render_hidden_items_section, render_portable_roots_section},
};
use crate::{
    i18n::{storage_mode_label, strings},
    launcher::SlingLauncher,
    theme::{Palette, s},
    widgets::kbd_cap,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Ai,
    About,
}

pub struct SettingsModalState {
    pub active_tab: SettingsTab,
    pub general_scroll_handle: ScrollHandle,
    pub ai_scroll_handle: ScrollHandle,
    pub about_scroll_handle: ScrollHandle,
    pub recording_hotkey: bool,
    pub hotkey_hint: Option<SharedString>,
    pub root_path_input: Entity<InputState>,
    pub root_label_input: Entity<InputState>,
    pub ai_base_url_input: Entity<InputState>,
    pub ai_model_input: Entity<InputState>,
    pub ai_api_key_input: Entity<InputState>,
    pub opacity_slider: Entity<SliderState>,
    pub font_size_slider: Entity<SliderState>,
}

pub struct SettingsModalProps<'a> {
    pub config: &'a SlingConfig,
    pub storage_mode: StorageMode,
    pub storage_root: &'a str,
    pub log_file_path: &'a str,
    pub indexed_count: usize,
    pub hidden_items: &'a [(AppId, String)],
    pub autostart_on: bool,
    pub dark_mode: bool,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub always_on_top: bool,
    pub backdrop: BackdropStyle,
    pub window_opacity_percent: u8,
    pub residency_mode: ResidencyMode,
    pub layout_mode: LauncherLayoutMode,
    pub language_pref: LanguagePreference,
    pub lang: UiLanguage,
    pub current_hotkey: &'a str,
    pub has_ai_key: bool,
    pub ai_running: bool,
}

pub fn render_settings_modal(
    state: &SettingsModalState,
    props: &SettingsModalProps<'_>,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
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
    let mode_label = storage_mode_label(props.storage_mode, lang);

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
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_settings(window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            v_flex()
                .id("settings-modal-card")
                .test_support()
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
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.cancel_hotkey_recording(cx);
                        cx.stop_propagation();
                    }),
                )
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
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_settings_tab(SettingsTab::General, cx);
                                    }),
                                ))
                                .child(settings_tab_btn(
                                    "settings-tab-ai",
                                    t.settings_tab_ai,
                                    state.active_tab == SettingsTab::Ai,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_settings_tab(SettingsTab::Ai, cx);
                                    }),
                                ))
                                .child(settings_tab_btn(
                                    "settings-tab-about",
                                    t.settings_tab_about,
                                    state.active_tab == SettingsTab::About,
                                    p,
                                    cx.listener(|this, _, _, cx| {
                                        this.set_settings_tab(SettingsTab::About, cx);
                                    }),
                                ))
                                .child(kbd_cap("Esc", p)),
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
                                .child(render_hidden_items_section(hidden_items, lang, p, cx))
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
                                    lang,
                                    p,
                                    cx,
                                ))
                                .into_any_element(),
                        })
                        .child(Scrollbar::vertical(match state.active_tab {
                            SettingsTab::General => &state.general_scroll_handle,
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
                .child(
                    h_flex()
                        .flex_none()
                        .px(s(9.0))
                        .py(s(6.0))
                        .rounded(s(7.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .justify_between()
                        .items_center()
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(s(10.5))
                                        .font_medium()
                                        .text_color(p.text_secondary)
                                        .child(mode_label),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(s(10.0))
                                        .text_color(p.text_muted)
                                        .child(storage_root.to_string()),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-close-btn")
                                .test_support()
                                .px(s(11.0))
                                .py(s(4.5))
                                .rounded(s(6.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.kbd_border)
                                .cursor_pointer()
                                .text_size(s(11.0))
                                .text_color(p.text_primary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_settings(window, cx);
                                }))
                                .child(t.settings_done),
                        ),
                ),
        )
}

fn settings_tab_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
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
        .child(label)
}

fn render_hotkey_and_toggles_row(
    state: &SettingsModalState,
    current_hotkey: &str,
    autostart_on: bool,
    dark_mode: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let recording = state.recording_hotkey;
    let hover_bg = p.pill_hover_bg;
    let recorder_text: SharedString = if recording {
        state
            .hotkey_hint
            .clone()
            .unwrap_or_else(|| t.settings_hotkey_prompt.into())
    } else {
        current_hotkey.to_string().into()
    };

    h_flex()
        .flex_none()
        .gap(s(10.0))
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(s(6.0))
                .items_center()
                .child(
                    div()
                        .flex_none()
                        .text_size(s(11.5))
                        .text_color(p.text_secondary)
                        .child(t.settings_hotkey),
                )
                .child(
                    h_flex()
                        .id("settings-hotkey-recorder")
                        .test_support()
                        .min_w(s(146.0))
                        .max_w(s(230.0))
                        .px(s(10.0))
                        .py(s(4.5))
                        .gap(s(6.0))
                        .rounded(s(6.0))
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .bg(if recording { p.accent_soft } else { p.card_bg })
                        .border_1()
                        .border_color(if recording { p.accent } else { p.card_border })
                        .hover(move |st| st.bg(if recording { p.accent_soft } else { hover_bg }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.toggle_hotkey_recording(window, cx);
                                cx.stop_propagation();
                            }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(s(11.0))
                                .font_medium()
                                .text_color(if recording {
                                    p.accent_text
                                } else {
                                    p.text_primary
                                })
                                .child(recorder_text),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(s(9.5))
                                .text_color(if recording {
                                    p.accent_text
                                } else {
                                    p.text_faint
                                })
                                .child(if recording {
                                    t.settings_hotkey_recording
                                } else {
                                    t.settings_hotkey_click_to_bind
                                }),
                        ),
                ),
        )
        .child(
            h_flex()
                .gap(s(6.0))
                .child(
                    div()
                        .id("settings-toggle-theme")
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(11.0))
                        .text_color(p.text_secondary)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_theme_public(window, cx);
                        }))
                        .child(if dark_mode {
                            t.settings_theme_dark
                        } else {
                            t.settings_theme_light
                        }),
                )
                .child(
                    div()
                        .id("settings-toggle-autostart")
                        .test_support()
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
                        .bg(if autostart_on {
                            p.success_bg
                        } else {
                            p.card_bg
                        })
                        .border_1()
                        .border_color(if autostart_on {
                            p.success
                        } else {
                            p.card_border
                        })
                        .cursor_pointer()
                        .text_size(s(11.0))
                        .text_color(if autostart_on {
                            p.success
                        } else {
                            p.text_secondary
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_autostart(cx);
                        }))
                        .child(if autostart_on {
                            t.settings_autostart_on
                        } else {
                            t.settings_autostart_off
                        }),
                ),
        )
}

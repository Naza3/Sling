use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, v_flex},
    div,
};
use sling_core::{LanguagePreference, LauncherLayoutMode, ResidencyMode, UiLanguage};

use super::{
    SlingSettingsWindow,
    appearance::{option_chip, section_card, section_heading},
};
use crate::{
    i18n::strings,
    theme::{Palette, s},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_general_section(
    view: &SlingSettingsWindow,
    layout_mode: LauncherLayoutMode,
    always_on_top: bool,
    residency_mode: ResidencyMode,
    autostart_on: bool,
    language_pref: LanguagePreference,
    current_hotkey: &str,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let recording = view.recording_hotkey;
    let hover_bg = p.pill_hover_bg;
    let recorder_text: SharedString = if recording {
        view.hotkey_hint
            .clone()
            .unwrap_or_else(|| t.settings_hotkey_prompt.into())
    } else {
        current_hotkey.to_string().into()
    };
    let layout_hint = match layout_mode {
        LauncherLayoutMode::Standard => t.app_layout_standard_hint,
        LauncherLayoutMode::Compact => t.app_layout_compact_hint,
        LauncherLayoutMode::Fullscreen => t.app_layout_fullscreen_hint,
    };
    let residency_hint = match residency_mode {
        ResidencyMode::Tray => t.app_residency_tray_hint,
        ResidencyMode::BackgroundSilent => t.app_residency_silent_hint,
        ResidencyMode::OnDemand => t.app_residency_ondemand_hint,
    };

    v_flex()
        .gap(s(12.0))
        // 1. Default Launch Mode
        .child(
            section_card(p)
                .child(section_heading(t.app_layout_heading, p))
                .child(h_flex().flex_wrap().gap(s(6.0)).children(
                    LauncherLayoutMode::ALL.into_iter().map(|mode| {
                        let active = layout_mode == mode;
                        let id = match mode {
                            LauncherLayoutMode::Standard => "layout-standard",
                            LauncherLayoutMode::Compact => "layout-compact",
                            LauncherLayoutMode::Fullscreen => "layout-fullscreen",
                        };
                        option_chip(
                            SharedString::from(id),
                            mode.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_layout_mode(mode, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .line_height(s(14.5))
                        .text_color(p.text_muted)
                        .child(layout_hint),
                ),
        )
        // 2. Global Hotkey & Startup
        .child(
            section_card(p)
                .child(section_heading(t.settings_hotkey, p))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(s(8.0))
                        .child(
                            h_flex()
                                .id("settings-hotkey-recorder")
                                .test_support()
                                .min_w(s(220.0))
                                .max_w(s(320.0))
                                .px(s(11.0))
                                .py(s(6.0))
                                .gap(s(8.0))
                                .rounded(s(7.0))
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .bg(if recording { p.accent_soft } else { p.kbd_bg })
                                .border_1()
                                .border_color(if recording { p.accent } else { p.kbd_border })
                                .hover(move |st| {
                                    st.bg(if recording { p.accent_soft } else { hover_bg })
                                })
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
                                        .text_size(s(11.5))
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
                                        .text_size(s(10.0))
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
                        )
                        .child(
                            div()
                                .id("settings-toggle-autostart")
                                .test_support()
                                .flex_none()
                                .whitespace_nowrap()
                                .px(s(10.0))
                                .py(s(5.5))
                                .rounded(s(7.0))
                                .bg(if autostart_on { p.success_bg } else { p.kbd_bg })
                                .border_1()
                                .border_color(if autostart_on {
                                    p.success
                                } else {
                                    p.kbd_border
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
                ),
        )
        // 3. Window Behavior & Residency
        .child(
            section_card(p)
                .child(section_heading(t.app_behavior_heading, p))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(s(6.0))
                        .child(option_chip(
                            SharedString::from("settings-toggle-topmost"),
                            if always_on_top {
                                t.app_topmost_on
                            } else {
                                t.app_topmost_off
                            },
                            always_on_top,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_always_on_top(cx);
                            }),
                        ))
                        .children(ResidencyMode::ALL.into_iter().map(|mode| {
                            let active = residency_mode == mode;
                            option_chip(
                                SharedString::from(residency_dom_id(mode)),
                                mode.label(lang),
                                active,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_residency_mode(mode, cx);
                                }),
                            )
                        })),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .line_height(s(14.5))
                        .text_color(p.text_muted)
                        .child(residency_hint),
                ),
        )
        // 4. Interface Language
        .child(
            section_card(p)
                .child(section_heading(t.app_language_heading, p))
                .child(h_flex().flex_wrap().gap(s(6.0)).children(
                    LanguagePreference::ALL.into_iter().map(|pref| {
                        let active = language_pref == pref;
                        option_chip(
                            SharedString::from(language_dom_id(pref)),
                            pref.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_language_preference(pref, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(t.app_language_hint),
                ),
        )
        // 5. Welcome Studio Quick Re-entry
        .child(
            h_flex()
                .p(s(12.0))
                .rounded(s(10.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .justify_between()
                .gap(s(10.0))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(s(2.0))
                        .child(section_heading(t.welcome_title, p))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child(t.welcome_hero_subtitle),
                        ),
                )
                .child(
                    div()
                        .id("settings-reopen-welcome-general")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(11.0))
                        .py(s(5.5))
                        .rounded(s(7.0))
                        .bg(p.accent_soft)
                        .border_1()
                        .border_color(p.accent_border)
                        .cursor_pointer()
                        .text_size(s(10.5))
                        .font_medium()
                        .text_color(p.accent_text)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_welcome_guide(window, cx);
                        }))
                        .child(t.settings_reopen_welcome),
                ),
        )
}

fn residency_dom_id(mode: ResidencyMode) -> &'static str {
    match mode {
        ResidencyMode::Tray => "residency-tray",
        ResidencyMode::BackgroundSilent => "residency-silent",
        ResidencyMode::OnDemand => "residency-ondemand",
    }
}

fn language_dom_id(pref: LanguagePreference) -> &'static str {
    match pref {
        LanguagePreference::Auto => "lang-auto",
        LanguagePreference::ZhCn => "lang-zh",
        LanguagePreference::EnUs => "lang-en",
    }
}

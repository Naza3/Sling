use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, v_flex},
    div,
};
use sling_core::{StorageMode, UiLanguage};

use super::SettingsModalState;
use crate::{
    i18n::{storage_mode_label, strings},
    launcher::SlingLauncher,
    theme::{Palette, s},
};

pub(super) fn render_hotkey_and_toggles_row(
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
                .flex_none()
                .gap(s(6.0))
                .child(
                    div()
                        .id("settings-toggle-theme")
                        .flex_none()
                        .whitespace_nowrap()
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
                        .flex_none()
                        .whitespace_nowrap()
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

pub(super) fn render_storage_footer_bar(
    storage_mode: StorageMode,
    storage_root: &str,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let mode_label = storage_mode_label(storage_mode, lang);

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
                .flex_none()
                .whitespace_nowrap()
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
        )
}

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{AiConfig, UiLanguage};

use super::SettingsModalState;
use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, s},
};

pub(super) fn render_ai_section(
    state: &SettingsModalState,
    ai_cfg: &AiConfig,
    has_ai_key: bool,
    ai_running: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let enabled = ai_cfg.enabled;
    let local_only = ai_cfg.local_only;

    v_flex()
        .gap(s(7.0))
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(5.0))
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(s(12.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(11.0))
                                .font_semibold()
                                .text_color(p.text_secondary)
                                .child(t.ai_heading),
                        ),
                )
                .child(
                    h_flex()
                        .gap(s(5.0))
                        .child(toggle_pill(
                            "ai-toggle-enabled",
                            if enabled {
                                t.ai_enabled_on
                            } else {
                                t.ai_enabled_off
                            },
                            enabled,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_ai_enabled(cx);
                            }),
                        ))
                        .child(toggle_pill(
                            "ai-toggle-local-only",
                            if local_only {
                                t.ai_local_only_on
                            } else {
                                t.ai_local_only_off
                            },
                            local_only,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_ai_local_only(cx);
                            }),
                        )),
                ),
        )
        .child(
            div()
                .px(s(8.0))
                .py(s(5.0))
                .rounded(s(6.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .text_size(s(10.0))
                .line_height(s(14.5))
                .text_color(p.text_muted)
                .child(t.ai_privacy_note),
        )
        .child(
            h_flex()
                .gap(s(6.0))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .px(s(8.0))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&state.ai_base_url_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .small()
                                .p_0(),
                        ),
                )
                .child(
                    div()
                        .w(s(138.0))
                        .px(s(8.0))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&state.ai_model_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .small()
                                .p_0(),
                        ),
                ),
        )
        .child(
            h_flex()
                .gap(s(6.0))
                .items_center()
                .child(
                    div()
                        .id("ai-api-key-box")
                        .test_support()
                        .flex_1()
                        .px(s(8.0))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&state.ai_api_key_input)
                                .id("ai-api-key-input")
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .mask_toggle()
                                .small()
                                .p_0(),
                        ),
                )
                .child(
                    div()
                        .id("ai-save-btn")
                        .test_support()
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(10.5))
                        .text_color(p.text_secondary)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_ai_settings(window, cx);
                        }))
                        .child(t.ai_save),
                )
                .when(has_ai_key, |this| {
                    this.child(
                        div()
                            .id("ai-clear-key-btn")
                            .px(s(8.0))
                            .py(s(4.5))
                            .rounded(s(6.0))
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .cursor_pointer()
                            .text_size(s(10.5))
                            .text_color(p.danger)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_ai_api_key(window, cx);
                            }))
                            .child(t.ai_clear_key),
                    )
                })
                .child(
                    h_flex()
                        .id("ai-run-enrich-btn")
                        .test_support()
                        .px(s(10.0))
                        .py(s(4.5))
                        .gap(s(4.0))
                        .items_center()
                        .rounded(s(6.0))
                        .bg(p.accent_soft)
                        .border_1()
                        .border_color(p.accent_border)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.trigger_ai_enrichment(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(s(11.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(if ai_running {
                                    t.ai_running
                                } else {
                                    t.ai_run_btn
                                }),
                        ),
                ),
        )
}

fn toggle_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .px(s(8.0))
        .py(s(2.5))
        .rounded(s(5.0))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.0))
        .when(active, |this| {
            this.bg(p.success_bg)
                .border_color(p.success)
                .text_color(p.success)
        })
        .when(!active, |this| {
            this.bg(p.card_bg)
                .border_color(p.card_border)
                .text_color(p.text_muted)
        })
        .on_click(on_click)
        .child(label)
}

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{AiConfig, AiReasoningEffort, AiWebLookupMode, UiLanguage};
use sling_engine::AiEnrichScope;

use super::SettingsModalState;
use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, s},
};

pub(super) fn render_ai_controls_section(
    state: &SettingsModalState,
    ai_cfg: &AiConfig,
    has_ai_key: bool,
    ai_running: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let active_effort = ai_cfg.reasoning_effort;
    let active_lookup = ai_cfg.web_lookup;
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .gap(s(7.0))
        .child(
            h_flex()
                .flex_wrap()
                .items_center()
                .gap(s(5.0))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(format!("{}:", t.ai_reasoning_label)),
                )
                .children(AiReasoningEffort::ALL.into_iter().map(|effort| {
                    option_pill(
                        SharedString::from(format!("ai-effort-{effort:?}")),
                        effort.label(lang),
                        effort == active_effort,
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.set_ai_reasoning_effort(effort, cx);
                        }),
                    )
                })),
        )
        .child(
            v_flex()
                .gap(s(4.0))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(s(5.0))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child(format!("{}:", t.ai_web_lookup_label)),
                        )
                        .children(AiWebLookupMode::ALL.into_iter().map(|mode| {
                            option_pill(
                                SharedString::from(format!("ai-lookup-{mode:?}")),
                                mode.label(lang),
                                mode == active_lookup,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_ai_web_lookup(mode, cx);
                                }),
                            )
                        })),
                )
                .child(
                    div()
                        .text_size(s(9.5))
                        .text_color(p.text_faint)
                        .child(t.ai_web_lookup_hint),
                )
                .when(ai_cfg.local_only && active_lookup.uses_network(), |this| {
                    this.child(
                        div()
                            .id("ai-web-lookup-local-warn")
                            .test_support()
                            .px(s(7.0))
                            .py(s(3.5))
                            .rounded(s(5.0))
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.accent_border)
                            .text_size(s(9.5))
                            .text_color(p.accent_text)
                            .child(t.ai_web_lookup_local_warn),
                    )
                }),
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
                        .min_w_0()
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
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(10.0))
                        .text_color(p.text_secondary)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_ai_settings(window, cx);
                        }))
                        .child(t.ai_save),
                )
                .when(has_ai_key, |this| {
                    this.child(
                        div()
                            .id("ai-clear-key-btn")
                            .test_support()
                            .flex_none()
                            .whitespace_nowrap()
                            .px(s(8.0))
                            .py(s(4.5))
                            .rounded(s(6.0))
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .cursor_pointer()
                            .text_size(s(10.0))
                            .text_color(p.danger)
                            .hover(move |st| st.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_ai_api_key(window, cx);
                            }))
                            .child(t.ai_clear_key),
                    )
                }),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(6.0))
                .items_center()
                .child(
                    h_flex()
                        .id("ai-run-enrich-btn")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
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
                            this.trigger_ai_enrichment_scoped(
                                AiEnrichScope::IncludeLowConfidence,
                                window,
                                cx,
                            );
                        }))
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(s(11.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(if ai_running {
                                    t.ai_running
                                } else {
                                    t.ai_run_btn
                                }),
                        ),
                )
                .child(
                    div()
                        .id("ai-reorganize-all-btn")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(10.0))
                        .text_color(p.text_secondary)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.trigger_ai_enrichment_scoped(
                                AiEnrichScope::ReorganizeAll,
                                window,
                                cx,
                            );
                        }))
                        .child(t.ai_reorganize_btn),
                ),
        )
}

pub(super) fn option_pill(
    id: SharedString,
    label: &'static str,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    option_pill_owned(id, label.to_string(), active, p, on_click)
}

pub(super) fn option_pill_owned(
    id: SharedString,
    label: String,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
        .px(s(7.0))
        .py(s(2.5))
        .rounded(s(5.0))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.0))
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

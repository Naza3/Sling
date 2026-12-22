use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{AI_GATEWAY_PRESETS, AiConfig, UiLanguage};

use super::{
    SlingSettingsWindow,
    ai_controls::{option_pill, option_pill_owned, render_ai_controls_section},
    appearance::section_card,
};
use crate::{
    i18n::strings,
    launcher::AiProbeUiState,
    theme::{Palette, s},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_ai_section(
    view: &SlingSettingsWindow,
    ai_cfg: &AiConfig,
    has_ai_key: bool,
    ai_running: bool,
    probe_state: &AiProbeUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let enabled = ai_cfg.enabled;
    let local_only = ai_cfg.local_only;
    let current_model = ai_cfg.model.clone();
    let probing = matches!(probe_state, AiProbeUiState::Probing);
    let hover_bg = p.pill_hover_bg;

    let probe_banner = match probe_state {
        AiProbeUiState::Idle => None,
        AiProbeUiState::Probing => Some((t.ai_probing.to_string(), false, false)),
        AiProbeUiState::Ready(res) => {
            let msg = match lang {
                UiLanguage::ZhCn => format!(
                    "已连接 ({}ms) · 发现 {} 个模型",
                    res.latency_ms,
                    res.models.len()
                ),
                UiLanguage::EnUs => format!(
                    "Connected ({}ms) · {} model(s)",
                    res.latency_ms,
                    res.models.len()
                ),
            };
            Some((msg, true, false))
        }
        AiProbeUiState::Failed(err) => Some((err.to_string(), false, true)),
    };

    let discovered_models = match probe_state {
        AiProbeUiState::Ready(res) if !res.models.is_empty() => Some(res.models.clone()),
        _ => None,
    };

    v_flex().gap(s(12.0)).child(
        section_card(p)
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(s(8.0))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(s(6.0))
                            .child(
                                div().flex_none().child(
                                    Icon::new(IconName::Sparkles)
                                        .size(s(13.0))
                                        .text_color(p.accent_text),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(s(11.5))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(t.ai_heading),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap(s(6.0))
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
                    .px(s(9.0))
                    .py(s(6.5))
                    .rounded(s(7.0))
                    .bg(p.kbd_bg)
                    .border_1()
                    .border_color(p.card_border)
                    .text_size(s(10.0))
                    .line_height(s(14.5))
                    .text_color(p.text_muted)
                    .child(t.ai_privacy_note),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap(s(5.0))
                    .child(
                        div()
                            .text_size(s(10.0))
                            .text_color(p.text_muted)
                            .child(format!("{}:", t.ai_presets_label)),
                    )
                    .children(AI_GATEWAY_PRESETS.iter().map(|&preset| {
                        let active = ai_cfg
                            .base_url
                            .trim()
                            .trim_end_matches('/')
                            .eq_ignore_ascii_case(preset.base_url);
                        option_pill(
                            SharedString::from(format!("ai-preset-{}", preset.id)),
                            preset.label,
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_ai_preset(preset, window, cx);
                            }),
                        )
                    })),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(s(6.0))
                    .items_center()
                    .child(
                        div()
                            .id("ai-base-url-box")
                            .test_support()
                            .flex_1()
                            .min_w(s(150.0))
                            .px(s(8.0))
                            .py(s(3.5))
                            .rounded(s(7.0))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .child(
                                Input::new(&view.ai_base_url_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .small()
                                    .p_0(),
                            ),
                    )
                    .child(
                        div()
                            .id("ai-model-box")
                            .test_support()
                            .flex_1()
                            .min_w(s(130.0))
                            .px(s(8.0))
                            .py(s(3.5))
                            .rounded(s(7.0))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .child(
                                Input::new(&view.ai_model_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .small()
                                    .p_0(),
                            ),
                    )
                    .child(
                        div()
                            .id("ai-probe-btn")
                            .test_support()
                            .flex_none()
                            .whitespace_nowrap()
                            .px(s(10.0))
                            .py(s(5.0))
                            .rounded(s(7.0))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .cursor_pointer()
                            .text_size(s(10.0))
                            .text_color(p.text_secondary)
                            .hover(move |st| st.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.probe_ai_endpoint(window, cx);
                            }))
                            .child(if probing {
                                t.ai_probing
                            } else {
                                t.ai_probe_btn
                            }),
                    ),
            )
            .when_some(probe_banner, |this, (msg, ok, is_err)| {
                this.child(
                    div()
                        .id("ai-probe-status")
                        .test_support()
                        .px(s(9.0))
                        .py(s(5.0))
                        .rounded(s(7.0))
                        .bg(if ok { p.success_bg } else { p.kbd_bg })
                        .border_1()
                        .border_color(if ok {
                            p.success
                        } else if is_err {
                            p.danger
                        } else {
                            p.card_border
                        })
                        .text_size(s(10.0))
                        .text_color(if ok {
                            p.success
                        } else if is_err {
                            p.danger
                        } else {
                            p.text_muted
                        })
                        .child(msg),
                )
            })
            .when_some(discovered_models, |this, models| {
                this.child(
                    v_flex()
                        .gap(s(4.0))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child(t.ai_discovered_models_label),
                        )
                        .child(h_flex().flex_wrap().gap(s(4.5)).children(
                            models.into_iter().take(16).enumerate().map(|(ix, m)| {
                                let id = m.id.clone();
                                let active = current_model.eq_ignore_ascii_case(&m.id);
                                let label = if m.supports_reasoning {
                                    format!("{} · R", m.id)
                                } else {
                                    m.id.clone()
                                };
                                option_pill_owned(
                                    SharedString::from(format!("ai-model-pick-{ix}")),
                                    label,
                                    active,
                                    p,
                                    cx.listener(move |this, _, window, cx| {
                                        this.select_probed_model(id.clone(), window, cx);
                                    }),
                                )
                            }),
                        )),
                )
            })
            .child(render_ai_controls_section(
                view, ai_cfg, has_ai_key, ai_running, lang, p, cx,
            )),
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
        .flex_none()
        .whitespace_nowrap()
        .px(s(8.5))
        .py(s(3.0))
        .rounded(s(6.0))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.0))
        .when(active, |this| {
            this.bg(p.success_bg)
                .border_color(p.success)
                .text_color(p.success)
        })
        .when(!active, |this| {
            this.bg(p.kbd_bg)
                .border_color(p.card_border)
                .text_color(p.text_muted)
        })
        .on_click(on_click)
        .child(label)
}

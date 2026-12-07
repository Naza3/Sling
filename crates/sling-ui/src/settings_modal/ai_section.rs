use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::AiConfig;

use super::SettingsModalState;
use crate::{
    launcher::SlingLauncher,
    theme::{Palette, s},
};

pub(super) fn render_ai_section(
    state: &SettingsModalState,
    ai_cfg: &AiConfig,
    has_ai_key: bool,
    ai_running: bool,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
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
                                .child("隐私优先 AI 自动分类与功能简介（支持功能搜索）"),
                        ),
                )
                .child(
                    h_flex()
                        .gap(s(5.0))
                        .child(toggle_pill(
                            "ai-toggle-enabled",
                            if enabled { "AI 补全: 开" } else { "AI 补全: 关" },
                            enabled,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_ai_enabled(cx);
                            }),
                        ))
                        .child(toggle_pill(
                            "ai-toggle-local-only",
                            if local_only {
                                "隐私锁: 仅本机"
                            } else {
                                "隐私锁: 允许云端"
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
                .child(
                    "内置常用软件词典零联网自动生效；开启 AI 后仅发送脱敏软件名与 exe 文件名，绝不上传路径、用户名或使用记录；API Key 经 Windows DPAPI 加密存储，手动分类始终优先于 AI。",
                ),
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
                        .child("保存"),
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_ai_api_key(cx);
                            }))
                            .child("清除密钥"),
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
                                    "AI 补全中..."
                                } else {
                                    "一键 AI 补全"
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

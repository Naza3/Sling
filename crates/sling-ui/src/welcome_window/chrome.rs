use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, WindowControlArea,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex},
    div,
    prelude::FluentBuilder as _,
    rgba,
};
use sling_core::{LanguagePreference, UiLanguage};

use super::{SlingWelcomeWindow, WelcomeRenderSnapshot, WelcomeStep};
use crate::{
    i18n::Strings,
    theme::{Palette, icon_gradient, s},
    widgets::app_squircle,
};

pub(super) fn render_welcome_top_bar(
    current_step: WelcomeStep,
    lang: UiLanguage,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    let version = env!("CARGO_PKG_VERSION");
    let next_lang_pref = if lang == UiLanguage::ZhCn {
        LanguagePreference::EnUs
    } else {
        LanguagePreference::ZhCn
    };
    let quick_lang_label = if lang == UiLanguage::ZhCn {
        "EN"
    } else {
        "中文"
    };

    h_flex()
        .id("welcome-top-bar")
        .test_support()
        .h(s(50.0))
        .w_full()
        .flex_none()
        .px(s(18.0))
        .items_center()
        .justify_between()
        .bg(p.top_sheen())
        .border_b_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .id("welcome-drag-brand")
                .h_full()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(s(8.0))
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_up(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(app_squircle(
                    IconName::Rocket,
                    (0x6366F1FF, 0x3B82F6FF),
                    s(22.0),
                    s(12.0),
                    s(6.0),
                ))
                .child(
                    div()
                        .text_size(s(12.5))
                        .font_semibold()
                        .text_color(p.text_primary)
                        .child("Sling"),
                )
                .child(
                    div()
                        .px(s(6.0))
                        .py(s(1.5))
                        .rounded_full()
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .text_size(s(9.5))
                        .text_color(p.text_muted)
                        .child(format!("v{version}")),
                ),
        )
        .child(
            h_flex()
                .id("welcome-stepper")
                .test_support()
                .flex_none()
                .items_center()
                .gap(s(6.0))
                .px(s(10.0))
                .py(s(5.0))
                .rounded_full()
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .children(WelcomeStep::ALL.into_iter().map(|step| {
                    let is_cur = step == current_step;
                    let is_done = step.index() < current_step.index();
                    h_flex()
                        .id(step.dom_id())
                        .test_support()
                        .items_center()
                        .gap(s(4.0))
                        .px(if is_cur { s(8.0) } else { s(4.0) })
                        .py(s(2.0))
                        .rounded_full()
                        .cursor_pointer()
                        .when(is_cur, |this| {
                            this.bg(p.accent_soft)
                                .border_1()
                                .border_color(p.accent_border)
                        })
                        .when(!is_cur, |this| this.hover(move |st| st.bg(hover_bg)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.go_to_step(step, window, cx);
                        }))
                        .child(
                            div()
                                .h(s(5.5))
                                .w(if is_cur { s(14.0) } else { s(5.5) })
                                .rounded_full()
                                .bg(if is_cur {
                                    p.accent
                                } else if is_done {
                                    p.success
                                } else {
                                    p.text_faint
                                }),
                        )
                        .when(is_cur, |this| {
                            this.child(
                                div()
                                    .text_size(s(10.0))
                                    .font_medium()
                                    .text_color(p.accent_text)
                                    .child(step.label(t)),
                            )
                        })
                })),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .justify_end()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .id("welcome-quick-lang")
                        .test_support()
                        .px(s(7.5))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(10.0))
                        .font_medium()
                        .text_color(p.text_secondary)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_language_preference(next_lang_pref, window, cx);
                        }))
                        .child(quick_lang_label),
                )
                .child(
                    div()
                        .id("welcome-skip-btn")
                        .test_support()
                        .px(s(9.0))
                        .py(s(3.5))
                        .rounded(s(6.0))
                        .cursor_pointer()
                        .text_size(s(10.5))
                        .text_color(p.text_muted)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.skip_and_close(window, cx);
                        }))
                        .child(t.welcome_skip),
                )
                .child(
                    div()
                        .id("welcome-close-btn")
                        .test_support()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(s(24.0))
                        .rounded(s(6.0))
                        .cursor_pointer()
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.skip_and_close(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::X)
                                .size(s(13.0))
                                .text_color(p.text_muted),
                        ),
                ),
        )
}

pub(super) fn render_welcome_footer(
    current_step: WelcomeStep,
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    let index_status = match (snap.lang, snap.is_scanning) {
        (UiLanguage::ZhCn, true) => "后台索引扫描中...".to_string(),
        (UiLanguage::EnUs, true) => "Scanning apps in background...".to_string(),
        (UiLanguage::ZhCn, false) => format!("后台已就绪 · {} 个应用", snap.indexed_app_count),
        (UiLanguage::EnUs, false) => format!("{} apps indexed", snap.indexed_app_count),
    };

    h_flex()
        .id("welcome-footer-dock")
        .test_support()
        .h(s(60.0))
        .w_full()
        .flex_none()
        .px(s(24.0))
        .items_center()
        .justify_between()
        .bg(p.footer_bg)
        .border_t_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .gap(s(10.0))
                .child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(s(5.5))
                        .px(s(8.5))
                        .py(s(3.5))
                        .rounded_full()
                        .bg(if snap.is_scanning {
                            p.accent_soft
                        } else {
                            p.success_bg
                        })
                        .child(div().size(s(6.0)).rounded_full().bg(if snap.is_scanning {
                            p.accent
                        } else {
                            p.success
                        }))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .font_medium()
                                .text_color(if snap.is_scanning {
                                    p.accent_text
                                } else {
                                    p.success
                                })
                                .child(index_status),
                        ),
                )
                .when_some(snap.status_toast.clone(), |bar, (msg, ok)| {
                    bar.child(
                        div()
                            .max_w(s(220.0))
                            .truncate()
                            .text_size(s(10.0))
                            .text_color(if ok { p.success } else { p.danger })
                            .child(msg),
                    )
                })
                .when(snap.status_toast.is_none(), |bar| {
                    bar.child(
                        div()
                            .truncate()
                            .text_size(s(10.0))
                            .text_color(p.text_faint)
                            .child(t.welcome_kbd_hint),
                    )
                }),
        )
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .gap(s(8.0))
                .when(current_step.prev().is_some(), |dock| {
                    dock.child(
                        h_flex()
                            .id("welcome-back-btn")
                            .test_support()
                            .px(s(13.0))
                            .py(s(7.0))
                            .gap(s(5.0))
                            .items_center()
                            .rounded(s(8.0))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.kbd_border)
                            .cursor_pointer()
                            .hover(move |st| st.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prev_step(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::ArrowLeft)
                                    .size(s(12.5))
                                    .text_color(p.text_secondary),
                            )
                            .child(
                                div()
                                    .text_size(s(11.5))
                                    .font_medium()
                                    .text_color(p.text_secondary)
                                    .child(t.welcome_back),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .id(if current_step == WelcomeStep::Ready {
                            "welcome-finish-btn"
                        } else {
                            "welcome-next-btn"
                        })
                        .test_support()
                        .px(s(18.0))
                        .py(s(7.5))
                        .gap(s(6.5))
                        .items_center()
                        .rounded(s(8.5))
                        .bg(icon_gradient(0x6E7BF2FF, 0x4F46E5FF))
                        .border_1()
                        .border_color(rgba(0xFFFFFF38))
                        .cursor_pointer()
                        .hover(|st| st.opacity(0.92))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.next_step(window, cx);
                        }))
                        .child(
                            div()
                                .text_size(s(11.5))
                                .font_semibold()
                                .text_color(rgba(0xFFFFFFFF))
                                .child(if current_step == WelcomeStep::Ready {
                                    t.welcome_start
                                } else {
                                    t.welcome_next
                                }),
                        )
                        .child(
                            Icon::new(if current_step == WelcomeStep::Ready {
                                IconName::Rocket
                            } else {
                                IconName::ArrowRight
                            })
                            .size(s(13.0))
                            .text_color(rgba(0xFFFFFFEE)),
                        ),
                ),
        )
}

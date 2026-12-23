use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, slider::Slider, v_flex},
    div,
    prelude::FluentBuilder as _,
    relative,
};
use sling_core::BackdropStyle;

use super::{
    SlingWelcomeWindow, WelcomeRenderSnapshot,
    previews::{render_live_showcase, theme_card},
};
use crate::{
    i18n::Strings,
    theme::{Palette, s},
};

pub(super) fn render_step_appearance(
    view: &SlingWelcomeWindow,
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .id("welcome-step-appearance")
        .test_support()
        .w_full()
        .gap(s(14.0))
        .child(step_header(
            t.welcome_appearance_title,
            t.welcome_appearance_subtitle,
            p,
        ))
        .child(
            h_flex()
                .w_full()
                .items_stretch()
                .gap(s(16.0))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .max_w(relative(0.50))
                        .gap(s(11.0))
                        .child(
                            h_flex()
                                .w_full()
                                .gap(s(10.0))
                                .child(theme_card(
                                    "welcome-theme-dark",
                                    true,
                                    snap.dark_mode,
                                    t.welcome_theme_dark_name,
                                    t.welcome_theme_dark_desc,
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.apply_dark_mode(true, window, cx);
                                    }),
                                ))
                                .child(theme_card(
                                    "welcome-theme-light",
                                    false,
                                    !snap.dark_mode,
                                    t.welcome_theme_light_name,
                                    t.welcome_theme_light_desc,
                                    p,
                                    cx.listener(|this, _, window, cx| {
                                        this.apply_dark_mode(false, window, cx);
                                    }),
                                )),
                        )
                        .child(
                            v_flex()
                                .p(s(11.0))
                                .gap(s(8.0))
                                .rounded(s(10.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    div()
                                        .text_size(s(11.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(t.welcome_material_label),
                                )
                                .child(h_flex().flex_wrap().gap(s(5.5)).children(
                                    BackdropStyle::ALL.into_iter().map(|style| {
                                        let active = snap.backdrop == style;
                                        let id = match style {
                                            BackdropStyle::Acrylic => "welcome-mat-acrylic",
                                            BackdropStyle::Mica => "welcome-mat-mica",
                                            BackdropStyle::MicaAlt => "welcome-mat-mica-alt",
                                            BackdropStyle::Blur => "welcome-mat-blur",
                                            BackdropStyle::Solid => "welcome-mat-solid",
                                        };
                                        div()
                                            .id(SharedString::from(id))
                                            .test_support()
                                            .px(s(8.5))
                                            .py(s(4.0))
                                            .rounded(s(6.5))
                                            .cursor_pointer()
                                            .border_1()
                                            .text_size(s(10.0))
                                            .when(active, |this| {
                                                this.bg(p.accent_soft)
                                                    .border_color(p.accent_border)
                                                    .text_color(p.accent_text)
                                                    .font_medium()
                                            })
                                            .when(!active, |this| {
                                                this.bg(p.kbd_bg)
                                                    .border_color(p.card_border)
                                                    .text_color(p.text_secondary)
                                                    .hover(move |st| st.bg(hover_bg))
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.apply_backdrop(style, window, cx);
                                            }))
                                            .child(style.label(snap.lang))
                                    }),
                                )),
                        )
                        .child(
                            v_flex()
                                .p(s(11.0))
                                .gap(s(7.0))
                                .rounded(s(10.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(s(11.0))
                                                .font_semibold()
                                                .text_color(p.text_primary)
                                                .child(t.app_opacity_label),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .font_semibold()
                                                .text_color(
                                                    if snap.backdrop == BackdropStyle::Solid {
                                                        p.text_muted
                                                    } else {
                                                        p.accent_text
                                                    },
                                                )
                                                .child(if snap.backdrop == BackdropStyle::Solid {
                                                    "100%".to_string()
                                                } else {
                                                    format!("{}%", snap.window_opacity_percent)
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(s(7.0))
                                        .child(
                                            div()
                                                .text_size(s(9.5))
                                                .text_color(p.text_faint)
                                                .child("10%"),
                                        )
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Slider::new(&view.opacity_slider)
                                                    .disabled(snap.backdrop == BackdropStyle::Solid)
                                                    .accessibility_label(t.app_opacity_a11y),
                                            ),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(9.5))
                                                .text_color(p.text_faint)
                                                .child("100%"),
                                        ),
                                ),
                        ),
                )
                .child(render_live_showcase(snap, t, p)),
        )
}

pub(super) fn step_header(
    title: &'static str,
    subtitle: &'static str,
    p: &Palette,
) -> impl IntoElement {
    v_flex()
        .flex_none()
        .gap(s(3.0))
        .child(
            div()
                .text_size(s(18.0))
                .font_bold()
                .text_color(p.text_primary)
                .child(title),
        )
        .child(
            div()
                .text_size(s(11.2))
                .text_color(p.text_muted)
                .child(subtitle),
        )
}

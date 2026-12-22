use gpui_kit::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, slider::Slider, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{BackdropStyle, SlingConfig, UiLanguage};

use super::SlingSettingsWindow;
use crate::{
    i18n::strings,
    theme::{Palette, UI_SCALE_PRESETS, s},
    widgets::{app_squircle, kbd_cap},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_appearance_section(
    view: &SlingSettingsWindow,
    dark_mode: bool,
    ui_scale_percent: u16,
    font_size_px: u8,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let scale_heading = match lang {
        UiLanguage::ZhCn => format!("界面缩放 ({ui_scale_percent}%) · {}", t.app_scale_suffix),
        UiLanguage::EnUs => format!("UI Scale ({ui_scale_percent}%) · {}", t.app_scale_suffix),
    };

    v_flex()
        .gap(s(12.0))
        // 1. Live visual preview banner
        .child(render_live_preview_card(t, p))
        // 2. Color Theme
        .child(
            section_card(p)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(section_heading(t.settings_theme_heading, p))
                        .child(kbd_cap("Ctrl+T", p)),
                )
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(s(6.0))
                        .child(option_chip(
                            SharedString::from("theme-dark-chip"),
                            t.settings_theme_dark,
                            dark_mode,
                            p,
                            cx.listener(|this, _, window, cx| {
                                this.apply_dark_mode(true, window, cx);
                            }),
                        ))
                        .child(option_chip(
                            SharedString::from("theme-light-chip"),
                            t.settings_theme_light,
                            !dark_mode,
                            p,
                            cx.listener(|this, _, window, cx| {
                                this.apply_dark_mode(false, window, cx);
                            }),
                        )),
                ),
        )
        // 3. Backdrop Material & Opacity
        .child(
            section_card(p)
                .child(section_heading(t.app_backdrop_heading, p))
                .child(h_flex().flex_wrap().gap(s(6.0)).children(
                    BackdropStyle::ALL.into_iter().map(|style| {
                        let active = backdrop == style;
                        option_chip(
                            SharedString::from(backdrop_dom_id(style)),
                            style.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_backdrop(style, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .pt(s(2.0))
                        .child(
                            div()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .child(t.app_opacity_label),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("10%"),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&view.opacity_slider)
                                    .disabled(backdrop == BackdropStyle::Solid)
                                    .accessibility_label(t.app_opacity_a11y),
                            ),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("100%"),
                        )
                        .child(
                            div()
                                .w(s(40.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(if backdrop == BackdropStyle::Solid {
                                    p.text_muted
                                } else {
                                    p.accent_text
                                })
                                .child(if backdrop == BackdropStyle::Solid {
                                    "100%".to_string()
                                } else {
                                    format!("{window_opacity_percent}%")
                                }),
                        ),
                ),
        )
        // 4. UI Scale & Font Size
        .child(
            section_card(p)
                .child(section_heading(scale_heading, p))
                .child(h_flex().flex_wrap().gap(s(6.0)).children(
                    UI_SCALE_PRESETS.iter().copied().map(|pct| {
                        let active = ui_scale_percent == pct;
                        option_chip(
                            SharedString::from(format!("scale-{pct}")),
                            format!("{pct}%"),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_ui_scale(pct, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    h_flex()
                        .pt(s(4.0))
                        .items_center()
                        .justify_between()
                        .child(section_heading(
                            format!("{} ({font_size_px}px · 12–22px)", t.app_font_label),
                            p,
                        ))
                        .when(font_size_px != SlingConfig::DEFAULT_FONT_SIZE_PX, |this| {
                            let hover_bg = p.pill_hover_bg;
                            this.child(
                                div()
                                    .id("font-size-reset")
                                    .test_support()
                                    .px(s(8.0))
                                    .py(s(2.5))
                                    .rounded(s(5.5))
                                    .bg(p.kbd_bg)
                                    .border_1()
                                    .border_color(p.kbd_border)
                                    .cursor_pointer()
                                    .text_size(s(10.0))
                                    .text_color(p.text_muted)
                                    .hover(move |st| st.bg(hover_bg))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.apply_font_size(
                                            SlingConfig::DEFAULT_FONT_SIZE_PX,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(t.app_font_reset),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("12px"),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&view.font_size_slider)
                                    .accessibility_label(t.app_font_a11y),
                            ),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("22px"),
                        )
                        .child(
                            div()
                                .w(s(42.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(format!("{font_size_px}px")),
                        ),
                ),
        )
}

fn render_live_preview_card(
    t: &'static crate::i18n::Strings,
    p: &Palette,
) -> impl IntoElement + use<> {
    v_flex()
        .gap(s(7.0))
        .p(s(12.0))
        .rounded(s(10.0))
        .bg(p.shell_bg)
        .border_1()
        .border_color(p.shell_border)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(s(10.0))
                        .font_semibold()
                        .text_color(p.text_muted)
                        .child(t.settings_preview_heading),
                )
                .child(kbd_cap("F11", p)),
        )
        .child(
            h_flex()
                .px(s(10.0))
                .py(s(6.5))
                .gap(s(8.0))
                .items_center()
                .rounded(s(9.0))
                .bg(p.lp_capsule_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    Icon::new(IconName::Search)
                        .size(s(13.0))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(11.5))
                        .text_color(p.text_muted)
                        .child(t.settings_preview_query),
                ),
        )
        .child(
            h_flex()
                .px(s(10.0))
                .py(s(7.0))
                .gap(s(9.0))
                .items_center()
                .rounded(s(8.0))
                .bg(p.lp_card_selected_bg)
                .border_1()
                .border_color(p.accent_border)
                .child(app_squircle(
                    IconName::Video,
                    (0x6366F1FF, 0x3B82F6FF),
                    s(28.0),
                    s(14.0),
                    s(7.5),
                ))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(s(12.0))
                                .font_medium()
                                .text_color(p.text_primary)
                                .child("PotPlayer"),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child(t.settings_preview_item_sub),
                        ),
                )
                .child(kbd_cap("↵", p)),
        )
}

pub(super) fn section_card(p: &Palette) -> Div {
    v_flex()
        .gap(s(8.0))
        .p(s(12.0))
        .rounded(s(10.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
}

pub(super) fn section_heading(title: impl Into<SharedString>, p: &Palette) -> impl IntoElement {
    div()
        .text_size(s(11.5))
        .font_semibold()
        .text_color(p.text_primary)
        .child(title.into())
}

pub(super) fn option_chip(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
        .flex_none()
        .whitespace_nowrap()
        .px(s(9.5))
        .py(s(4.5))
        .rounded(s(6.5))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.5))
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
        .on_click(on_click)
        .child(label.into())
}

fn backdrop_dom_id(style: BackdropStyle) -> &'static str {
    match style {
        BackdropStyle::Acrylic => "backdrop-acrylic",
        BackdropStyle::Mica => "backdrop-mica",
        BackdropStyle::MicaAlt => "backdrop-mica-alt",
        BackdropStyle::Blur => "backdrop-blur",
        BackdropStyle::Solid => "backdrop-solid",
    }
}

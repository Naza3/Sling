use gpui_kit::{
    Div, ParentElement, Pixels, SharedString, Styled,
    assets::IconName,
    component::{Icon, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::SourceKind;

use crate::theme::{Palette, icon_gradient};

pub fn app_squircle(
    icon: IconName,
    gradient: (u32, u32),
    box_size: Pixels,
    icon_size: Pixels,
    radius: Pixels,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(box_size)
        .rounded(radius)
        .bg(icon_gradient(gradient.0, gradient.1))
        .border_1()
        .border_color(rgba(0xFFFFFF38))
        .child(Icon::new(icon).size(icon_size).text_color(rgba(0xFFFFFFFF)))
}

pub fn source_badge(kind: SourceKind, p: &Palette) -> Div {
    let c = p.source_badge(kind);
    h_flex()
        .items_center()
        .gap(px(5.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(c.bg)
        .border_1()
        .border_color(c.border)
        .flex_none()
        .child(div().size(px(5.0)).rounded_full().bg(c.dot))
        .child(
            div()
                .text_size(px(10.5))
                .line_height(px(13.0))
                .text_color(c.text)
                .child(kind.label()),
        )
}

pub fn kbd_cap(label: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px(px(5.5))
        .py(px(1.5))
        .rounded(px(5.0))
        .bg(p.kbd_bg)
        .border_1()
        .border_color(p.kbd_border)
        .text_size(px(10.5))
        .line_height(px(13.0))
        .text_color(p.kbd_text)
        .child(label.into())
}

pub fn footer_hint(key: &'static str, label: &'static str, p: &Palette) -> Div {
    h_flex()
        .items_center()
        .gap(px(5.0))
        .child(kbd_cap(key, p))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(p.text_muted)
                .child(label),
        )
}

pub fn meta_row(
    label: &'static str,
    value: impl Into<SharedString>,
    mono: bool,
    p: &Palette,
) -> Div {
    v_flex()
        .gap(px(2.0))
        .w_full()
        .child(
            div()
                .text_size(px(10.5))
                .text_color(p.text_muted)
                .child(label),
        )
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .truncate()
                .text_size(px(11.5))
                .text_color(p.text_secondary)
                .when(mono, |this| this.font_family("Cascadia Mono"))
                .child(value.into()),
        )
}

pub fn flag_chip(text: &'static str, p: &Palette) -> Div {
    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .text_size(px(10.0))
        .text_color(p.text_secondary)
        .child(text)
}

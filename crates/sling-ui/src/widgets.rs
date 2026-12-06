use std::path::PathBuf;

use gpui_kit::{
    AnyElement, Div, Hsla, IntoElement as _, ParentElement, Pixels, SharedString, Styled,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div, img,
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

/// Renders the cached native PNG icon when available, falling back smoothly to the
/// gradient squircle badge while background icon extraction runs.
pub fn app_icon_view(
    icon_path: Option<&PathBuf>,
    fallback_icon: IconName,
    gradient: (u32, u32),
    box_size: Pixels,
    icon_size: Pixels,
    radius: Pixels,
) -> AnyElement {
    if let Some(path) = icon_path {
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(box_size)
            .rounded(radius)
            .overflow_hidden()
            .child(img(path.clone()).size(box_size).rounded(radius))
            .into_any_element()
    } else {
        app_squircle(fallback_icon, gradient, box_size, icon_size, radius).into_any_element()
    }
}

/// Renders a single-line title highlighting exact `nucleo` matched character indices.
pub fn highlighted_label(
    text: &str,
    matched_indices: &[usize],
    base_color: Hsla,
    highlight_color: Hsla,
) -> Div {
    if matched_indices.is_empty() {
        return div()
            .truncate()
            .text_size(px(13.0))
            .font_medium()
            .text_color(base_color)
            .child(text.to_string());
    }

    let mut row = h_flex()
        .items_center()
        .overflow_hidden()
        .text_size(px(13.0));

    let mut run = String::new();
    let mut run_is_hit = false;

    for (char_ix, ch) in text.chars().enumerate() {
        let is_hit = matched_indices.binary_search(&char_ix).is_ok();
        if !run.is_empty() && is_hit != run_is_hit {
            row = push_run(
                row,
                std::mem::take(&mut run),
                run_is_hit,
                base_color,
                highlight_color,
            );
        }
        run_is_hit = is_hit;
        run.push(ch);
    }
    if !run.is_empty() {
        row = push_run(row, run, run_is_hit, base_color, highlight_color);
    }
    row
}

fn push_run(row: Div, text: String, is_hit: bool, base: Hsla, hi: Hsla) -> Div {
    row.child(
        div()
            .when(is_hit, |this| this.font_semibold().text_color(hi))
            .when(!is_hit, |this| this.font_medium().text_color(base))
            .child(text),
    )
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

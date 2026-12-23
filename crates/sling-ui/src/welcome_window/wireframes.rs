use gpui_kit::{
    Hsla, IntoElement, ParentElement, Styled,
    component::{h_flex, v_flex},
    div, relative, rgba,
};
use sling_core::LauncherLayoutMode;

use crate::theme::{Palette, s};

pub(super) fn render_mode_wireframe(
    mode: LauncherLayoutMode,
    selected: bool,
    p: &Palette,
) -> impl IntoElement {
    let screen_bg = if p.is_dark {
        rgba(0x0B0D13FF)
    } else {
        rgba(0xE8EEF8FF)
    };
    let surface: Hsla = if p.is_dark {
        rgba(0x181C28FF).into()
    } else {
        rgba(0xFFFFFFFF).into()
    };
    let line: Hsla = if p.is_dark {
        rgba(0xFFFFFF26).into()
    } else {
        rgba(0x0F172A22).into()
    };
    let hi: Hsla = if selected {
        p.accent
    } else if p.is_dark {
        rgba(0x6E7BF288).into()
    } else {
        rgba(0x5E6AD288).into()
    };

    let frame = div()
        .w_full()
        .h(s(98.0))
        .rounded(s(8.0))
        .bg(screen_bg)
        .border_1()
        .border_color(if selected {
            p.accent_border
        } else {
            p.card_border
        })
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden();

    match mode {
        LauncherLayoutMode::Standard => frame.child(
            v_flex()
                .w(relative(0.78))
                .max_w(s(144.0))
                .h(s(74.0))
                .rounded(s(6.0))
                .bg(surface)
                .border_1()
                .border_color(p.card_border)
                .overflow_hidden()
                .child(
                    h_flex()
                        .h(s(16.0))
                        .px(s(6.0))
                        .gap(s(4.0))
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().flex_none().size(s(5.0)).rounded_full().bg(hi))
                        .child(
                            div()
                                .flex_1()
                                .max_w(s(54.0))
                                .h(s(3.5))
                                .rounded_full()
                                .bg(line),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .p(s(5.0))
                                .gap(s(4.0))
                                .child(div().h(s(11.0)).w_full().rounded(s(3.0)).bg(p.accent_soft))
                                .child(div().h(s(9.0)).w_full().rounded(s(3.0)).bg(p.card_bg))
                                .child(div().h(s(9.0)).w_full().rounded(s(3.0)).bg(p.card_bg)),
                        )
                        .child(
                            v_flex()
                                .w(relative(0.32))
                                .max_w(s(44.0))
                                .h_full()
                                .p(s(5.0))
                                .gap(s(4.0))
                                .border_l_1()
                                .border_color(p.divider)
                                .items_center()
                                .child(div().size(s(14.0)).rounded(s(4.0)).bg(hi))
                                .child(
                                    div()
                                        .w(relative(0.75))
                                        .max_w(s(26.0))
                                        .h(s(3.0))
                                        .rounded_full()
                                        .bg(line),
                                )
                                .child(
                                    div()
                                        .w(relative(0.58))
                                        .max_w(s(20.0))
                                        .h(s(3.0))
                                        .rounded_full()
                                        .bg(line),
                                ),
                        ),
                ),
        ),
        LauncherLayoutMode::Compact => frame.child(
            v_flex().w_full().h_full().pt(s(26.0)).items_center().child(
                h_flex()
                    .w(relative(0.80))
                    .max_w(s(148.0))
                    .h(s(22.0))
                    .px(s(8.0))
                    .gap(s(6.0))
                    .items_center()
                    .rounded(s(6.5))
                    .bg(surface)
                    .border_1()
                    .border_color(if selected {
                        p.accent_border
                    } else {
                        p.card_border
                    })
                    .child(div().size(s(7.0)).rounded(s(2.0)).bg(hi))
                    .child(div().h(s(9.0)).w(s(1.5)).rounded_full().bg(hi)),
            ),
        ),
        LauncherLayoutMode::Fullscreen => frame.child(
            v_flex()
                .size_full()
                .p(s(8.0))
                .gap(s(7.0))
                .items_center()
                .justify_center()
                .child(
                    h_flex()
                        .w(relative(0.62))
                        .max_w(s(94.0))
                        .h(s(13.0))
                        .px(s(5.0))
                        .gap(s(4.0))
                        .items_center()
                        .rounded_full()
                        .bg(surface)
                        .border_1()
                        .border_color(p.card_border)
                        .child(div().flex_none().size(s(4.5)).rounded_full().bg(hi))
                        .child(
                            div()
                                .flex_1()
                                .max_w(s(40.0))
                                .h(s(2.5))
                                .rounded_full()
                                .bg(line),
                        ),
                )
                .child(v_flex().w_full().gap(s(6.0)).children((0..2).map(|r| {
                    h_flex()
                        .w_full()
                        .gap(s(6.0))
                        .justify_center()
                        .children((0..4).map(move |c| {
                            let is_hi = r == 0 && c == 0;
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .max_w(s(32.0))
                                .h(s(24.0))
                                .rounded(s(5.0))
                                .items_center()
                                .justify_center()
                                .gap(s(3.0))
                                .bg(if is_hi { p.accent_soft } else { surface })
                                .border_1()
                                .border_color(if is_hi {
                                    p.accent_border
                                } else {
                                    p.card_border
                                })
                                .child(div().size(s(9.0)).rounded(s(3.0)).bg(if is_hi {
                                    hi
                                } else {
                                    line
                                }))
                                .child(
                                    div()
                                        .w(relative(0.58))
                                        .max_w(s(16.0))
                                        .h(s(2.0))
                                        .rounded_full()
                                        .bg(line),
                                )
                        }))
                }))),
        ),
    }
}

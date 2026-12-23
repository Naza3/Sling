use gpui_kit::{
    InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div, linear_color_stop, linear_gradient,
    prelude::FluentBuilder as _,
    rgba,
};
use sling_core::BackdropStyle;

use super::WelcomeRenderSnapshot;
use crate::{
    i18n::Strings,
    theme::{Palette, s},
    widgets::{app_squircle, kbd_cap},
};

pub(super) fn theme_card(
    id: &'static str,
    card_dark: bool,
    selected: bool,
    title: &'static str,
    desc: &'static str,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    let thumb_bg = if card_dark {
        rgba(0x0F1219FF)
    } else {
        rgba(0xEEF2F8FF)
    };
    let thumb_bar = if card_dark {
        rgba(0x1C2130FF)
    } else {
        rgba(0xFFFFFFFF)
    };
    let thumb_row = if card_dark {
        rgba(0x6E7BF238)
    } else {
        rgba(0x5E6AD226)
    };
    let thumb_line = if card_dark {
        rgba(0xFFFFFF2E)
    } else {
        rgba(0x0F172A24)
    };

    v_flex()
        .id(id)
        .test_support()
        .flex_1()
        .min_w_0()
        .p(s(9.0))
        .gap(s(7.0))
        .rounded(s(10.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { p.accent_soft } else { p.card_bg })
        .border_color(if selected {
            p.accent_border
        } else {
            p.card_border
        })
        .when(!selected, |this| this.hover(move |st| st.bg(hover_bg)))
        .on_click(on_click)
        .child(
            v_flex()
                .w_full()
                .h(s(52.0))
                .p(s(7.0))
                .gap(s(5.0))
                .rounded(s(7.0))
                .bg(thumb_bg)
                .border_1()
                .border_color(if card_dark {
                    rgba(0xFFFFFF18)
                } else {
                    rgba(0x0F172A1A)
                })
                .child(
                    h_flex()
                        .h(s(12.0))
                        .w_full()
                        .px(s(5.0))
                        .gap(s(4.0))
                        .items_center()
                        .rounded(s(4.0))
                        .bg(thumb_bar)
                        .child(div().size(s(5.0)).rounded_full().bg(rgba(0x6E7BF2FF)))
                        .child(div().h(s(3.5)).w(s(52.0)).rounded_full().bg(thumb_line)),
                )
                .child(
                    h_flex()
                        .h(s(11.0))
                        .w_full()
                        .px(s(5.0))
                        .gap(s(4.0))
                        .items_center()
                        .rounded(s(3.5))
                        .bg(thumb_row)
                        .child(div().size(s(5.0)).rounded(s(2.0)).bg(rgba(0x34D399FF)))
                        .child(div().h(s(3.0)).w(s(44.0)).rounded_full().bg(thumb_line)),
                )
                .child(
                    h_flex()
                        .h(s(8.0))
                        .w_full()
                        .px(s(5.0))
                        .gap(s(4.0))
                        .items_center()
                        .child(div().size(s(4.5)).rounded(s(2.0)).bg(thumb_line))
                        .child(div().h(s(2.5)).w(s(34.0)).rounded_full().bg(thumb_line)),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(s(4.0))
                .child(
                    div()
                        .truncate()
                        .text_size(s(11.0))
                        .font_semibold()
                        .text_color(if selected {
                            p.accent_text
                        } else {
                            p.text_primary
                        })
                        .child(title),
                )
                .when(selected, |this| {
                    this.child(
                        Icon::new(IconName::Check)
                            .size(s(11.5))
                            .text_color(p.accent_text),
                    )
                }),
        )
        .child(
            div()
                .truncate()
                .text_size(s(9.5))
                .text_color(p.text_muted)
                .child(desc),
        )
}

pub(super) fn render_live_showcase(
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
) -> impl IntoElement + use<> {
    let wallpaper = if p.is_dark {
        linear_gradient(
            135.0,
            linear_color_stop(rgba(0x1E1B4BFF), 0.0),
            linear_color_stop(rgba(0x0F2942FF), 1.0),
        )
    } else {
        linear_gradient(
            135.0,
            linear_color_stop(rgba(0xE0E7FFFF), 0.0),
            linear_color_stop(rgba(0xCCFBF1FF), 1.0),
        )
    };

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .p(s(16.0))
        .rounded(s(13.0))
        .bg(wallpaper)
        .border_1()
        .border_color(p.card_border)
        .justify_between()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .px(s(8.0))
                        .py(s(2.5))
                        .rounded_full()
                        .bg(p.lp_dock_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .text_size(s(9.5))
                        .font_medium()
                        .text_color(p.text_secondary)
                        .child(t.welcome_showcase_label),
                )
                .child(
                    div()
                        .px(s(8.0))
                        .py(s(2.5))
                        .rounded_full()
                        .bg(p.lp_dock_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .text_size(s(9.5))
                        .text_color(p.text_muted)
                        .child(format!(
                            "{} · {}%",
                            snap.backdrop.label(snap.lang),
                            if snap.backdrop == BackdropStyle::Solid {
                                100
                            } else {
                                snap.window_opacity_percent
                            }
                        )),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .rounded(s(11.0))
                .bg(p.shell_bg)
                .border_1()
                .border_color(p.shell_border)
                .overflow_hidden()
                .child(
                    h_flex()
                        .px(s(12.0))
                        .py(s(10.0))
                        .gap(s(8.0))
                        .items_center()
                        .bg(p.top_sheen())
                        .border_b_1()
                        .border_color(p.divider)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(s(20.0))
                                .rounded(s(5.5))
                                .bg(p.accent_soft)
                                .border_1()
                                .border_color(p.accent_border)
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(s(11.0))
                                        .text_color(p.accent_text),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(s(11.5))
                                .text_color(p.text_primary)
                                .child(t.settings_preview_query),
                        )
                        .child(kbd_cap("↵", p)),
                )
                .child(
                    v_flex()
                        .p(s(8.0))
                        .gap(s(5.0))
                        .child(showcase_row(
                            IconName::Video,
                            (0x6366F1FF, 0x3B82F6FF),
                            "PotPlayer",
                            t.settings_preview_item_sub,
                            "Portable",
                            true,
                            p,
                        ))
                        .child(showcase_row(
                            IconName::CodeXml,
                            (0x0EA5E9FF, 0x2563EBFF),
                            "Visual Studio Code",
                            "Code editor · Ctrl+K",
                            "Installed",
                            false,
                            p,
                        )),
                )
                .child(
                    h_flex()
                        .px(s(11.0))
                        .py(s(6.0))
                        .items_center()
                        .justify_between()
                        .bg(p.footer_bg)
                        .border_t_1()
                        .border_color(p.divider)
                        .child(
                            div()
                                .text_size(s(9.0))
                                .text_color(p.text_muted)
                                .child("Sling · GPU Vector Glass"),
                        )
                        .child(
                            h_flex()
                                .gap(s(4.0))
                                .child(kbd_cap("Ctrl+G", p))
                                .child(kbd_cap("F11", p)),
                        ),
                ),
        )
        .child(div().h(s(2.0)))
}

fn showcase_row(
    icon: IconName,
    grad: (u32, u32),
    name: &'static str,
    sub: &'static str,
    tag: &'static str,
    selected: bool,
    p: &Palette,
) -> impl IntoElement {
    h_flex()
        .px(s(8.0))
        .py(s(6.5))
        .gap(s(8.0))
        .items_center()
        .rounded(s(7.5))
        .when(selected, |this| {
            this.bg(p.row_selected_bg)
                .border_1()
                .border_color(p.row_selected_border)
        })
        .child(app_squircle(icon, grad, s(26.0), s(13.0), s(7.0)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(s(11.5))
                        .font_medium()
                        .text_color(p.text_primary)
                        .child(name),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(s(9.5))
                        .text_color(p.text_muted)
                        .child(sub),
                ),
        )
        .child(
            div()
                .px(s(6.0))
                .py(s(1.5))
                .rounded(s(4.5))
                .bg(if selected { p.success_bg } else { p.card_bg })
                .text_size(s(9.0))
                .text_color(if selected { p.success } else { p.text_muted })
                .child(tag),
        )
}

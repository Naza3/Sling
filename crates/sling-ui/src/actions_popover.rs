use gpui_kit::{
    BoxShadow, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    SharedString, Size, StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};

use sling_core::UiLanguage;

use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    model::ActionEntry,
    theme::{Palette, s},
    widgets::kbd_cap,
};

/// Computes clamped `(left, top)` coordinates in logical pixels for a cursor-anchored
/// right-click context menu so it opens directly at the pointer and flips left or upward
/// whenever it would otherwise overflow the launcher viewport.
pub fn compute_context_menu_origin(
    cursor_x: f32,
    cursor_y: f32,
    menu_w: f32,
    menu_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    margin: f32,
) -> (f32, f32) {
    let x = if cursor_x + menu_w + margin <= viewport_w {
        cursor_x
    } else {
        cursor_x - menu_w
    };
    let y = if cursor_y + menu_h + margin <= viewport_h {
        cursor_y
    } else {
        cursor_y - menu_h
    };
    let max_x = (viewport_w - menu_w - margin).max(margin);
    let max_y = (viewport_h - menu_h - margin).max(margin);
    (x.clamp(margin, max_x), y.clamp(margin, max_y))
}

#[allow(clippy::too_many_arguments)]
pub fn render_actions_popover(
    item_name: SharedString,
    actions: &[ActionEntry],
    selected_idx: usize,
    anchor: Option<Point<Pixels>>,
    viewport: Size<Pixels>,
    rem_px: f32,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let shadow = BoxShadow {
        color: rgba(0x00000078).into(),
        offset: point(px(0.0), px(12.0)),
        blur_radius: px(28.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let max_menu_h = (f32::from(viewport.height) - 16.0).max(120.0);
    let clamped_origin = anchor.map(|pos| {
        let rem_scale = (rem_px / 16.0).clamp(0.5, 2.5);
        let menu_w = 262.0 * rem_scale;
        let menu_h = ((48.0 + (actions.len() as f32) * 34.0) * rem_scale).min(max_menu_h);
        compute_context_menu_origin(
            f32::from(pos.x),
            f32::from(pos.y),
            menu_w,
            menu_h,
            f32::from(viewport.width),
            f32::from(viewport.height),
            8.0,
        )
    });

    // Full-window transparent occlusion backdrop prevents background row hover hijacking,
    // accidental clicks launching underlying rows on dismiss, and background scroll detachment.
    div()
        .id("actions-popover-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.close_actions(cx);
                cx.stop_propagation();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _, cx| {
                this.close_actions(cx);
                cx.stop_propagation();
            }),
        )
        .child(
            v_flex()
                .id("actions-popover")
                .test_support()
                .absolute()
                .when_some(clamped_origin, |this, (left, top)| {
                    this.left(px(left)).top(px(top))
                })
                .when(clamped_origin.is_none(), |this| {
                    this.right(s(12.0)).bottom(s(46.0))
                })
                .w(s(262.0))
                .max_h(px(max_menu_h))
                .overflow_y_scroll()
                .occlude()
                .rounded(s(11.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(s(6.0))
                .gap(s(2.0))
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .px(s(8.0))
                        .py(s(5.0))
                        .gap(s(8.0))
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(s(10.5))
                                .font_semibold()
                                .text_color(p.text_muted)
                                .truncate()
                                .child(format!("{} · {item_name}", t.actions_header_prefix)),
                        )
                        .child(div().flex_none().child(kbd_cap("Esc", p))),
                )
                .child(
                    div()
                        .h(px(1.0))
                        .w_full()
                        .flex_none()
                        .bg(p.divider)
                        .my(s(2.0)),
                )
                .children(actions.iter().enumerate().map(|(ix, act)| {
                    let active = ix == selected_idx;
                    let kind = act.kind;
                    let fg = if act.destructive {
                        p.danger
                    } else if active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    let hover_bg = p.row_hover_bg;

                    h_flex()
                        .id(("act-row", ix))
                        .test_support()
                        .w_full()
                        .flex_none()
                        .h(s(32.0))
                        .px(s(8.0))
                        .gap(s(6.0))
                        .rounded(s(7.0))
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .when(active, |this| {
                            this.bg(p.row_selected_bg)
                                .border_1()
                                .border_color(p.row_selected_border)
                        })
                        .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.set_action_index(ix, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_action_kind(kind, window, cx);
                        }))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(s(8.0))
                                .child(Icon::new(act.icon).size(s(13.5)).text_color(fg))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(12.0))
                                        .text_color(fg)
                                        .child(act.label.clone()),
                                ),
                        )
                        .child(div().flex_none().child(kbd_cap(act.shortcut, p)))
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::compute_context_menu_origin;

    #[test]
    fn cursor_context_menu_follows_pointer_and_flips_inside_viewport() {
        let (x, y) = compute_context_menu_origin(180.0, 140.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!((x, y), (180.0, 140.0));

        let (x_bot, y_bot) =
            compute_context_menu_origin(200.0, 500.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!(x_bot, 200.0);
        assert_eq!(y_bot, 200.0);
        assert!(y_bot + 300.0 <= 548.0);

        let (x_right, y_right) =
            compute_context_menu_origin(760.0, 120.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!(x_right, 498.0);
        assert_eq!(y_right, 120.0);
        assert!(x_right + 262.0 <= 820.0);
    }
}

use gpui_kit::{
    BoxShadow, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    ScrollHandle, SharedString, Size, StatefulInteractiveElement, Styled, TestSupportExt as _,
    Window,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::SourceKind;

use crate::{
    launcher::SlingLauncher,
    model::{ActionEntry, AppActionKind, UiItem},
    theme::{Palette, s},
    widgets::{app_icon_view, flag_chip, kbd_cap, meta_row, source_badge},
};

pub fn render_inspector(
    item: Option<&UiItem>,
    scroll_handle: &ScrollHandle,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let Some(item) = item else {
        return v_flex()
            .w(s(252.0))
            .max_w(gpui_kit::relative(0.38))
            .h_full()
            .flex_none()
            .bg(p.inspector_bg)
            .border_l_1()
            .border_color(p.divider)
            .items_center()
            .justify_center()
            .p(s(20.0))
            .gap(s(8.0))
            .child(
                Icon::new(IconName::Sparkles)
                    .size(s(22.0))
                    .text_color(p.text_faint),
            )
            .child(
                div()
                    .text_size(s(12.0))
                    .text_color(p.text_muted)
                    .child("选择条目查看详情"),
            );
    };

    let usage_ratio = ((item.launches as f32) / 50.0).clamp(0.08, 1.0);
    let pinned = item.pinned;
    let pe_summary = item.score.as_ref().map(|sc| {
        format!(
            "PE 启发式得分 {} (GUI {:+} · 图标 {:+} · 命名 {:+} · 层级 {:+})",
            sc.total(),
            sc.pe_gui_points,
            sc.icon_points,
            sc.name_affinity_points,
            sc.depth_points
        )
    });

    v_flex()
        .w(s(252.0))
        .max_w(gpui_kit::relative(0.38))
        .h_full()
        .flex_none()
        .overflow_hidden()
        .bg(p.inspector_bg)
        .border_l_1()
        .border_color(p.divider)
        .p(s(14.0))
        .gap(s(10.0))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(
                    v_flex()
                        .id("inspector-scroll")
                        .test_support()
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(scroll_handle)
                        .pr(s(4.0))
                        .gap(s(11.0))
                        .child(
                            h_flex()
                                .gap(s(11.0))
                                .items_center()
                                .child(app_icon_view(
                                    item.icon_path.as_ref(),
                                    item.icon,
                                    item.gradient,
                                    s(42.0),
                                    s(20.0),
                                    s(11.0),
                                ))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(s(4.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .text_size(s(13.5))
                                                .font_semibold()
                                                .text_color(p.text_primary)
                                                .child(item.name.clone()),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap(s(6.0))
                                                .child(source_badge(item.source, p))
                                                .when(item.version != "—", |this| {
                                                    this.child(
                                                        div()
                                                            .text_size(s(10.5))
                                                            .text_color(p.text_muted)
                                                            .child(format!("v{}", item.version)),
                                                    )
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .text_size(s(11.5))
                                .line_height(s(17.0))
                                .text_color(p.text_secondary)
                                .child(item.description.clone()),
                        )
                        .child(div().h(px(1.0)).w_full().bg(p.divider))
                        .child(
                            v_flex()
                                .gap(s(9.0))
                                .child(meta_row(
                                    "来源 / 分类",
                                    format!("{} · {}", item.source.label_zh(), item.category),
                                    false,
                                    p,
                                ))
                                .child(meta_row("主程序", item.executable.clone(), true, p))
                                .child(meta_row(
                                    "工作目录 (CWD)",
                                    item.working_dir.clone(),
                                    true,
                                    p,
                                ))
                                .child(meta_row("别名", item.aliases_display.clone(), false, p)),
                        )
                        .when_some(pe_summary, |this, summary| {
                            this.child(
                                div()
                                    .p(s(8.0))
                                    .rounded(s(7.0))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .text_size(s(10.5))
                                    .line_height(s(15.0))
                                    .text_color(p.text_secondary)
                                    .child(summary),
                            )
                        })
                        .child(
                            v_flex()
                                .gap(s(5.0))
                                .p(s(9.0))
                                .rounded(s(8.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .text_color(p.text_muted)
                                                .child("Frecency 热度"),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .text_color(p.text_secondary)
                                                .child(format!(
                                                    "{} 次 · {}",
                                                    item.launches, item.last_used
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .h(s(4.0))
                                        .w_full()
                                        .rounded_full()
                                        .bg(p.divider)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui_kit::relative(usage_ratio))
                                                .rounded_full()
                                                .bg(p.accent),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap(s(5.0))
                                .when_some(item.arch_badge, |this, arch| {
                                    this.child(flag_chip(arch, p))
                                })
                                .when_some(item.ai_source_label, |this, src| {
                                    this.child(flag_chip(src, p))
                                })
                                .when(item.score.is_some(), |this| {
                                    this.child(flag_chip("PE GUI 校验", p))
                                })
                                .when(item.usb_relative, |this| {
                                    this.child(flag_chip("相对路径", p))
                                })
                                .when(item.source == SourceKind::Portable, |this| {
                                    this.child(flag_chip("自动 CWD", p))
                                })
                                .children(
                                    item.ai_keywords
                                        .iter()
                                        .take(4)
                                        .map(|kw| flag_chip(format!("#{kw}"), p)),
                                ),
                        ),
                )
                .child(Scrollbar::vertical(scroll_handle)),
        )
        .child(
            h_flex()
                .flex_none()
                .pt(s(8.0))
                .border_t_1()
                .border_color(p.divider)
                .gap(s(6.0))
                .child(inspector_btn(
                    "insp-launch",
                    IconName::Play,
                    "启动",
                    true,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.run_action_kind(AppActionKind::Open, window, cx);
                    }),
                ))
                .child(inspector_btn(
                    "insp-pin",
                    IconName::Pin,
                    if pinned { "已置顶" } else { "置顶" },
                    false,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.run_action_kind(AppActionKind::TogglePin, window, cx);
                    }),
                ))
                .child(inspector_btn(
                    "insp-folder",
                    IconName::FolderOpen,
                    "目录",
                    false,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.run_action_kind(AppActionKind::OpenFolder, window, cx);
                    }),
                )),
        )
}

fn inspector_btn(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    primary: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let bg = if primary { p.accent_soft } else { p.card_bg };
    let border = if primary {
        p.accent_border
    } else {
        p.card_border
    };
    let text = if primary {
        p.accent_text
    } else {
        p.text_secondary
    };
    let hover = if primary {
        p.accent_border
    } else {
        p.pill_hover_bg
    };

    h_flex()
        .id(id)
        .test_support()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(s(5.0))
        .h(s(28.0))
        .rounded(s(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |st| st.bg(hover))
        .on_click(on_click)
        .child(Icon::new(icon).size(s(12.0)).text_color(text))
        .child(div().text_size(s(11.0)).text_color(text).child(label))
}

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
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let shadow = BoxShadow {
        color: rgba(0x00000078).into(),
        offset: point(px(0.0), px(12.0)),
        blur_radius: px(28.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let clamped_origin = anchor.map(|pos| {
        let rem_scale = (rem_px / 16.0).clamp(0.5, 2.5);
        let menu_w = 262.0 * rem_scale;
        let menu_h = (48.0 + (actions.len() as f32) * 34.0) * rem_scale;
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
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(s(10.5))
                        .font_semibold()
                        .text_color(p.text_muted)
                        .truncate()
                        .child(format!("操作 · {item_name}")),
                )
                .child(kbd_cap("Esc", p)),
        )
        .child(div().h(px(1.0)).w_full().bg(p.divider).my(s(2.0)))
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
                .w_full()
                .h(s(32.0))
                .px(s(8.0))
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
                        .items_center()
                        .gap(s(8.0))
                        .child(Icon::new(act.icon).size(s(13.5)).text_color(fg))
                        .child(
                            div()
                                .text_size(s(12.0))
                                .text_color(fg)
                                .child(act.label.clone()),
                        ),
                )
                .child(kbd_cap(act.shortcut, p))
        }))
}

#[cfg(test)]
mod tests {
    use super::compute_context_menu_origin;

    #[test]
    fn cursor_context_menu_follows_pointer_and_flips_inside_viewport() {
        // Normal top-left click opens right at pointer.
        let (x, y) = compute_context_menu_origin(180.0, 140.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!((x, y), (180.0, 140.0));

        // Near bottom edge flips upward cleanly without clipping off the viewport.
        let (x_bot, y_bot) =
            compute_context_menu_origin(200.0, 500.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!(x_bot, 200.0);
        assert_eq!(y_bot, 200.0);
        assert!(y_bot + 300.0 <= 548.0);

        // Near right edge flips left cleanly without overflowing viewport width.
        let (x_right, y_right) =
            compute_context_menu_origin(760.0, 120.0, 262.0, 300.0, 820.0, 548.0, 8.0);
        assert_eq!(x_right, 498.0);
        assert_eq!(y_right, 120.0);
        assert!(x_right + 262.0 <= 820.0);
    }
}

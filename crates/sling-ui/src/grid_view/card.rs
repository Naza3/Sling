use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    launcher::SlingLauncher,
    model::{AppActionKind, UiItem},
    theme::{Palette, s},
    widgets::app_icon_view,
};

pub(super) fn render_section(
    items: &[UiItem],
    title: String,
    cards: Vec<(usize, usize)>,
    selected_idx: usize,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let count = cards.len();
    v_flex()
        .gap(s(8.0))
        .w_full()
        .child(
            h_flex()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .text_size(s(10.5))
                        .font_semibold()
                        .text_color(p.text_muted)
                        .child(title),
                )
                .child(
                    div()
                        .px(s(5.0))
                        .py(s(1.0))
                        .rounded_full()
                        .bg(p.card_bg)
                        .text_size(s(9.5))
                        .text_color(p.text_faint)
                        .child(count.to_string()),
                ),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(8.0))
                .w_full()
                .children(cards.into_iter().map(|(item_idx, sel_ix)| {
                    render_grid_card(&items[item_idx], sel_ix, sel_ix == selected_idx, p, cx)
                })),
        )
}

fn render_grid_card(
    item: &UiItem,
    sel_ix: usize,
    selected: bool,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let badge = p.source_badge(item.source);
    let hover_bg = p.row_hover_bg;
    let card_sub = item
        .ai_summary_short
        .clone()
        .unwrap_or_else(|| item.category.clone());

    v_flex()
        .id(SharedString::from(format!("grid-{}", item.id.as_str())))
        .test_support()
        .w(s(130.0))
        .h(s(96.0))
        .p(s(8.5))
        .rounded(s(10.0))
        .items_center()
        .justify_between()
        .cursor_pointer()
        .border_1()
        .bg(if selected {
            p.row_selected_bg
        } else {
            p.card_bg
        })
        .border_color(if selected {
            p.accent_border
        } else {
            p.card_border
        })
        .when(!selected, |this| this.hover(move |st| st.bg(hover_bg)))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.select_index(sel_ix, cx);
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.select_index(sel_ix, cx);
            this.run_action_kind(AppActionKind::Open, window, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.open_context_menu_for(sel_ix, Some(ev.position), cx);
                cx.stop_propagation();
            }),
        )
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_start()
                .child(div().size(s(6.0)).rounded_full().bg(badge.dot))
                .child(app_icon_view(
                    item.icon_image.as_ref(),
                    item.icon_path.as_ref(),
                    item.icon,
                    item.gradient,
                    s(32.0),
                    s(16.0),
                    s(8.5),
                ))
                .child(div().size(s(10.0)).child(if item.pinned {
                    Icon::new(IconName::Pin)
                        .size(s(10.0))
                        .text_color(p.accent_text)
                        .into_any_element()
                } else if item.ai_low_confidence {
                    div()
                        .text_size(s(9.0))
                        .font_semibold()
                        .text_color(p.accent_text)
                        .child("?")
                        .into_any_element()
                } else {
                    div().size(px(0.0)).into_any_element()
                })),
        )
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(s(1.5))
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(s(11.0))
                        .font_medium()
                        .text_color(if selected {
                            p.text_primary
                        } else {
                            p.text_secondary
                        })
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(s(9.5))
                        .text_color(p.text_faint)
                        .child(card_sub),
                ),
        )
}

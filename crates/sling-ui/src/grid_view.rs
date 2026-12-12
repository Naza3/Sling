use std::collections::BTreeMap;

use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};

use sling_core::UiLanguage;

use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    model::{AppActionKind, UiItem},
    theme::{Palette, s},
    widgets::app_icon_view,
};

/// Visual grid section: `(category_title, Vec<(item_idx, visual_selection_idx)>)`.
pub type GridSection = (String, Vec<(usize, usize)>);

/// Groups visible items by Pinned + Category and returns both visual sections and the exact
/// flat visual item-index order so keyboard navigation matches the rendered grid cards 1:1.
pub fn group_grid_items(
    items: &[UiItem],
    matched_indices: &[(usize, Vec<usize>)],
    lang: UiLanguage,
) -> (Vec<GridSection>, Vec<usize>) {
    let pinned_heading = format!("00::{}", strings(lang).group_pinned);
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &(item_idx, _) in matched_indices {
        let item = &items[item_idx];
        let group_key = if item.pinned {
            pinned_heading.clone()
        } else {
            format!("01::{}", item.category)
        };
        grouped.entry(group_key).or_default().push(item_idx);
    }

    let mut sections = Vec::with_capacity(grouped.len());
    let mut flat_order = Vec::with_capacity(matched_indices.len());
    for (raw_key, idxs) in grouped {
        let title = raw_key
            .split_once("::")
            .map_or(raw_key.as_str(), |(_, t)| t)
            .to_string();
        let mut cards = Vec::with_capacity(idxs.len());
        for item_idx in idxs {
            let visual_sel_ix = flat_order.len();
            flat_order.push(item_idx);
            cards.push((item_idx, visual_sel_ix));
        }
        sections.push((title, cards));
    }

    (sections, flat_order)
}

/// Dual-mode Portable Category Grid Drawer (`Ctrl+G`, Direction 2B).
///
/// Groups visible applications by Pinned + custom/portable category into tactile
/// bento-style cards ideal for browsing portable utilities whose names are easy to forget.
pub fn render_category_grid(
    items: &[UiItem],
    sections: Vec<GridSection>,
    selected_idx: usize,
    scroll_handle: &ScrollHandle,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    div()
        .relative()
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            v_flex()
                .id("grid-scroll")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll_handle)
                .px(s(14.0))
                .py(s(12.0))
                .gap(s(14.0))
                .when(sections.is_empty(), |this| {
                    this.child(
                        v_flex()
                            .py(s(54.0))
                            .items_center()
                            .gap(s(8.0))
                            .child(
                                Icon::new(IconName::LayoutGrid)
                                    .size(s(24.0))
                                    .text_color(p.text_faint),
                            )
                            .child(
                                div()
                                    .text_size(s(13.0))
                                    .text_color(p.text_secondary)
                                    .child(t.grid_empty_title),
                            )
                            .child(
                                div()
                                    .text_size(s(11.0))
                                    .text_color(p.text_muted)
                                    .child(t.grid_empty_hint),
                            ),
                    )
                })
                .children(sections.into_iter().map(|(title, cards)| {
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
                        .child(h_flex().flex_wrap().gap(s(8.0)).w_full().children(
                            cards.into_iter().map(|(item_idx, sel_ix)| {
                                let item = &items[item_idx];
                                let selected = sel_ix == selected_idx;
                                let badge = p.source_badge(item.source);
                                let hover_bg = p.row_hover_bg;

                                v_flex()
                                    .id(SharedString::from(format!("grid-{}", item.id.as_str())))
                                    .test_support()
                                    .w(s(118.0))
                                    .h(s(84.0))
                                    .p(s(9.0))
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
                                            this.open_context_menu_for(
                                                sel_ix,
                                                Some(ev.position),
                                                cx,
                                            );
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
                                                s(34.0),
                                                s(17.0),
                                                s(9.0),
                                            ))
                                            .child(div().size(s(10.0)).when(item.pinned, |this| {
                                                this.child(
                                                    Icon::new(IconName::Pin)
                                                        .size(s(10.0))
                                                        .text_color(p.accent_text),
                                                )
                                            })),
                                    )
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
                            }),
                        ))
                }))
                .child(
                    h_flex()
                        .mt(s(4.0))
                        .px(s(10.0))
                        .py(s(7.0))
                        .rounded(s(8.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .items_center()
                        .gap(s(7.0))
                        .child(
                            Icon::new(IconName::FolderPlus)
                                .size(s(13.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(11.0))
                                .text_color(p.text_muted)
                                .child(t.grid_drop_tip),
                        ),
                ),
        )
        .child(Scrollbar::vertical(scroll_handle))
}

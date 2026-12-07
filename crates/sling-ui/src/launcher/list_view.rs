use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};

use super::{ListRow, SlingLauncher};
use crate::{
    model::AppActionKind,
    theme::{Palette, s},
    widgets::{app_icon_view, app_squircle, highlighted_label, kbd_cap, source_badge},
};

impl SlingLauncher {
    pub(super) fn render_list_body(
        &self,
        rows: Vec<ListRow>,
        query: &str,
        calc_result: Option<String>,
        sel_idx: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                v_flex()
                    .id("results-scroll")
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .px(s(8.0))
                    .py(s(8.0))
                    .gap(s(2.0))
                    .when_some(calc_result.clone(), |this, ans| {
                        this.child(self.render_calc_card(query, &ans, p, cx))
                    })
                    .when(rows.is_empty() && calc_result.is_none(), |this| {
                        this.child(
                            v_flex()
                                .py(s(54.0))
                                .items_center()
                                .gap(s(8.0))
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(s(24.0))
                                        .text_color(p.text_faint),
                                )
                                .child(div().text_size(s(13.0)).text_color(p.text_secondary).child(
                                    if self.is_scanning {
                                        "正在后台扫描本机程序与便携目录..."
                                    } else {
                                        "未找到匹配的程序或便携包"
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(s(11.0))
                                        .text_color(p.text_muted)
                                        .child("支持模糊匹配与中文拼音首字母，按 Esc 清空"),
                                ),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(row_ix, row)| {
                        match row {
                            ListRow::Heading(title) => div()
                                .id(("heading", row_ix))
                                .px(s(10.0))
                                .pt(s(if row_ix == 0 { 2.0 } else { 10.0 }))
                                .pb(s(4.0))
                                .text_size(s(10.0))
                                .font_semibold()
                                .text_color(p.text_muted)
                                .child(title)
                                .into_any_element(),
                            ListRow::Item {
                                item_idx,
                                selectable_idx,
                                matched_indices,
                            } => {
                                let item = &self.items[item_idx];
                                let selected = selectable_idx == sel_idx && calc_result.is_none();
                                let hover_bg = p.row_hover_bg;
                                let title_color = if selected {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                };

                                h_flex()
                                    .id(SharedString::from(item.id.as_str().to_string()))
                                    .test_support()
                                    .relative()
                                    .w_full()
                                    .h(s(46.0))
                                    .px(s(10.0))
                                    .gap(s(10.0))
                                    .rounded(s(8.0))
                                    .items_center()
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(if selected {
                                        p.row_selected_border
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .when(selected, |this| this.bg(p.row_selected_bg))
                                    .when(!selected, |this| this.hover(move |st| st.bg(hover_bg)))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered && this.selected_idx != selectable_idx {
                                            this.selected_idx = selectable_idx;
                                            cx.notify();
                                        }
                                    }))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected_idx = selectable_idx;
                                        this.run_action_kind(AppActionKind::Open, window, cx);
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            this.open_context_menu_for(
                                                selectable_idx,
                                                Some(ev.position),
                                                cx,
                                            );
                                            cx.stop_propagation();
                                        }),
                                    )
                                    .when(selected, |this| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .left(s(0.0))
                                                .top(s(10.0))
                                                .bottom(s(10.0))
                                                .w(s(2.5))
                                                .rounded_r(s(3.0))
                                                .bg(p.accent),
                                        )
                                    })
                                    .child(app_icon_view(
                                        item.icon_path.as_ref(),
                                        item.icon,
                                        item.gradient,
                                        s(30.0),
                                        s(15.0),
                                        s(8.0),
                                    ))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(s(1.5))
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap(s(6.0))
                                                    .min_w_0()
                                                    .child(highlighted_label(
                                                        &item.name,
                                                        &matched_indices,
                                                        title_color,
                                                        p.accent_text,
                                                    ))
                                                    .when(item.pinned, |this| {
                                                        this.child(
                                                            Icon::new(IconName::Pin)
                                                                .size(s(10.5))
                                                                .text_color(p.accent_text),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_size(s(11.0))
                                                    .text_color(p.text_muted)
                                                    .child(item.subtitle.clone()),
                                            ),
                                    )
                                    .child(source_badge(item.source, p))
                                    .when(selected, |this| this.child(kbd_cap("↵", p)))
                                    .into_any_element()
                            }
                        }
                    })),
            )
            .child(Scrollbar::vertical(&self.scroll_handle))
    }

    pub(super) fn render_calc_card(
        &self,
        expr: &str,
        ans: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let ans_owned = ans.to_string();
        h_flex()
            .id("calc-card")
            .test_support()
            .w_full()
            .mb(s(6.0))
            .px(s(12.0))
            .py(s(10.0))
            .rounded(s(10.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(ans_owned.clone()));
                this.status_toast = Some((format!("已复制计算结果: {ans_owned}").into(), true));
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(s(10.0))
                    .child(app_squircle(
                        IconName::Calculator,
                        (0x6366F1FF, 0x8B5CF6FF),
                        s(32.0),
                        s(16.0),
                        s(8.0),
                    ))
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_size(s(10.5))
                                    .text_color(p.accent_text)
                                    .child(format!("即时计算 · {expr}")),
                            )
                            .child(
                                div()
                                    .text_size(s(18.0))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(format!("= {ans}")),
                            ),
                    ),
            )
            .child(kbd_cap("↵ 复制结果", p))
    }
}

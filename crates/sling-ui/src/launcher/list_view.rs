use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};

use sling_core::UiLanguage;

use super::{ListRow, SlingLauncher};
use crate::{
    i18n::strings,
    model::{AppActionKind, FilterTab},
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
        let t = strings(self.lang);
        let lang = self.lang;
        let show_onboarding = !self.has_portable_roots
            && !self.is_scanning
            && query.trim().is_empty()
            && self.filter != FilterTab::Scoop;

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .when(show_onboarding, |this| {
                this.child(self.render_portable_onboarding_banner(p, cx))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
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
                                        .child(
                                            div()
                                                .text_size(s(13.0))
                                                .text_color(p.text_secondary)
                                                .child(if self.is_scanning {
                                                    t.empty_scanning
                                                } else {
                                                    t.empty_no_results
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(11.0))
                                                .text_color(p.text_muted)
                                                .child(t.empty_hint),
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
                                        let selected =
                                            selectable_idx == sel_idx && calc_result.is_none();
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
                                            .when(!selected, |this| {
                                                this.hover(move |st| st.bg(hover_bg))
                                            })
                                            .on_hover(cx.listener(
                                                move |this, hovered: &bool, _, cx| {
                                                    if *hovered {
                                                        this.select_index(selectable_idx, cx);
                                                    }
                                                },
                                            ))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.selected_idx = selectable_idx;
                                                this.run_action_kind(
                                                    AppActionKind::Open,
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .on_mouse_down(
                                                MouseButton::Right,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, _, cx| {
                                                        this.open_context_menu_for(
                                                            selectable_idx,
                                                            Some(ev.position),
                                                            cx,
                                                        );
                                                        cx.stop_propagation();
                                                    },
                                                ),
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
                                            .child(source_badge(item.source, lang, p))
                                            .when(selected, |this| this.child(kbd_cap("↵", p)))
                                            .into_any_element()
                                    }
                                }
                            })),
                    )
                    .child(Scrollbar::vertical(&self.scroll_handle)),
            )
    }

    fn render_portable_onboarding_banner(
        &self,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let hover_bg = p.accent_border;
        h_flex()
            .id("portable-onboarding-banner")
            .test_support()
            .flex_none()
            .mx(s(8.0))
            .mt(s(7.0))
            .px(s(10.0))
            .py(s(6.0))
            .gap(s(8.0))
            .rounded(s(8.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(move |st| st.bg(hover_bg))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_settings_at_roots(window, cx);
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(s(7.0))
                    .child(
                        Icon::new(IconName::FolderPlus)
                            .size(s(13.5))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(s(11.0))
                            .text_color(p.text_secondary)
                            .child(t.onboarding_banner_text),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(s(7.5))
                    .py(s(2.0))
                    .rounded(s(5.0))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.accent_border)
                    .text_size(s(10.0))
                    .font_medium()
                    .text_color(p.accent_text)
                    .child(t.onboarding_banner_cta),
            )
    }

    pub(super) fn render_calc_card(
        &self,
        expr: &str,
        ans: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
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
                this.status_toast = Some((
                    match this.lang {
                        UiLanguage::ZhCn => format!("已复制计算结果: {ans_owned}"),
                        UiLanguage::EnUs => format!("Copied result: {ans_owned}"),
                    }
                    .into(),
                    true,
                ));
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
                                    .child(format!("{} · {expr}", t.calc_header_prefix)),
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
            .child(kbd_cap(t.calc_copy_kbd, p))
    }
}

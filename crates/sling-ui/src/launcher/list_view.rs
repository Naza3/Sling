use std::rc::Rc;

use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, SharedString, Size, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    base::v_virtual_list,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
    px, size,
};

use sling_core::{AppId, ProviderResult, SourceKind};

use super::{ListRow, SlingLauncher};
use crate::{
    i18n::strings,
    model::{AppActionKind, FilterTab},
    theme::{Palette, s},
    widgets::{app_icon_view, highlighted_label, kbd_cap, source_badge},
};

enum VirtualEntry {
    Calc {
        expr: String,
        ans: String,
    },
    Provider {
        ix: usize,
        res: ProviderResult,
    },
    Heading {
        row_ix: usize,
        title: &'static str,
    },
    Item {
        item_idx: usize,
        selectable_idx: usize,
        matched_indices: Vec<usize>,
    },
}

impl SlingLauncher {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_list_body(
        &self,
        rows: Vec<ListRow>,
        query: &str,
        calc_result: Option<String>,
        provider_results: Vec<ProviderResult>,
        sel_idx: usize,
        rem_px: f32,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        if self.is_file_search_active() {
            return self
                .render_file_search_body(sel_idx, p, cx)
                .into_any_element();
        }
        let t = strings(self.lang);
        let lang = self.lang;
        let has_calc = calc_result.is_some();
        let p_len = if has_calc { 0 } else { provider_results.len() };
        let show_onboarding = !self.has_portable_roots
            && !self.is_scanning
            && query.trim().is_empty()
            && self.filter != FilterTab::Scoop;

        // Fold Calc, Provider cards, section headings, and app rows into one unified virtualized
        // list so 6 provider cards at 22px font still scroll smoothly without squashing app rows.
        let scale_unit = (rem_px / 16.0).max(0.5);
        let mut entries: Vec<VirtualEntry> =
            Vec::with_capacity(usize::from(has_calc) + provider_results.len() + rows.len());
        let mut row_sizes: Vec<Size<Pixels>> = Vec::with_capacity(entries.capacity());

        if let Some(ans) = calc_result {
            entries.push(VirtualEntry::Calc {
                expr: query.to_string(),
                ans,
            });
            row_sizes.push(size(px(0.0), px(64.0 * scale_unit)));
        }
        for (ix, res) in provider_results.into_iter().enumerate() {
            entries.push(VirtualEntry::Provider { ix, res });
            row_sizes.push(size(px(0.0), px(57.0 * scale_unit)));
        }
        for (row_ix, row) in rows.into_iter().enumerate() {
            match row {
                ListRow::Heading(title) => {
                    let h = if row_ix == 0 { 22.0 } else { 30.0 };
                    entries.push(VirtualEntry::Heading { row_ix, title });
                    row_sizes.push(size(px(0.0), px(h * scale_unit)));
                }
                ListRow::Item {
                    item_idx,
                    selectable_idx,
                    matched_indices,
                } => {
                    entries.push(VirtualEntry::Item {
                        item_idx,
                        selectable_idx,
                        matched_indices,
                    });
                    row_sizes.push(size(px(0.0), px(48.0 * scale_unit)));
                }
            }
        }

        let is_empty = entries.is_empty();
        let entries_rc = Rc::new(entries);
        let row_sizes_rc = Rc::new(row_sizes);
        let palette = *p;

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
                    .id("results-scroll")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .when(is_empty, |this| {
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
                    .when(!is_empty, |this| {
                        let entries_for_list = Rc::clone(&entries_rc);
                        this.child(
                            v_virtual_list(
                                cx.entity(),
                                "results-virtual-list",
                                row_sizes_rc,
                                move |launcher, visible_range, _, cx| {
                                    let mut rendered: Vec<AnyElement> =
                                        Vec::with_capacity(visible_range.len());
                                    let mut missing_icons: Vec<AppId> = Vec::new();
                                    for slot_ix in visible_range {
                                        let Some(entry) = entries_for_list.get(slot_ix) else {
                                            continue;
                                        };
                                        match entry {
                                            VirtualEntry::Calc { expr, ans } => {
                                                rendered.push(
                                                    div()
                                                        .w_full()
                                                        .h(s(64.0))
                                                        .pb(s(6.0))
                                                        .overflow_hidden()
                                                        .child(launcher.render_calc_card(
                                                            expr, ans, &palette, cx,
                                                        ))
                                                        .into_any_element(),
                                                );
                                            }
                                            VirtualEntry::Provider { ix, res } => {
                                                rendered.push(
                                                    div()
                                                        .w_full()
                                                        .h(s(57.0))
                                                        .pb(s(5.0))
                                                        .overflow_hidden()
                                                        .child(launcher.render_provider_card(
                                                            res.clone(),
                                                            *ix,
                                                            !has_calc && sel_idx == *ix,
                                                            &palette,
                                                            cx,
                                                        ))
                                                        .into_any_element(),
                                                );
                                            }
                                            VirtualEntry::Heading { row_ix, title } => {
                                                rendered.push(
                                                    div()
                                                        .id(("heading", *row_ix))
                                                        .w_full()
                                                        .h(s(if *row_ix == 0 { 22.0 } else { 30.0 }))
                                                        .overflow_hidden()
                                                        .px(s(10.0))
                                                        .pt(s(if *row_ix == 0 { 2.0 } else { 10.0 }))
                                                        .pb(s(4.0))
                                                        .text_size(s(10.0))
                                                        .font_semibold()
                                                        .text_color(palette.text_muted)
                                                        .child(*title)
                                                        .into_any_element(),
                                                );
                                            }
                                            VirtualEntry::Item {
                                                item_idx,
                                                selectable_idx,
                                                matched_indices,
                                            } => {
                                                let Some(item) = launcher.items.get(*item_idx)
                                                else {
                                                    continue;
                                                };
                                                if item.icon_path.is_none()
                                                    && item.source != SourceKind::Command
                                                {
                                                    missing_icons.push(item.id.clone());
                                                }
                                                let unified_idx = p_len + *selectable_idx;
                                                let selected = !has_calc && unified_idx == sel_idx;
                                                let hover_bg = palette.row_hover_bg;
                                                let title_color = if selected {
                                                    palette.text_primary
                                                } else {
                                                    palette.text_secondary
                                                };

                                                rendered.push(
                                                    div()
                                                        .w_full()
                                                        .h(s(48.0))
                                                        .pb(s(2.0))
                                                        .overflow_hidden()
                                                        .child(
                                                            h_flex()
                                                                .id(SharedString::from(
                                                                    item.id.as_str().to_string(),
                                                                ))
                                                                .test_support()
                                                                .relative()
                                                                .w_full()
                                                                .h(s(46.0))
                                                                .overflow_hidden()
                                                                .px(s(10.0))
                                                                .gap(s(10.0))
                                                                .rounded(s(8.0))
                                                                .items_center()
                                                                .cursor_pointer()
                                                                .border_1()
                                                                .border_color(if selected {
                                                                    palette.row_selected_border
                                                                } else {
                                                                    gpui_kit::transparent_black()
                                                                })
                                                                .when(selected, |el| {
                                                                    el.bg(palette.row_selected_bg)
                                                                })
                                                                .when(!selected, |el| {
                                                                    el.hover(move |st| {
                                                                        st.bg(hover_bg)
                                                                    })
                                                                })
                                                                .on_hover(cx.listener(
                                                                    move |this,
                                                                          hovered: &bool,
                                                                          _,
                                                                          cx| {
                                                                        if *hovered {
                                                                            this.select_index(
                                                                                unified_idx,
                                                                                cx,
                                                                            );
                                                                        }
                                                                    },
                                                                ))
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.selected_idx =
                                                                            unified_idx;
                                                                        this.run_action_kind(
                                                                            AppActionKind::Open,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .on_mouse_down(
                                                                    MouseButton::Right,
                                                                    cx.listener(
                                                                        move |this,
                                                                              ev: &MouseDownEvent,
                                                                              _,
                                                                              cx| {
                                                                            this.open_context_menu_for(
                                                                                unified_idx,
                                                                                Some(ev.position),
                                                                                cx,
                                                                            );
                                                                            cx.stop_propagation();
                                                                        },
                                                                    ),
                                                                )
                                                                .when(selected, |el| {
                                                                    el.child(
                                                                        div()
                                                                            .absolute()
                                                                            .left(s(0.0))
                                                                            .top(s(10.0))
                                                                            .bottom(s(10.0))
                                                                            .w(s(2.5))
                                                                            .rounded_r(s(3.0))
                                                                            .bg(palette.accent),
                                                                    )
                                                                })
                                                                .child(app_icon_view(
                                                                    item.icon_image.as_ref(),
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
                                                                                .child(
                                                                                    highlighted_label(
                                                                                        &item.name,
                                                                                        matched_indices,
                                                                                        title_color,
                                                                                        palette.accent_text,
                                                                                    ),
                                                                                )
                                                                                .when(
                                                                                    item.pinned,
                                                                                    |el| {
                                                                                        el.child(
                                                                                            Icon::new(
                                                                                                IconName::Pin,
                                                                                            )
                                                                                            .size(s(10.5))
                                                                                            .text_color(
                                                                                                palette
                                                                                                    .accent_text,
                                                                                            ),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .w_full()
                                                                                .truncate()
                                                                                .text_size(s(11.0))
                                                                                .text_color(
                                                                                    palette
                                                                                        .text_muted,
                                                                                )
                                                                                .child(
                                                                                    item.subtitle
                                                                                        .clone(),
                                                                                ),
                                                                        ),
                                                                )
                                                                .child(source_badge(
                                                                    item.source,
                                                                    lang,
                                                                    &palette,
                                                                ))
                                                                .when(selected, |el| {
                                                                    el.child(kbd_cap("↵", &palette))
                                                                }),
                                                        )
                                                        .into_any_element(),
                                                );
                                            }
                                        }
                                    }
                                    if !missing_icons.is_empty() {
                                        launcher.request_missing_icons(missing_icons);
                                    }
                                    rendered
                                },
                            )
                            .track_scroll(&self.list_scroll_handle)
                            .px(s(8.0))
                            .py(s(6.0)),
                        )
                        .child(Scrollbar::vertical(&self.list_scroll_handle))
                    }),
            )
            .into_any_element()
    }
}

mod card;
mod model;

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::UiLanguage;
use sling_engine::AiEnrichScope;

use self::card::render_section;
pub use self::model::{GridSection, GridSidebarEntry, build_grid_model};
use crate::{
    i18n::strings,
    launcher::{GridCategoryFilter, SlingLauncher},
    model::UiItem,
    theme::{Palette, s},
};

/// Dual-mode Category Grid Drawer (`Ctrl+G`) with left category navigation rail,
/// functional-summary cards, and Needs-Review AI auto-classification workflow.
#[allow(clippy::too_many_arguments)]
pub fn render_category_grid(
    items: &[UiItem],
    sidebar: Vec<GridSidebarEntry>,
    sections: Vec<GridSection>,
    active_filter: &GridCategoryFilter,
    review_count: usize,
    ai_enabled: bool,
    ai_running: bool,
    selected_idx: usize,
    sidebar_scroll_handle: &ScrollHandle,
    scroll_handle: &ScrollHandle,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let in_review = *active_filter == GridCategoryFilter::NeedsReview;

    h_flex()
        .flex_1()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .child(render_sidebar(
            sidebar,
            active_filter,
            sidebar_scroll_handle,
            p,
            cx,
        ))
        .child(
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
                        .gap(s(12.0))
                        .when(in_review && review_count > 0, |this| {
                            this.child(render_review_banner(
                                review_count,
                                ai_enabled,
                                ai_running,
                                lang,
                                p,
                                cx,
                            ))
                        })
                        .when(sections.is_empty(), |this| {
                            this.child(render_empty_grid(t, p))
                        })
                        .children(sections.into_iter().map(|(title, cards)| {
                            render_section(items, title, cards, selected_idx, p, cx)
                        }))
                        .child(render_drop_tip(t.grid_drop_tip, p)),
                )
                .child(Scrollbar::vertical(scroll_handle)),
        )
}

fn render_sidebar(
    sidebar: Vec<GridSidebarEntry>,
    active_filter: &GridCategoryFilter,
    scroll_handle: &ScrollHandle,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let hover_bg = p.row_hover_bg;
    v_flex()
        .id("grid-sidebar")
        .test_support()
        .w(s(146.0))
        .flex_none()
        .h_full()
        .overflow_y_scroll()
        .track_scroll(scroll_handle)
        .border_r_1()
        .border_color(p.divider)
        .bg(p.inspector_bg)
        .p(s(8.0))
        .gap(s(3.0))
        .children(sidebar.into_iter().enumerate().map(|(ix, entry)| {
            let active = entry.filter == *active_filter;
            let filter_clone = entry.filter.clone();
            let is_empty = entry.count == 0 && !active;

            h_flex()
                .id(("grid-nav", ix))
                .test_support()
                .w_full()
                .px(s(8.0))
                .py(s(5.5))
                .rounded(s(6.5))
                .items_center()
                .justify_between()
                .gap(s(5.0))
                .cursor_pointer()
                .border_1()
                .bg(if active {
                    p.accent_soft
                } else {
                    gpui_kit::transparent_black()
                })
                .border_color(if active {
                    p.accent_border
                } else {
                    gpui_kit::transparent_black()
                })
                .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_grid_category_filter(filter_clone.clone(), cx);
                }))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(s(5.0))
                        .when(entry.accent_dot, |this| {
                            this.child(div().size(s(5.5)).rounded_full().flex_none().bg(p.accent))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(s(11.0))
                                .font_medium()
                                .text_color(if active {
                                    p.accent_text
                                } else if is_empty {
                                    p.text_faint
                                } else {
                                    p.text_secondary
                                })
                                .child(entry.label),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(s(9.5))
                        .text_color(if active { p.accent_text } else { p.text_faint })
                        .child(entry.count.to_string()),
                )
        }))
}

fn render_review_banner(
    review_count: usize,
    ai_enabled: bool,
    ai_running: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let summary = match lang {
        UiLanguage::ZhCn => {
            format!("{review_count} 个应用尚未归类或置信度较低 — 右键卡片可一键归类")
        }
        UiLanguage::EnUs => {
            format!("{review_count} app(s) need categorization — right-click any card to move")
        }
    };
    h_flex()
        .w_full()
        .px(s(10.0))
        .py(s(7.0))
        .rounded(s(8.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.accent_border)
        .items_center()
        .justify_between()
        .gap(s(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(s(10.5))
                .text_color(p.text_secondary)
                .child(summary),
        )
        .child(
            h_flex()
                .id("grid-review-ai-btn")
                .test_support()
                .flex_none()
                .px(s(9.0))
                .py(s(4.0))
                .gap(s(4.0))
                .items_center()
                .rounded(s(6.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if ai_enabled {
                        this.trigger_ai_enrichment_scoped(
                            AiEnrichScope::IncludeLowConfidence,
                            window,
                            cx,
                        );
                    } else {
                        this.open_settings_at_ai(window, cx);
                    }
                }))
                .child(
                    Icon::new(IconName::Sparkles)
                        .size(s(11.0))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .font_medium()
                        .text_color(p.accent_text)
                        .child(if ai_running {
                            t.ai_running
                        } else {
                            t.grid_review_cta
                        }),
                ),
        )
}

fn render_empty_grid(t: &'static crate::i18n::Strings, p: &Palette) -> impl IntoElement + use<> {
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
        )
}

fn render_drop_tip(tip: &'static str, p: &Palette) -> impl IntoElement + use<> {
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
        .child(div().text_size(s(10.5)).text_color(p.text_muted).child(tip))
}

mod card;
mod header;

use gpui_kit::{
    AnyElement, BoxShadow, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, input::InputState, scroll::Scrollbar, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, relative, rgba,
};
use sling_core::UiLanguage;

pub use self::card::compute_launchpad_columns;
pub(crate) use self::card::step_section_grid_vertical;
use self::card::{
    LAUNCHPAD_INSPECTOR_MAX_RATIO, LAUNCHPAD_INSPECTOR_OUTER_W, LAUNCHPAD_INSPECTOR_PL,
    LAUNCHPAD_INSPECTOR_PR, LAUNCHPAD_STAGE_MAX_W, LAUNCHPAD_STAGE_PAD_X,
    render_launchpad_review_banner, render_launchpad_section,
};
use self::header::{render_category_ribbon, render_launchpad_top_bar, render_search_capsule};
use crate::{
    grid_view::{GridSection, GridSidebarEntry},
    i18n::{format_footer_status, strings},
    launcher::{GridCategoryFilter, SlingLauncher},
    model::{FilterTab, UiItem},
    theme::{Palette, s},
    widgets::footer_hint,
};

pub(crate) enum LaunchpadSpotlight {
    /// Fixed-height bounded scroll body (Everything file search uses internal `file-results-scroll`).
    BoundedList(AnyElement),
    /// Content-sized Spotlight card(s) (Calc or Custom Providers) that scroll vertically past max height.
    AutoFlow(AnyElement),
}

pub(crate) struct LaunchpadViewProps<'a> {
    pub search_input: &'a Entity<InputState>,
    pub query: &'a str,
    pub items: &'a [UiItem],
    pub sidebar: Vec<GridSidebarEntry>,
    pub sections: Vec<GridSection>,
    pub active_source_filter: FilterTab,
    pub tab_counts: [(FilterTab, usize); 4],
    pub active_cat_filter: &'a GridCategoryFilter,
    pub review_count: usize,
    pub total_matched: usize,
    pub ai_enabled: bool,
    pub ai_running: bool,
    pub show_inspector: bool,
    pub settings_open: bool,
    pub dark_mode: bool,
    pub selected_idx: usize,
    pub is_scanning: bool,
    pub mode_tag: &'static str,
    pub scan_ms: u64,
    pub status_toast: Option<(SharedString, bool)>,
    pub staged_update_version: Option<String>,
    pub scroll_handle: &'a ScrollHandle,
    pub spotlight_panel: Option<LaunchpadSpotlight>,
    pub inspector_panel: Option<AnyElement>,
    pub lang: UiLanguage,
}

/// Edge-to-edge macOS Launchpad × Linear glass gallery covering the active monitor.
pub(crate) fn render_launchpad_view(
    props: LaunchpadViewProps<'_>,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(props.lang);
    let in_review = *props.active_cat_filter == GridCategoryFilter::NeedsReview;
    let has_spotlight = props.spotlight_panel.is_some();

    let floating_shadow = BoxShadow {
        color: if p.is_dark {
            rgba(0x00000064).into()
        } else {
            rgba(0x0F172A22).into()
        },
        offset: point(px(0.0), px(16.0)),
        blur_radius: px(40.0),
        spread_radius: px(0.0),
        inset: false,
    };

    v_flex()
        .id("launchpad-canvas")
        .test_support()
        .size_full()
        .items_center()
        .bg(p.top_sheen())
        .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
            if event.button == MouseButton::Left && !this.has_open_overlay() {
                this.dismiss_or_quit(cx);
                cx.stop_propagation();
            }
        }))
        .child(render_launchpad_top_bar(
            props.active_source_filter,
            props.tab_counts,
            props.show_inspector,
            props.settings_open,
            props.dark_mode,
            props.lang,
            p,
            cx,
        ))
        .child(
            v_flex()
                .flex_none()
                .w_full()
                .items_center()
                .pt(s(4.0))
                .pb(s(14.0))
                .gap(s(14.0))
                .child(render_search_capsule(
                    props.search_input,
                    props.query,
                    props.total_matched,
                    p,
                    cx,
                ))
                .when(!has_spotlight, |this| {
                    this.child(render_category_ribbon(
                        props.sidebar,
                        props.active_cat_filter,
                        p,
                        cx,
                    ))
                }),
        )
        .when_some(props.spotlight_panel, |this, spotlight| {
            let (is_bounded, panel) = match spotlight {
                LaunchpadSpotlight::BoundedList(el) => (true, el),
                LaunchpadSpotlight::AutoFlow(el) => (false, el),
            };
            this.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(s(6.0))
                    .pb(s(16.0))
                    .px(s(24.0))
                    .child(
                        v_flex()
                            .id("launchpad-spotlight-panel")
                            .test_support()
                            .w(s(740.0))
                            .max_w(relative(0.90))
                            .when(is_bounded, |box_el| {
                                box_el.h(s(460.0)).max_h(relative(0.88)).overflow_hidden()
                            })
                            .when(!is_bounded, |box_el| {
                                box_el.max_h(relative(0.88)).overflow_y_scroll()
                            })
                            .rounded(s(15.0))
                            .bg(p.popover_bg)
                            .border_1()
                            .border_color(p.popover_border)
                            .shadow(vec![floating_shadow.clone()])
                            .p(s(10.0))
                            .gap(s(6.0))
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(panel),
                    ),
            )
        })
        .when(!has_spotlight, |this| {
            this.child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .max_w(s(LAUNCHPAD_STAGE_MAX_W))
                            .h_full()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                v_flex()
                                    .id("grid-scroll")
                                    .test_support()
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(props.scroll_handle)
                                    .px(s(LAUNCHPAD_STAGE_PAD_X))
                                    .pt(s(4.0))
                                    .pb(s(28.0))
                                    .gap(s(22.0))
                                    .when(in_review && props.review_count > 0, |body| {
                                        body.child(render_launchpad_review_banner(
                                            props.review_count,
                                            props.ai_enabled,
                                            props.ai_running,
                                            props.lang,
                                            p,
                                            cx,
                                        ))
                                    })
                                    .when(props.sections.is_empty(), |body| {
                                        body.child(render_launchpad_empty(t, p))
                                    })
                                    .children(props.sections.into_iter().enumerate().map(
                                        |(sec_ix, (title, cards))| {
                                            render_launchpad_section(
                                                props.items,
                                                sec_ix,
                                                title,
                                                cards,
                                                props.selected_idx,
                                                p,
                                                cx,
                                            )
                                        },
                                    )),
                            )
                            .child(Scrollbar::vertical(props.scroll_handle)),
                    )
                    .when_some(props.inspector_panel, |row, insp| {
                        row.child(
                            div()
                                .id("launchpad-inspector-drawer")
                                .test_support()
                                .flex_none()
                                .w(s(LAUNCHPAD_INSPECTOR_OUTER_W))
                                .max_w(relative(LAUNCHPAD_INSPECTOR_MAX_RATIO))
                                .h_full()
                                .py(s(8.0))
                                .pl(s(LAUNCHPAD_INSPECTOR_PL))
                                .pr(s(LAUNCHPAD_INSPECTOR_PR))
                                .on_any_mouse_down(|_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    div()
                                        .id("launchpad-inspector-card")
                                        .test_support()
                                        .size_full()
                                        .rounded(s(14.0))
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(p.popover_border)
                                        .bg(p.popover_bg)
                                        .shadow(vec![floating_shadow])
                                        .child(insp),
                                ),
                        )
                    }),
            )
        })
        .child(render_launchpad_footer(
            props.is_scanning,
            props.mode_tag,
            props.scan_ms,
            props.total_matched,
            props.status_toast,
            props.staged_update_version,
            props.lang,
            p,
            cx,
        ))
}

fn render_launchpad_empty(
    t: &'static crate::i18n::Strings,
    p: &Palette,
) -> impl IntoElement + use<> {
    v_flex()
        .py(s(88.0))
        .items_center()
        .gap(s(10.0))
        .child(
            Icon::new(IconName::LayoutGrid)
                .size(s(32.0))
                .text_color(p.text_faint),
        )
        .child(
            div()
                .text_size(s(14.0))
                .font_medium()
                .text_color(p.text_secondary)
                .child(t.grid_empty_title),
        )
        .child(
            div()
                .text_size(s(11.5))
                .text_color(p.text_muted)
                .child(t.launchpad_empty_hint),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_launchpad_footer(
    is_scanning: bool,
    mode_tag: &'static str,
    scan_ms: u64,
    total_matched: usize,
    status_toast: Option<(SharedString, bool)>,
    staged_update_version: Option<String>,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let status = format_footer_status(is_scanning, mode_tag, scan_ms, total_matched, lang);
    let dock_bg = p.lp_dock_bg;

    h_flex()
        .id("launchpad-footer")
        .test_support()
        .flex_none()
        .w_full()
        .px(s(28.0))
        .pb(s(16.0))
        .pt(s(4.0))
        .justify_center()
        .on_any_mouse_down(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            h_flex()
                .max_w(s(LAUNCHPAD_STAGE_MAX_W))
                .w_full()
                .h(s(34.0))
                .overflow_hidden()
                .px(s(14.0))
                .rounded(s(10.0))
                .bg(dock_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .justify_between()
                .gap(s(12.0))
                .child(match (status_toast, staged_update_version) {
                    (Some((msg, is_ok)), _) => h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(s(6.0))
                        .child(
                            Icon::new(if is_ok {
                                IconName::Check
                            } else {
                                IconName::Sparkles
                            })
                            .size(s(12.0))
                            .text_color(if is_ok {
                                p.success
                            } else {
                                p.accent_text
                            }),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(s(10.5))
                                .text_color(if is_ok { p.success } else { p.text_secondary })
                                .child(msg),
                        )
                        .into_any_element(),
                    (None, Some(ver)) => {
                        let ready_label = match lang {
                            UiLanguage::ZhCn => {
                                format!("新版本 v{ver} 已就绪 · 点击退出并安装")
                            }
                            UiLanguage::EnUs => format!("v{ver} ready · Click to install"),
                        };
                        h_flex()
                            .id("footer-update-ready-pill")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(s(6.0))
                            .px(s(8.0))
                            .py(s(2.0))
                            .rounded(s(6.0))
                            .bg(p.accent_soft)
                            .border_1()
                            .border_color(p.accent_border)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings_at_about(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::Sparkles)
                                    .size(s(11.5))
                                    .text_color(p.accent_text),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(s(10.5))
                                    .text_color(p.accent_text)
                                    .child(ready_label),
                            )
                            .into_any_element()
                    }
                    (None, None) => h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(s(6.0))
                        .child(
                            Icon::new(IconName::Rocket)
                                .size(s(12.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .child(status),
                        )
                        .into_any_element(),
                })
                .child(
                    h_flex()
                        .flex_none()
                        .min_w_0()
                        .overflow_hidden()
                        .items_center()
                        .gap(s(12.0))
                        .child(footer_hint("↑↓←→", t.footer_select, p))
                        .child(footer_hint("Tab", t.footer_filter, p))
                        .child(footer_hint("↵", t.footer_launch, p))
                        .child(footer_hint("F11", t.footer_floating, p))
                        .child(footer_hint("Ctrl+K", t.footer_more_actions, p))
                        .child(footer_hint("Esc", t.footer_close, p)),
                ),
        )
}

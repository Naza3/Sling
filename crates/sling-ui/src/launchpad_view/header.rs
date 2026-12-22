use gpui_kit::{
    App, BoxShadow, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputState},
    },
    div, point,
    prelude::FluentBuilder as _,
    px, relative, rgba,
};
use sling_core::UiLanguage;

use crate::{
    grid_view::GridSidebarEntry,
    launcher::{GridCategoryFilter, SlingLauncher},
    model::FilterTab,
    theme::{Palette, s},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_launchpad_top_bar(
    active_filter: FilterTab,
    tab_counts: [(FilterTab, usize); 4],
    show_inspector: bool,
    settings_open: bool,
    dark_mode: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let dock_bg = p.lp_dock_bg;
    let hover_bg = p.pill_hover_bg;

    h_flex()
        .w_full()
        .flex_none()
        .overflow_hidden()
        .px(s(28.0))
        .pt(s(20.0))
        .pb(s(4.0))
        .items_center()
        .justify_between()
        .gap(s(12.0))
        .child(
            h_flex()
                .id("launchpad-source-dock")
                .test_support()
                .flex_none()
                .p(s(3.0))
                .gap(s(3.0))
                .rounded(s(10.0))
                .bg(dock_bg)
                .border_1()
                .border_color(p.card_border)
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .children(tab_counts.into_iter().map(|(tab, count)| {
                    let active = active_filter == tab;
                    h_flex()
                        .id(("lp-tab", tab as usize))
                        .test_support()
                        .h(s(25.0))
                        .px(s(9.0))
                        .rounded(s(7.0))
                        .items_center()
                        .gap(s(5.0))
                        .cursor_pointer()
                        .when(active, |this| {
                            this.bg(p.pill_active_bg)
                                .border_1()
                                .border_color(p.pill_active_border)
                        })
                        .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_source_filter(tab, window, cx);
                        }))
                        .child(
                            div()
                                .text_size(s(11.0))
                                .font_medium()
                                .text_color(if active { p.text_primary } else { p.text_muted })
                                .child(tab.label(lang)),
                        )
                        .child(
                            div()
                                .text_size(s(9.5))
                                .text_color(if active { p.accent_text } else { p.text_faint })
                                .child(count.to_string()),
                        )
                })),
        )
        .child(
            h_flex()
                .id("launchpad-utility-dock")
                .test_support()
                .flex_none()
                .p(s(3.0))
                .gap(s(3.0))
                .rounded(s(10.0))
                .bg(dock_bg)
                .border_1()
                .border_color(p.card_border)
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(utility_btn(
                    "btn-fullscreen",
                    IconName::Minimize2,
                    true,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.toggle_fullscreen(window, cx);
                    }),
                ))
                .child(utility_btn(
                    "btn-inspector",
                    IconName::PanelRight,
                    show_inspector,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.toggle_inspector(cx);
                        this.focus_search_input(window, cx);
                    }),
                ))
                .child(utility_btn(
                    "btn-settings",
                    IconName::Settings,
                    settings_open,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.open_settings(window, cx);
                    }),
                ))
                .child(utility_btn(
                    "btn-theme",
                    if dark_mode {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    },
                    false,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.toggle_theme(window, cx);
                    }),
                ))
                .child(utility_btn(
                    "btn-close",
                    IconName::X,
                    false,
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.dismiss_or_quit(cx);
                    }),
                )),
        )
}

pub(super) fn render_search_capsule(
    search_input: &Entity<InputState>,
    query: &str,
    total_matched: usize,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let capsule_bg = p.lp_capsule_bg;
    let shadow = BoxShadow {
        color: if p.is_dark {
            rgba(0x00000052).into()
        } else {
            rgba(0x0F172A1E).into()
        },
        offset: point(px(0.0), px(12.0)),
        blur_radius: px(32.0),
        spread_radius: px(0.0),
        inset: false,
    };

    h_flex()
        .id("launchpad-search-capsule")
        .test_support()
        .flex_none()
        .w(s(540.0))
        .max_w(relative(0.86))
        .h(s(48.0))
        .px(s(14.0))
        .gap(s(10.0))
        .items_center()
        .rounded(s(15.0))
        .bg(capsule_bg)
        .border_1()
        .border_color(p.popover_border)
        .shadow(vec![shadow])
        .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            if event.button != MouseButton::Left || !this.is_search_input_focused(window, cx) {
                this.focus_search_input(window, cx);
                window.prevent_default();
            }
        }))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(s(28.0))
                .rounded(s(8.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .child(
                    Icon::new(if query.trim().is_empty() {
                        IconName::Command
                    } else {
                        IconName::Search
                    })
                    .size(s(14.5))
                    .text_color(p.accent_text),
                ),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(search_input)
                    .id("search-input")
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .cleanable(true)
                    .large()
                    .p_0(),
            ),
        )
        .when(!query.trim().is_empty(), |this| {
            this.child(
                div()
                    .flex_none()
                    .px(s(8.0))
                    .py(s(2.0))
                    .rounded_full()
                    .bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
                    .text_size(s(10.0))
                    .font_medium()
                    .text_color(p.accent_text)
                    .child(total_matched.to_string()),
            )
        })
}

pub(super) fn render_category_ribbon(
    sidebar: Vec<GridSidebarEntry>,
    active_filter: &GridCategoryFilter,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    let inactive_bg = p.lp_dock_bg;

    h_flex()
        .id("launchpad-category-dock")
        .test_support()
        .flex_none()
        .flex_wrap()
        .justify_center()
        .max_w(s(1140.0))
        .px(s(24.0))
        .gap(s(6.0))
        .on_any_mouse_down(|_, _, cx| {
            cx.stop_propagation();
        })
        .children(sidebar.into_iter().enumerate().map(|(ix, entry)| {
            let active = entry.filter == *active_filter;
            let filter_clone = entry.filter.clone();
            let is_empty = entry.count == 0 && !active;

            h_flex()
                .id(("grid-nav", ix))
                .test_support()
                .px(s(11.0))
                .py(s(4.5))
                .rounded(s(9.0))
                .items_center()
                .gap(s(5.5))
                .cursor_pointer()
                .border_1()
                .bg(if active { p.accent_soft } else { inactive_bg })
                .border_color(if active {
                    p.accent_border
                } else {
                    p.card_border
                })
                .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_grid_category_filter(filter_clone.clone(), cx);
                    this.focus_search_input(window, cx);
                }))
                .when(entry.accent_dot, |this| {
                    this.child(div().size(s(5.5)).rounded_full().flex_none().bg(p.accent))
                })
                .child(
                    div()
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
                )
                .child(
                    div()
                        .text_size(s(9.5))
                        .text_color(if active { p.accent_text } else { p.text_faint })
                        .child(entry.count.to_string()),
                )
        }))
}

fn utility_btn(
    id: &'static str,
    icon: IconName,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
        .flex()
        .items_center()
        .justify_center()
        .size(s(26.0))
        .rounded(s(7.0))
        .cursor_pointer()
        .when(active, |this| {
            this.bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
        })
        .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
        .on_click(on_click)
        .child(Icon::new(icon).size(s(13.5)).text_color(if active {
            p.accent_text
        } else {
            p.text_muted
        }))
}

use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, WindowControlArea,
    assets::IconName,
    component::{Icon, Sizable as _, h_flex, input::Input},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::ViewMode;

use super::SlingLauncher;
use crate::{
    i18n::{format_footer_status, strings},
    model::FilterTab,
    theme::{Palette, s},
    widgets::{footer_hint, kbd_cap},
};

impl SlingLauncher {
    pub(super) fn render_header(
        &self,
        query: &str,
        compact_collapsed: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .id("drag-header")
            .test_support()
            .h(s(56.0))
            .w_full()
            .flex_none()
            .px(s(16.0))
            .gap(s(10.0))
            .items_center()
            .bg(p.top_sheen())
            .window_control_area(WindowControlArea::Drag)
            .when(!compact_collapsed, |this| {
                this.border_b_1().border_color(p.divider)
            })
            .child(
                div()
                    .id("drag-header-icon")
                    .test_support()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(s(26.0))
                    .rounded(s(7.0))
                    .bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
                    .child(
                        Icon::new(if query.is_empty() {
                            IconName::Command
                        } else {
                            IconName::Search
                        })
                        .size(s(14.0))
                        .text_color(p.accent_text),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        // Stop propagation so `WindowControlArea::Drag` never drags from the text box,
                        // and keep inner text input focused on right/middle clicks (avoiding BaseInput's
                        // outer `frame_focus_handle` stealing focus with no `EntityInputHandler`).
                        cx.stop_propagation();
                        if event.button != MouseButton::Left
                            || !this.is_search_input_focused(window, cx)
                        {
                            this.focus_search_input(window, cx);
                            window.prevent_default();
                        }
                    }))
                    .child(
                        Input::new(&self.search_input)
                            .id("search-input")
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .cleanable(true)
                            .large()
                            .p_0(),
                    ),
            )
            .when(compact_collapsed, |this| {
                this.when_some(self.status_toast.clone(), |bar, (msg, is_ok)| {
                    bar.child(
                        h_flex()
                            .id("compact-inline-toast")
                            .test_support()
                            .flex_none()
                            .max_w(s(200.0))
                            .items_center()
                            .gap(s(4.0))
                            .px(s(7.0))
                            .py(s(2.5))
                            .rounded(s(6.0))
                            .bg(if is_ok { p.success_bg } else { p.accent_soft })
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Icon::new(if is_ok {
                                    IconName::Check
                                } else {
                                    IconName::Sparkles
                                })
                                .size(s(11.5))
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
                            ),
                    )
                })
            })
            .child(
                h_flex()
                    .items_center()
                    .gap(s(4.0))
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(self.icon_btn(
                        "btn-grid",
                        if self.view_mode == ViewMode::CategoryGrid {
                            IconName::List
                        } else {
                            IconName::LayoutGrid
                        },
                        self.view_mode == ViewMode::CategoryGrid,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_view_mode(window, cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-settings",
                        IconName::Settings,
                        self.settings_modal.is_some(),
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        }),
                    ))
                    .when(!compact_collapsed, |bar| {
                        bar.child(self.icon_btn(
                            "btn-inspector",
                            IconName::PanelRight,
                            self.show_inspector,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_inspector(cx);
                            }),
                        ))
                    })
                    .child(self.icon_btn(
                        "btn-theme",
                        if self.dark_mode {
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
                    .child(self.icon_btn(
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

    pub(super) fn render_filter_bar(
        &self,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .h(s(38.0))
            .w_full()
            .flex_none()
            .px(s(14.0))
            .gap(s(8.0))
            .items_center()
            .justify_between()
            .bg(p.sub_bar_bg)
            .border_b_1()
            .border_color(p.divider)
            .child(h_flex().flex_none().items_center().gap(s(4.0)).children(
                FilterTab::ALL.into_iter().map(|tab| {
                    let active = self.filter == tab;
                    let count = self.count_for(tab);
                    let hover_bg = p.pill_hover_bg;
                    h_flex()
                        .id(("tab", tab as usize))
                        .h(s(24.0))
                        .px(s(9.0))
                        .rounded(s(6.0))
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
                            this.filter = tab;
                            this.selected_idx = 0;
                            this.scroll_handle.scroll_to_item(0);
                            this.reset_inspector_scroll();
                            this.sync_window_size(window, cx);
                            this.focus_search_input(window, cx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(s(11.5))
                                .text_color(if active { p.text_primary } else { p.text_muted })
                                .child(tab.label(self.lang)),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(if active { p.accent_text } else { p.text_faint })
                                .child(count.to_string()),
                        )
                }),
            ))
            .child(
                h_flex()
                    .id("portable-summary-trigger")
                    .min_w_0()
                    .items_center()
                    .gap(s(5.0))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings_at_roots(window, cx);
                    }))
                    .child(
                        div()
                            .flex_none()
                            .child(Icon::new(IconName::Usb).size(s(11.5)).text_color(p.success)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(s(10.5))
                            .text_color(p.text_muted)
                            .child(self.portable_root_label.clone()),
                    ),
            )
    }

    pub(super) fn render_footer(
        &self,
        mode_tag: &str,
        scan_ms: u64,
        total_matched: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let footer_status = format_footer_status(
            self.is_scanning,
            mode_tag,
            scan_ms,
            total_matched,
            self.lang,
        );

        h_flex()
            .h(s(38.0))
            .w_full()
            .flex_none()
            .px(s(14.0))
            .items_center()
            .justify_between()
            .bg(p.footer_bg)
            .border_t_1()
            .border_color(p.divider)
            .child(match &self.status_toast {
                Some((msg, is_ok)) => h_flex()
                    .items_center()
                    .gap(s(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(s(12.0))
                    .px(s(7.0))
                    .py(s(2.5))
                    .rounded(s(6.0))
                    .when(*is_ok, |this| this.bg(p.success_bg))
                    .when(!*is_ok, |this| this.bg(p.accent_soft))
                    .child(
                        Icon::new(if *is_ok {
                            IconName::Check
                        } else {
                            IconName::Sparkles
                        })
                        .size(s(12.5))
                        .text_color(if *is_ok {
                            p.success
                        } else {
                            p.accent_text
                        }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(s(11.0))
                            .text_color(if *is_ok { p.success } else { p.text_secondary })
                            .child(msg.clone()),
                    ),
                None => h_flex()
                    .items_center()
                    .gap(s(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(s(12.0))
                    .child(
                        Icon::new(IconName::Rocket)
                            .size(s(12.5))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(s(11.0))
                            .text_color(p.text_muted)
                            .child(footer_status),
                    ),
            })
            .child(
                h_flex()
                    .items_center()
                    .gap(s(10.0))
                    .flex_none()
                    .child(footer_hint("↑↓", t.footer_select, p))
                    .child(footer_hint("Tab", t.footer_filter, p))
                    .child(footer_hint(
                        "Ctrl+G",
                        if self.view_mode == ViewMode::CategoryGrid {
                            t.footer_list
                        } else {
                            t.footer_grid
                        },
                        p,
                    ))
                    .child(footer_hint("↵", t.footer_launch, p))
                    .child(
                        h_flex()
                            .id("footer-actions-btn")
                            .test_support()
                            .items_center()
                            .gap(s(5.0))
                            .px(s(7.0))
                            .py(s(3.0))
                            .rounded(s(6.0))
                            .cursor_pointer()
                            .when(self.show_actions, |this| this.bg(p.accent_soft))
                            .hover(move |st| st.bg(p.pill_hover_bg))
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_actions = !this.show_actions;
                                this.actions_anchor = None;
                                this.action_idx = 0;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(s(11.0))
                                    .text_color(if self.show_actions {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    })
                                    .child(t.footer_more_actions),
                            )
                            .child(kbd_cap("Ctrl+K", p)),
                    ),
            )
    }

    fn icon_btn(
        &self,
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
            .rounded(s(6.0))
            .cursor_pointer()
            .when(active, |this| {
                this.bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
            })
            .when(!active, |this| this.hover(move |st| st.bg(hover_bg)))
            .on_click(on_click)
            .child(Icon::new(icon).size(s(14.0)).text_color(if active {
                p.accent_text
            } else {
                p.text_muted
            }))
    }
}

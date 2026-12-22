use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, WindowControlArea,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::ViewMode;

use super::SlingLauncher;
use crate::{
    i18n::strings,
    model::FilterTab,
    theme::{Palette, s},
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
            .items_center()
            .bg(p.top_sheen())
            .when(!compact_collapsed, |this| {
                this.border_b_1().border_color(p.divider)
            })
            .child(
                // Dedicated native `HTCAPTION` drag handle on the left so `search-input` and
                // header buttons stay true `HTCLIENT` (preserving Win32 `SetCapture`, text
                // drag-selection, and preventing `WM_NCRBUTTONUP` system-menu popups).
                div()
                    .id("drag-header-handle")
                    .test_support()
                    .h_full()
                    .pl(s(16.0))
                    .pr(s(10.0))
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_up(MouseButton::Right, |_, _, cx| {
                        cx.stop_propagation();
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
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        // Keep inner text input focused on right/middle clicks (avoiding BaseInput's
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
                        div().w_full().min_w_0().child(
                            Input::new(&self.search_input)
                                .id("search-input")
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .cleanable(true)
                                .large()
                                .p_0(),
                        ),
                    ),
            )
            .when(compact_collapsed, |this| {
                this.when_some(self.status_toast.clone(), |bar, (msg, is_ok)| {
                    bar.child(
                        h_flex()
                            .id("compact-inline-toast")
                            .test_support()
                            .flex_none()
                            .ml(s(10.0))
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
                    .h_full()
                    .pl(s(10.0))
                    .pr(s(16.0))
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
                        "btn-fullscreen",
                        IconName::Maximize2,
                        self.is_fullscreen,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_fullscreen(window, cx);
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
                            this.reset_list_scroll();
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

    pub(super) fn render_portable_onboarding_banner(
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
}

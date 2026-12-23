use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{SettingsTab, SlingSettingsWindow, update_progress::mini_progress_ring};
use crate::{
    launcher::SidebarAboutBadge,
    theme::{Palette, s},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_sidebar(
    active_tab: SettingsTab,
    cat_count: usize,
    about_badge: SidebarAboutBadge,
    mode_label: &'static str,
    storage_root: &str,
    t: &'static crate::i18n::Strings,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    v_flex()
        .id("settings-sidebar")
        .test_support()
        .w(s(192.0))
        .max_w(px(236.0))
        .flex_none()
        .h_full()
        .bg(p.inspector_bg)
        .border_r_1()
        .border_color(p.divider)
        .p(s(12.0))
        .gap(s(10.0))
        .child(
            h_flex()
                .flex_none()
                .px(s(6.0))
                .py(s(4.0))
                .items_center()
                .gap(s(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(s(26.0))
                        .rounded(s(7.5))
                        .bg(p.accent_soft)
                        .border_1()
                        .border_color(p.accent_border)
                        .child(
                            Icon::new(IconName::Settings)
                                .size(s(14.0))
                                .text_color(p.accent_text),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(13.0))
                        .font_semibold()
                        .text_color(p.text_primary)
                        .child(t.settings_title),
                ),
        )
        .child(
            v_flex()
                .id("settings-sidebar-nav")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(s(3.0))
                .children(SettingsTab::ALL.into_iter().map(|tab| {
                    let active = tab == active_tab;
                    let (label, _) = tab.label_and_desc(t);
                    h_flex()
                        .id(tab.dom_id())
                        .test_support()
                        .flex_none()
                        .w_full()
                        .px(s(9.0))
                        .py(s(6.5))
                        .gap(s(8.0))
                        .items_center()
                        .justify_between()
                        .rounded(s(7.5))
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
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_active_tab(tab, window, cx);
                        }))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(s(7.5))
                                .child(Icon::new(tab.icon()).size(s(13.5)).text_color(if active {
                                    p.accent_text
                                } else {
                                    p.text_muted
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(11.5))
                                        .font_medium()
                                        .text_color(if active {
                                            p.accent_text
                                        } else {
                                            p.text_secondary
                                        })
                                        .child(label),
                                ),
                        )
                        .when(tab == SettingsTab::Categories, |row| {
                            row.child(
                                div()
                                    .flex_none()
                                    .text_size(s(9.5))
                                    .text_color(if active { p.accent_text } else { p.text_faint })
                                    .child(cat_count.to_string()),
                            )
                        })
                        .when(
                            tab == SettingsTab::About && about_badge != SidebarAboutBadge::None,
                            |row| match about_badge {
                                SidebarAboutBadge::None => row,
                                SidebarAboutBadge::Dot => row.child(
                                    div()
                                        .id("settings-tab-about-badge")
                                        .test_support()
                                        .flex_none()
                                        .size(s(6.5))
                                        .rounded_full()
                                        .bg(p.accent),
                                ),
                                SidebarAboutBadge::Ready => row.child(
                                    div()
                                        .id("settings-tab-about-badge")
                                        .test_support()
                                        .flex_none()
                                        .size(s(6.5))
                                        .rounded_full()
                                        .bg(p.success),
                                ),
                                SidebarAboutBadge::Downloading { percent, stalled } => {
                                    row.child(mini_progress_ring(
                                        "settings-tab-about-badge",
                                        percent,
                                        stalled,
                                        if stalled { p.warning } else { p.accent },
                                        14.0,
                                    ))
                                }
                            },
                        )
                })),
        )
        .child(
            v_flex()
                .flex_none()
                .gap(s(8.0))
                .child(div().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    v_flex()
                        .id("settings-storage-card")
                        .test_support()
                        .px(s(7.0))
                        .py(s(6.0))
                        .gap(s(2.0))
                        .rounded(s(7.5))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            div()
                                .truncate()
                                .text_size(s(10.0))
                                .font_medium()
                                .text_color(p.text_secondary)
                                .child(mode_label),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(s(9.0))
                                .text_color(p.text_muted)
                                .child(storage_root.to_string()),
                        ),
                )
                .child(
                    div()
                        .id("settings-close-btn")
                        .test_support()
                        .w_full()
                        .py(s(6.0))
                        .rounded(s(7.5))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.kbd_border)
                        .cursor_pointer()
                        .text_center()
                        .text_size(s(11.0))
                        .font_medium()
                        .text_color(p.text_primary)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_window(window, cx);
                        }))
                        .child(t.settings_done),
                ),
        )
}

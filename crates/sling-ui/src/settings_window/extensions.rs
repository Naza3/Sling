use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{SlingConfig, UiLanguage};

use super::{
    SlingSettingsWindow,
    appearance::{option_chip, section_card, section_heading},
};
use crate::{
    i18n::strings,
    theme::{Palette, s},
};

pub(super) fn render_extensions_section(
    view: &SlingSettingsWindow,
    config: &SlingConfig,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let ev = &config.everything;
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .gap(s(12.0))
        // 1. Everything Instant File Search
        .child(
            section_card(p)
                .child(section_heading(t.ext_everything_heading, p))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(s(8.0))
                        .child(option_chip(
                            SharedString::from("settings-toggle-everything"),
                            if ev.enabled {
                                t.ext_everything_on
                            } else {
                                t.ext_everything_off
                            },
                            ev.enabled,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_everything_enabled(cx);
                            }),
                        ))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(s(6.0))
                                .child(
                                    div()
                                        .text_size(s(10.5))
                                        .text_color(p.text_muted)
                                        .child(t.ext_everything_prefix_label),
                                )
                                .child(
                                    div()
                                        .w(s(70.0))
                                        .px(s(8.0))
                                        .py(s(3.5))
                                        .rounded(s(6.5))
                                        .bg(p.kbd_bg)
                                        .border_1()
                                        .border_color(p.card_border)
                                        .child(
                                            Input::new(&view.everything_prefix_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .focus_bordered(false)
                                                .small()
                                                .p_0(),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("settings-save-ev-prefix")
                                        .test_support()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .px(s(9.5))
                                        .py(s(4.0))
                                        .rounded(s(6.5))
                                        .bg(p.accent_soft)
                                        .border_1()
                                        .border_color(p.accent_border)
                                        .cursor_pointer()
                                        .text_size(s(10.5))
                                        .text_color(p.accent_text)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.save_everything_prefix(window, cx);
                                        }))
                                        .child(t.ext_everything_save_prefix),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .line_height(s(14.5))
                        .text_color(p.text_muted)
                        .child(t.ext_everything_hint),
                ),
        )
        // 2. Web Search Shortcuts & Direct URLs
        .child(
            section_card(p)
                .child(section_heading(t.ext_web_heading, p))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(s(6.0))
                        .child(option_chip(
                            SharedString::from("settings-toggle-web-shortcuts"),
                            if config.web_shortcuts_enabled {
                                t.ext_web_on
                            } else {
                                t.ext_web_off
                            },
                            config.web_shortcuts_enabled,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_web_shortcuts_enabled(cx);
                            }),
                        ))
                        .child(
                            div()
                                .id("settings-reset-web-shortcuts")
                                .test_support()
                                .flex_none()
                                .whitespace_nowrap()
                                .px(s(9.0))
                                .py(s(3.5))
                                .rounded(s(6.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .cursor_pointer()
                                .text_size(s(10.0))
                                .text_color(p.text_secondary)
                                .hover(move |st| st.bg(hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.reset_web_shortcuts_defaults(cx);
                                }))
                                .child(t.ext_web_reset),
                        ),
                )
                .when(config.web_shortcuts.is_empty(), |this| {
                    this.child(
                        div()
                            .px(s(10.0))
                            .py(s(8.0))
                            .rounded(s(7.0))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .text_size(s(10.5))
                            .text_color(p.text_muted)
                            .child(t.ext_web_empty),
                    )
                })
                .children(config.web_shortcuts.iter().enumerate().map(|(ix, sc)| {
                    let kw_toggle = sc.keyword.clone();
                    let kw_del = sc.keyword.clone();
                    let enabled = sc.enabled;
                    h_flex()
                        .id(SharedString::from(format!("web-sc-{ix}-{}", sc.keyword)))
                        .px(s(9.5))
                        .py(s(6.0))
                        .rounded(s(7.5))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .items_center()
                        .justify_between()
                        .gap(s(8.0))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(s(8.0))
                                .child(
                                    div()
                                        .flex_none()
                                        .px(s(6.5))
                                        .py(s(2.0))
                                        .rounded(s(5.0))
                                        .bg(if enabled { p.accent_soft } else { p.card_bg })
                                        .border_1()
                                        .border_color(if enabled {
                                            p.accent_border
                                        } else {
                                            p.kbd_border
                                        })
                                        .text_size(s(10.0))
                                        .font_semibold()
                                        .text_color(if enabled {
                                            p.accent_text
                                        } else {
                                            p.text_muted
                                        })
                                        .child(sc.keyword.clone()),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(s(11.0))
                                                .font_medium()
                                                .text_color(if enabled {
                                                    p.text_primary
                                                } else {
                                                    p.text_muted
                                                })
                                                .child(sc.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(s(9.5))
                                                .text_color(p.text_muted)
                                                .child(sc.url_template.clone()),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_none()
                                .gap(s(4.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "tog-web-{ix}-{}",
                                            sc.keyword
                                        )))
                                        .px(s(7.0))
                                        .py(s(2.5))
                                        .rounded(s(5.0))
                                        .bg(p.card_bg)
                                        .border_1()
                                        .border_color(p.kbd_border)
                                        .cursor_pointer()
                                        .text_size(s(9.5))
                                        .text_color(p.text_secondary)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_web_shortcut_by_keyword(&kw_toggle, cx);
                                        }))
                                        .child(if enabled {
                                            t.roots_disable
                                        } else {
                                            t.roots_enable
                                        }),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "del-web-{ix}-{}",
                                            sc.keyword
                                        )))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(s(22.0))
                                        .rounded(s(5.0))
                                        .cursor_pointer()
                                        .hover(|st| st.bg(p.row_hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_web_shortcut_by_keyword(&kw_del, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Trash)
                                                .size(s(12.0))
                                                .text_color(p.danger),
                                        ),
                                ),
                        )
                }))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(s(6.0))
                        .items_center()
                        .child(
                            div()
                                .id("ext-web-kw-box")
                                .test_support()
                                .w(s(76.0))
                                .flex_none()
                                .px(s(7.5))
                                .py(s(4.0))
                                .rounded(s(7.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    Input::new(&view.web_keyword_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .small()
                                        .p_0(),
                                ),
                        )
                        .child(
                            div()
                                .id("ext-web-name-box")
                                .test_support()
                                .w(s(96.0))
                                .flex_none()
                                .px(s(7.5))
                                .py(s(4.0))
                                .rounded(s(7.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    Input::new(&view.web_name_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .small()
                                        .p_0(),
                                ),
                        )
                        .child(
                            div()
                                .id("ext-web-url-box")
                                .test_support()
                                .flex_1()
                                .min_w(s(140.0))
                                .px(s(7.5))
                                .py(s(4.0))
                                .rounded(s(7.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    Input::new(&view.web_url_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .small()
                                        .p_0(),
                                ),
                        )
                        .child(
                            h_flex()
                                .id("settings-add-web-shortcut")
                                .test_support()
                                .flex_none()
                                .whitespace_nowrap()
                                .h(s(30.0))
                                .px(s(10.0))
                                .gap(s(4.0))
                                .items_center()
                                .rounded(s(7.0))
                                .bg(p.accent_soft)
                                .border_1()
                                .border_color(p.accent_border)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_web_shortcut_from_settings(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Plus)
                                        .size(s(12.0))
                                        .text_color(p.accent_text),
                                )
                                .child(
                                    div()
                                        .text_size(s(10.5))
                                        .text_color(p.accent_text)
                                        .child(t.ext_web_add),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .line_height(s(14.5))
                        .text_color(p.text_muted)
                        .child(t.ext_web_hint),
                ),
        )
}

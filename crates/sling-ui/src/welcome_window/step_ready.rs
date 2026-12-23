use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div, rgba,
};
use sling_core::{BackdropStyle, UiLanguage};

use super::{SlingWelcomeWindow, WelcomeRenderSnapshot};
use crate::{
    i18n::Strings,
    theme::{Palette, s},
    widgets::{app_squircle, kbd_cap},
};

pub(super) fn render_step_ready(
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    let look_val = format!(
        "{} · {}",
        if snap.dark_mode {
            t.settings_theme_dark
        } else {
            t.settings_theme_light
        },
        if snap.backdrop == BackdropStyle::Solid {
            snap.backdrop.label(snap.lang).to_string()
        } else {
            format!(
                "{} {}%",
                snap.backdrop.label(snap.lang),
                snap.window_opacity_percent
            )
        }
    );
    let index_val = match snap.lang {
        UiLanguage::ZhCn => format!(
            "{} 款应用 · {} 个便携目录",
            snap.indexed_app_count,
            snap.portable_roots.len()
        ),
        UiLanguage::EnUs => format!(
            "{} apps · {} portable roots",
            snap.indexed_app_count,
            snap.portable_roots.len()
        ),
    };

    v_flex()
        .id("welcome-step-ready")
        .test_support()
        .w_full()
        .py(s(6.0))
        .items_center()
        .gap(s(15.0))
        // Celebratory badge + headline
        .child(
            v_flex()
                .items_center()
                .gap(s(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(s(64.0))
                        .rounded(s(19.0))
                        .bg(p.success_bg)
                        .border_1()
                        .border_color(rgba(0x10B98155))
                        .child(app_squircle(
                            IconName::Check,
                            (0x10B981FF, 0x059669FF),
                            s(46.0),
                            s(23.0),
                            s(13.0),
                        )),
                )
                .child(
                    div()
                        .text_size(s(22.0))
                        .font_bold()
                        .text_color(p.text_primary)
                        .child(t.welcome_ready_title),
                )
                .child(
                    div()
                        .text_size(s(11.8))
                        .text_color(p.text_secondary)
                        .child(t.welcome_ready_subtitle),
                ),
        )
        // 4-Chip Live Configuration Receipt
        .child(
            h_flex()
                .w_full()
                .gap(s(9.0))
                .child(receipt_chip(
                    IconName::KeyRound,
                    t.welcome_receipt_hotkey,
                    snap.current_hotkey.clone(),
                    p,
                ))
                .child(receipt_chip(
                    IconName::LayoutGrid,
                    t.welcome_receipt_layout,
                    snap.layout_mode.label(snap.lang).to_string(),
                    p,
                ))
                .child(receipt_chip(
                    IconName::Palette,
                    t.welcome_receipt_look,
                    look_val,
                    p,
                ))
                .child(receipt_chip(
                    IconName::Sparkles,
                    t.welcome_receipt_index,
                    index_val,
                    p,
                )),
        )
        // 2x2 Muscle-Memory Shortcut Cheat Sheet
        .child(
            v_flex()
                .w_full()
                .p(s(13.0))
                .gap(s(9.0))
                .rounded(s(11.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    h_flex()
                        .w_full()
                        .gap(s(16.0))
                        .child(shortcut_row(&snap.current_hotkey, t.welcome_tip_toggle, p))
                        .child(shortcut_row("Ctrl+G / F11", t.welcome_tip_views, p)),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(s(16.0))
                        .child(shortcut_row("Ctrl+K", t.welcome_tip_actions, p))
                        .child(shortcut_row("Ctrl+,", t.welcome_tip_settings, p)),
                ),
        )
        // Secondary subtle link to jump straight into Full Settings
        .child(
            h_flex()
                .id("welcome-open-full-settings")
                .test_support()
                .px(s(12.0))
                .py(s(5.0))
                .gap(s(5.5))
                .items_center()
                .rounded(s(7.0))
                .cursor_pointer()
                .hover(move |st| st.bg(hover_bg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.complete_and_open_settings(window, cx);
                }))
                .child(
                    Icon::new(IconName::Settings)
                        .size(s(12.0))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .text_size(s(10.8))
                        .font_medium()
                        .text_color(p.accent_text)
                        .child(t.welcome_open_settings),
                )
                .child(
                    Icon::new(IconName::ArrowRight)
                        .size(s(11.5))
                        .text_color(p.accent_text),
                ),
        )
}

fn receipt_chip(
    icon: IconName,
    label: &'static str,
    value: String,
    p: &Palette,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .p(s(10.0))
        .gap(s(4.5))
        .rounded(s(9.5))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .child(
            h_flex()
                .items_center()
                .gap(s(5.0))
                .child(Icon::new(icon).size(s(11.5)).text_color(p.accent_text))
                .child(
                    div()
                        .truncate()
                        .text_size(s(9.8))
                        .text_color(p.text_muted)
                        .child(label),
                ),
        )
        .child(
            div()
                .truncate()
                .text_size(s(11.2))
                .font_semibold()
                .text_color(p.text_primary)
                .child(value),
        )
}

fn shortcut_row(kbd: &str, desc: &'static str, p: &Palette) -> impl IntoElement {
    h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(s(8.5))
        .child(kbd_cap(kbd, p))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(s(10.8))
                .text_color(p.text_secondary)
                .child(desc),
        )
}

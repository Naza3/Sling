use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    rgba,
};
use sling_core::{LanguagePreference, StorageMode};

use super::{SlingWelcomeWindow, WelcomeRenderSnapshot};
use crate::{
    i18n::{Strings, storage_mode_label},
    theme::{Palette, s},
    widgets::app_squircle,
};

pub(super) fn render_step_welcome(
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let storage_text = storage_mode_label(snap.storage_mode, snap.lang);
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .id("welcome-step-welcome")
        .test_support()
        .w_full()
        .py(s(6.0))
        .items_center()
        .gap(s(16.0))
        // Hero multi-layer luminous squircle emblem
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(s(84.0))
                .rounded(s(24.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .child(app_squircle(
                    IconName::Rocket,
                    (0x6E7BF2FF, 0x3B82F6FF),
                    s(64.0),
                    s(32.0),
                    s(17.0),
                )),
        )
        // Editorial headline + serene subtitle
        .child(
            v_flex()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .text_size(s(24.0))
                        .font_bold()
                        .text_color(p.text_primary)
                        .child(t.welcome_hero_title),
                )
                .child(
                    div()
                        .text_size(s(12.5))
                        .text_color(p.text_secondary)
                        .child(t.welcome_hero_subtitle),
                ),
        )
        // 3 Glass Bento highlight cards
        .child(
            h_flex()
                .w_full()
                .gap(s(12.0))
                .child(feature_bento_card(
                    IconName::Zap,
                    (0xF59E0BFF, 0xEA580CFF),
                    t.welcome_feat_speed_title,
                    t.welcome_feat_speed_desc,
                    p,
                ))
                .child(feature_bento_card(
                    IconName::Usb,
                    (0x10B981FF, 0x059669FF),
                    t.welcome_feat_portable_title,
                    t.welcome_feat_portable_desc,
                    p,
                ))
                .child(feature_bento_card(
                    IconName::Shield,
                    (0x6366F1FF, 0x4F46E5FF),
                    t.welcome_feat_local_title,
                    t.welcome_feat_local_desc,
                    p,
                )),
        )
        // Language selector bar + storage mode badge
        .child(
            h_flex()
                .flex_wrap()
                .w_full()
                .px(s(14.0))
                .py(s(10.0))
                .rounded(s(11.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .justify_between()
                .gap(s(10.0))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(s(8.0))
                        .child(
                            Icon::new(IconName::Globe)
                                .size(s(13.5))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(s(11.0))
                                .font_medium()
                                .text_color(p.text_secondary)
                                .child(t.welcome_lang_label),
                        )
                        .child(h_flex().flex_wrap().gap(s(5.0)).children(
                            LanguagePreference::ALL.into_iter().map(|pref| {
                                let active = snap.language_pref == pref;
                                let id = match pref {
                                    LanguagePreference::Auto => "welcome-lang-auto",
                                    LanguagePreference::ZhCn => "welcome-lang-zh",
                                    LanguagePreference::EnUs => "welcome-lang-en",
                                };
                                div()
                                    .id(SharedString::from(id))
                                    .test_support()
                                    .whitespace_nowrap()
                                    .px(s(9.5))
                                    .py(s(4.0))
                                    .rounded(s(6.5))
                                    .cursor_pointer()
                                    .border_1()
                                    .text_size(s(10.5))
                                    .when(active, |this| {
                                        this.bg(p.accent_soft)
                                            .border_color(p.accent_border)
                                            .text_color(p.accent_text)
                                            .font_medium()
                                    })
                                    .when(!active, |this| {
                                        this.bg(p.kbd_bg)
                                            .border_color(p.card_border)
                                            .text_color(p.text_secondary)
                                            .hover(move |st| st.bg(hover_bg))
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.apply_language_preference(pref, window, cx);
                                    }))
                                    .child(pref.label(snap.lang))
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .id("welcome-storage-badge")
                        .test_support()
                        .flex_none()
                        .max_w_full()
                        .items_center()
                        .gap(s(5.0))
                        .px(s(8.5))
                        .py(s(3.5))
                        .rounded(s(6.5))
                        .bg(if snap.storage_mode == StorageMode::Portable {
                            p.success_bg
                        } else {
                            p.kbd_bg
                        })
                        .border_1()
                        .border_color(if snap.storage_mode == StorageMode::Portable {
                            rgba(0x10B98144).into()
                        } else {
                            p.card_border
                        })
                        .child(div().flex_none().size(s(5.5)).rounded_full().bg(
                            if snap.storage_mode == StorageMode::Portable {
                                p.success
                            } else {
                                p.accent
                            },
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .whitespace_nowrap()
                                .text_size(s(10.0))
                                .text_color(if snap.storage_mode == StorageMode::Portable {
                                    p.success
                                } else {
                                    p.text_muted
                                })
                                .child(storage_text),
                        ),
                ),
        )
}

fn feature_bento_card(
    icon: IconName,
    grad: (u32, u32),
    title: &'static str,
    desc: &'static str,
    p: &Palette,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .p(s(13.0))
        .gap(s(7.0))
        .rounded(s(11.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .child(app_squircle(icon, grad, s(28.0), s(14.0), s(8.0)))
        .child(
            div()
                .text_size(s(12.0))
                .font_semibold()
                .text_color(p.text_primary)
                .child(title),
        )
        .child(
            div()
                .text_size(s(10.2))
                .line_height(s(14.5))
                .text_color(p.text_muted)
                .child(desc),
        )
}

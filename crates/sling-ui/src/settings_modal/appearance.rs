use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, slider::Slider, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{
    BackdropStyle, DoubleTapModifier, LanguagePreference, LauncherLayoutMode, ResidencyMode,
    SlingConfig, UiLanguage,
};

use super::SettingsModalState;
use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, UI_SCALE_PRESETS, s},
};

#[allow(clippy::too_many_arguments)]
pub fn render_appearance_section(
    state: &SettingsModalState,
    layout_mode: LauncherLayoutMode,
    ui_scale_percent: u16,
    font_size_px: u8,
    always_on_top: bool,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    residency_mode: ResidencyMode,
    double_tap_modifier: DoubleTapModifier,
    language_pref: LanguagePreference,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let layout_hint = match layout_mode {
        LauncherLayoutMode::Standard => t.app_layout_standard_hint,
        LauncherLayoutMode::Compact => t.app_layout_compact_hint,
    };
    let residency_hint = match residency_mode {
        ResidencyMode::Tray => t.app_residency_tray_hint,
        ResidencyMode::BackgroundSilent => t.app_residency_silent_hint,
        ResidencyMode::OnDemand => t.app_residency_ondemand_hint,
    };
    let scale_heading = match lang {
        UiLanguage::ZhCn => format!("界面缩放 ({ui_scale_percent}%) · {}", t.app_scale_suffix),
        UiLanguage::EnUs => format!("UI Scale ({ui_scale_percent}%) · {}", t.app_scale_suffix),
    };

    v_flex()
        .gap(s(9.0))
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(t.app_layout_heading, p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    LauncherLayoutMode::ALL.into_iter().map(|mode| {
                        let active = layout_mode == mode;
                        let id = match mode {
                            LauncherLayoutMode::Standard => "layout-standard",
                            LauncherLayoutMode::Compact => "layout-compact",
                        };
                        option_chip(
                            SharedString::from(id),
                            mode.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_layout_mode(mode, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(layout_hint),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(scale_heading, p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    UI_SCALE_PRESETS.iter().copied().map(|pct| {
                        let active = ui_scale_percent == pct;
                        option_chip(
                            SharedString::from(format!("scale-{pct}")),
                            format!("{pct}%"),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_ui_scale_percent(pct, window, cx);
                            }),
                        )
                    }),
                )),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(section_heading(
                            format!("{} ({font_size_px}px · 12–22px)", t.app_font_label),
                            p,
                        ))
                        .when(font_size_px != SlingConfig::DEFAULT_FONT_SIZE_PX, |this| {
                            let hover_bg = p.pill_hover_bg;
                            this.child(
                                div()
                                    .id("font-size-reset")
                                    .test_support()
                                    .px(s(7.0))
                                    .py(s(2.0))
                                    .rounded(s(5.0))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .cursor_pointer()
                                    .text_size(s(10.0))
                                    .text_color(p.text_muted)
                                    .hover(move |st| st.bg(hover_bg))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_font_size_px(
                                            SlingConfig::DEFAULT_FONT_SIZE_PX,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(t.app_font_reset),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("12px"),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&state.font_size_slider)
                                    .accessibility_label(t.app_font_a11y),
                            ),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("22px"),
                        )
                        .child(
                            div()
                                .w(s(40.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(format!("{font_size_px}px")),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(t.app_backdrop_heading, p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    BackdropStyle::ALL.into_iter().map(|style| {
                        let active = backdrop == style;
                        option_chip(
                            SharedString::from(backdrop_dom_id(style)),
                            style.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_backdrop(style, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .pt(s(2.0))
                        .child(
                            div()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .child(t.app_opacity_label),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("10%"),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&state.opacity_slider)
                                    .disabled(backdrop == BackdropStyle::Solid)
                                    .accessibility_label(t.app_opacity_a11y),
                            ),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("100%"),
                        )
                        .child(
                            div()
                                .w(s(38.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(if backdrop == BackdropStyle::Solid {
                                    p.text_muted
                                } else {
                                    p.accent_text
                                })
                                .child(if backdrop == BackdropStyle::Solid {
                                    "100%".to_string()
                                } else {
                                    format!("{window_opacity_percent}%")
                                }),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(t.app_behavior_heading, p))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(s(5.0))
                        .child(option_chip(
                            SharedString::from("settings-toggle-topmost"),
                            if always_on_top {
                                t.app_topmost_on
                            } else {
                                t.app_topmost_off
                            },
                            always_on_top,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_always_on_top(cx);
                            }),
                        ))
                        .children(ResidencyMode::ALL.into_iter().map(|mode| {
                            let active = residency_mode == mode;
                            option_chip(
                                SharedString::from(residency_dom_id(mode)),
                                mode.label(lang),
                                active,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_residency_mode(mode, cx);
                                }),
                            )
                        })),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(residency_hint),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(t.app_double_tap_heading, p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    DoubleTapModifier::ALL.into_iter().map(|opt| {
                        let active = double_tap_modifier == opt;
                        option_chip(
                            SharedString::from(double_tap_dom_id(opt)),
                            opt.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, _, cx| {
                                this.set_double_tap_modifier(opt, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(t.app_double_tap_hint),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(t.app_language_heading, p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    LanguagePreference::ALL.into_iter().map(|pref| {
                        let active = language_pref == pref;
                        option_chip(
                            SharedString::from(language_dom_id(pref)),
                            pref.label(lang),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_language_preference(pref, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(t.app_language_hint),
                ),
        )
}

pub(super) fn section_heading(title: impl Into<SharedString>, p: &Palette) -> impl IntoElement {
    div()
        .text_size(s(11.0))
        .font_semibold()
        .text_color(p.text_secondary)
        .child(title.into())
}

pub(super) fn option_chip(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
        .px(s(8.5))
        .py(s(3.5))
        .rounded(s(6.0))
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
            this.bg(p.card_bg)
                .border_color(p.card_border)
                .text_color(p.text_secondary)
                .hover(move |st| st.bg(hover_bg))
        })
        .on_click(on_click)
        .child(label.into())
}

fn backdrop_dom_id(style: BackdropStyle) -> &'static str {
    match style {
        BackdropStyle::Acrylic => "backdrop-acrylic",
        BackdropStyle::Mica => "backdrop-mica",
        BackdropStyle::MicaAlt => "backdrop-mica-alt",
        BackdropStyle::Blur => "backdrop-blur",
        BackdropStyle::Solid => "backdrop-solid",
    }
}

fn residency_dom_id(mode: ResidencyMode) -> &'static str {
    match mode {
        ResidencyMode::Tray => "residency-tray",
        ResidencyMode::BackgroundSilent => "residency-silent",
        ResidencyMode::OnDemand => "residency-ondemand",
    }
}

fn language_dom_id(pref: LanguagePreference) -> &'static str {
    match pref {
        LanguagePreference::Auto => "lang-auto",
        LanguagePreference::ZhCn => "lang-zh",
        LanguagePreference::EnUs => "lang-en",
    }
}

fn double_tap_dom_id(modifier: DoubleTapModifier) -> &'static str {
    match modifier {
        DoubleTapModifier::Disabled => "double-tap-off",
        DoubleTapModifier::Ctrl => "double-tap-ctrl",
        DoubleTapModifier::Alt => "double-tap-alt",
        DoubleTapModifier::Shift => "double-tap-shift",
    }
}

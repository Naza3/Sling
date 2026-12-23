use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    rgba,
};
use sling_core::{LauncherLayoutMode, ResidencyMode};

use super::{
    SlingWelcomeWindow, WelcomeRenderSnapshot, step_appearance::step_header,
    wireframes::render_mode_wireframe,
};
use crate::{
    i18n::Strings,
    theme::{Palette, s},
};

pub(super) fn render_step_layout(
    view: &SlingWelcomeWindow,
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let recording = view.recording_hotkey;
    let hover_bg = p.pill_hover_bg;
    let recorder_text: SharedString = if recording {
        view.hotkey_hint
            .clone()
            .unwrap_or_else(|| t.settings_hotkey_prompt.into())
    } else {
        snap.current_hotkey.clone().into()
    };

    v_flex()
        .id("welcome-step-layout")
        .test_support()
        .w_full()
        .gap(s(12.0))
        .child(step_header(
            t.welcome_layout_title,
            t.welcome_layout_subtitle,
            p,
        ))
        // 3 Architectural Wireframe Layout Mode Cards
        .child(
            h_flex()
                .w_full()
                .gap(s(11.0))
                .child(layout_wireframe_card(
                    "welcome-layout-standard",
                    LauncherLayoutMode::Standard,
                    snap.layout_mode == LauncherLayoutMode::Standard,
                    LauncherLayoutMode::Standard.label(snap.lang),
                    t.welcome_layout_std_tag,
                    t.welcome_layout_std_desc,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.apply_layout_mode(LauncherLayoutMode::Standard, window, cx);
                    }),
                ))
                .child(layout_wireframe_card(
                    "welcome-layout-compact",
                    LauncherLayoutMode::Compact,
                    snap.layout_mode == LauncherLayoutMode::Compact,
                    LauncherLayoutMode::Compact.label(snap.lang),
                    t.welcome_layout_compact_tag,
                    t.welcome_layout_compact_desc,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.apply_layout_mode(LauncherLayoutMode::Compact, window, cx);
                    }),
                ))
                .child(layout_wireframe_card(
                    "welcome-layout-fullscreen",
                    LauncherLayoutMode::Fullscreen,
                    snap.layout_mode == LauncherLayoutMode::Fullscreen,
                    LauncherLayoutMode::Fullscreen.label(snap.lang),
                    t.welcome_layout_fs_tag,
                    t.welcome_layout_fs_desc,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.apply_layout_mode(LauncherLayoutMode::Fullscreen, window, cx);
                    }),
                )),
        )
        .child(
            h_flex()
                .items_center()
                .gap(s(6.0))
                .child(
                    Icon::new(IconName::Sparkles)
                        .size(s(11.5))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .text_size(s(10.2))
                        .text_color(p.text_muted)
                        .child(t.welcome_layout_f11_note),
                ),
        )
        // Bottom 2-column strip: Global Hotkey Recorder + Residency & Autostart
        .child(
            h_flex()
                .w_full()
                .gap(s(12.0))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .max_w(gpui_kit::relative(0.42))
                        .p(s(11.0))
                        .gap(s(7.0))
                        .rounded(s(10.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap(s(5.5))
                                .child(
                                    Icon::new(IconName::KeyRound)
                                        .size(s(12.0))
                                        .text_color(p.accent_text),
                                )
                                .child(
                                    div()
                                        .text_size(s(11.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(t.settings_hotkey),
                                ),
                        )
                        .child(
                            h_flex()
                                .id("welcome-hotkey-recorder")
                                .test_support()
                                .w_full()
                                .px(s(10.0))
                                .py(s(6.0))
                                .gap(s(6.0))
                                .rounded(s(7.5))
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .bg(if recording { p.accent_soft } else { p.kbd_bg })
                                .border_1()
                                .border_color(if recording { p.accent } else { p.kbd_border })
                                .hover(move |st| {
                                    st.bg(if recording { p.accent_soft } else { hover_bg })
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        this.toggle_hotkey_recording(window, cx);
                                        cx.stop_propagation();
                                    }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(11.5))
                                        .font_semibold()
                                        .text_color(if recording {
                                            p.accent_text
                                        } else {
                                            p.text_primary
                                        })
                                        .child(recorder_text),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(s(9.5))
                                        .text_color(if recording {
                                            p.accent_text
                                        } else {
                                            p.text_faint
                                        })
                                        .child(if recording {
                                            t.settings_hotkey_recording
                                        } else {
                                            t.settings_hotkey_click_to_bind
                                        }),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .p(s(11.0))
                        .gap(s(7.0))
                        .rounded(s(10.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap(s(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(11.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(t.app_behavior_heading),
                                )
                                .child(
                                    div()
                                        .id("welcome-toggle-autostart")
                                        .test_support()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .px(s(8.5))
                                        .py(s(2.5))
                                        .rounded(s(6.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .text_size(s(10.0))
                                        .bg(if snap.autostart_on {
                                            p.success_bg
                                        } else {
                                            p.kbd_bg
                                        })
                                        .border_color(if snap.autostart_on {
                                            p.success
                                        } else {
                                            p.kbd_border
                                        })
                                        .text_color(if snap.autostart_on {
                                            p.success
                                        } else {
                                            p.text_secondary
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_autostart(cx);
                                        }))
                                        .child(if snap.autostart_on {
                                            t.settings_autostart_on
                                        } else {
                                            t.settings_autostart_off
                                        }),
                                ),
                        )
                        .child(h_flex().flex_wrap().gap(s(5.5)).children(
                            ResidencyMode::ALL.into_iter().map(|mode| {
                                let active = snap.residency_mode == mode;
                                let id = match mode {
                                    ResidencyMode::Tray => "welcome-residency-tray",
                                    ResidencyMode::BackgroundSilent => "welcome-residency-silent",
                                    ResidencyMode::OnDemand => "welcome-residency-ondemand",
                                };
                                div()
                                    .id(SharedString::from(id))
                                    .test_support()
                                    .px(s(8.5))
                                    .py(s(4.5))
                                    .rounded(s(6.5))
                                    .cursor_pointer()
                                    .border_1()
                                    .text_size(s(10.0))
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
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_residency_mode(mode, cx);
                                    }))
                                    .child(mode.label(snap.lang))
                            }),
                        )),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn layout_wireframe_card(
    id: &'static str,
    mode: LauncherLayoutMode,
    selected: bool,
    title: &'static str,
    tag: &'static str,
    desc: &'static str,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .id(id)
        .test_support()
        .flex_1()
        .min_w_0()
        .p(s(11.0))
        .gap(s(9.0))
        .rounded(s(11.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { p.accent_soft } else { p.card_bg })
        .border_color(if selected {
            p.accent_border
        } else {
            p.card_border
        })
        .when(!selected, |this| this.hover(move |st| st.bg(hover_bg)))
        .on_click(on_click)
        .child(render_mode_wireframe(mode, selected, p))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(s(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(12.5))
                        .font_semibold()
                        .text_color(if selected {
                            p.accent_text
                        } else {
                            p.text_primary
                        })
                        .child(title),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(s(4.0))
                        .child(
                            div()
                                .whitespace_nowrap()
                                .px(s(6.0))
                                .py(s(1.5))
                                .rounded_full()
                                .bg(if selected { p.accent } else { p.kbd_bg })
                                .text_size(s(9.0))
                                .font_medium()
                                .text_color(if selected {
                                    rgba(0xFFFFFFFF).into()
                                } else {
                                    p.text_muted
                                })
                                .child(tag),
                        )
                        .when(selected, |row| {
                            row.child(
                                Icon::new(IconName::Check)
                                    .size(s(11.5))
                                    .text_color(p.accent_text),
                            )
                        }),
                ),
        )
        .child(
            div()
                .text_size(s(10.0))
                .line_height(s(14.5))
                .text_color(p.text_muted)
                .child(desc),
        )
}

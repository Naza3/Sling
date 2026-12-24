use gpui_kit::{
    ClickEvent, Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{ProcessDisplayGroup, UiLanguage};

use super::{UninstallGuardBusyKind, UninstallGuardPhase, UninstallGuardState};
use crate::{
    i18n::{Strings, strings},
    theme::{Palette, s},
    widgets::kbd_cap,
};

pub(super) fn render_header(title: &str, app_name: &str, p: &Palette) -> impl IntoElement {
    h_flex()
        .flex_none()
        .gap(s(8.0))
        .justify_between()
        .items_center()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(s(8.0))
                .child(
                    div().flex_none().child(
                        Icon::new(IconName::Shield)
                            .size(s(15.0))
                            .text_color(p.warning),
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
                        .child(format!("{title} · {app_name}")),
                ),
        )
        .child(div().flex_none().child(kbd_cap("Esc", p)))
}

pub(super) fn render_process_row(
    ix: usize,
    g: ProcessDisplayGroup,
    t: &'static Strings,
    p: &Palette,
) -> impl IntoElement {
    let suffix = match g.single_pid {
        Some(pid) => format!("PID {pid}"),
        None => format!("× {}", g.count),
    };
    h_flex()
        .id(("uninstall-guard-proc", ix))
        .test_support()
        .items_center()
        .justify_between()
        .gap(s(8.0))
        .px(s(9.0))
        .py(s(6.0))
        .rounded(s(7.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(if g.any_elevated || g.any_external_lock {
            p.warning_border
        } else {
            p.card_border
        })
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(11.5))
                        .font_medium()
                        .text_color(p.text_primary)
                        .child(g.image_name),
                )
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(suffix),
                ),
        )
        .when(g.any_elevated, |row| {
            row.child(proc_badge(
                t.uninstall_guard_badge_elevated,
                p.warning_bg,
                p.warning_border,
                p.warning,
            ))
        })
        .when(!g.any_elevated && g.any_external_lock, |row| {
            row.child(proc_badge(
                t.uninstall_guard_badge_external,
                p.warning_bg,
                p.warning_border,
                p.warning,
            ))
        })
        .when(
            !g.any_elevated && !g.any_external_lock && !g.has_visible_window,
            |row| {
                row.child(proc_badge(
                    t.uninstall_guard_badge_background,
                    p.kbd_bg,
                    p.kbd_border,
                    p.text_muted,
                ))
            },
        )
}

fn proc_badge(label: &'static str, bg: Hsla, border: Hsla, text: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .whitespace_nowrap()
        .px(s(6.0))
        .py(s(1.5))
        .rounded(s(4.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(s(9.5))
        .text_color(text)
        .child(label)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn guard_btn(
    id: &'static str,
    label: &'static str,
    bg: Hsla,
    border: Hsla,
    hover_bg: Hsla,
    text: Hsla,
    bold: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .flex_none()
        .whitespace_nowrap()
        .px(s(10.0))
        .py(s(5.0))
        .rounded(s(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .text_size(s(11.0))
        .when(bold, |d| d.font_medium())
        .text_color(text)
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(label)
}

pub(super) fn status_banner(
    guard: &UninstallGuardState,
    lang: UiLanguage,
) -> Option<(&'static str, bool)> {
    let t = strings(lang);
    match guard.phase {
        UninstallGuardPhase::Prompt => None,
        UninstallGuardPhase::Busy(kind) => Some((
            match kind {
                UninstallGuardBusyKind::Rechecking => t.uninstall_guard_busy_rechecking,
                UninstallGuardBusyKind::Closing => t.uninstall_guard_busy_closing,
                UninstallGuardBusyKind::Forcing => t.uninstall_guard_busy_forcing,
            },
            false,
        )),
        UninstallGuardPhase::Escalated {
            privilege_blocked,
            after_graceful_attempt,
        } => {
            let msg = if guard.any_elevated() {
                if guard.can_delegate_to_uninstaller {
                    t.uninstall_guard_hint_elevated_installed
                } else {
                    t.uninstall_guard_hint_elevated
                }
            } else if guard.any_external_lock() {
                t.uninstall_guard_hint_external
            } else if privilege_blocked {
                if guard.can_delegate_to_uninstaller {
                    t.uninstall_guard_hint_elevated_installed
                } else {
                    t.uninstall_guard_hint_elevated
                }
            } else if after_graceful_attempt {
                t.uninstall_guard_hint_stubborn
            } else {
                t.uninstall_guard_hint_background
            };
            Some((msg, true))
        }
    }
}

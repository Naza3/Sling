mod body;

use gpui_kit::{
    BoxShadow, Context, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ScrollHandle, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    component::{StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::{
    AppEntry, ProcessCloseMode, RunningProcessInfo, SourceKind, UiLanguage, group_running_processes,
};

use self::body::{guard_btn, render_header, render_process_row, status_banner};
use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, s},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UninstallGuardBusyKind {
    Rechecking,
    Closing,
    Forcing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UninstallGuardPhase {
    /// Initial prompt when at least one user-closable visible window exists.
    Prompt,
    /// Background close / terminate / re-check operation in progress.
    Busy(UninstallGuardBusyKind),
    /// Processes remain (tray/background-only, unsaved prompt, external locker, or Admin/Service).
    Escalated {
        privilege_blocked: bool,
        after_graceful_attempt: bool,
    },
}

pub struct UninstallGuardState {
    pub entry: AppEntry,
    pub processes: Vec<RunningProcessInfo>,
    pub can_delegate_to_uninstaller: bool,
    pub phase: UninstallGuardPhase,
    pub scroll_handle: ScrollHandle,
}

impl UninstallGuardState {
    pub fn new(
        entry: AppEntry,
        processes: Vec<RunningProcessInfo>,
        can_delegate_to_uninstaller: bool,
    ) -> Self {
        let phase = initial_phase_for(&processes);
        Self {
            entry,
            processes,
            can_delegate_to_uninstaller,
            phase,
            scroll_handle: ScrollHandle::new(),
        }
    }

    pub fn any_elevated(&self) -> bool {
        self.processes
            .iter()
            .any(|p| !p.can_terminate && !p.is_external_lock)
    }

    pub fn any_external_lock(&self) -> bool {
        self.processes.iter().any(|p| p.is_external_lock)
    }

    pub fn all_terminable(&self) -> bool {
        !self.processes.is_empty()
            && self
                .processes
                .iter()
                .all(|p| p.can_terminate && !p.is_external_lock)
    }
}

pub(crate) fn initial_phase_for(processes: &[RunningProcessInfo]) -> UninstallGuardPhase {
    let any_visible_closable = processes
        .iter()
        .any(|p| p.can_terminate && !p.is_external_lock && p.has_visible_window);
    if any_visible_closable {
        UninstallGuardPhase::Prompt
    } else {
        UninstallGuardPhase::Escalated {
            privilege_blocked: processes
                .iter()
                .any(|p| !p.can_terminate || p.is_external_lock),
            after_graceful_attempt: false,
        }
    }
}

pub fn render_uninstall_guard(
    guard: &UninstallGuardState,
    modal_focus_handle: &FocusHandle,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let is_portable = guard.entry.source == SourceKind::Portable;
    let is_busy = matches!(guard.phase, UninstallGuardPhase::Busy(_));
    let groups = group_running_processes(&guard.processes);
    let show_close_btn = matches!(guard.phase, UninstallGuardPhase::Prompt);
    let show_force_btn = matches!(
        guard.phase,
        UninstallGuardPhase::Escalated {
            privilege_blocked: false,
            ..
        }
    ) && guard.all_terminable();
    let show_delegate_btn = guard.can_delegate_to_uninstaller && !is_busy;
    let promote_delegate = show_delegate_btn && !show_close_btn && !show_force_btn;
    let (danger_bg, danger_border, danger_hover): (Hsla, Hsla, Hsla) = if p.is_dark {
        (
            rgba(0xF8717122).into(),
            rgba(0xF8717155).into(),
            rgba(0xF8717138).into(),
        )
    } else {
        (
            rgba(0xDC262618).into(),
            rgba(0xDC262648).into(),
            rgba(0xDC26262A).into(),
        )
    };

    let shadow = BoxShadow {
        color: rgba(0x00000090).into(),
        offset: point(px(0.0), px(16.0)),
        blur_radius: px(36.0),
        spread_radius: px(0.0),
        inset: false,
    };

    div()
        .id("uninstall-guard-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000068))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left {
                this.close_uninstall_guard(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
        }))
        .child(
            v_flex()
                .id("uninstall-guard-card")
                .test_support()
                .track_focus(modal_focus_handle)
                .w(s(468.0))
                .max_w(gpui_kit::relative(0.92))
                .max_h(gpui_kit::relative(0.88))
                .overflow_hidden()
                .rounded(s(12.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(s(14.0))
                .gap(s(10.0))
                .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    if !window.default_prevented() {
                        this.focus_modal_container(window, cx);
                        window.prevent_default();
                    }
                    cx.stop_propagation();
                }))
                .child(render_header(
                    if is_portable {
                        t.uninstall_guard_title_portable
                    } else {
                        t.uninstall_guard_title_app
                    },
                    &guard.entry.name,
                    p,
                ))
                .child(div().flex_none().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .id("uninstall-guard-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&guard.scroll_handle)
                                .pr(s(6.0))
                                .gap(s(9.0))
                                .child(div().text_size(s(11.5)).text_color(p.text_secondary).child(
                                    if is_portable {
                                        t.uninstall_guard_desc_portable
                                    } else {
                                        t.uninstall_guard_desc_app
                                    },
                                ))
                                .child(
                                    v_flex()
                                        .gap(s(5.0))
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .font_medium()
                                                .text_color(p.text_muted)
                                                .child(t.uninstall_guard_processes_label),
                                        )
                                        .children(
                                            groups
                                                .into_iter()
                                                .enumerate()
                                                .map(|(ix, g)| render_process_row(ix, g, t, p)),
                                        ),
                                )
                                .when_some(status_banner(guard, lang), |body, (msg, is_warn)| {
                                    body.child(
                                        div()
                                            .id("uninstall-guard-status-banner")
                                            .test_support()
                                            .px(s(9.0))
                                            .py(s(7.0))
                                            .rounded(s(7.0))
                                            .bg(if is_warn { p.warning_bg } else { p.accent_soft })
                                            .border_1()
                                            .border_color(if is_warn {
                                                p.warning_border
                                            } else {
                                                p.accent_border
                                            })
                                            .text_size(s(10.5))
                                            .text_color(if is_warn {
                                                p.warning
                                            } else {
                                                p.accent_text
                                            })
                                            .child(msg),
                                    )
                                }),
                        )
                        .child(Scrollbar::vertical(&guard.scroll_handle)),
                )
                .child(div().flex_none().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    h_flex()
                        .flex_none()
                        .flex_wrap()
                        .justify_end()
                        .gap(s(6.0))
                        .child(guard_btn(
                            "uninstall-guard-cancel-btn",
                            t.uninstall_guard_btn_cancel,
                            p.card_bg,
                            p.card_border,
                            p.pill_hover_bg,
                            p.text_secondary,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.close_uninstall_guard(window, cx);
                            }),
                        ))
                        .when(!is_busy, |row| {
                            row.child(guard_btn(
                                "uninstall-guard-recheck-btn",
                                t.uninstall_guard_btn_recheck,
                                p.card_bg,
                                p.card_border,
                                p.pill_hover_bg,
                                p.text_primary,
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.uninstall_guard_recheck(window, cx);
                                }),
                            ))
                        })
                        .when(show_delegate_btn, |row| {
                            row.child(guard_btn(
                                "uninstall-guard-delegate-btn",
                                t.uninstall_guard_btn_delegate,
                                if promote_delegate {
                                    p.accent_soft
                                } else {
                                    p.card_bg
                                },
                                if promote_delegate {
                                    p.accent_border
                                } else {
                                    p.card_border
                                },
                                if promote_delegate {
                                    p.accent_border
                                } else {
                                    p.pill_hover_bg
                                },
                                if promote_delegate {
                                    p.accent_text
                                } else {
                                    p.text_primary
                                },
                                promote_delegate,
                                cx.listener(|this, _, window, cx| {
                                    this.uninstall_guard_delegate_installer(window, cx);
                                }),
                            ))
                        })
                        .when(show_force_btn, |row| {
                            row.child(guard_btn(
                                "uninstall-guard-force-btn",
                                t.uninstall_guard_btn_force,
                                danger_bg,
                                danger_border,
                                danger_hover,
                                p.danger,
                                true,
                                cx.listener(|this, _, window, cx| {
                                    this.uninstall_guard_close_processes(
                                        ProcessCloseMode::Force,
                                        window,
                                        cx,
                                    );
                                }),
                            ))
                        })
                        .when(show_close_btn, |row| {
                            row.child(guard_btn(
                                "uninstall-guard-close-btn",
                                t.uninstall_guard_btn_close,
                                p.accent_soft,
                                p.accent_border,
                                p.accent_border,
                                p.accent_text,
                                true,
                                cx.listener(|this, _, window, cx| {
                                    this.uninstall_guard_close_processes(
                                        ProcessCloseMode::Graceful,
                                        window,
                                        cx,
                                    );
                                }),
                            ))
                        }),
                ),
        )
}

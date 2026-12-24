use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{Context, Window};
use sling_core::{
    AppEntry, ProcessCloseMode, ResidencyMode, SourceKind, UiLanguage, UninstallKind,
    UninstallOptions,
};

use super::SlingLauncher;
use crate::{
    i18n::format_uninstall_outcome,
    uninstall_modal::{
        UninstallGuardBusyKind, UninstallGuardPhase, UninstallGuardState, initial_phase_for,
    },
};

impl SlingLauncher {
    /// Entry point for `AppActionKind::UninstallOrTrash`: runs a fast off-thread pre-flight check
    /// for live processes before suspending `HWND_TOPMOST` or launching any native dialog.
    pub(super) fn start_uninstall_or_trash(
        &mut self,
        entry: AppEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.native_dialog_count > 0 || self.uninstall_guard.is_some() {
            cx.notify();
            return;
        }
        let portable_roots = self.engine.config().portable_roots;
        let executor = Arc::clone(&self.executor);
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        let my_gen = self.uninstall_guard_gen;
        // Flush closed popover state immediately instead of freezing until pre-flight finishes.
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let entry_for_bg = entry.clone();
            let res =
                cx.background_executor()
                    .spawn(async move {
                        executor.inspect_running_processes(&entry_for_bg, &portable_roots)
                    })
                    .await;

            let _ = this.update_in(cx, |view, window, cx| {
                if view.uninstall_guard_gen != my_gen
                    || view.native_dialog_count > 0
                    || view.metadata_editor.is_some()
                {
                    return;
                }
                match res {
                    Ok(detected) if !detected.is_empty() => {
                        let can_delegate = entry.source == SourceKind::Installed;
                        view.open_uninstall_guard(entry, detected, can_delegate, window, cx);
                    }
                    Ok(_) => {
                        view.execute_uninstall_or_trash(
                            entry,
                            UninstallOptions::default(),
                            window,
                            cx,
                        );
                    }
                    Err(err) => {
                        // Fail closed: never bypass running-process safety on inspection errors.
                        let msg = match view.lang {
                            UiLanguage::ZhCn => format!("检测运行进程失败，已取消卸载: {err}"),
                            UiLanguage::EnUs => {
                                format!("Failed to inspect running processes; cancelled: {err}")
                            }
                        };
                        view.status_toast = Some((msg.into(), false));
                        view.reconcile_focus(window, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn open_uninstall_guard(
        &mut self,
        entry: AppEntry,
        processes: Vec<sling_core::RunningProcessInfo>,
        can_delegate_to_uninstaller: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;
        self.uninstall_guard = Some(UninstallGuardState::new(
            entry,
            processes,
            can_delegate_to_uninstaller,
        ));
        // Suspend HWND_TOPMOST while the guard modal is open so save-changes dialogs triggered by
        // WM_CLOSE and system-tray exit menus are never trapped behind a topmost/fullscreen Sling.
        if (self.always_on_top || self.is_fullscreen)
            && !self.topmost_suspended_for_external
            && self.native_dialog_count == 0
        {
            self.topmost_suspended_for_external = true;
            self.schedule_always_on_top_sync(false, cx);
        }
        self.sync_window_size(window, cx);
        self.focus_modal_container(window, cx);
        cx.notify();
    }

    pub fn close_uninstall_guard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.uninstall_guard.take().is_some() {
            self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
            if self.topmost_suspended_for_external
                && self.native_dialog_count == 0
                && (self.always_on_top || self.is_fullscreen)
            {
                self.topmost_suspended_for_external = false;
                self.schedule_always_on_top_sync(true, cx);
            }
            self.sync_window_size(window, cx);
            self.reconcile_focus(window, cx);
            cx.notify();
        }
    }

    pub fn uninstall_guard_recheck(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(guard) = self.uninstall_guard.as_mut() else {
            return;
        };
        if matches!(guard.phase, UninstallGuardPhase::Busy(_)) {
            return;
        }
        let entry = guard.entry.clone();
        let prev_phase = guard.phase;
        guard.phase = UninstallGuardPhase::Busy(UninstallGuardBusyKind::Rechecking);
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        let my_gen = self.uninstall_guard_gen;
        let portable_roots = self.engine.config().portable_roots;
        let executor = Arc::clone(&self.executor);
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let entry_bg = entry.clone();
            let res = cx
                .background_executor()
                .spawn(
                    async move { executor.inspect_running_processes(&entry_bg, &portable_roots) },
                )
                .await;

            let _ = this.update_in(cx, |view, window, cx| {
                if view.uninstall_guard_gen != my_gen {
                    return;
                }
                match res {
                    Ok(remaining) if remaining.is_empty() => {
                        view.uninstall_guard = None;
                        view.sync_window_size(window, cx);
                        view.execute_uninstall_or_trash(
                            entry,
                            UninstallOptions::default(),
                            window,
                            cx,
                        );
                    }
                    Ok(remaining) => {
                        if let Some(guard) = view.uninstall_guard.as_mut() {
                            guard.phase = initial_phase_for(&remaining);
                            guard.processes = remaining;
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        if let Some(guard) = view.uninstall_guard.as_mut() {
                            guard.phase = prev_phase;
                        }
                        let msg = match view.lang {
                            UiLanguage::ZhCn => format!("重新检测进程失败: {err}"),
                            UiLanguage::EnUs => format!("Failed to re-check processes: {err}"),
                        };
                        view.status_toast = Some((msg.into(), false));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn uninstall_guard_close_processes(
        &mut self,
        mode: ProcessCloseMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(guard) = self.uninstall_guard.as_mut() else {
            return;
        };
        if matches!(guard.phase, UninstallGuardPhase::Busy(_)) {
            return;
        }
        let entry = guard.entry.clone();
        let procs = guard.processes.clone();
        let prev_phase = guard.phase;
        guard.phase = UninstallGuardPhase::Busy(match mode {
            ProcessCloseMode::Graceful => UninstallGuardBusyKind::Closing,
            ProcessCloseMode::Force => UninstallGuardBusyKind::Forcing,
        });
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        let my_gen = self.uninstall_guard_gen;
        let portable_roots = self.engine.config().portable_roots;
        let executor = Arc::clone(&self.executor);
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let entry_bg = entry.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    executor.close_running_processes(&entry_bg, &portable_roots, &procs, mode)
                })
                .await;

            let _ = this.update_in(cx, |view, window, cx| {
                if view.uninstall_guard_gen != my_gen {
                    return;
                }
                match res {
                    Ok(outcome) if outcome.remaining.is_empty() => {
                        view.uninstall_guard = None;
                        view.sync_window_size(window, cx);
                        view.execute_uninstall_or_trash(
                            entry,
                            UninstallOptions::default(),
                            window,
                            cx,
                        );
                    }
                    Ok(outcome) => {
                        if let Some(guard) = view.uninstall_guard.as_mut() {
                            let privilege_blocked = outcome.privilege_blocked
                                || outcome
                                    .remaining
                                    .iter()
                                    .any(|p| !p.can_terminate || p.is_external_lock);
                            guard.processes = outcome.remaining;
                            guard.phase = UninstallGuardPhase::Escalated {
                                privilege_blocked,
                                after_graceful_attempt: mode == ProcessCloseMode::Graceful,
                            };
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        if let Some(guard) = view.uninstall_guard.as_mut() {
                            guard.phase = prev_phase;
                        }
                        let msg = match view.lang {
                            UiLanguage::ZhCn => format!("关闭进程失败: {err}"),
                            UiLanguage::EnUs => format!("Failed to close process: {err}"),
                        };
                        view.status_toast = Some((msg.into(), false));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn uninstall_guard_delegate_installer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(guard) = self.uninstall_guard.as_ref() else {
            return;
        };
        if matches!(guard.phase, UninstallGuardPhase::Busy(_))
            || !guard.can_delegate_to_uninstaller
            || guard.entry.source != SourceKind::Installed
        {
            return;
        }
        let entry = guard.entry.clone();
        self.uninstall_guard = None;
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        self.sync_window_size(window, cx);
        self.execute_uninstall_or_trash(
            entry,
            UninstallOptions {
                allow_running_installed_uninstaller: true,
            },
            window,
            cx,
        );
    }

    pub(super) fn execute_uninstall_or_trash(
        &mut self,
        entry: AppEntry,
        options: UninstallOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.native_dialog_count > 0 {
            return;
        }
        let portable_roots = self.engine.config().portable_roots;
        let executor = Arc::clone(&self.executor);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let on_topmost = Arc::clone(&self.callbacks.on_always_on_top_change);
        let on_focus_window = Arc::clone(&self.callbacks.on_focus_window);
        let suspend_topmost =
            (self.always_on_top || self.is_fullscreen) && !self.topmost_suspended_for_external;
        self.native_dialog_count += 1;

        cx.spawn_in(window, async move |this, cx| {
            // Suspend HWND_TOPMOST strictly outside `&mut App` borrow BEFORE spawning any native
            // Recycle Bin / uninstaller UI so it never hides behind Sling or re-enters WndProc.
            if suspend_topmost {
                (on_topmost)(false);
            }
            let entry_bg = entry.clone();
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    executor.uninstall_or_trash_with_options(&entry_bg, &portable_roots, options)
                })
                .await;

            let mut should_restore_topmost = false;
            let mut should_reclaim_focus = false;
            let _ = this.update_in(cx, |view, window, cx| {
                view.native_dialog_count = view.native_dialog_count.saturating_sub(1);
                view.suppress_blur_until = Some(Instant::now() + Duration::from_millis(450));
                let mut launched_external = false;
                let mut opened_guard = false;
                match outcome {
                    Ok(res) => match res.kind {
                        UninstallKind::BlockedRunning {
                            processes,
                            can_delegate_to_uninstaller,
                            ..
                        } => {
                            opened_guard = true;
                            if view.always_on_top || view.is_fullscreen {
                                view.topmost_suspended_for_external = true;
                            }
                            view.open_uninstall_guard(
                                entry,
                                processes,
                                can_delegate_to_uninstaller,
                                window,
                                cx,
                            );
                        }
                        _ => {
                            launched_external = res.is_external_handoff();
                            let msg = format_uninstall_outcome(&res, view.lang);
                            view.status_toast = Some((msg.into(), !res.cancelled));
                            if res.removed {
                                (on_rescan)();
                            }
                        }
                    },
                    Err(err) => {
                        let msg = match view.lang {
                            UiLanguage::ZhCn => format!("卸载/删除失败: {err}"),
                            UiLanguage::EnUs => format!("Uninstall/remove failed: {err}"),
                        };
                        view.status_toast = Some((msg.into(), false));
                    }
                }
                if view.native_dialog_count == 0 {
                    if launched_external {
                        if view.residency_mode != ResidencyMode::OnDemand {
                            view.prepare_for_hide(cx);
                            let on_hide = Arc::clone(&view.callbacks.on_hide);
                            cx.foreground_executor()
                                .spawn(async move {
                                    (on_hide)();
                                })
                                .detach();
                        } else if view.always_on_top || view.is_fullscreen {
                            view.topmost_suspended_for_external = true;
                        }
                    } else if opened_guard {
                        // Keep HWND_TOPMOST suspended while the guard modal is active, but bring
                        // Sling back to foreground so the user sees the running-process warning.
                        should_reclaim_focus = true;
                    } else {
                        view.topmost_suspended_for_external = false;
                        should_restore_topmost = view.always_on_top || view.is_fullscreen;
                        should_reclaim_focus = true;
                        view.reconcile_focus(window, cx);
                    }
                }
                cx.notify();
            });
            if should_restore_topmost {
                (on_topmost)(true);
            }
            if should_reclaim_focus {
                (on_focus_window)();
            }
        })
        .detach();
    }
}

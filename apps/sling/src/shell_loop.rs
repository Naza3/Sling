use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use sling_core::{LauncherLayoutMode, ResidencyMode, SlingConfig, ThemePreference};
use sling_engine::SlingEngine;
use sling_ui::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, SlingLauncher, compact_bar_logical_height};
use sling_win::{NativeWindowHandle, ShellCommand, is_autostart_enabled, set_autostart_enabled};

use crate::runtime::{AsyncFlag, AsyncSignalQueue, IDLE_TRIM_AFTER_HIDE, IdleMemoryCompactor};

pub(crate) fn initial_logical_size(cfg: &SlingConfig) -> (f32, f32, f32) {
    let scale = cfg.ui_scale();
    let w = BASE_WINDOW_WIDTH * scale;
    let full_h = BASE_WINDOW_HEIGHT * scale;
    let h = match cfg.layout_mode {
        LauncherLayoutMode::Standard | LauncherLayoutMode::Fullscreen => full_h,
        LauncherLayoutMode::Compact => {
            compact_bar_logical_height(cfg.font_size_px, cfg.ui_scale_percent)
        }
    };
    (w, h, full_h)
}

#[derive(Clone, Copy)]
pub(crate) enum RevealIntent {
    Default,
    ToggleGrid,
}

/// Coalesces shell commands queued by early hotkey registration before the window finished
/// initialization so rapid pre-boot `Alt+Space` presses open the launcher cleanly without
/// flashing show-then-hide (or immediately hiding a freshly shown foreground launch).
pub(crate) fn coalesce_pre_ready_commands(
    cmds: Vec<ShellCommand>,
    already_visible: bool,
) -> Vec<ShellCommand> {
    if cmds.contains(&ShellCommand::Quit) {
        return vec![ShellCommand::Quit];
    }
    let mut want_show = false;
    let mut has_explicit_reveal = false;
    let mut out = Vec::new();
    for cmd in cmds {
        match cmd {
            ShellCommand::ToggleWindow | ShellCommand::ShowWindow => {
                if !already_visible {
                    want_show = true;
                }
            }
            ShellCommand::ToggleGrid | ShellCommand::OpenSettings | ShellCommand::OpenWelcome => {
                has_explicit_reveal = true;
                out.push(cmd);
            }
            ShellCommand::Rescan | ShellCommand::ToggleAutostart | ShellCommand::Quit => {
                out.push(cmd);
            }
        }
    }
    if want_show && !has_explicit_reveal {
        out.insert(0, ShellCommand::ShowWindow);
    }
    out
}

/// Runs the event-driven Win32 shell command dispatcher (hotkey, tray menu, single-instance wake)
/// with zero idle polling, first draining any commands queued during early startup.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_shell_command_loop(
    initial_cmds: Vec<ShellCommand>,
    shell_queue: Arc<AsyncSignalQueue<ShellCommand>>,
    hwnd_slot: Arc<Mutex<Option<NativeWindowHandle>>>,
    hwnd_is_fullscreen: Arc<AtomicBool>,
    rescan_signal: Arc<AsyncFlag>,
    manual_rescan: Arc<AtomicBool>,
    engine: Arc<SlingEngine>,
    idle_trim: IdleMemoryCompactor,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let mut pending = std::collections::VecDeque::from(initial_cmds);
    loop {
        let cmd = match pending.pop_front() {
            Some(c) => c,
            None => shell_queue.next().await,
        };
        let native = hwnd_slot.lock().ok().and_then(|g| *g);
        match cmd {
            ShellCommand::ToggleWindow => {
                if let Some(hwnd) = native {
                    if hwnd.is_visible() {
                        let aux_open = weak_view
                            .read_with(cx, |view, _| {
                                view.is_settings_open() || view.is_welcome_open()
                            })
                            .unwrap_or(false);
                        if engine.config().residency_mode == ResidencyMode::OnDemand && !aux_open {
                            let eng = Arc::clone(&engine);
                            cx.background_executor()
                                .spawn(async move {
                                    let _ = eng.flush_config();
                                    eng.checkpoint_wal();
                                })
                                .await;
                            cx.update(|cx| cx.quit());
                            return;
                        }
                        let _ = weak_view.update(cx, |view, cx| view.prepare_for_hide(cx));
                        hwnd.hide();
                        if hwnd_is_fullscreen.swap(false, Ordering::SeqCst) {
                            let (w, h, _) = initial_logical_size(&engine.config());
                            hwnd.shrink_hidden_to_floating(w, h);
                        }
                        idle_trim.schedule(IDLE_TRIM_AFTER_HIDE);
                    } else {
                        idle_trim.cancel();
                        let cfg = engine.config();
                        show_launcher_window(
                            hwnd,
                            &hwnd_is_fullscreen,
                            &cfg,
                            RevealIntent::Default,
                            window_handle,
                            &weak_view,
                            cx,
                        );
                    }
                }
            }
            ShellCommand::ShowWindow => {
                if let Some(hwnd) = native {
                    idle_trim.cancel();
                    let cfg = engine.config();
                    show_launcher_window(
                        hwnd,
                        &hwnd_is_fullscreen,
                        &cfg,
                        RevealIntent::Default,
                        window_handle,
                        &weak_view,
                        cx,
                    );
                }
            }
            ShellCommand::ToggleGrid => {
                if let Some(hwnd) = native {
                    idle_trim.cancel();
                    let cfg = engine.config();
                    show_launcher_window(
                        hwnd,
                        &hwnd_is_fullscreen,
                        &cfg,
                        RevealIntent::ToggleGrid,
                        window_handle,
                        &weak_view,
                        cx,
                    );
                }
            }
            ShellCommand::OpenSettings => {
                idle_trim.cancel();
                let _ = window_handle.update(cx, |_, window, cx| {
                    if let Some(view) = weak_view.upgrade() {
                        view.update(cx, |launcher, cx| {
                            launcher.open_settings(window, cx);
                        });
                    }
                });
            }
            ShellCommand::OpenWelcome => {
                idle_trim.cancel();
                let _ = window_handle.update(cx, |_, window, cx| {
                    if let Some(view) = weak_view.upgrade() {
                        view.update(cx, |launcher, cx| {
                            launcher.open_welcome(window, cx);
                        });
                    }
                });
            }
            ShellCommand::Rescan => {
                manual_rescan.store(true, Ordering::SeqCst);
                rescan_signal.trigger();
            }
            ShellCommand::ToggleAutostart => {
                let eng = Arc::clone(&engine);
                cx.background_executor()
                    .spawn(async move {
                        let next = !is_autostart_enabled();
                        if set_autostart_enabled(next).is_ok() {
                            let _ = eng.update_config(|c| c.launch_at_startup = next);
                        }
                    })
                    .detach();
            }
            ShellCommand::Quit => {
                let eng = Arc::clone(&engine);
                cx.background_executor()
                    .spawn(async move {
                        let _ = eng.flush_config();
                        eng.checkpoint_wal();
                    })
                    .await;
                cx.update(|cx| cx.quit());
                return;
            }
        }
    }
}

pub(crate) fn show_launcher_window(
    hwnd: NativeWindowHandle,
    hwnd_is_fullscreen: &AtomicBool,
    cfg: &SlingConfig,
    intent: RevealIntent,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: &gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let was_visible = hwnd.is_visible();
    let mut target_geom = initial_logical_size(cfg);
    let mut want_fullscreen = cfg.layout_mode.is_fullscreen();
    // Step 1: Prepare UI state while still hidden so no stale query or size jump flashes.
    let _ = window_handle.update(cx, |_, window, cx| {
        if let Some(view) = weak_view.upgrade() {
            view.update(cx, |launcher, cx| {
                if !was_visible || matches!(intent, RevealIntent::Default) {
                    launcher.prepare_for_show(window, cx);
                }
                match intent {
                    RevealIntent::Default => {}
                    RevealIntent::ToggleGrid => {
                        if was_visible {
                            launcher.toggle_view_mode(window, cx);
                        } else {
                            launcher.enter_grid_mode(window, cx);
                        }
                    }
                }
                want_fullscreen = launcher.is_fullscreen();
                let geom = launcher.target_window_geometry(cx);
                if want_fullscreen {
                    launcher.mark_window_size_synced(0.0, 0.0);
                } else {
                    launcher.mark_window_size_synced(geom.0, geom.1);
                }
                target_geom = geom;
            });
        }
    });

    // Step 2: Position, size, and reveal OUTSIDE `&mut App` borrow so `WM_SIZE` / `WM_DPICHANGED`
    // cleanly invoke `window.bounds_changed(cx)` before the first visible frame paints.
    let (w, h, full_h) = target_geom;
    let dark = cfg.theme != ThemePreference::Light;
    let _ = hwnd.apply_backdrop(cfg.backdrop, dark);
    if want_fullscreen {
        hwnd_is_fullscreen.store(true, Ordering::SeqCst);
        hwnd.position_fullscreen_on_cursor_monitor();
        hwnd.show_and_focus(true);
    } else {
        hwnd_is_fullscreen.store(false, Ordering::SeqCst);
        hwnd.set_rounded_corners(true);
        hwnd.position_and_size_on_cursor_monitor(w, h, full_h, cfg.always_on_top);
        hwnd.show_and_focus(cfg.always_on_top);
    }
    if hwnd.needs_post_show_backdrop_refresh(cfg.backdrop) {
        let _ = hwnd.apply_backdrop(cfg.backdrop, dark);
    }
    let _ = hwnd.ensure_keyboard_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_pre_ready_toggles_without_hiding_foreground_launch() {
        assert_eq!(
            coalesce_pre_ready_commands(
                vec![ShellCommand::ToggleWindow, ShellCommand::ToggleWindow],
                false
            ),
            vec![ShellCommand::ShowWindow]
        );
        assert_eq!(
            coalesce_pre_ready_commands(
                vec![
                    ShellCommand::ToggleWindow,
                    ShellCommand::OpenSettings,
                    ShellCommand::Rescan
                ],
                false
            ),
            vec![ShellCommand::OpenSettings, ShellCommand::Rescan]
        );
        assert_eq!(
            coalesce_pre_ready_commands(
                vec![
                    ShellCommand::ToggleWindow,
                    ShellCommand::ShowWindow,
                    ShellCommand::Rescan
                ],
                true
            ),
            vec![ShellCommand::Rescan]
        );
        assert_eq!(
            coalesce_pre_ready_commands(
                vec![
                    ShellCommand::ToggleWindow,
                    ShellCommand::ShowWindow,
                    ShellCommand::OpenWelcome,
                    ShellCommand::Rescan
                ],
                true
            ),
            vec![ShellCommand::OpenWelcome, ShellCommand::Rescan]
        );
        assert_eq!(
            coalesce_pre_ready_commands(
                vec![
                    ShellCommand::ToggleWindow,
                    ShellCommand::OpenSettings,
                    ShellCommand::Quit
                ],
                false
            ),
            vec![ShellCommand::Quit]
        );
    }
}

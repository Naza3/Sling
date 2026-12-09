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
        LauncherLayoutMode::Standard => full_h,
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
    OpenSettings,
}

/// Spawns the event-driven Win32 shell command dispatcher (hotkey, tray menu, single-instance wake)
/// with zero idle polling.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_shell_command_loop(
    shell_queue: Arc<AsyncSignalQueue<ShellCommand>>,
    hwnd_slot: Arc<Mutex<Option<NativeWindowHandle>>>,
    rescan_signal: Arc<AsyncFlag>,
    manual_rescan: Arc<AtomicBool>,
    engine: Arc<SlingEngine>,
    idle_trim: IdleMemoryCompactor,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    cx: &gpui_kit::App,
) {
    cx.spawn(async move |cx| {
        loop {
            let cmd = shell_queue.next().await;
            let native = hwnd_slot.lock().ok().and_then(|g| *g);
            match cmd {
                ShellCommand::ToggleWindow => {
                    if let Some(hwnd) = native {
                        if hwnd.is_visible() {
                            if engine.config().residency_mode == ResidencyMode::OnDemand {
                                let _ = engine.flush_config();
                                cx.update(|cx| cx.quit());
                                return;
                            }
                            let _ = weak_view.update(cx, |view, cx| view.prepare_for_hide(cx));
                            hwnd.hide();
                            idle_trim.schedule(IDLE_TRIM_AFTER_HIDE);
                        } else {
                            idle_trim.cancel();
                            let cfg = engine.config();
                            show_launcher_window(
                                hwnd,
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
                            &cfg,
                            RevealIntent::ToggleGrid,
                            window_handle,
                            &weak_view,
                            cx,
                        );
                    }
                }
                ShellCommand::OpenSettings => {
                    if let Some(hwnd) = native {
                        idle_trim.cancel();
                        let cfg = engine.config();
                        show_launcher_window(
                            hwnd,
                            &cfg,
                            RevealIntent::OpenSettings,
                            window_handle,
                            &weak_view,
                            cx,
                        );
                    }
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
                    let _ = engine.flush_config();
                    cx.update(|cx| cx.quit());
                    return;
                }
            }
        }
    })
    .detach();
}

pub(crate) fn show_launcher_window(
    hwnd: NativeWindowHandle,
    cfg: &SlingConfig,
    intent: RevealIntent,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: &gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let was_visible = hwnd.is_visible();
    let mut target_geom = initial_logical_size(cfg);
    // Step 1: Prepare UI state while still hidden so no stale query or 58px->548px jump flashes.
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
                    RevealIntent::OpenSettings => {
                        launcher.open_settings(window, cx);
                    }
                }
                let geom = launcher.target_window_geometry(cx);
                launcher.mark_window_size_synced(geom.0, geom.1);
                target_geom = geom;
            });
        }
    });

    // Step 2: Position, size, and reveal OUTSIDE `&mut App` borrow so `WM_SIZE` / `WM_DPICHANGED`
    // cleanly invoke `window.bounds_changed(cx)` before the first visible frame paints.
    let (w, h, full_h) = target_geom;
    let dark = cfg.theme != ThemePreference::Light;
    let _ = hwnd.apply_backdrop(cfg.backdrop, dark);
    hwnd.position_and_size_on_cursor_monitor(w, h, full_h, cfg.always_on_top);
    hwnd.show_and_focus(cfg.always_on_top);
    // Only WCA-backed styles (`Blur` or Win10 glass) need a post-show re-apply after ShowWindow;
    // Win11 22H2+ native DWM backdrops persist cleanly without redundant frame/icon work.
    if hwnd.needs_post_show_backdrop_refresh(cfg.backdrop) {
        let _ = hwnd.apply_backdrop(cfg.backdrop, dark);
    }
    let _ = hwnd.ensure_keyboard_focus();
}

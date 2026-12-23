#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod callbacks;
mod runtime;
mod shell_loop;
mod startup;
mod update_helper;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use gpui_kit::{
    AppContext as _, Styled as _, TitlebarOptions, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use raw_window_handle::HasWindowHandle;
use sling_core::{
    AppExecutor, AppId, StorageMode, StoragePaths, ThemePreference, init_file_logger,
    install_panic_hook, log_error, log_info,
};
use sling_engine::SlingEngine;
use sling_ui::{SlingAssets, SlingLauncher, gpui_backdrop};
use sling_win::{
    NativeWindowHandle, POST_UPDATE_FLAG, SingleInstanceGuard, WindowsPlatform,
    init_process_app_identity,
};

use callbacks::build_launcher_callbacks;
use runtime::{AsyncFlag, AsyncSignalQueue, IdleMemoryCompactor, spawn_lazy_icon_loader};
use shell_loop::{coalesce_pre_ready_commands, initial_logical_size, run_shell_command_loop};
use startup::{
    EarlyShellBoot, WatcherState, init_early_shell_host, spawn_background_rescan_loop,
    spawn_deferred_watcher_and_cleanup,
};
use update_helper::maybe_run_apply_update_helper;

fn main() {
    // 0. Post-exit self-update swapper mode: runs inside staged `sling.exe` before acquiring
    // single-instance lock, waits for old PID to exit, swaps `sling.exe` atomically, and relaunches.
    if maybe_run_apply_update_helper() {
        return;
    }

    let boot_started = Instant::now();
    let is_post_update = std::env::args().any(|arg| arg == POST_UPDATE_FLAG);
    // 1. Single-instance guard: if Sling is already running, wake it and exit immediately.
    // On `--post-update` relaunch, allow a brief 2.5s window for the departing old mutex to close.
    let retry_ms = if is_post_update { 2_500 } else { 0 };
    let _single_instance = match SingleInstanceGuard::acquire_or_wake_with_retry(retry_ms) {
        Ok(Some(guard)) => guard,
        Ok(None) | Err(_) => return,
    };
    init_process_app_identity();

    let start_hidden = std::env::args().any(|arg| arg == "--background");

    let paths = StoragePaths::detect()
        .unwrap_or_else(|_| StoragePaths::from_root(StorageMode::Portable, "data".into()));
    let cleanup_updates_dir = paths.updates_dir();
    init_file_logger(paths.log_file());
    install_panic_hook();
    log_info(&format!(
        "starting Sling v{} (mode={}, gpui_fast={})",
        env!("CARGO_PKG_VERSION"),
        paths.mode.as_str(),
        gpui_kit::GPUI_FAST
    ));

    // 2. Early Global Hotkey Registration BEFORE GPUI/DirectWrite/D3D11 and SQLite boot.
    let EarlyShellBoot {
        early_cfg_loaded,
        system_locale,
        shell_queue,
        shell_host: shell_host_for_app,
        shell_ms,
    } = init_early_shell_host(&paths, boot_started);

    // 3. Window-First Parallel Bootstrap: run SQLite/icon-index load on a dedicated thread while
    // the main thread immediately initializes GPUI + DirectWrite + D3D11 (reusing loaded config).
    let early_cfg_was_loaded = early_cfg_loaded.is_some();
    let cfg_for_boot = early_cfg_loaded.clone();
    let bootstrap_thread = std::thread::Builder::new()
        .name("sling-bootstrap".into())
        .spawn(move || {
            let engine = match cfg_for_boot {
                Some(cfg) => SlingEngine::bootstrap_with_config(paths, cfg),
                None => SlingEngine::bootstrap(paths),
            }
            .map(Arc::new);
            let done_ms = boot_started.elapsed().as_millis();
            (engine, done_ms)
        })
        .ok();

    gpui_kit::application()
        .with_assets(SlingAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            sling_ui::bind_keys(cx);
            let gpui_init_ms = boot_started.elapsed().as_millis();

            let (engine_res, bootstrap_ms) = match bootstrap_thread.and_then(|h| h.join().ok()) {
                Some(res) => res,
                None => {
                    let fallback = StoragePaths::detect().unwrap_or_else(|_| {
                        StoragePaths::from_root(StorageMode::Portable, "data".into())
                    });
                    let engine = match early_cfg_loaded {
                        Some(cfg) => SlingEngine::bootstrap_with_config(fallback, cfg),
                        None => SlingEngine::bootstrap(fallback),
                    }
                    .map(Arc::new);
                    (engine, boot_started.elapsed().as_millis())
                }
            };
            let engine_for_app = match engine_res {
                Ok(engine) => engine,
                Err(err) => {
                    log_error(&format!("failed to bootstrap SlingEngine: {err}"));
                    cx.quit();
                    return;
                }
            };
            engine_for_app.set_host_arch(sling_engine::HostArch::from_machine(
                sling_win::detect_native_machine(),
            ));
            let cached_entries = engine_for_app.snapshot().entries.len();
            let platform_for_app = Arc::new(WindowsPlatform::new());
            let rescan_for_app = Arc::new(AsyncFlag::new(cached_entries == 0));
            let manual_rescan_for_app = Arc::new(AtomicBool::new(false));
            let boot_cfg = engine_for_app.config();
            if !early_cfg_was_loaded
                && let Some(host) = shell_host_for_app.as_ref()
            {
                let _ = host.update_hotkey(&boot_cfg.hotkey);
                host.set_tray_visible(boot_cfg.residency_mode.shows_tray());
                host.set_language(boot_cfg.language.resolve(&system_locale));
            }

            // Single-mutex deferred watcher state populated after first-frame show (zero TOCTOU).
            let watcher_state = Arc::new(Mutex::new(WatcherState::new()));
            let icon_request_queue = Arc::new(AsyncSignalQueue::<Vec<AppId>>::new());

            let init_scale = boot_cfg.ui_scale();
            let (init_w, init_h, full_h) = initial_logical_size(&boot_cfg);
            let window_size = size(px(init_w), px(init_h));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, window_size, cx)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Sling".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_background: gpui_backdrop(boot_cfg.backdrop),
                kind: WindowKind::Normal,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                // Always open hidden first so `apply_tool_window_style()` clears `WS_EX_APPWINDOW`
                // and sets `WS_EX_TOOLWINDOW` before first reveal (zero taskbar button flash).
                focus: false,
                show: false,
                ..Default::default()
            };

            let native_hwnd_slot = Arc::new(Mutex::new(None::<NativeWindowHandle>));
            let hwnd_is_fullscreen = Arc::new(AtomicBool::new(false));
            let idle_trim = IdleMemoryCompactor::spawn(
                Arc::clone(&engine_for_app),
                Arc::clone(&native_hwnd_slot),
                cx,
            );
            let callbacks = build_launcher_callbacks(
                system_locale.clone(),
                &engine_for_app,
                &native_hwnd_slot,
                &hwnd_is_fullscreen,
                &rescan_for_app,
                &manual_rescan_for_app,
                &idle_trim,
                &shell_host_for_app,
                &watcher_state,
                &icon_request_queue,
            );

            let engine_for_view = Arc::clone(&engine_for_app);
            let executor_for_view: Arc<dyn AppExecutor> = platform_for_app.clone();
            let hwnd_capture = Arc::clone(&native_hwnd_slot);
            let initial_dark = boot_cfg.theme != ThemePreference::Light;
            let initial_backdrop = boot_cfg.backdrop;
            let initial_theme = if initial_dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            let initial_font_px = boot_cfg.font_size_px_clamped();
            let initial_always_on_top = boot_cfg.always_on_top;
            let initial_fullscreen = boot_cfg.layout_mode.is_fullscreen();
            let should_open_welcome = !start_hidden && !boot_cfg.onboarding_completed;

            Theme::change(initial_theme, None, cx);
            Theme::global_mut(cx).font_size = px(initial_font_px * init_scale);

            let mut built_view = None;
            let Ok(window_handle) = cx.open_window(options, |window, cx| {
                if let Ok(raw_handle) = HasWindowHandle::window_handle(window)
                    && let Some(native) = NativeWindowHandle::from_window_handle(raw_handle)
                {
                    native.apply_app_icon();
                    native.apply_rounded_corners();
                    if let Ok(mut guard) = hwnd_capture.lock() {
                        *guard = Some(native);
                    }
                }
                let view = cx.new(|cx| {
                    SlingLauncher::new(engine_for_view, executor_for_view, callbacks, window, cx)
                });
                built_view = Some(view.clone());
                cx.new(|cx| {
                    gpui_kit::base::Root::new(view, window, cx).bg(gpui_kit::transparent_black())
                })
            }) else {
                log_error("failed to open Sling window");
                cx.quit();
                return;
            };
            let window_handle: gpui_kit::AnyWindowHandle = window_handle.into();
            let Some(view) = built_view else {
                cx.quit();
                return;
            };

            // Apply tool-window ex-style, initial Win32 backdrop, z-order, and upper-third
            // positioning outside `&mut App` borrow BEFORE dispatching any early queued hotkey
            // commands so the window never flashes a Taskbar button and never drops early presses.
            let hwnd_for_init = Arc::clone(&native_hwnd_slot);
            let fs_for_init = Arc::clone(&hwnd_is_fullscreen);
            let shell_queue_loop = Arc::clone(&shell_queue);
            let rescan_for_shell = Arc::clone(&rescan_for_app);
            let manual_for_shell = Arc::clone(&manual_rescan_for_app);
            let engine_for_shell = Arc::clone(&engine_for_app);
            let idle_for_shell = idle_trim.clone();
            let weak_for_shell = view.downgrade();
            cx.spawn(async move |cx| {
                if let Some(hwnd) = hwnd_for_init.lock().ok().and_then(|g| *g) {
                    hwnd.apply_tool_window_style();
                    let _ = hwnd.apply_backdrop(initial_backdrop, initial_dark);
                    hwnd.set_always_on_top(initial_always_on_top || initial_fullscreen);
                    if !start_hidden && !should_open_welcome {
                        if initial_fullscreen {
                            fs_for_init.store(true, Ordering::SeqCst);
                            hwnd.position_fullscreen_on_cursor_monitor();
                            hwnd.show_and_focus(true);
                        } else {
                            fs_for_init.store(false, Ordering::SeqCst);
                            hwnd.position_and_size_on_cursor_monitor(
                                init_w,
                                init_h,
                                full_h,
                                initial_always_on_top,
                            );
                            hwnd.show_and_focus(initial_always_on_top);
                        }
                        if hwnd.needs_post_show_backdrop_refresh(initial_backdrop) {
                            let _ = hwnd.apply_backdrop(initial_backdrop, initial_dark);
                        }
                        let _ = hwnd.ensure_keyboard_focus();
                    }
                }
                if should_open_welcome {
                    let _ = window_handle.update(cx, |_, window, cx| {
                        if let Some(view) = weak_for_shell.upgrade() {
                            view.update(cx, |launcher, cx| {
                                launcher.open_welcome(window, cx);
                            });
                        }
                    });
                }
                log_info(&format!(
                    "startup_ready: bootstrap_ms={bootstrap_ms} shell_ms={shell_ms} window_ready_ms={} cached_entries={cached_entries} hidden={start_hidden} welcome={should_open_welcome} gpui_init_ms={gpui_init_ms}",
                    boot_started.elapsed().as_millis()
                ));
                let initial_cmds =
                    coalesce_pre_ready_commands(shell_queue_loop.drain_pending(), !start_hidden);
                run_shell_command_loop(
                    initial_cmds,
                    shell_queue_loop,
                    hwnd_for_init,
                    fs_for_init,
                    rescan_for_shell,
                    manual_for_shell,
                    engine_for_shell,
                    idle_for_shell,
                    window_handle,
                    weak_for_shell,
                    cx,
                )
                .await;
            })
            .detach();

            // 4. Deferred post-show lazy icon loader, watcher/cleanup/RAM preload, & background rescan.
            spawn_lazy_icon_loader(
                Arc::clone(&icon_request_queue),
                Arc::clone(&engine_for_app),
                Arc::clone(&platform_for_app),
                view.downgrade(),
                cx,
            );
            spawn_deferred_watcher_and_cleanup(
                Arc::clone(&engine_for_app),
                Arc::clone(&platform_for_app),
                Arc::clone(&rescan_for_app),
                Arc::clone(&watcher_state),
                cleanup_updates_dir,
                view.downgrade(),
                cx,
            );
            spawn_background_rescan_loop(
                Arc::clone(&engine_for_app),
                Arc::clone(&platform_for_app),
                Arc::clone(&rescan_for_app),
                Arc::clone(&manual_rescan_for_app),
                idle_trim,
                view.downgrade(),
                cached_entries,
                start_hidden,
                boot_started,
                cx,
            );
        });
}

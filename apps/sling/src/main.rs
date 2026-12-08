#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod runtime;

use std::sync::{Arc, Mutex};

use gpui_kit::{
    AppContext as _, Styled as _, TitlebarOptions, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use raw_window_handle::HasWindowHandle;
use sling_core::{
    AppExecutor, JsonHttpClient, LauncherLayoutMode, ResidencyMode, SecretStore as _, SlingConfig,
    StorageMode, StoragePaths, ThemePreference, init_file_logger, install_panic_hook, log_error,
    log_info, log_warn,
};
use sling_engine::{EngineVolumeMount, SlingEngine};
use sling_ui::{
    BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, LauncherCallbacks, SlingAssets, SlingLauncher,
    compact_bar_logical_height, gpui_backdrop,
};
use sling_win::{
    DpapiSecretStore, NativeWindowHandle, ShellCommand, SingleInstanceGuard, WinHttpClient,
    WinShellHost, WindowsPlatform, detect_system_locale, enumerate_drive_volumes,
    init_process_app_identity, is_autostart_enabled, set_autostart_enabled, volume_serial_for_path,
};

use runtime::{AsyncFlag, AsyncSignalQueue, spawn_icon_warmup};

const AI_API_KEY_SECRET_NAME: &str = "ai_api_key";

fn initial_logical_size(cfg: &SlingConfig) -> (f32, f32, f32) {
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

fn main() {
    // 1. Single-instance guard: if Sling is already running, wake it and exit immediately.
    let _single_instance = match SingleInstanceGuard::acquire_or_wake() {
        Ok(Some(guard)) => guard,
        Ok(None) | Err(_) => return,
    };
    init_process_app_identity();

    let start_hidden = std::env::args().any(|arg| arg == "--background");

    let paths = StoragePaths::detect()
        .unwrap_or_else(|_| StoragePaths::from_root(StorageMode::Portable, "data".into()));
    init_file_logger(paths.log_file());
    install_panic_hook();
    log_info(&format!(
        "starting Sling v{} (mode={}, gpui_fast={})",
        env!("CARGO_PKG_VERSION"),
        paths.mode.as_str(),
        gpui_kit::GPUI_FAST
    ));

    let engine = match SlingEngine::bootstrap(paths) {
        Ok(engine) => Arc::new(engine),
        Err(err) => {
            log_error(&format!("failed to bootstrap SlingEngine: {err}"));
            return;
        }
    };
    let platform = Arc::new(WindowsPlatform::new());
    let rescan_signal = Arc::new(AsyncFlag::new(true));

    // 2. Trailing-edge debounced watcher across Start Menu, Scoop, and Portable roots.
    let watcher_signal = Arc::clone(&rescan_signal);
    let watcher = engine
        .start_watcher(platform.watched_system_dirs(), move || {
            watcher_signal.trigger();
        })
        .inspect_err(|err| log_warn(&format!("failed to start directory watcher: {err}")))
        .ok()
        .map(Arc::new);

    // 3. Global hotkey + system tray + wake-broadcast receiver on dedicated Win32 thread.
    let shell_queue = Arc::new(AsyncSignalQueue::<ShellCommand>::new());
    let shell_queue_tx = Arc::clone(&shell_queue);
    let initial_cfg = engine.config();
    let system_locale = detect_system_locale();
    let initial_lang = initial_cfg.language.resolve(&system_locale);
    let shell_host = WinShellHost::start(
        &initial_cfg.hotkey,
        initial_cfg.residency_mode.shows_tray(),
        initial_lang,
        move |cmd| {
            shell_queue_tx.push(cmd);
        },
    )
    .inspect_err(|err| {
        log_error(&format!(
            "failed to start WinShellHost (global hotkey/tray): {err}"
        ));
    })
    .ok()
    .map(Arc::new);

    let engine_for_app = Arc::clone(&engine);
    let platform_for_app = Arc::clone(&platform);
    let rescan_for_app = Arc::clone(&rescan_signal);
    let shell_host_for_app = shell_host.clone();
    let watcher_for_app = watcher.clone();

    gpui_kit::application()
        .with_assets(SlingAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            sling_ui::bind_keys(cx);

            let boot_cfg = engine_for_app.config();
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

            let trigger_signal = Arc::clone(&rescan_for_app);
            let native_hwnd_slot = Arc::new(Mutex::new(None::<NativeWindowHandle>));
            let hide_slot = Arc::clone(&native_hwnd_slot);
            let backdrop_slot = Arc::clone(&native_hwnd_slot);
            let topmost_slot = Arc::clone(&native_hwnd_slot);
            let resize_slot = Arc::clone(&native_hwnd_slot);
            let host_for_hk = shell_host_for_app.clone();
            let host_for_hk_suspend = shell_host_for_app.clone();
            let host_for_residency = shell_host_for_app.clone();
            let host_for_lang = shell_host_for_app.clone();
            let watcher_for_cb = watcher_for_app.clone();
            let secret_store = Arc::new(DpapiSecretStore::new(&engine_for_app.paths().root_dir));
            let secret_has = Arc::clone(&secret_store);
            let secret_load = Arc::clone(&secret_store);
            let secret_save = Arc::clone(&secret_store);
            let http_client: Arc<dyn JsonHttpClient> = Arc::new(WinHttpClient::new());

            let callbacks = LauncherCallbacks {
                system_locale: system_locale.clone(),
                on_rescan: Arc::new(move || {
                    trigger_signal.trigger();
                }),
                on_hide: Arc::new(move || {
                    if let Ok(guard) = hide_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        hwnd.hide();
                    }
                }),
                on_hotkey_change: Arc::new(move |spec| {
                    host_for_hk
                        .as_ref()
                        .is_some_and(|host| host.update_hotkey(spec))
                }),
                on_hotkey_suspend: Arc::new(move |suspended| {
                    if let Some(host) = host_for_hk_suspend.as_ref() {
                        host.set_hotkey_suspended(suspended);
                    }
                }),
                on_backdrop_change: Arc::new(move |style, dark| {
                    if let Ok(guard) = backdrop_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        return hwnd.apply_backdrop(style, dark);
                    }
                    true
                }),
                on_always_on_top_change: Arc::new(move |enabled| {
                    if let Ok(guard) = topmost_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        hwnd.set_always_on_top(enabled);
                    }
                }),
                on_resize_client: Some(Arc::new(move |w, h| {
                    if let Ok(guard) = resize_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        hwnd.resize_client_logical(w, h);
                    }
                })),
                on_residency_change: Arc::new(move |mode| {
                    if let Some(host) = host_for_residency.as_ref() {
                        host.set_tray_visible(mode.shows_tray());
                    }
                }),
                on_language_change: Arc::new(move |lang| {
                    if let Some(host) = host_for_lang.as_ref() {
                        host.set_language(lang);
                    }
                }),
                is_autostart_enabled: Arc::new(is_autostart_enabled),
                set_autostart_enabled: Arc::new(|enabled| {
                    set_autostart_enabled(enabled).map_err(|e| e.to_string())
                }),
                resolve_volume_serial: Arc::new(volume_serial_for_path),
                on_watch_dir: Arc::new(move |dir| {
                    if let Some(w) = watcher_for_cb.as_ref() {
                        w.watch_dir(dir);
                    }
                }),
                ai_http_client: Some(http_client),
                has_ai_key: Arc::new(move || secret_has.has_secret(AI_API_KEY_SECRET_NAME)),
                load_ai_key: Arc::new(move || {
                    secret_load
                        .load_secret(AI_API_KEY_SECRET_NAME)
                        .ok()
                        .flatten()
                }),
                save_ai_key: Arc::new(move |val| {
                    secret_save
                        .save_secret(AI_API_KEY_SECRET_NAME, val)
                        .map_err(|e| e.to_string())
                }),
            };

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

            let mut built_view = None;
            let Ok(window_handle) = cx.open_window(options, |window, cx| {
                Theme::change(initial_theme, Some(window), cx);
                Theme::global_mut(cx).font_size = px(initial_font_px * init_scale);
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
            // positioning outside `&mut App` borrow so synchronous `WM_SIZE` -> `bounds_changed`
            // succeeds cleanly and the window never flashes a Taskbar button on startup.
            let hwnd_for_init = Arc::clone(&native_hwnd_slot);
            cx.spawn(async move |_| {
                if let Some(hwnd) = hwnd_for_init.lock().ok().and_then(|g| *g) {
                    hwnd.apply_tool_window_style();
                    let _ = hwnd.apply_backdrop(initial_backdrop, initial_dark);
                    hwnd.set_always_on_top(initial_always_on_top);
                    if !start_hidden {
                        hwnd.position_and_size_on_cursor_monitor(
                            init_w,
                            init_h,
                            full_h,
                            initial_always_on_top,
                        );
                        hwnd.show_and_focus(initial_always_on_top);
                        let _ = hwnd.apply_backdrop(initial_backdrop, initial_dark);
                    }
                }
            })
            .detach();

            // 4. Event-driven shell command loop (zero idle polling).
            let shell_queue_rx = Arc::clone(&shell_queue);
            let hwnd_for_shell = Arc::clone(&native_hwnd_slot);
            let rescan_from_shell = Arc::clone(&rescan_for_app);
            let engine_from_shell = Arc::clone(&engine_for_app);
            let weak_view_shell = view.downgrade();

            cx.spawn(async move |cx| {
                loop {
                    let cmd = shell_queue_rx.next().await;
                    let native = hwnd_for_shell.lock().ok().and_then(|g| *g);
                    match cmd {
                        ShellCommand::ToggleWindow => {
                            if let Some(hwnd) = native {
                                if hwnd.is_visible() {
                                    if engine_from_shell.config().residency_mode
                                        == ResidencyMode::OnDemand
                                    {
                                        let _ = engine_from_shell.flush_config();
                                        cx.update(|cx| cx.quit());
                                        return;
                                    }
                                    hwnd.hide();
                                } else {
                                    let cfg = engine_from_shell.config();
                                    show_launcher_window(
                                        hwnd,
                                        &cfg,
                                        RevealIntent::Default,
                                        window_handle,
                                        &weak_view_shell,
                                        cx,
                                    );
                                }
                            }
                        }
                        ShellCommand::ShowWindow => {
                            if let Some(hwnd) = native {
                                let cfg = engine_from_shell.config();
                                show_launcher_window(
                                    hwnd,
                                    &cfg,
                                    RevealIntent::Default,
                                    window_handle,
                                    &weak_view_shell,
                                    cx,
                                );
                            }
                        }
                        ShellCommand::ToggleGrid => {
                            if let Some(hwnd) = native {
                                let cfg = engine_from_shell.config();
                                show_launcher_window(
                                    hwnd,
                                    &cfg,
                                    RevealIntent::ToggleGrid,
                                    window_handle,
                                    &weak_view_shell,
                                    cx,
                                );
                            }
                        }
                        ShellCommand::OpenSettings => {
                            if let Some(hwnd) = native {
                                let cfg = engine_from_shell.config();
                                show_launcher_window(
                                    hwnd,
                                    &cfg,
                                    RevealIntent::OpenSettings,
                                    window_handle,
                                    &weak_view_shell,
                                    cx,
                                );
                            }
                        }
                        ShellCommand::Rescan => {
                            rescan_from_shell.trigger();
                        }
                        ShellCommand::ToggleAutostart => {
                            let eng = Arc::clone(&engine_from_shell);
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
                            let _ = engine_from_shell.flush_config();
                            cx.update(|cx| cx.quit());
                            return;
                        }
                    }
                }
            })
            .detach();

            // 5. Event-driven background reconciliation + icon warm-up (zero idle polling).
            let engine_bg = Arc::clone(&engine_for_app);
            let platform_bg = Arc::clone(&platform_for_app);
            let signal_bg = Arc::clone(&rescan_for_app);
            let weak_view = view.downgrade();

            cx.spawn(async move |cx| {
                loop {
                    signal_bg.wait().await;
                    let _ = weak_view.update(cx, |view, cx| view.set_scanning(true, cx));
                    let eng = Arc::clone(&engine_bg);
                    let plat = Arc::clone(&platform_bg);
                    let refreshed = cx
                        .background_executor()
                        .spawn(async move {
                            let mounts: Vec<EngineVolumeMount> = enumerate_drive_volumes()
                                .into_iter()
                                .map(|(drive_root, serial)| EngineVolumeMount {
                                    drive_root,
                                    serial,
                                })
                                .collect();
                            eng.refresh_with_volumes(&[plat.as_ref()], mounts)
                        })
                        .await;
                    match refreshed {
                        Ok(snapshot) => {
                            let _ = weak_view.update(cx, |view, cx| {
                                view.apply_snapshot(Arc::clone(&snapshot), cx);
                            });
                            spawn_icon_warmup(
                                Arc::clone(&engine_bg),
                                Arc::clone(&platform_bg),
                                snapshot,
                                weak_view.clone(),
                                cx,
                            );
                        }
                        Err(err) => {
                            log_warn(&format!("background index scan failed: {err}"));
                            let _ = weak_view.update(cx, |view, cx| {
                                view.report_scan_error(&err.to_string(), cx);
                            });
                        }
                    }
                }
            })
            .detach();
        });
}

#[derive(Clone, Copy)]
enum RevealIntent {
    Default,
    ToggleGrid,
    OpenSettings,
}

fn show_launcher_window(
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
    // Re-apply DWM/Win10 backdrop and app icon after ShowWindow so `--background` cold-start
    // windows reliably get Win10 blur and crisp Task Manager / Taskbar icon handles on reveal.
    let _ = hwnd.apply_backdrop(cfg.backdrop, dark);
    hwnd.apply_app_icon();
}

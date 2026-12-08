#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod runtime;
mod shell_loop;

use std::sync::{Arc, Mutex, atomic::AtomicBool};
use std::time::Instant;

use gpui_kit::{
    AppContext as _, Styled as _, TitlebarOptions, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use raw_window_handle::HasWindowHandle;
use sling_core::{
    AppExecutor, FileSearchBackend, JsonHttpClient, SecretStore as _, StorageMode, StoragePaths,
    ThemePreference, UpdateInstaller, init_file_logger, install_panic_hook, log_error, log_info,
    log_warn,
};
use sling_engine::{EngineVolumeMount, SlingEngine};
use sling_ui::{LauncherCallbacks, SlingAssets, SlingLauncher, gpui_backdrop};
use sling_win::{
    DpapiSecretStore, EverythingClient, NativeWindowHandle, POST_UPDATE_FLAG, ShellCommand,
    SingleInstanceGuard, WinHttpClient, WinShellHost, WinUpdateInstaller, WindowsPlatform,
    cleanup_post_update_artifacts, detect_system_locale, enumerate_drive_volumes,
    init_process_app_identity, is_autostart_enabled, set_autostart_enabled, volume_serial_for_path,
};

use runtime::{AsyncFlag, AsyncSignalQueue, maybe_run_apply_update_helper, spawn_icon_warmup};
use shell_loop::{initial_logical_size, spawn_shell_command_loop};

const AI_API_KEY_SECRET_NAME: &str = "ai_api_key";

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
    std::thread::spawn(move || {
        cleanup_post_update_artifacts(&cleanup_updates_dir, env!("CARGO_PKG_VERSION"));
    });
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
    let bootstrap_ms = boot_started.elapsed().as_millis();
    let cached_entries = engine.snapshot().entries.len();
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
        initial_cfg.double_tap_modifier,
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
    let shell_ms = boot_started.elapsed().as_millis();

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
            let ensure_focus_slot = Arc::clone(&native_hwnd_slot);
            let focus_window_slot = Arc::clone(&native_hwnd_slot);
            let host_for_hk = shell_host_for_app.clone();
            let host_for_hk_suspend = shell_host_for_app.clone();
            let host_for_double_tap = shell_host_for_app.clone();
            let host_for_residency = shell_host_for_app.clone();
            let host_for_lang = shell_host_for_app.clone();
            let watcher_for_cb = watcher_for_app.clone();
            let secret_store = Arc::new(DpapiSecretStore::new(&engine_for_app.paths().root_dir));
            let secret_has = Arc::clone(&secret_store);
            let secret_load = Arc::clone(&secret_store);
            let secret_save = Arc::clone(&secret_store);
            let http_client: Arc<dyn JsonHttpClient> = Arc::new(WinHttpClient::new());
            let file_search: Arc<dyn FileSearchBackend> = Arc::new(EverythingClient::new());
            let update_installer: Arc<dyn UpdateInstaller> = Arc::new(WinUpdateInstaller::new());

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
                on_double_tap_change: Arc::new(move |modifier| {
                    if let Some(host) = host_for_double_tap.as_ref() {
                        host.update_double_tap(modifier);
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
                on_ensure_keyboard_focus: Arc::new(move || {
                    if let Ok(guard) = ensure_focus_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        let _ = hwnd.ensure_keyboard_focus();
                    }
                }),
                on_focus_window: Arc::new(move || {
                    if let Ok(guard) = focus_window_slot.lock()
                        && let Some(hwnd) = *guard
                    {
                        let _ = hwnd.focus_if_visible();
                    }
                }),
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
                file_search_backend: Some(file_search),
                ai_http_client: Some(Arc::clone(&http_client)),
                update_http_client: Some(http_client),
                update_installer: Some(update_installer),
                on_quit_for_update: None,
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
                        if hwnd.needs_post_show_backdrop_refresh(initial_backdrop) {
                            let _ = hwnd.apply_backdrop(initial_backdrop, initial_dark);
                        }
                        let _ = hwnd.ensure_keyboard_focus();
                    }
                }
                log_info(&format!(
                    "startup_ready: bootstrap_ms={bootstrap_ms} shell_ms={shell_ms} window_ready_ms={} cached_entries={cached_entries} hidden={start_hidden}",
                    boot_started.elapsed().as_millis()
                ));
            })
            .detach();

            // 4. Event-driven shell command loop (zero idle polling).
            spawn_shell_command_loop(
                Arc::clone(&shell_queue),
                Arc::clone(&native_hwnd_slot),
                Arc::clone(&rescan_for_app),
                Arc::clone(&engine_for_app),
                window_handle,
                view.downgrade(),
                cx,
            );

            // 5. Event-driven background reconciliation + icon warm-up (zero idle polling).
            let engine_bg = Arc::clone(&engine_for_app);
            let platform_bg = Arc::clone(&platform_for_app);
            let signal_bg = Arc::clone(&rescan_for_app);
            let weak_view = view.downgrade();

            cx.spawn(async move |cx| {
                let mut logged_first_scan = false;
                let logged_first_warmup = Arc::new(AtomicBool::new(false));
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
                            if !logged_first_scan {
                                logged_first_scan = true;
                                log_info(&format!(
                                    "first_scan_done: total_since_boot_ms={} scan_duration_ms={} entries={}",
                                    boot_started.elapsed().as_millis(),
                                    snapshot.scan_duration_ms,
                                    snapshot.entries.len()
                                ));
                            }
                            spawn_icon_warmup(
                                Arc::clone(&engine_bg),
                                Arc::clone(&platform_bg),
                                snapshot,
                                weak_view.clone(),
                                boot_started,
                                Arc::clone(&logged_first_warmup),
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

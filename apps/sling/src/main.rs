#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use gpui_kit::{
    AppContext as _, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use raw_window_handle::HasWindowHandle;
use sling_core::{AppExecutor, StorageMode, StoragePaths};
use sling_engine::{EngineVolumeMount, IndexSnapshot, SlingEngine};
use sling_ui::{LauncherCallbacks, SlingAssets, SlingLauncher};
use sling_win::{
    NativeWindowHandle, ShellCommand, SingleInstanceGuard, WinShellHost, WindowsPlatform,
    enumerate_drive_volumes, is_autostart_enabled, set_autostart_enabled, volume_serial_for_path,
};

const ICON_PREFETCH_BATCH_SIZE: usize = 12;

fn main() {
    // 1. Single-instance guard: if Sling is already running, wake it and exit immediately.
    let _single_instance = match SingleInstanceGuard::acquire_or_wake() {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(_) => return,
    };

    let start_hidden = std::env::args().any(|arg| arg == "--background");

    let paths = StoragePaths::detect()
        .unwrap_or_else(|_| StoragePaths::from_root(StorageMode::Portable, "data".into()));
    let engine = Arc::new(SlingEngine::bootstrap(paths).expect("failed to bootstrap SlingEngine"));
    let platform = Arc::new(WindowsPlatform::new());
    let rescan_flag = Arc::new(AtomicBool::new(true));

    // 2. Debounced filesystem watcher across Start Menu, Scoop, and Portable roots.
    let watcher_flag = Arc::clone(&rescan_flag);
    let _watcher = engine
        .start_watcher(platform.watched_system_dirs(), move || {
            watcher_flag.store(true, Ordering::SeqCst);
        })
        .ok();

    // 3. Global hotkey + system tray + wake-broadcast receiver on dedicated Win32 thread.
    let (shell_tx, shell_rx) = mpsc::channel::<ShellCommand>();
    let shell_rx = Arc::new(Mutex::new(shell_rx));
    let initial_hotkey = engine.config().hotkey;
    let shell_host = WinShellHost::start(&initial_hotkey, move |cmd| {
        let _ = shell_tx.send(cmd);
    })
    .ok()
    .map(Arc::new);

    let engine_for_app = Arc::clone(&engine);
    let platform_for_app = Arc::clone(&platform);
    let rescan_for_app = Arc::clone(&rescan_flag);
    let shell_host_for_app = shell_host.clone();

    gpui_kit::application()
        .with_assets(SlingAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            sling_ui::bind_keys(cx);

            let window_size = size(px(820.0), px(548.0));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, window_size, cx)),
                titlebar: None,
                window_background: WindowBackgroundAppearance::Blurred,
                kind: WindowKind::Normal,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                focus: !start_hidden,
                show: !start_hidden,
                ..Default::default()
            };

            let trigger_flag = Arc::clone(&rescan_for_app);
            let native_hwnd_slot = Arc::new(Mutex::new(None::<NativeWindowHandle>));
            let hide_slot = Arc::clone(&native_hwnd_slot);
            let host_for_hk = shell_host_for_app.clone();

            let callbacks = LauncherCallbacks {
                on_rescan: Arc::new(move || {
                    trigger_flag.store(true, Ordering::SeqCst);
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
                is_autostart_enabled: Arc::new(is_autostart_enabled),
                set_autostart_enabled: Arc::new(|enabled| {
                    set_autostart_enabled(enabled).map_err(|e| e.to_string())
                }),
                resolve_volume_serial: Arc::new(volume_serial_for_path),
            };

            let engine_for_view = Arc::clone(&engine_for_app);
            let executor_for_view: Arc<dyn AppExecutor> = platform_for_app.clone();
            let hwnd_capture = Arc::clone(&native_hwnd_slot);

            let (window_handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
                Theme::change(ThemeMode::Dark, Some(window), cx);
                if let Ok(raw_handle) = HasWindowHandle::window_handle(window)
                    && let Some(native) = NativeWindowHandle::from_window_handle(raw_handle)
                {
                    native.apply_rounded_corners();
                    if !start_hidden {
                        native.position_on_cursor_monitor();
                    }
                    if let Ok(mut guard) = hwnd_capture.lock() {
                        *guard = Some(native);
                    }
                }
                cx.new(|cx| {
                    SlingLauncher::new(engine_for_view, executor_for_view, callbacks, window, cx)
                })
            })
            .expect("failed to open Sling window");

            // 4. Shell command loop (global hotkey, system tray, single-instance wake).
            let shell_rx_bg = Arc::clone(&shell_rx);
            let hwnd_for_shell = Arc::clone(&native_hwnd_slot);
            let rescan_from_shell = Arc::clone(&rescan_for_app);
            let weak_view_shell = view.downgrade();

            cx.spawn(async move |cx| {
                loop {
                    let pending: Vec<ShellCommand> = shell_rx_bg
                        .lock()
                        .map(|rx| rx.try_iter().collect())
                        .unwrap_or_default();

                    for cmd in pending {
                        let native = hwnd_for_shell.lock().ok().and_then(|g| *g);
                        match cmd {
                            ShellCommand::ToggleWindow => {
                                if let Some(hwnd) = native {
                                    if hwnd.is_visible() {
                                        hwnd.hide();
                                    } else {
                                        show_launcher_window(
                                            hwnd,
                                            window_handle,
                                            &weak_view_shell,
                                            cx,
                                        );
                                    }
                                }
                            }
                            ShellCommand::ShowWindow => {
                                if let Some(hwnd) = native {
                                    show_launcher_window(hwnd, window_handle, &weak_view_shell, cx);
                                }
                            }
                            ShellCommand::ToggleGrid => {
                                if let Some(hwnd) = native {
                                    show_launcher_window(hwnd, window_handle, &weak_view_shell, cx);
                                }
                                let _ = window_handle.update(cx, |_, _, cx| {
                                    if let Some(v) = weak_view_shell.upgrade() {
                                        v.update(cx, |l, cx| l.toggle_view_mode(cx));
                                    }
                                });
                            }
                            ShellCommand::OpenSettings => {
                                if let Some(hwnd) = native {
                                    show_launcher_window(hwnd, window_handle, &weak_view_shell, cx);
                                }
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    if let Some(v) = weak_view_shell.upgrade() {
                                        v.update(cx, |l, cx| l.open_settings(window, cx));
                                    }
                                });
                            }
                            ShellCommand::Rescan => {
                                rescan_from_shell.store(true, Ordering::SeqCst);
                            }
                            ShellCommand::ToggleAutostart => {
                                let next = !is_autostart_enabled();
                                let _ = set_autostart_enabled(next);
                            }
                            ShellCommand::Quit => {
                                cx.update(|cx| cx.quit());
                                return;
                            }
                        }
                    }

                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
            })
            .detach();

            // 5. Background reconciliation (with live USB volume serial mapping) + icon warm-up.
            let engine_bg = Arc::clone(&engine_for_app);
            let platform_bg = Arc::clone(&platform_for_app);
            let flag_bg = Arc::clone(&rescan_for_app);
            let weak_view = view.downgrade();

            cx.spawn(async move |cx| {
                loop {
                    if flag_bg.swap(false, Ordering::SeqCst) {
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
                        if let Ok(snapshot) = refreshed {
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
                        } else {
                            let _ = weak_view.update(cx, |view, cx| view.set_scanning(false, cx));
                        }
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                }
            })
            .detach();
        });
}

fn show_launcher_window(
    hwnd: NativeWindowHandle,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: &gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    hwnd.position_on_cursor_monitor();
    hwnd.show_and_focus();
    let _ = window_handle.update(cx, |_, window, cx| {
        if let Some(view) = weak_view.upgrade() {
            view.update(cx, |launcher, cx| {
                launcher.prepare_for_show(window, cx);
            });
        }
    });
}

fn spawn_icon_warmup(
    engine: Arc<SlingEngine>,
    platform: Arc<WindowsPlatform>,
    snapshot: Arc<IndexSnapshot>,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let entries: Vec<_> = snapshot
        .entries
        .iter()
        .filter(|app| {
            !app.hidden
                && app.entry.source != sling_core::SourceKind::Command
                && engine.cached_icon_path(&app.entry).is_none()
        })
        .map(|app| app.entry.clone())
        .collect();
    if entries.is_empty() {
        return;
    }

    cx.spawn(async move |cx| {
        for chunk in entries.chunks(ICON_PREFETCH_BATCH_SIZE) {
            let batch = chunk.to_vec();
            let eng = Arc::clone(&engine);
            let plat = Arc::clone(&platform);
            let extracted_any = cx
                .background_executor()
                .spawn(async move {
                    let mut count = 0usize;
                    for entry in &batch {
                        if let Ok(Some(_)) = eng.ensure_icon_cached(entry, plat.as_ref()) {
                            count += 1;
                        }
                    }
                    count > 0
                })
                .await;
            if extracted_any
                && weak_view
                    .update(cx, |view, cx| view.refresh_icons(cx))
                    .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

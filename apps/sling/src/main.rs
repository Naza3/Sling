#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use gpui_kit::{
    AppContext as _, Styled as _, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use raw_window_handle::HasWindowHandle;
use sling_core::{
    AppExecutor, JsonHttpClient, ResidencyMode, SecretStore as _, StorageMode, StoragePaths,
    ThemePreference,
};
use sling_engine::{EngineVolumeMount, IndexSnapshot, SlingEngine};
use sling_ui::{
    BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, LauncherCallbacks, SlingAssets, SlingLauncher,
    gpui_backdrop,
};
use sling_win::{
    DpapiSecretStore, NativeWindowHandle, ShellCommand, SingleInstanceGuard, WinHttpClient,
    WinShellHost, WindowsPlatform, enumerate_drive_volumes, is_autostart_enabled,
    set_autostart_enabled, volume_serial_for_path,
};

const ICON_PREFETCH_BATCH_SIZE: usize = 16;
const ICON_WORKER_THREADS: usize = 4;
const AI_API_KEY_SECRET_NAME: &str = "ai_api_key";

/// Zero-polling async event queue woken directly from Win32 / watcher OS threads.
struct AsyncSignalQueue<T> {
    inner: Mutex<(VecDeque<T>, Option<Waker>)>,
}

impl<T> AsyncSignalQueue<T> {
    fn new() -> Self {
        Self {
            inner: Mutex::new((VecDeque::new(), None)),
        }
    }

    fn push(&self, item: T) {
        let waker = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.0.push_back(item);
            guard.1.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    async fn next(&self) -> T {
        poll_fn(|cx| {
            let Ok(mut guard) = self.inner.lock() else {
                return Poll::Pending;
            };
            if let Some(item) = guard.0.pop_front() {
                Poll::Ready(item)
            } else {
                guard.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

/// Zero-polling coalescing async flag for background rescan signals.
struct AsyncFlag {
    inner: Mutex<(bool, Option<Waker>)>,
}

impl AsyncFlag {
    fn new(initial: bool) -> Self {
        Self {
            inner: Mutex::new((initial, None)),
        }
    }

    fn trigger(&self) {
        let waker = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.0 = true;
            guard.1.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    async fn wait(&self) {
        poll_fn(|cx| {
            let Ok(mut guard) = self.inner.lock() else {
                return Poll::Pending;
            };
            if guard.0 {
                guard.0 = false;
                Poll::Ready(())
            } else {
                guard.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

fn main() {
    // 1. Single-instance guard: if Sling is already running, wake it and exit immediately.
    let _single_instance = match SingleInstanceGuard::acquire_or_wake() {
        Ok(Some(guard)) => guard,
        Ok(None) | Err(_) => return,
    };

    let start_hidden = std::env::args().any(|arg| arg == "--background");

    let paths = StoragePaths::detect()
        .unwrap_or_else(|_| StoragePaths::from_root(StorageMode::Portable, "data".into()));
    let engine = match SlingEngine::bootstrap(paths) {
        Ok(engine) => Arc::new(engine),
        Err(err) => {
            eprintln!("failed to bootstrap SlingEngine: {err}");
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
        .ok()
        .map(Arc::new);

    // 3. Global hotkey + system tray + wake-broadcast receiver on dedicated Win32 thread.
    let shell_queue = Arc::new(AsyncSignalQueue::<ShellCommand>::new());
    let shell_queue_tx = Arc::clone(&shell_queue);
    let initial_cfg = engine.config();
    let shell_host = WinShellHost::start(
        &initial_cfg.hotkey,
        initial_cfg.residency_mode.shows_tray(),
        move |cmd| {
            shell_queue_tx.push(cmd);
        },
    )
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
            let window_size = size(
                px(BASE_WINDOW_WIDTH * init_scale),
                px(BASE_WINDOW_HEIGHT * init_scale),
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, window_size, cx)),
                titlebar: None,
                window_background: gpui_backdrop(boot_cfg.backdrop),
                kind: WindowKind::Normal,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                focus: !start_hidden,
                show: !start_hidden,
                ..Default::default()
            };

            let trigger_signal = Arc::clone(&rescan_for_app);
            let native_hwnd_slot = Arc::new(Mutex::new(None::<NativeWindowHandle>));
            let hide_slot = Arc::clone(&native_hwnd_slot);
            let backdrop_slot = Arc::clone(&native_hwnd_slot);
            let topmost_slot = Arc::clone(&native_hwnd_slot);
            let resize_slot = Arc::clone(&native_hwnd_slot);
            let host_for_hk = shell_host_for_app.clone();
            let host_for_residency = shell_host_for_app.clone();
            let watcher_for_cb = watcher_for_app.clone();
            let secret_store = Arc::new(DpapiSecretStore::new(&engine_for_app.paths().root_dir));
            let secret_has = Arc::clone(&secret_store);
            let secret_load = Arc::clone(&secret_store);
            let secret_save = Arc::clone(&secret_store);
            let http_client: Arc<dyn JsonHttpClient> = Arc::new(WinHttpClient::new());

            let callbacks = LauncherCallbacks {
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
                    native.apply_rounded_corners();
                    let _ = native.apply_backdrop(initial_backdrop, initial_dark);
                    native.set_always_on_top(initial_always_on_top);
                    if !start_hidden {
                        native.position_on_cursor_monitor(initial_always_on_top);
                    }
                    if let Ok(mut guard) = hwnd_capture.lock() {
                        *guard = Some(native);
                    }
                }
                let view = cx.new(|cx| {
                    SlingLauncher::new(engine_for_view, executor_for_view, callbacks, window, cx)
                });
                built_view = Some(view.clone());
                // Clear `gpui-component`'s opaque RootPlugin background so Windows 11 DWM
                // Acrylic / Mica / Blur frosted glass shines cleanly through the client area.
                cx.new(|cx| {
                    gpui_kit::base::Root::new(view, window, cx).bg(gpui_kit::transparent_black())
                })
            }) else {
                eprintln!("failed to open Sling window");
                cx.quit();
                return;
            };
            let window_handle: gpui_kit::AnyWindowHandle = window_handle.into();
            let Some(view) = built_view else {
                cx.quit();
                return;
            };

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
                                    window_handle,
                                    &weak_view_shell,
                                    cx,
                                );
                            }
                            let _ = window_handle.update(cx, |_, _, cx| {
                                if let Some(v) = weak_view_shell.upgrade() {
                                    v.update(cx, |l, cx| l.toggle_view_mode(cx));
                                }
                            });
                        }
                        ShellCommand::OpenSettings => {
                            if let Some(hwnd) = native {
                                let cfg = engine_from_shell.config();
                                show_launcher_window(
                                    hwnd,
                                    &cfg,
                                    window_handle,
                                    &weak_view_shell,
                                    cx,
                                );
                            }
                            let _ = window_handle.update(cx, |_, window, cx| {
                                if let Some(v) = weak_view_shell.upgrade() {
                                    v.update(cx, |l, cx| l.open_settings(window, cx));
                                }
                            });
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
                            let _ = weak_view.update(cx, |view, cx| {
                                view.report_error(format!("后台扫描失败: {err}"), cx);
                            });
                        }
                    }
                }
            })
            .detach();
        });
}

fn show_launcher_window(
    hwnd: NativeWindowHandle,
    cfg: &sling_core::SlingConfig,
    window_handle: gpui_kit::AnyWindowHandle,
    weak_view: &gpui_kit::WeakEntity<SlingLauncher>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let scale = cfg.ui_scale();
    let full_h = BASE_WINDOW_HEIGHT * scale;
    hwnd.position_and_size_on_cursor_monitor(
        BASE_WINDOW_WIDTH * scale,
        full_h,
        full_h,
        cfg.always_on_top,
    );
    hwnd.show_and_focus(cfg.always_on_top);
    // Re-apply DWM/Win10 backdrop after ShowWindow so `--background` cold-start windows
    // reliably receive Win10 SetWindowCompositionAttribute blur on first reveal.
    let _ = hwnd.apply_backdrop(cfg.backdrop, cfg.theme != ThemePreference::Light);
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
    // Prioritize pinned & frequently-launched apps first so visible top-fold icons appear in <150ms.
    let mut ranked: Vec<_> = snapshot
        .entries
        .iter()
        .filter(|app| {
            !app.hidden
                && app.entry.source != sling_core::SourceKind::Command
                && engine.memory_cached_icon_path(&app.entry).is_none()
        })
        .collect();
    if ranked.is_empty() {
        return;
    }
    ranked.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.launch_count.cmp(&a.launch_count))
            .then_with(|| a.entry.name.cmp(&b.entry.name))
    });
    let entries: Vec<_> = ranked.into_iter().map(|app| app.entry.clone()).collect();

    cx.spawn(async move |cx| {
        for chunk in entries.chunks(ICON_PREFETCH_BATCH_SIZE) {
            let batch = chunk.to_vec();
            let eng = Arc::clone(&engine);
            let plat = Arc::clone(&platform);
            let extracted_any = cx
                .background_executor()
                .spawn(async move {
                    let per_worker = batch.len().div_ceil(ICON_WORKER_THREADS).max(1);
                    let extracted = std::sync::atomic::AtomicUsize::new(0);
                    std::thread::scope(|scope| {
                        for slice in batch.chunks(per_worker) {
                            let eng_ref = &eng;
                            let plat_ref = &plat;
                            let extracted_ref = &extracted;
                            scope.spawn(move || {
                                for entry in slice {
                                    if let Ok(Some(_)) =
                                        eng_ref.ensure_icon_cached(entry, plat_ref.as_ref())
                                    {
                                        extracted_ref
                                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    }
                                }
                            });
                        }
                    });
                    extracted.load(std::sync::atomic::Ordering::Relaxed) > 0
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

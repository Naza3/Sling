use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use sling_core::{SlingConfig, StoragePaths, log_error, log_info, log_warn};
use sling_engine::{DirectoryWatcher, EngineVolumeMount, SlingEngine};
use sling_ui::SlingLauncher;
use sling_win::{
    BackgroundIoGuard, ShellCommand, WinShellHost, WindowsPlatform, cleanup_post_update_artifacts,
    detect_system_locale, enumerate_drive_volumes,
};

use crate::runtime::{
    AsyncFlag, AsyncSignalQueue, INITIAL_ICON_WARMUP_LIMIT, IdleMemoryCompactor, spawn_icon_warmup,
};

/// Result of early config/hotkey initialization executed before GPUI/DirectWrite/SQLite boot.
pub(crate) struct EarlyShellBoot {
    pub(crate) early_cfg_loaded: Option<SlingConfig>,
    pub(crate) system_locale: String,
    pub(crate) shell_queue: Arc<AsyncSignalQueue<ShellCommand>>,
    pub(crate) shell_host: Option<Arc<WinShellHost>>,
    pub(crate) shell_ms: u128,
}

/// Loads tiny `config.toml` (< 2 KiB) and binds `WinShellHost` (global hotkey/tray/wake) BEFORE
/// GPUI/DirectWrite/D3D11 and SQLite initialize so early `Alt+Space` presses right after reboot
/// are never dropped. On transient OS read errors, uses defaults only for the temporary shell
/// host and leaves `early_cfg_loaded = None` so `SlingEngine::bootstrap` retries safely.
pub(crate) fn init_early_shell_host(paths: &StoragePaths, boot_started: Instant) -> EarlyShellBoot {
    let early_cfg_loaded = match SlingConfig::load_or_default(&paths.config_file) {
        Ok(cfg) => Some(cfg),
        Err(err) => {
            log_warn(&format!(
                "early config read failed, retrying during bootstrap: {err}"
            ));
            None
        }
    };
    let shell_init_cfg = early_cfg_loaded.clone().unwrap_or_default();
    let system_locale = detect_system_locale();
    let initial_lang = shell_init_cfg.language.resolve(&system_locale);
    let shell_queue = Arc::new(AsyncSignalQueue::<ShellCommand>::new());
    let shell_queue_tx = Arc::clone(&shell_queue);
    let shell_host = WinShellHost::start(
        &shell_init_cfg.hotkey,
        shell_init_cfg.residency_mode.shows_tray(),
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
    EarlyShellBoot {
        early_cfg_loaded,
        system_locale,
        shell_queue,
        shell_host,
        shell_ms,
    }
}

const CACHED_RESCAN_GRACE_FG: Duration = Duration::from_millis(900);
/// Delay automatic background-boot rescans past Windows logon disk/Defender storm when a cached
/// snapshot is already loaded; filesystem watcher events & manual rescans still run immediately.
const CACHED_RESCAN_GRACE_BG: Duration = Duration::from_secs(15);

/// Single-mutex state machine preventing lost-watch TOCTOU races between startup watcher
/// initialization and early `on_watch_dir` calls.
pub(crate) enum WatcherState {
    Pending(Vec<PathBuf>),
    Ready(Arc<DirectoryWatcher>),
}

impl WatcherState {
    pub(crate) fn new() -> Self {
        Self::Pending(Vec::new())
    }

    pub(crate) fn watch_or_queue(slot: &Mutex<Self>, dir: &Path) {
        let ready = {
            let Ok(mut guard) = slot.lock() else {
                return;
            };
            match &mut *guard {
                Self::Pending(dirs) => {
                    dirs.push(dir.to_path_buf());
                    None
                }
                Self::Ready(watcher) => Some(Arc::clone(watcher)),
            }
        };
        if let Some(watcher) = ready {
            watcher.watch_dir(dir);
        }
    }
}

/// Starts directory watching, post-update artifact cleanup, and Top-32 RAM icon preloading off
/// the startup critical path under low Windows background I/O priority.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_deferred_watcher_and_cleanup(
    engine: Arc<SlingEngine>,
    platform: Arc<WindowsPlatform>,
    rescan_signal: Arc<AsyncFlag>,
    watcher_state: Arc<Mutex<WatcherState>>,
    cleanup_updates_dir: PathBuf,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    cx: &gpui_kit::App,
) {
    cx.spawn(async move |cx| {
        let preloaded = cx
            .background_executor()
            .spawn(async move {
                let _bg = BackgroundIoGuard::enter();
                cleanup_post_update_artifacts(&cleanup_updates_dir, env!("CARGO_PKG_VERSION"));
                match engine.start_watcher(platform.watched_system_dirs(), move || {
                    rescan_signal.trigger();
                }) {
                    Ok(w) => {
                        let w = Arc::new(w);
                        let queued = {
                            match watcher_state.lock() {
                                Ok(mut guard) => match std::mem::replace(
                                    &mut *guard,
                                    WatcherState::Ready(Arc::clone(&w)),
                                ) {
                                    WatcherState::Pending(dirs) => dirs,
                                    WatcherState::Ready(_) => Vec::new(),
                                },
                                Err(_) => Vec::new(),
                            }
                        };
                        for dir in queued {
                            w.watch_dir(&dir);
                        }
                    }
                    Err(err) => {
                        log_warn(&format!("failed to start directory watcher: {err}"));
                    }
                }
                let snap = engine.snapshot();
                engine.preload_top_icon_bytes(&snap, INITIAL_ICON_WARMUP_LIMIT)
            })
            .await;
        if preloaded > 0 {
            let _ = weak_view.update(cx, |view, cx| view.refresh_icons(cx));
        }
    })
    .detach();
}

/// Runs the event-driven background reconciliation loop + capped top-32 icon warm-up.
///
/// When cached entries already exist, defers the initial rescan past Frame 1 so D3D11
/// presentation and the user's immediate keystroke get 100% uncontested CPU & SSD I/O.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_background_rescan_loop(
    engine: Arc<SlingEngine>,
    platform: Arc<WindowsPlatform>,
    rescan_signal: Arc<AsyncFlag>,
    manual_rescan: Arc<AtomicBool>,
    idle_trim: IdleMemoryCompactor,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    cached_entries: usize,
    start_hidden: bool,
    boot_started: Instant,
    cx: &gpui_kit::App,
) {
    let initial_scan_queued = Arc::new(AtomicBool::new(cached_entries == 0));

    if cached_entries > 0 {
        let grace_sig = Arc::clone(&rescan_signal);
        let grace_queued = Arc::clone(&initial_scan_queued);
        let grace_delay = if start_hidden {
            CACHED_RESCAN_GRACE_BG
        } else {
            CACHED_RESCAN_GRACE_FG
        };
        cx.spawn(async move |cx| {
            cx.background_executor().timer(grace_delay).await;
            if !grace_queued.swap(true, Ordering::SeqCst) {
                grace_sig.trigger();
            }
        })
        .detach();
    }

    cx.spawn(async move |cx| {
        let mut logged_first_scan = false;
        let logged_first_warmup = Arc::new(AtomicBool::new(false));
        loop {
            rescan_signal.wait().await;
            initial_scan_queued.store(true, Ordering::SeqCst);
            let is_manual = manual_rescan.swap(false, Ordering::SeqCst);
            if logged_first_scan || cached_entries == 0 || is_manual {
                let _ = weak_view.update(cx, |view, cx| view.set_scanning(true, cx));
            }
            let eng = Arc::clone(&engine);
            let plat = Arc::clone(&platform);
            let refreshed = cx
                .background_executor()
                .spawn(async move {
                    let mounts: Vec<EngineVolumeMount> = enumerate_drive_volumes()
                        .into_iter()
                        .map(|(drive_root, serial)| EngineVolumeMount { drive_root, serial })
                        .collect();
                    if is_manual {
                        eng.refresh_with_volumes(&[plat.as_ref()], mounts)
                    } else {
                        let bg_plat = plat.as_background_discoverer();
                        eng.refresh_with_volumes_in_scope(&[&bg_plat], mounts, |run| {
                            let _bg = BackgroundIoGuard::enter();
                            run();
                        })
                    }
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
                            "first_scan_done: total_since_boot_ms={} scan_duration_ms={} entries={} pe_hits={} pe_misses={}",
                            boot_started.elapsed().as_millis(),
                            snapshot.scan_duration_ms,
                            snapshot.entries.len(),
                            snapshot.pe_cache_hits,
                            snapshot.pe_cache_misses,
                        ));
                    }
                    spawn_icon_warmup(
                        Arc::clone(&engine),
                        Arc::clone(&platform),
                        snapshot,
                        weak_view.clone(),
                        boot_started,
                        Arc::clone(&logged_first_warmup),
                        idle_trim.clone(),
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
}

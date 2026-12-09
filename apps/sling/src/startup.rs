use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use sling_core::{log_info, log_warn};
use sling_engine::{DirectoryWatcher, EngineVolumeMount, SlingEngine};
use sling_ui::SlingLauncher;
use sling_win::{WindowsPlatform, cleanup_post_update_artifacts, enumerate_drive_volumes};

use crate::runtime::{AsyncFlag, IdleMemoryCompactor, spawn_icon_warmup};

const CACHED_RESCAN_GRACE_FG: Duration = Duration::from_millis(900);
const CACHED_RESCAN_GRACE_BG: Duration = Duration::from_millis(150);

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

/// Starts directory watching and post-update artifact cleanup off the startup critical path.
pub(crate) fn spawn_deferred_watcher_and_cleanup(
    engine: Arc<SlingEngine>,
    platform: Arc<WindowsPlatform>,
    rescan_signal: Arc<AsyncFlag>,
    watcher_state: Arc<Mutex<WatcherState>>,
    cleanup_updates_dir: PathBuf,
    cx: &gpui_kit::App,
) {
    cx.background_executor()
        .spawn(async move {
            cleanup_post_update_artifacts(&cleanup_updates_dir, env!("CARGO_PKG_VERSION"));
            match engine.start_watcher(platform.watched_system_dirs(), move || {
                rescan_signal.trigger();
            }) {
                Ok(w) => {
                    let w = Arc::new(w);
                    let queued = {
                        let Ok(mut guard) = watcher_state.lock() else {
                            return;
                        };
                        match std::mem::replace(&mut *guard, WatcherState::Ready(Arc::clone(&w))) {
                            WatcherState::Pending(dirs) => dirs,
                            WatcherState::Ready(_) => Vec::new(),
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

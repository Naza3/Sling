use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::task::{Poll, Waker};
use std::time::Instant;

use sling_core::{
    StorageMode, StoragePaths, init_file_logger, is_safe_apply_update_target, log_error, log_info,
};
use sling_engine::{IndexSnapshot, SlingEngine};
use sling_ui::SlingLauncher;
use sling_win::{WindowsPlatform, parse_apply_update_args, run_apply_update_helper};

const ICON_PREFETCH_BATCH_SIZE: usize = 16;
const ICON_WORKER_THREADS: usize = 4;

/// Zero-polling async event queue woken directly from Win32 / watcher OS threads.
pub struct AsyncSignalQueue<T> {
    inner: Mutex<(VecDeque<T>, Option<Waker>)>,
}

impl<T> AsyncSignalQueue<T> {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new((VecDeque::new(), None)),
        }
    }

    pub fn push(&self, item: T) {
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

    pub async fn next(&self) -> T {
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
pub struct AsyncFlag {
    inner: Mutex<(bool, Option<Waker>)>,
}

impl AsyncFlag {
    pub fn new(initial: bool) -> Self {
        Self {
            inner: Mutex::new((initial, None)),
        }
    }

    pub fn trigger(&self) {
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

    pub async fn wait(&self) {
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

pub fn spawn_icon_warmup(
    engine: Arc<SlingEngine>,
    platform: Arc<WindowsPlatform>,
    snapshot: Arc<IndexSnapshot>,
    weak_view: gpui_kit::WeakEntity<SlingLauncher>,
    boot_started: Instant,
    logged_first_warmup: Arc<AtomicBool>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let warmup_started = Instant::now();
    let mut ranked: Vec<_> = snapshot
        .entries
        .iter()
        .filter(|app| {
            !app.hidden
                && app.entry.source != sling_core::SourceKind::Command
                && engine.memory_cached_icon_path(&app.entry).is_none()
                && !app
                    .entry
                    .icon_key
                    .as_ref()
                    .is_some_and(|k| engine.icons().is_known_missing(k))
        })
        .collect();
    if ranked.is_empty() {
        if !logged_first_warmup.swap(true, Ordering::SeqCst) {
            log_info(&format!(
                "icon_warmup_done: total_since_boot_ms={} duration_ms=0 extracted=0",
                boot_started.elapsed().as_millis()
            ));
        }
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
        let mut total_extracted = 0usize;
        for chunk in entries.chunks(ICON_PREFETCH_BATCH_SIZE) {
            let batch = chunk.to_vec();
            let eng = Arc::clone(&engine);
            let plat = Arc::clone(&platform);
            let extracted_batch = cx
                .background_executor()
                .spawn(async move {
                    let per_worker = batch.len().div_ceil(ICON_WORKER_THREADS).max(1);
                    let extracted = AtomicUsize::new(0);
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
                                        extracted_ref.fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                            });
                        }
                    });
                    extracted.load(Ordering::Relaxed)
                })
                .await;
            total_extracted += extracted_batch;
            if extracted_batch > 0
                && weak_view
                    .update(cx, |view, cx| view.refresh_icons(cx))
                    .is_err()
            {
                break;
            }
        }
        if !logged_first_warmup.swap(true, Ordering::SeqCst) {
            log_info(&format!(
                "icon_warmup_done: total_since_boot_ms={} duration_ms={} extracted={total_extracted}",
                boot_started.elapsed().as_millis(),
                warmup_started.elapsed().as_millis(),
            ));
        }
    })
    .detach();
}

/// Dispatches `--apply-update` post-exit self-update swapper mode before acquiring the single-instance lock.
///
/// Returns `true` when this process ran as the update helper (caller should exit immediately);
/// exits with status code `1` on malformed arguments or swap failure so failures are observable.
pub fn maybe_run_apply_update_helper() -> bool {
    match parse_apply_update_args(std::env::args()) {
        Ok(Some(req)) => {
            if let Err(err) = run_apply_update_helper(&req) {
                init_helper_logger(Some(&req.target_exe));
                log_error(&format!("apply-update helper failed: {err}"));
                std::process::exit(1);
            }
            true
        }
        Err(bad_args) => {
            init_helper_logger(None);
            log_error(&format!("invalid apply-update invocation: {bad_args}"));
            std::process::exit(1);
        }
        Ok(None) => false,
    }
}

fn init_helper_logger(target_exe: Option<&std::path::Path>) {
    // Preserve 5A Self-Portable isolation: resolve log dir from the target install folder
    // (where `portable` / `data/` lives) rather than the staged `data/updates/vX.Y.Z/` subfolder.
    if let Some(target) = target_exe.filter(|p| is_safe_apply_update_target(p))
        && let Some(target_dir) = target.parent()
        && let Ok(paths) = StoragePaths::detect_for_dir(target_dir)
    {
        init_file_logger(paths.log_file());
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(ver_dir) = exe.parent()
        && let Some(updates_dir) = ver_dir.parent()
        && updates_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("updates"))
        && let Some(data_dir) = updates_dir.parent()
        && data_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("data"))
    {
        let paths = StoragePaths::from_root(StorageMode::Portable, data_dir.to_path_buf());
        init_file_logger(paths.log_file());
        return;
    }
    if let Ok(paths) = StoragePaths::detect() {
        init_file_logger(paths.log_file());
    }
}

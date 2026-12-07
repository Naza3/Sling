use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use sling_core::{SlingError, SlingResult};

/// Trailing-edge debounced directory watcher (`ReadDirectoryChangesW` on Windows) that
/// coalesces bursts of filesystem events into a single refresh signal and supports adding
/// new watched portable roots dynamically at runtime.
pub struct DirectoryWatcher {
    watcher: Mutex<RecommendedWatcher>,
    stop_tx: Option<mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl DirectoryWatcher {
    pub fn start(
        dirs: Vec<PathBuf>,
        debounce: Duration,
        on_change: impl Fn() + Send + 'static,
    ) -> SlingResult<Self> {
        let (raw_tx, raw_rx) = mpsc::channel::<()>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();

        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res
                && !event.kind.is_access()
            {
                let _ = raw_tx.send(());
            }
        })
        .map_err(|e| SlingError::Platform(format!("failed to create directory watcher: {e}")))?;

        for dir in dirs {
            if dir.is_dir() {
                let _ = watcher.watch(&dir, RecursiveMode::Recursive);
            }
        }

        let worker = thread::Builder::new()
            .name("sling-fs-debounce".into())
            .spawn(move || {
                let mut last_event: Option<Instant> = None;
                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }
                    let wait = match last_event {
                        Some(ts) => debounce.saturating_sub(ts.elapsed()),
                        None => Duration::from_millis(200),
                    };
                    match raw_rx.recv_timeout(wait) {
                        Ok(()) => {
                            // True trailing-edge debounce: push deadline forward while events arrive.
                            last_event = Some(Instant::now());
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(ts) = last_event
                                && ts.elapsed() >= debounce
                            {
                                last_event = None;
                                on_change();
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(SlingError::Io)?;

        Ok(Self {
            watcher: Mutex::new(watcher),
            stop_tx: Some(stop_tx),
            worker: Some(worker),
        })
    }

    /// Dynamically begins watching a newly added portable root directory.
    pub fn watch_dir(&self, dir: &Path) {
        if dir.is_dir() {
            let _ = self.watcher.lock().watch(dir, RecursiveMode::Recursive);
        }
    }
}

impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn debounces_file_changes_into_refresh_callback() {
        let tmp = tempfile::tempdir().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        let _watcher = DirectoryWatcher::start(
            vec![tmp.path().to_path_buf()],
            Duration::from_millis(80),
            move || {
                hits_clone.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();

        fs::write(tmp.path().join("demo.exe"), b"test").unwrap();
        fs::write(tmp.path().join("demo2.exe"), b"test2").unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        while hits.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(40));
        }

        assert!(
            hits.load(Ordering::SeqCst) >= 1,
            "expected debounced watcher callback to fire"
        );
    }
}

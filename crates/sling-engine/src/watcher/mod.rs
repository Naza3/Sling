mod filter;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use sling_core::{SlingError, SlingResult};

pub use self::filter::WatchFilter;

enum WorkerMsg {
    Changed,
    Stop,
}

/// Trailing-edge debounced directory watcher (`ReadDirectoryChangesExW` on Windows) that
/// coalesces bursts of launch-relevant filesystem events into a single refresh signal and
/// supports adding new watched portable roots dynamically at runtime.
pub struct DirectoryWatcher {
    watcher: Mutex<RecommendedWatcher>,
    filter: WatchFilter,
    worker_tx: Option<mpsc::Sender<WorkerMsg>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl DirectoryWatcher {
    pub fn start(
        dirs: Vec<PathBuf>,
        debounce: Duration,
        on_change: impl Fn() + Send + 'static,
    ) -> SlingResult<Self> {
        let filter = WatchFilter::new(&[], &[]);
        Self::start_filtered(dirs, Vec::new(), debounce, filter, on_change)
    }

    pub fn start_filtered(
        portable_dirs: Vec<PathBuf>,
        system_dirs: Vec<PathBuf>,
        debounce: Duration,
        filter: WatchFilter,
        on_change: impl Fn() + Send + 'static,
    ) -> SlingResult<Self> {
        let (worker_tx, worker_rx) = mpsc::channel::<WorkerMsg>();
        let cb_tx = worker_tx.clone();
        let cb_filter = filter.clone();

        let make_handler = move || {
            let tx = cb_tx.clone();
            let flt = cb_filter.clone();
            move |res: Result<Event, notify::Error>| {
                if let Ok(event) = res
                    && flt.is_relevant_event(&event)
                {
                    let _ = tx.send(WorkerMsg::Changed);
                }
            }
        };

        // Opt into Windows `ReadDirectoryChangesExW` (Win10 1709+) so the kernel distinguishes
        // `CreateKind::Folder`/`File` and `RemoveKind::Folder`/`File` natively.
        let ext_cfg = Config::default().with_windows_extended_information(true);
        let mut watcher = RecommendedWatcher::new(make_handler(), ext_cfg)
            .or_else(|_| RecommendedWatcher::new(make_handler(), Config::default()))
            .map_err(|e| {
                SlingError::Platform(format!("failed to create directory watcher: {e}"))
            })?;

        for (dir, apply_ignored_dirs) in portable_dirs
            .into_iter()
            .map(|d| (d, true))
            .chain(system_dirs.into_iter().map(|d| (d, false)))
        {
            if dir.is_dir() && !filter.is_excluded(&dir) {
                filter.add_watched_root(&dir, apply_ignored_dirs);
                let _ = watcher.watch(&dir, RecursiveMode::Recursive);
            }
        }

        let worker = thread::Builder::new()
            .name("sling-fs-debounce".into())
            .spawn(move || {
                let mut last_event: Option<Instant> = None;
                loop {
                    let res = match last_event {
                        Some(ts) => {
                            let wait = debounce.saturating_sub(ts.elapsed());
                            worker_rx.recv_timeout(wait)
                        }
                        None => worker_rx
                            .recv()
                            .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                    };
                    match res {
                        Ok(WorkerMsg::Changed) => {
                            // True trailing-edge debounce: push deadline forward while events arrive.
                            last_event = Some(Instant::now());
                        }
                        Ok(WorkerMsg::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(ts) = last_event
                                && ts.elapsed() >= debounce
                            {
                                last_event = None;
                                on_change();
                            }
                        }
                    }
                }
            })
            .map_err(SlingError::Io)?;

        Ok(Self {
            watcher: Mutex::new(watcher),
            filter,
            worker_tx: Some(worker_tx),
            worker: Some(worker),
        })
    }

    /// Dynamically begins watching a newly added or re-enabled portable root directory.
    pub fn watch_dir(&self, dir: &Path) {
        if dir.is_dir() && !self.filter.is_excluded(dir) {
            self.filter.add_watched_root(dir, true);
            let _ = self.watcher.lock().watch(dir, RecursiveMode::Recursive);
        }
    }
}

impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.worker_tx.take() {
            let _ = tx.send(WorkerMsg::Stop);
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

    use notify::EventKind;
    use notify::event::{
        AccessKind, CreateKind, DataChange, Flag, MetadataKind, ModifyKind, RemoveKind, RenameMode,
    };
    use sling_core::normalize_windows_path;

    use super::*;

    fn event_with(kind: EventKind, path: PathBuf) -> Event {
        Event {
            kind,
            paths: vec![path],
            attrs: Default::default(),
        }
    }

    #[test]
    fn filter_blocks_self_data_and_noise_while_catching_real_changes_and_edge_cases() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Portable");
        let start_menu = tmp.path().join("StartMenu");
        let sling_data = root.join("sling").join("data");
        let new_app_dir = root.join("Everything-1.4.1.1024.x64");
        let nested_dir = root.join("Dev").join("Sub").join("WizTree");
        fs::create_dir_all(&sling_data).unwrap();
        fs::create_dir_all(&start_menu).unwrap();
        fs::create_dir_all(&new_app_dir).unwrap();
        fs::create_dir_all(&nested_dir).unwrap();

        let filter = WatchFilter::new(
            std::slice::from_ref(&sling_data),
            &[
                "cache".into(),
                "temp".into(),
                "resources".into(),
                "node_modules".into(),
            ],
        );
        filter.add_watched_root(&root, true);
        filter.add_watched_root(&start_menu, false);

        // 1) Self-feedback loop prevention (including verbatim/dot/alias paths).
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            sling_data.join("sling.db-wal"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            sling_data.join("updates").join("v0.2.0").join("sling.exe"),
        )));
        // Alias root projection (e.g. `subst X:` -> canonical `root`): `X:\sling\data\sling.exe` excluded.
        filter.add_watched_root_normalized(r"x:".into(), Some(normalize_windows_path(&root)), true);
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            PathBuf::from(r"X:\sling\data\updates\v0.2.0\sling.exe"),
        )));
        // Sibling prefix overlap (`data2`) MUST NOT be excluded.
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            root.join("sling").join("data2").join("tool.exe"),
        )));

        // 2) Portable app runtime noise & deep browser extension `manifest.json` blocked.
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Any),
            root.join("LocalSend-1.17.0").join("settings.json"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            root.join("LocalSend-1.17.0").join("LOCK"),
        )));
        // Atomic saves / log rotations inside a portable app folder (rel_depth == 2) must NOT fire.
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            root.join("LocalSend-1.17.0").join("app.log.1"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            root.join("App").join("Preferences"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::File),
            root.join("README"),
        )));
        assert!(
            !filter.is_relevant_event(&event_with(
                EventKind::Modify(ModifyKind::Data(DataChange::Any)),
                root.join("ChromePortable")
                    .join("Data")
                    .join("Default")
                    .join("Extensions")
                    .join("ext1")
                    .join("manifest.json"),
            ))
        );
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            root.join("AppA").join("cache").join("helper.exe"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Access(AccessKind::Any),
            root.join("Rufus").join("rufus.exe"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
            root.join("Rufus").join("rufus.exe"),
        )));

        // 3) Real discoverable changes, kernel-typed folders (depth <= 3), root deletion,
        //    buffer-overflow `Flag::Rescan`, `RenameMode::Both`, and Start Menu `resources/`.
        assert!(filter.is_relevant_event(&Event::new(EventKind::Other).set_flag(Flag::Rescan)));
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::Folder),
            root.clone(),
        )));
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            root.join("Rufus").join("rufus.exe"),
        )));
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            root.join("Rufus").join("manifest.json"),
        )));
        assert!(
            filter.is_relevant_event(&event_with(
                EventKind::Modify(ModifyKind::Data(DataChange::Any)),
                root.join("PotPlayer")
                    .join("App")
                    .join("AppInfo")
                    .join("appinfo.ini"),
            ))
        );
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::Folder),
            nested_dir.clone(),
        )));
        // Kernel-typed folder removal catches categorized apps & dot-ext folder names (`MyApp.old`).
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::Folder),
            root.join("MyApp.old"),
        )));
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::Folder),
            root.join("Dev").join("Everything"),
        )));
        // Fallback `RemoveKind::Any` still catches top-level dot-version folders and rejects `.txt`.
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::Any),
            root.join("Dism++10.1.1002.1B"),
        )));
        assert!(!filter.is_relevant_event(&event_with(
            EventKind::Remove(RemoveKind::Any),
            root.join("readme.txt"),
        )));
        // `RenameMode::Both`: hiding `App` -> `.App` still matches via `paths[0]` (`RenameFrom`).
        assert!(filter.is_relevant_event(&Event {
            kind: EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            paths: vec![root.join("OldApp"), root.join(".OldApp")],
            attrs: Default::default(),
        }));
        // Start Menu does NOT apply portable `ignored_dirs` (e.g. `Resources\Tool.lnk`).
        assert!(filter.is_relevant_event(&event_with(
            EventKind::Create(CreateKind::File),
            start_menu.join("Resources").join("Tool.lnk"),
        )));
    }

    #[test]
    fn debounces_file_changes_excludes_self_exe_and_drops_immediately() {
        let tmp = tempfile::tempdir().unwrap();
        let sling_data = tmp.path().join("sling").join("data");
        let staged_dir = sling_data.join("updates").join("v0.2.0");
        fs::create_dir_all(&staged_dir).unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        let filter = WatchFilter::new(std::slice::from_ref(&sling_data), &["cache".into()]);
        let watcher = DirectoryWatcher::start_filtered(
            vec![tmp.path().to_path_buf()],
            Vec::new(),
            Duration::from_millis(80),
            filter,
            move || {
                hits_clone.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();

        // Noise AND discoverable `.exe` inside excluded `sling_data` must NEVER fire callback.
        fs::write(sling_data.join("sling.db-wal"), b"wal").unwrap();
        fs::write(staged_dir.join("sling.exe"), b"MZ").unwrap();
        fs::write(tmp.path().join("settings.json"), b"{}").unwrap();
        thread::sleep(Duration::from_millis(240));
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "excluded data dir (even with .exe) and non-app files must not trigger watcher"
        );

        fs::write(tmp.path().join("demo.exe"), b"test").unwrap();
        fs::write(tmp.path().join("demo2.exe"), b"test2").unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        while hits.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(40));
        }
        assert!(
            hits.load(Ordering::SeqCst) >= 1,
            "expected debounced watcher callback to fire for .exe changes"
        );

        // Dropping with a large debounce must return immediately (never stall or fire post-drop).
        drop(watcher);
        let post_hits = Arc::new(AtomicUsize::new(0));
        let post_hits_c = Arc::clone(&post_hits);
        let slow_watcher = DirectoryWatcher::start_filtered(
            vec![tmp.path().to_path_buf()],
            Vec::new(),
            Duration::from_secs(5),
            WatchFilter::new(std::slice::from_ref(&sling_data), &[]),
            move || {
                post_hits_c.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();
        fs::write(tmp.path().join("demo3.exe"), b"test3").unwrap();
        thread::sleep(Duration::from_millis(50));
        let drop_started = Instant::now();
        drop(slow_watcher);
        assert!(
            drop_started.elapsed() < Duration::from_millis(500),
            "DirectoryWatcher::drop must not block on pending debounce timer"
        );
        assert_eq!(
            post_hits.load(Ordering::SeqCst),
            0,
            "DirectoryWatcher::drop must never fire on_change after stop"
        );
    }
}

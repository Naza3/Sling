use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use gpui_kit::{
    AppContext as _, Bounds, MouseButton, Point, TestAppContext, WindowBounds, WindowOptions, px,
    size,
    test::{ClickOptions, TestWindowExt as _},
};
use sling_core::{
    AppDiscoverer, AppEntry, AppExecutor, AppId, LaunchSpec, SlingResult, SourceKind, StorageMode,
    StoragePaths, UninstallOutcome, ViewMode,
};
use sling_engine::SlingEngine;
use sling_ui::{LauncherCallbacks, SlingLauncher, bind_keys};

struct FixtureDiscoverer;

impl AppDiscoverer for FixtureDiscoverer {
    fn source_name(&self) -> &'static str {
        "fixture"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        Ok(vec![
            AppEntry {
                id: AppId::new("portable::usb::potplayer/potplayermini64.exe"),
                name: "PotPlayer".into(),
                subtitle: "影音工具 · PotPlayerMini64.exe".into(),
                description: "Portable media player".into(),
                source: SourceKind::Portable,
                target_path: PathBuf::from(r"D:\Portable\PotPlayer\PotPlayerMini64.exe"),
                working_dir: PathBuf::from(r"D:\Portable\PotPlayer"),
                version: Some("1.7.22".into()),
                category: Some("影音工具".into()),
                aliases: vec!["player".into()],
                tags: Vec::new(),
                icon_key: None,
                usb_relative: true,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
            AppEntry {
                id: AppId::new("lnk::cloudmusic"),
                name: "网易云音乐".into(),
                subtitle: "已安装 · cloudmusic.exe".into(),
                description: "Cloud Music".into(),
                source: SourceKind::Installed,
                target_path: PathBuf::from(r"C:\Apps\CloudMusic\cloudmusic.exe"),
                working_dir: PathBuf::from(r"C:\Apps\CloudMusic"),
                version: None,
                category: Some("音乐娱乐".into()),
                aliases: Vec::new(),
                tags: Vec::new(),
                icon_key: None,
                usb_relative: false,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
            AppEntry {
                id: AppId::new("portable::usb::7-zip/7zfm.exe"),
                name: "7-Zip".into(),
                subtitle: "文件归档 · 7zFM.exe".into(),
                description: "File archiver".into(),
                source: SourceKind::Portable,
                target_path: PathBuf::from(r"D:\Portable\7-Zip\7zFM.exe"),
                working_dir: PathBuf::from(r"D:\Portable\7-Zip"),
                version: Some("24.08".into()),
                category: Some("文件归档".into()),
                aliases: vec!["zip".into()],
                tags: vec!["x64".into()],
                icon_key: None,
                usb_relative: true,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
            AppEntry {
                id: AppId::new("portable::usb::hexpad/hexpad64.exe"),
                name: "HexPad".into(),
                subtitle: "便携工具 · hexpad64.exe".into(),
                description: "Hex inspector".into(),
                source: SourceKind::Portable,
                target_path: PathBuf::from(r"D:\Portable\HexPad\hexpad64.exe"),
                working_dir: PathBuf::from(r"D:\Portable\HexPad"),
                version: Some("1.2".into()),
                category: Some("Portable".into()),
                aliases: Vec::new(),
                tags: vec!["x64".into()],
                icon_key: None,
                usb_relative: true,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
        ])
    }
}

#[derive(Default)]
struct RecordingExecutor {
    launched: Mutex<Vec<LaunchSpec>>,
    opened_folders: Mutex<Vec<PathBuf>>,
    uninstalled: Mutex<Vec<AppId>>,
    uninstall_options: Mutex<Vec<sling_core::UninstallOptions>>,
    close_calls: Mutex<Vec<sling_core::ProcessCloseMode>>,
    running_procs: Mutex<Vec<sling_core::RunningProcessInfo>>,
    fail_inspect_running: AtomicBool,
    stubborn_graceful_close: AtomicBool,
    block_next_uninstall_toctou: Mutex<Option<Vec<sling_core::RunningProcessInfo>>>,
    cancel_next_uninstall: AtomicBool,
    external_next_uninstall: AtomicBool,
}

impl AppExecutor for RecordingExecutor {
    fn launch(&self, spec: &LaunchSpec) -> SlingResult<()> {
        self.launched.lock().unwrap().push(spec.clone());
        Ok(())
    }

    fn open_containing_folder(&self, target: &Path) -> SlingResult<()> {
        self.opened_folders
            .lock()
            .unwrap()
            .push(target.to_path_buf());
        Ok(())
    }

    fn uninstall_or_trash(
        &self,
        entry: &AppEntry,
        portable_roots: &[sling_core::PortableRoot],
    ) -> SlingResult<UninstallOutcome> {
        self.uninstall_or_trash_with_options(
            entry,
            portable_roots,
            sling_core::UninstallOptions::default(),
        )
    }

    fn uninstall_or_trash_with_options(
        &self,
        entry: &AppEntry,
        _portable_roots: &[sling_core::PortableRoot],
        options: sling_core::UninstallOptions,
    ) -> SlingResult<UninstallOutcome> {
        if let Some(procs) = self.block_next_uninstall_toctou.lock().unwrap().take() {
            return Ok(UninstallOutcome::blocked_running(
                &entry.name,
                procs,
                entry.source == SourceKind::Installed,
            ));
        }
        self.uninstalled.lock().unwrap().push(entry.id.clone());
        self.uninstall_options.lock().unwrap().push(options);
        if self.cancel_next_uninstall.swap(false, Ordering::SeqCst) {
            Ok(UninstallOutcome::cancelled_by_user())
        } else if self.external_next_uninstall.swap(false, Ordering::SeqCst) {
            Ok(UninstallOutcome::apps_settings_opened(&entry.name))
        } else if entry.source == SourceKind::Installed {
            Ok(UninstallOutcome::installer_launched(&entry.name))
        } else {
            Ok(UninstallOutcome::portable_trashed(&entry.name))
        }
    }

    fn inspect_running_processes(
        &self,
        _entry: &AppEntry,
        _portable_roots: &[sling_core::PortableRoot],
    ) -> SlingResult<Vec<sling_core::RunningProcessInfo>> {
        if self.fail_inspect_running.load(Ordering::SeqCst) {
            return Err(sling_core::SlingError::Platform(
                "simulated process snapshot failure".into(),
            ));
        }
        Ok(self.running_procs.lock().unwrap().clone())
    }

    fn close_running_processes(
        &self,
        _entry: &AppEntry,
        _portable_roots: &[sling_core::PortableRoot],
        processes: &[sling_core::RunningProcessInfo],
        mode: sling_core::ProcessCloseMode,
    ) -> SlingResult<sling_core::CloseProcessOutcome> {
        self.close_calls.lock().unwrap().push(mode);
        let mut live = self.running_procs.lock().unwrap();
        if mode == sling_core::ProcessCloseMode::Graceful
            && self.stubborn_graceful_close.load(Ordering::SeqCst)
        {
            return Ok(sling_core::CloseProcessOutcome {
                signaled: processes.len(),
                remaining: live.clone(),
                privilege_blocked: live.iter().any(|p| !p.can_terminate),
            });
        }
        live.retain(|p| !p.can_terminate);
        let remaining = live.clone();
        Ok(sling_core::CloseProcessOutcome {
            signaled: processes.iter().filter(|p| p.can_terminate).count(),
            privilege_blocked: remaining.iter().any(|p| !p.can_terminate),
            remaining,
        })
    }
}

fn setup_engine() -> (tempfile::TempDir, Arc<SlingEngine>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = StoragePaths::from_root(StorageMode::Portable, dir.path().to_path_buf());
    let engine = Arc::new(SlingEngine::bootstrap(paths).expect("bootstrap engine"));
    let fixture = FixtureDiscoverer;
    engine
        .refresh_from(&[&fixture])
        .expect("refresh fixture entries");
    (dir, engine)
}

fn open_launcher(
    cx: &mut TestAppContext,
    engine: Arc<SlingEngine>,
    executor: Arc<dyn AppExecutor>,
    callbacks: LauncherCallbacks,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<SlingLauncher>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(860.0), px(560.0)),
        };
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |window, cx| {
                let view = cx.new(|cx| SlingLauncher::new(engine, executor, callbacks, window, cx));
                view.update(cx, |launcher, cx| launcher.set_scanning(false, cx));
                view
            },
        )
        .expect("open headless sling window")
    })
}

fn settings_window_handle(
    cx: &TestAppContext,
    launcher: &gpui_kit::Entity<SlingLauncher>,
) -> gpui_kit::AnyWindowHandle {
    cx.read(|cx| {
        launcher
            .read(cx)
            .settings_window_handle()
            .expect("standalone Settings window must be open")
    })
}

#[gpui_kit::test]
fn search_pinyin_and_inline_calculator_flow(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, _launcher) = open_launcher(cx, engine, executor, LauncherCallbacks::default());

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("results-scroll").is_some());
        assert!(
            window
                .try_find("portable::usb::potplayer/potplayermini64.exe")
                .is_some()
        );
        assert!(window.try_find("lnk::cloudmusic").is_some());

        // Type Chinese Pinyin initials "wyy" -> matches 网易云音乐, filters out PotPlayer.
        window.input("wyy", cx);
        assert!(window.try_find("lnk::cloudmusic").is_some());
        assert!(
            window
                .try_find("portable::usb::potplayer/potplayermini64.exe")
                .is_none()
        );

        // Escape clears search query and restores list.
        window.press("escape", cx);
        assert!(
            window
                .try_find("portable::usb::potplayer/potplayermini64.exe")
                .is_some()
        );

        // Instant calculator expression renders inline calc-card.
        window.input("128 * 4", cx);
        assert!(window.try_find("calc-card").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ctrl_k_actions_ctrl_g_grid_and_ctrl_comma_settings_flows(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let autostart = Arc::new(AtomicBool::new(false));
    let autostart_read = Arc::clone(&autostart);
    let autostart_write = Arc::clone(&autostart);

    let callbacks = LauncherCallbacks {
        is_autostart_enabled: Arc::new(move || autostart_read.load(Ordering::Relaxed)),
        set_autostart_enabled: Arc::new(move |enabled| {
            autostart_write.store(enabled, Ordering::Relaxed);
            Ok(())
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(cx, engine, executor, callbacks);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(launcher.read(cx).view_mode(), ViewMode::SearchList);

        // Ctrl+K opens Actions popover; Escape dismisses it.
        window.press("ctrl-k", cx);
        assert!(window.try_find("actions-popover").is_some());
        window.press("escape", cx);
        assert!(window.try_find("actions-popover").is_none());

        // Ctrl+G toggles into Portable Category Grid Drawer.
        window.press("ctrl-g", cx);
        assert_eq!(launcher.read(cx).view_mode(), ViewMode::CategoryGrid);
        assert!(window.try_find("grid-scroll").is_some());
        assert!(window.try_find("results-scroll").is_none());
        assert!(
            window
                .try_find("grid-portable::usb::potplayer/potplayermini64.exe")
                .is_some()
        );

        // Ctrl+G toggles cleanly back to SearchList.
        window.press("ctrl-g", cx);
        assert_eq!(launcher.read(cx).view_mode(), ViewMode::SearchList);
        assert!(window.try_find("results-scroll").is_some());

        // Ctrl+, opens standalone resizable Settings window.
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("settings-window-root").is_some());
        window.click("settings-toggle-autostart", cx);
        window.click("settings-close-btn", cx);
    })
    .unwrap();

    cx.run_until_parked();
    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "closing standalone Settings window must destroy its handle cleanly"
    );
    assert!(autostart.load(Ordering::Relaxed));
}

#[gpui_kit::test]
fn ctrl_shift_enter_launches_as_admin_and_theme_persists_to_config(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, _launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks::default(),
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("pot", cx);
        window.press("ctrl-shift-enter", cx);
        window.press("ctrl-t", cx);
    })
    .unwrap();

    cx.run_until_parked();

    let launched = executor.launched.lock().unwrap();
    assert_eq!(launched.len(), 1);
    assert!(
        launched[0].run_as_admin,
        "Ctrl+Shift+Enter must launch with run_as_admin = true"
    );
    assert_eq!(
        engine.config().theme,
        sling_core::ThemePreference::Light,
        "toggling theme via Ctrl+T must persist to config.toml"
    );
}

#[gpui_kit::test]
fn launch_portable_app_sets_working_directory_and_hides_window(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let hidden = Arc::new(AtomicBool::new(false));
    let hidden_write = Arc::clone(&hidden);

    let callbacks = LauncherCallbacks {
        on_hide: Arc::new(move || hidden_write.store(true, Ordering::Relaxed)),
        ..LauncherCallbacks::default()
    };

    let (handle, _launcher) = open_launcher(
        cx,
        engine,
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("pot", cx);
        window.click("portable::usb::potplayer/potplayermini64.exe", cx);
    })
    .unwrap();

    cx.run_until_parked();

    let launched = executor.launched.lock().unwrap();
    assert_eq!(launched.len(), 1);
    assert_eq!(
        launched[0].target_path,
        PathBuf::from(r"D:\Portable\PotPlayer\PotPlayerMini64.exe")
    );
    assert_eq!(
        launched[0].working_dir.as_deref(),
        Some(Path::new(r"D:\Portable\PotPlayer"))
    );
    assert!(
        hidden.load(Ordering::Relaxed),
        "launcher should auto-hide after successful app launch"
    );
}

#[gpui_kit::test]
fn ui_scale_font_size_topmost_backdrop_opacity_and_residency_persist(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let last_backdrop = Arc::new(Mutex::new(None));
    let last_backdrop_w = Arc::clone(&last_backdrop);
    let last_topmost = Arc::new(Mutex::new(None));
    let last_topmost_w = Arc::clone(&last_topmost);
    let last_residency = Arc::new(Mutex::new(None));
    let last_residency_w = Arc::clone(&last_residency);

    let callbacks = LauncherCallbacks {
        on_backdrop_change: Arc::new(move |style, dark| {
            *last_backdrop_w.lock().unwrap() = Some((style, dark));
            true
        }),
        on_always_on_top_change: Arc::new(move |enabled| {
            *last_topmost_w.lock().unwrap() = Some(enabled);
        }),
        on_residency_change: Arc::new(move |mode| {
            *last_residency_w.lock().unwrap() = Some(mode);
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(cx, Arc::clone(&engine), executor, callbacks);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(launcher.read(cx).ui_scale_percent(), 100);
        assert_eq!(launcher.read(cx).font_size_px(), 16);
        assert!(launcher.read(cx).always_on_top());
        assert_eq!(
            launcher.read(cx).backdrop(),
            sling_core::BackdropStyle::Acrylic
        );

        // Ctrl+= steps zoom 100% -> 110%, Ctrl+0 resets -> 100%.
        window.press("ctrl-=", cx);
        assert_eq!(launcher.read(cx).ui_scale_percent(), 110);
        window.press("ctrl-0", cx);
        assert_eq!(launcher.read(cx).ui_scale_percent(), 100);

        // Open standalone Settings window.
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-window-root").is_some());
        assert!(swin.try_find("settings-general-body").is_some());
        swin.click("settings-toggle-topmost", cx);
        swin.click("residency-silent", cx);

        swin.click("settings-tab-appearance", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-appearance-body").is_some());
        swin.click("scale-125", cx);
        swin.click("backdrop-mica", cx);
        swin.render_frame(cx);
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.set_window_opacity_percent(18, window, cx);
            l.set_font_size_px(20, window, cx);
        });
        window.render_frame(cx);

        assert_eq!(launcher.read(cx).ui_scale_percent(), 125);
        assert_eq!(launcher.read(cx).font_size_px(), 20);
        assert!(!launcher.read(cx).always_on_top());
        assert_eq!(
            launcher.read(cx).backdrop(),
            sling_core::BackdropStyle::Mica
        );
        assert_eq!(launcher.read(cx).window_opacity_percent(), 18);
        assert_eq!(
            launcher.read(cx).residency_mode(),
            sling_core::ResidencyMode::BackgroundSilent
        );
        // Verify GPUI-Component Theme::font_size tracks font_size_px * scale (20 * 1.25 = 25px)
        // and survives a Dark -> Light theme toggle without resetting to 16px.
        assert_eq!(gpui_kit::component::Theme::global(cx).font_size, px(25.0));
        window.press("ctrl-t", cx);
        window.render_frame(cx);
        assert_eq!(gpui_kit::component::Theme::global(cx).font_size, px(25.0));
    })
    .unwrap();

    cx.run_until_parked();

    let cfg = sling_core::SlingConfig::load_or_default(&engine.paths().config_file)
        .expect("reload config.toml from disk");
    assert_eq!(cfg.ui_scale_percent, 125);
    assert_eq!(cfg.font_size_px, 20);
    assert!(!cfg.always_on_top);
    assert_eq!(cfg.backdrop, sling_core::BackdropStyle::Mica);
    assert_eq!(cfg.window_opacity_percent, 18);
    assert_eq!(
        cfg.residency_mode,
        sling_core::ResidencyMode::BackgroundSilent
    );
    assert_eq!(
        *last_backdrop.lock().unwrap(),
        Some((sling_core::BackdropStyle::Mica, false))
    );
    assert_eq!(*last_topmost.lock().unwrap(), Some(false));
    assert_eq!(
        *last_residency.lock().unwrap(),
        Some(sling_core::ResidencyMode::BackgroundSilent)
    );
}

#[gpui_kit::test]
fn context_menu_uninstall_and_scrollable_inspector_keep_footer_visible(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let rescanned = Arc::new(AtomicBool::new(false));
    let rescanned_w = Arc::clone(&rescanned);

    let callbacks = LauncherCallbacks {
        on_rescan: Arc::new(move || rescanned_w.store(true, Ordering::Relaxed)),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // Inspector body scrolls independently while pinned launch button stays visible inside frame.
        assert!(window.try_find("inspector-scroll").is_some());
        let launch_btn = window
            .try_find("insp-launch")
            .expect("pinned inspector launch button must be visible");
        assert!(
            launch_btn.bounds().bottom() <= px(560.0),
            "pinned inspector footer must never clip below window bottom"
        );

        // Right-click context menu follows mouse cursor on the left list instead of docking far right,
        // and flips upward when invoked near the bottom edge so it never overflows the window.
        window.input("pot", cx);
        launcher.update(cx, |l, cx| {
            l.open_context_menu_for(0, Some(gpui_kit::point(px(180.0), px(150.0))), cx);
        });
        window.render_frame(cx);
        let cursor_pop = window
            .try_find("actions-popover")
            .expect("right-click must open actions-popover");
        assert!(
            cursor_pop.bounds().left() < px(240.0),
            "right-click menu must open near cursor on left list, got left={:?}",
            cursor_pop.bounds().left()
        );

        launcher.update(cx, |l, cx| {
            l.open_context_menu_for(0, Some(gpui_kit::point(px(180.0), px(520.0))), cx);
        });
        window.render_frame(cx);
        let flipped_pop = window
            .try_find("actions-popover")
            .expect("bottom-edge right-click menu must remain visible");
        assert!(
            flipped_pop.bounds().bottom() <= px(560.0),
            "bottom-edge right-click menu must flip upward inside viewport"
        );

        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();

    cx.run_until_parked();

    let uninstalled = executor.uninstalled.lock().unwrap();
    assert_eq!(uninstalled.len(), 1);
    assert_eq!(
        uninstalled[0].as_str(),
        "portable::usb::potplayer/potplayermini64.exe"
    );
    assert!(
        rescanned.load(Ordering::Relaxed),
        "moving a portable app to Recycle Bin must trigger automatic index rescan"
    );
}

#[gpui_kit::test]
fn actions_popover_guards_hover_modals_shortcut_and_cancelled_uninstall(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let rescanned = Arc::new(AtomicBool::new(false));
    let rescanned_w = Arc::clone(&rescanned);
    let topmost_events = Arc::new(Mutex::new(Vec::<bool>::new()));
    let topmost_w = Arc::clone(&topmost_events);

    let callbacks = LauncherCallbacks {
        on_rescan: Arc::new(move || rescanned_w.store(true, Ordering::Relaxed)),
        on_always_on_top_change: Arc::new(move |val| topmost_w.lock().unwrap().push(val)),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // Open actions menu via Ctrl+K: full-window backdrop mounts and blocks hover target hijacking.
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        assert!(window.try_find("actions-popover-backdrop").is_some());
        assert!(window.try_find("actions-popover").is_some());

        launcher.update(cx, |l, cx| l.select_index(1, cx));
        // Dismiss via backdrop click without launching any underlying row.
        window.click("actions-popover-backdrop", cx);
        window.render_frame(cx);
        assert!(window.try_find("actions-popover").is_none());

        // Open standalone Settings window: app-action shortcuts (Ctrl+H / Ctrl+P / Ctrl+E / Ctrl+Shift+Del)
        // inside the Settings window must be completely ignored until Settings closes.
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.press("ctrl-h", cx);
        swin.press("ctrl-p", cx);
        swin.press("ctrl-e", cx);
        swin.press("ctrl-shift-delete", cx);
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        // Built-in Command items must hide Pin & Folder actions in Inspector and ignore non-Open actions.
        window.input("rescan", cx);
        window.render_frame(cx);
        assert!(window.try_find("insp-launch").is_some());
        assert!(window.try_find("insp-pin").is_none());
        assert!(window.try_find("insp-folder").is_none());
        window.press("ctrl-p", cx);

        // Clear search, select PotPlayer, and press Ctrl+Shift+Del with a cancelled dialog outcome.
        window.press("escape", cx);
        window.input("pot", cx);
        window.render_frame(cx);
        executor.cancel_next_uninstall.store(true, Ordering::SeqCst);
        window.press("ctrl-shift-delete", cx);
    })
    .unwrap();

    cx.run_until_parked();

    assert!(
        executor.launched.lock().unwrap().is_empty(),
        "dismissing actions popover must never launch background apps"
    );
    assert_eq!(
        executor.uninstalled.lock().unwrap().len(),
        1,
        "Ctrl+Shift+Del must fire only after Settings modal is closed"
    );
    assert!(
        !rescanned.load(Ordering::Relaxed),
        "cancelling Recycle Bin confirmation must NOT trigger a full index rescan"
    );
    assert_eq!(
        *topmost_events.lock().unwrap(),
        vec![false, true],
        "always_on_top must temporarily suspend while Recycle Bin dialog is open and restore afterward"
    );
}

#[gpui_kit::test]
fn compact_mode_expands_on_input_recent_leads_detail_and_hotkey_records_on_press(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    // Record a launch for an Installed app (`网易云音乐`) so Detail mode surfaces it in Recent
    // strictly ahead of unlaunched Portable apps.
    let snap = engine
        .record_launch(&AppId::new("lnk::cloudmusic"), Some("wyy"))
        .expect("record launch");
    let executor = Arc::new(RecordingExecutor::default());
    let resize_events = Arc::new(Mutex::new(Vec::<(u32, u32)>::new()));
    let resize_w = Arc::clone(&resize_events);
    let hotkey_suspends = Arc::new(Mutex::new(Vec::<bool>::new()));
    let suspend_w = Arc::clone(&hotkey_suspends);
    let bound_hotkeys = Arc::new(Mutex::new(Vec::<String>::new()));
    let bound_w = Arc::clone(&bound_hotkeys);

    let hidden = Arc::new(AtomicBool::new(false));
    let hidden_w = Arc::clone(&hidden);

    let callbacks = LauncherCallbacks {
        on_hide: Arc::new(move || hidden_w.store(true, Ordering::Relaxed)),
        on_resize_client: Some(Arc::new(move |w, h| {
            resize_w
                .lock()
                .unwrap()
                .push((w.round() as u32, h.round() as u32));
        })),
        on_hotkey_suspend: Arc::new(move |s| suspend_w.lock().unwrap().push(s)),
        on_hotkey_change: Arc::new(move |spec| {
            bound_w.lock().unwrap().push(spec.to_string());
            true
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.apply_snapshot(snap, cx));
        window.render_frame(cx);

        // 1. Standard detail mode without query: pressing Enter launches the top-ranked recently
        // used Installed app (`网易云音乐`) ahead of unlaunched Portable apps.
        assert!(!launcher.read(cx).is_compact_collapsed(cx));
        window.press("enter", cx);

        // Switch into CategoryGrid + Portable filter BEFORE opening Settings to verify switching
        // to Compact mode resets both and collapses immediately upon closing Settings (P0-3).
        window.press("ctrl-g", cx);
        window.press("tab", cx);
        window.render_frame(cx);

        // 2. Open standalone Settings: test click-to-record global hotkey (Esc cancels without
        // closing Settings, then Ctrl+Alt+K binds immediately on press), and switch to Compact mode.
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-hotkey-recorder", cx);
        swin.render_frame(cx);
        swin.press("escape", cx);
        swin.render_frame(cx);
        assert!(
            launcher.read(cx).is_settings_open(),
            "Esc during hotkey recording must cancel recording without closing Settings"
        );

        swin.click("settings-hotkey-recorder", cx);
        swin.render_frame(cx);
        swin.press("ctrl-alt-k", cx);
        swin.render_frame(cx);

        swin.click("layout-compact", cx);
        swin.press("escape", cx);
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        // 3. Compact mode collapses cleanly, hides dead btn-inspector, surfaces inline toast pill,
        // ignores Enter / Down while collapsed, and NEVER invokes native resize synchronously
        // while GPUI holds `&mut App` (P0-1 re-entrancy guard).
        assert!(launcher.read(cx).is_compact_collapsed(cx));
        assert!(window.try_find("results-scroll").is_none());
        assert!(window.try_find("btn-inspector").is_none());
        assert!(window.try_find("compact-inline-toast").is_some());
        assert!(
            resize_events.lock().unwrap().is_empty(),
            "on_resize_client must defer outside &mut App borrow to prevent GPUI WM_SIZE BorrowMutError"
        );
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();

    // Drain deferred foreground resize after closing Settings -> Compact collapsed (~58px).
    cx.run_until_parked();
    assert!(
        resize_events.lock().unwrap().iter().any(|&(_, h)| h <= 70),
        "Compact collapse must resize window down to single-bar height, got {:?}",
        resize_events.lock().unwrap()
    );

    // 4. Typing expands Compact mode to full dropdown (~548px), and Esc clears & re-collapses.
    cx.update_window(handle, |_, window, cx| {
        window.input("pot", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_compact_collapsed(cx));
        assert!(window.try_find("results-scroll").is_some());
        assert!(window.try_find("btn-inspector").is_some());
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        resize_events.lock().unwrap().iter().any(|&(_, h)| h >= 540),
        "Compact expansion on input must resize window back to full dropdown height, got {:?}",
        resize_events.lock().unwrap()
    );

    // 5. Esc clears query -> re-collapses; Ctrl+G opens Grid temporarily without persisting
    // default_view, first Esc returns to collapsed single bar, and Esc on whitespace-only hides.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_compact_collapsed(cx));
        assert!(window.try_find("results-scroll").is_none());

        window.press("ctrl-g", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_compact_collapsed(cx));
        assert_eq!(
            launcher.read(cx).view_mode(),
            sling_core::ViewMode::CategoryGrid
        );

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_compact_collapsed(cx));
        assert_eq!(
            launcher.read(cx).view_mode(),
            sling_core::ViewMode::SearchList
        );

        hidden.store(false, Ordering::Relaxed);
        window.input("  ", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_compact_collapsed(cx));
        window.press("escape", cx);
        window.render_frame(cx);
    })
    .unwrap();

    cx.run_until_parked();

    assert!(
        hidden.load(Ordering::Relaxed),
        "Esc on whitespace-only collapsed Compact bar must dismiss instead of getting stuck"
    );

    let launched = executor.launched.lock().unwrap();
    assert_eq!(launched.len(), 1, "Enter while collapsed must NOT launch");
    assert_eq!(
        launched[0].target_path,
        PathBuf::from(r"C:\Apps\CloudMusic\cloudmusic.exe"),
        "Detail mode empty query must surface recently launched app first"
    );

    assert_eq!(*bound_hotkeys.lock().unwrap(), vec!["Ctrl+Alt+K"]);
    assert_eq!(
        *hotkey_suspends.lock().unwrap(),
        vec![true, false, true],
        "hotkey must suspend on record start, resume on Esc cancel, and suspend again for next record"
    );

    let cfg = sling_core::SlingConfig::load_or_default(&engine.paths().config_file)
        .expect("reload config.toml");
    assert_eq!(cfg.layout_mode, sling_core::LauncherLayoutMode::Compact);
    assert_eq!(cfg.hotkey, "Ctrl+Alt+K");
}

struct MockAiTransport {
    captured_token: Mutex<Option<String>>,
}
impl sling_core::JsonHttpClient for MockAiTransport {
    fn post_json(
        &self,
        _url: &str,
        bearer_token: Option<&str>,
        _body_json: &str,
        _timeout_ms: u32,
    ) -> SlingResult<String> {
        *self.captured_token.lock().unwrap() = bearer_token.map(str::to_string);
        Ok(r#"{"choices":[{"message":{"content":"{\"items\":[{\"idx\":0,\"category\":\"开发编程\",\"summary\":\"十六进制二进制文件查看编辑器\",\"keywords\":[\"十六进制\",\"二进制分析\",\"hex\"]}]}"}}]}"#.to_string())
    }
}

#[gpui_kit::test]
fn offline_catalog_and_ai_enrichment_enable_functional_search_in_ui(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let transport = Arc::new(MockAiTransport {
        captured_token: Mutex::new(None),
    });
    let saved_secret = Arc::new(Mutex::new(None::<String>));
    let saved_secret_w = Arc::clone(&saved_secret);
    let saved_secret_r = Arc::clone(&saved_secret);

    let callbacks = LauncherCallbacks {
        ai_http_client: Some(Arc::clone(&transport) as Arc<dyn sling_core::JsonHttpClient>),
        save_ai_key: Arc::new(move |val| {
            *saved_secret_w.lock().unwrap() = (!val.is_empty()).then(|| val.to_string());
            Ok(())
        }),
        load_ai_key: Arc::new(move || saved_secret_r.lock().unwrap().clone()),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(cx, Arc::clone(&engine), executor, callbacks);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        // Built-in zero-network offline catalog already enriches PotPlayer -> query "看视频" matches it!
        window.input("看视频", cx);
        assert!(
            window
                .try_find("portable::usb::potplayer/potplayermini64.exe")
                .is_some()
        );
        assert!(
            window
                .try_find("portable::usb::hexpad/hexpad64.exe")
                .is_none()
        );
        window.press("escape", cx);

        // Open standalone Settings -> AI tab -> type fresh API key & click "一键 AI 补全" directly
        // (regression test for DPAPI save/load race condition).
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-ai", cx);
        swin.click("ai-toggle-enabled", cx);
        swin.click("ai-api-key-box", cx);
        swin.input("sk-live-race-free", cx);
        swin.click("ai-run-enrich-btn", cx);
    })
    .unwrap();

    cx.run_until_parked();

    assert_eq!(
        saved_secret.lock().unwrap().as_deref(),
        Some("sk-live-race-free"),
        "newly entered API key must be saved sequentially before AI enrichment runs"
    );
    assert_eq!(
        transport.captured_token.lock().unwrap().as_deref(),
        Some("sk-live-race-free"),
        "AI enrichment must immediately receive the newly entered API key with zero race"
    );

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        // Searching the AI-generated functional keyword now surfaces HexPad immediately!
        window.input("二进制分析", cx);
        assert!(
            window
                .try_find("portable::usb::hexpad/hexpad64.exe")
                .is_some()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn language_switching_about_diagnostics_and_portable_onboarding_flow(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let lang_events = Arc::new(Mutex::new(Vec::<sling_core::UiLanguage>::new()));
    let lang_events_w = Arc::clone(&lang_events);
    let topmost_events = Arc::new(Mutex::new(Vec::<bool>::new()));
    let topmost_events_w = Arc::clone(&topmost_events);

    let callbacks = LauncherCallbacks {
        system_locale: "en-US".to_string(),
        on_language_change: Arc::new(move |lang| {
            lang_events_w.lock().unwrap().push(lang);
        }),
        on_always_on_top_change: Arc::new(move |enabled| {
            topmost_events_w.lock().unwrap().push(enabled);
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // Auto preference resolves against injected system_locale ("en-US" -> EnUs).
        assert_eq!(
            launcher.read(cx).language_preference(),
            sling_core::LanguagePreference::Auto
        );
        assert_eq!(
            launcher.read(cx).resolved_language(),
            sling_core::UiLanguage::EnUs
        );

        // First-run portable root onboarding banner shows when portable_roots is empty & query is empty.
        assert!(window.try_find("portable-onboarding-banner").is_some());
        window.input("pot", cx);
        assert!(window.try_find("portable-onboarding-banner").is_none());
        window.press("escape", cx);
        assert!(window.try_find("portable-onboarding-banner").is_some());

        // Clicking the onboarding banner opens standalone Settings directly on the Sources page
        // so the root add button is immediately visible inside the viewport without manual scroll.
        window.click("portable-onboarding-banner", cx);
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-window-root").is_some());
        let scroll_bounds = swin
            .try_find("settings-sources-body")
            .expect("settings-sources-body")
            .bounds();
        let add_root_bounds = swin
            .try_find("settings-add-root")
            .expect("settings-add-root")
            .bounds();
        assert!(
            add_root_bounds.bottom() <= scroll_bounds.bottom() + px(4.0)
                && add_root_bounds.top() >= scroll_bounds.top() - px(4.0),
            "onboarding banner must land directly on Sources with add-root visible: add_root={add_root_bounds:?}, scroll={scroll_bounds:?}"
        );

        // Switch to General tab to verify language switching ZhCn -> EnUs.
        swin.click("settings-tab-general", cx);
        swin.render_frame(cx);
        swin.click("lang-zh", cx);
        assert_eq!(
            launcher.read(cx).resolved_language(),
            sling_core::UiLanguage::ZhCn
        );
        swin.click("lang-en", cx);
        assert_eq!(
            launcher.read(cx).resolved_language(),
            sling_core::UiLanguage::EnUs
        );

        // Switch to About & Diagnostics tab at default 16px: all 3 action buttons are immediately
        // visible without scrolling.
        swin.click("settings-tab-about", cx);
        assert!(swin.try_find("settings-about-body").is_some());
        swin.click("settings-open-data-dir", cx);
        swin.click("settings-open-logs-dir", cx);
        swin.click("settings-copy-diagnostics", cx);
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_font_size_px(22, window, cx));
    })
    .unwrap();

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        // At max 22px font size, all 7 sidebar tabs & close button remain clickable without clipping.
        let root_bounds = swin
            .try_find("settings-window-root")
            .expect("settings-window-root")
            .bounds();
        for tab_id in [
            "settings-tab-general",
            "settings-tab-appearance",
            "settings-tab-sources",
            "settings-tab-categories",
            "settings-tab-extensions",
            "settings-tab-ai",
            "settings-tab-about",
            "settings-close-btn",
        ] {
            let tab_bounds = swin.try_find(tab_id).expect(tab_id).bounds();
            assert!(
                tab_bounds.right() <= root_bounds.right(),
                "{tab_id} overflowed Settings window at 22px: tab={tab_bounds:?}, root={root_bounds:?}"
            );
        }
        swin.click("settings-tab-general", cx);
        swin.render_frame(cx);
    })
    .unwrap();

    cx.run_until_parked();

    // Opening Explorer folders temporarily suspends always-on-top so Explorer surfaces in front;
    // closing Settings restores always-on-top automatically.
    assert!(
        topmost_events.lock().unwrap().contains(&false),
        "opening data/logs folder must temporarily lower always-on-top"
    );
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        topmost_events.lock().unwrap().last().copied(),
        Some(true),
        "closing Settings must restore always-on-top"
    );

    assert_eq!(
        *lang_events.lock().unwrap(),
        vec![sling_core::UiLanguage::ZhCn, sling_core::UiLanguage::EnUs]
    );
    let opened = executor.opened_folders.lock().unwrap();
    assert_eq!(opened.len(), 2);
    assert!(
        opened.contains(&engine.paths().root_dir),
        "expected root_dir in opened folders: {opened:?}"
    );
    assert!(
        opened.contains(&engine.paths().logs_dir),
        "expected logs_dir in opened folders: {opened:?}"
    );

    let clip = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("clipboard should hold sanitized diagnostic summary");
    assert!(clip.contains("Sling Diagnostics"));
    assert!(clip.contains("Renderer: gpui-fast"));
    assert!(clip.contains("Language: EnUs -> en-US"));
    assert!(
        !clip.contains(":\\"),
        "diagnostic summary must not leak local filesystem paths: {clip}"
    );

    let cfg = sling_core::SlingConfig::load_or_default(&engine.paths().config_file)
        .expect("reload config.toml");
    assert_eq!(cfg.language, sling_core::LanguagePreference::EnUs);

    // Searching by Pinyin in English mode still finds built-in system commands and renders
    // localized English metadata (name, subtitle, description, category) with zero Hanzi leakage.
    cx.update_window(handle, |_, window, cx| {
        window.input("suoping", cx);
        window.render_frame(cx);
        assert!(
            window.try_find(sling_engine::CMD_LOCK_ID).is_some(),
            "Pinyin query must still surface built-in Lock Workstation command in English mode"
        );
        let (name, sub, desc, cat) = launcher
            .read(cx)
            .item_display_fields(&AppId::new(sling_engine::CMD_LOCK_ID))
            .expect("Lock Workstation command item");
        assert_eq!(name, "Lock Workstation");
        assert_eq!(cat, "System Commands");
        for field in [name, sub, desc, cat] {
            assert!(
                !field
                    .chars()
                    .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
                "English command field leaked CJK characters: {field}"
            );
        }

        // Trigger portable uninstall in English mode and verify the status toast uses English copy.
        window.press("escape", cx);
        window.input("potplayer", cx);
        window.render_frame(cx);
        window.press("ctrl-shift-delete", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, _, cx| {
        let toast = launcher
            .read(cx)
            .status_toast_text()
            .expect("English uninstall toast");
        assert_eq!(toast, "Moved PotPlayer to Recycle Bin");
    })
    .unwrap();
}

struct DemoWikiProvider;
impl sling_core::ResultProvider for DemoWikiProvider {
    fn name(&self) -> &'static str {
        "demo-wiki"
    }

    fn query(&self, input: &str) -> Vec<sling_core::ProviderResult> {
        let Some(term) = input.trim().strip_prefix("wiki ").map(str::trim) else {
            return Vec::new();
        };
        if term.is_empty() {
            return Vec::new();
        }
        let url = format!("https://en.wikipedia.org/wiki/{term}");
        vec![sling_core::ProviderResult::copy(
            "wiki::page",
            format!("Wikipedia: \"{term}\""),
            url.clone(),
            url,
        )]
    }
}

#[gpui_kit::test]
fn registered_custom_result_provider_renders_live_card_and_copies_on_enter(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    engine.register_provider(Arc::new(DemoWikiProvider));

    let executor = Arc::new(RecordingExecutor::default());
    let callbacks = LauncherCallbacks {
        system_locale: "en-US".to_string(),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    cx.update_window(handle, |_, window, cx| {
        window.input("wiki sling", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("provider-card-wiki::page").is_some(),
            "custom ResultProvider card must render in live list"
        );
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            launcher.read(cx).status_toast_text(),
            Some("Copied provider result: https://en.wikipedia.org/wiki/sling")
        );
    })
    .unwrap();

    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("https://en.wikipedia.org/wiki/sling")
    );
    assert!(
        executor.launched.lock().unwrap().is_empty(),
        "confirming a copy-only provider card must not launch an underlying app"
    );

    // Unregistering immediately removes the live card on next frame.
    assert!(engine.unregister_provider("demo-wiki"));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("provider-card-wiki::page").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn backdrop_material_switches_and_settings_tabs_preserve_typing_and_shortcuts(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let backdrop_calls = Arc::new(Mutex::new(Vec::<sling_core::BackdropStyle>::new()));
    let backdrop_w = Arc::clone(&backdrop_calls);
    let ensure_focus_calls = Arc::new(AtomicUsize::new(0));
    let ensure_focus_w = Arc::clone(&ensure_focus_calls);

    let callbacks = LauncherCallbacks {
        on_backdrop_change: Arc::new(move |style, _| {
            backdrop_w.lock().unwrap().push(style);
            true
        }),
        on_ensure_keyboard_focus: Arc::new(move || {
            ensure_focus_w.fetch_add(1, Ordering::SeqCst);
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Rapidly cycle through all 5 backdrop materials (including Blur & Solid disabling opacity
    // slider) and close via Done button: coalesced backdrop sync + immediate typing works.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("ctrl-,", cx);
    })
    .unwrap();

    let sh1 = settings_window_handle(cx, &launcher);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-appearance", cx);
        swin.render_frame(cx);
        for id in [
            "backdrop-blur",
            "backdrop-mica",
            "backdrop-mica-alt",
            "backdrop-solid",
            "backdrop-acrylic",
        ] {
            swin.click(id, cx);
        }
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_window_opacity_percent(60, window, cx));
    })
    .unwrap();
    cx.update_window(sh1, |_, swin, cx| {
        swin.click("backdrop-solid", cx);
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "closing Settings via Done must destroy standalone Settings window"
    );
    assert_eq!(
        *backdrop_calls.lock().unwrap(),
        vec![sling_core::BackdropStyle::Solid],
        "rapid material switches must coalesce into a single deferred Win32 backdrop call"
    );
    assert!(
        ensure_focus_calls.load(Ordering::SeqCst) > 0,
        "reconciling focus must schedule Win32 keyboard focus guard"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            launcher.read(cx).is_search_input_focused(window, cx),
            "closing Settings via Done after switching materials must focus main search input"
        );
        window.input("abc", cx);
        assert_eq!(launcher.read(cx).query(cx), "abc");
    })
    .unwrap();

    // 2. Switching to About (input-less) and AI tabs must keep Esc and Ctrl+, alive and restore
    // main search input immediately on close.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx); // clear "abc"
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let sh2 = settings_window_handle(cx, &launcher);
    cx.update_window(sh2, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "Esc on About tab must close Settings instead of dropping into dangling focus"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("pot", cx);
        assert_eq!(launcher.read(cx).query(cx), "pot");

        window.press("escape", cx);
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let sh3 = settings_window_handle(cx, &launcher);
    cx.update_window(sh3, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-ai", cx);
        swin.render_frame(cx);
        swin.press("ctrl-,", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "Ctrl+, on AI tab must close Settings"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("zip", cx);
        assert_eq!(launcher.read(cx).query(cx), "zip");
    })
    .unwrap();
}

#[gpui_kit::test]
fn main_ui_pointer_interactions_and_mouse_buttons_never_steal_search_focus(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    engine.register_provider(Arc::new(DemoWikiProvider));
    let executor = Arc::new(RecordingExecutor::default());

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks::default(),
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        // 1. Dedicated left drag handle is isolated from the search input (`HTCLIENT`) so
        // clicking or right-clicking it never steals focus or breaks input drag-selection.
        let handle_bounds = window.find("drag-header-handle").bounds();
        let grid_btn_bounds = window.find("btn-grid").bounds();
        assert!(
            handle_bounds.size.width <= px(80.0) && handle_bounds.right() < grid_btn_bounds.left(),
            "HTCAPTION drag handle must stay scoped to the left icon zone, not over search-input: handle={handle_bounds:?}, grid_btn={grid_btn_bounds:?}"
        );
        window.click("drag-header-handle", cx);
        window.right_click("drag-header-handle", cx);
        window.click("drag-header-icon", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_search_input_focused(window, cx));
        window.input("1+2", cx);
        assert_eq!(launcher.read(cx).query(cx), "1+2");

        // 2. Clicking calculator card copies result without stealing search focus.
        window.render_frame(cx);
        window.click("calc-card", cx);
        window.render_frame(cx);
        window.input("0", cx);
        assert_eq!(launcher.read(cx).query(cx), "1+20");

        // 3. Clicking custom ResultProvider card keeps search focus alive.
        window.press("escape", cx);
        window.input("wiki ok", cx);
        window.render_frame(cx);
        window.click("provider-card-wiki::page", cx);
        window.render_frame(cx);
        window.input("!", cx);
        assert_eq!(launcher.read(cx).query(cx), "wiki ok!");

        // 4. Clicking blank areas in list/inspector, right/middle clicking search header,
        // toggling header buttons/grid, and dismissing actions popover never break typing.
        window.press("escape", cx);
        window.render_frame(cx);
        let list_bounds = window.find("results-scroll").bounds();
        window.click_at(
            "results-scroll",
            gpui_kit::point(px(24.0), list_bounds.size.height - px(10.0)),
            cx,
        );
        window.render_frame(cx);
        window.input("a", cx);
        assert_eq!(launcher.read(cx).query(cx), "a");

        window.click("inspector-scroll", cx);
        window.render_frame(cx);
        window.input("b", cx);
        assert_eq!(launcher.read(cx).query(cx), "ab");

        window.right_click("drag-header", cx);
        window.click_with_options(
            "drag-header",
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
        window.render_frame(cx);
        window.input("c", cx);
        assert_eq!(launcher.read(cx).query(cx), "abc");

        window.click("btn-inspector", cx);
        window.click("btn-theme", cx);
        window.click("btn-grid", cx);
        window.render_frame(cx);
        window.click("grid-scroll", cx);
        window.click("btn-grid", cx);
        window.render_frame(cx);
        window.input("d", cx);
        assert_eq!(launcher.read(cx).query(cx), "abcd");

        window.press("escape", cx);
        window.render_frame(cx);
        window.click("footer-actions-btn", cx);
        window.render_frame(cx);
        window.click_with_options(
            "actions-popover-backdrop",
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
        window.click_at(
            "actions-popover-backdrop",
            gpui_kit::point(px(12.0), px(12.0)),
            cx,
        );
        window.render_frame(cx);
        assert!(launcher.read(cx).is_search_input_focused(window, cx));
        window.input("e", cx);
        assert_eq!(launcher.read(cx).query(cx), "e");

        // 5. Self-healing focus invariants: even an unexpected `window.blur(cx)` (dangling focus)
        // or stray third-party FocusHandle theft in MainSearch heals back to search_input.
        window.blur(cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            launcher.read(cx).is_search_input_focused(window, cx),
            "on_focus_lost must self-heal dangling focus back to main search input"
        );
        window.input("f", cx);
        assert_eq!(launcher.read(cx).query(cx), "ef");

        let stray_handle = cx.focus_handle();
        window.focus(&stray_handle, cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            launcher.read(cx).is_search_input_focused(window, cx),
            "on_blur self-healing must reclaim focus stolen by stray handles in MainSearch"
        );
        window.input("g", cx);
        assert_eq!(launcher.read(cx).query(cx), "efg");
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotkey_recorder_metadata_editor_and_cancelled_uninstall_reconcile_focus(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    executor
        .cancel_next_uninstall
        .store(true, Ordering::Relaxed);
    let focus_window_calls = Arc::new(AtomicUsize::new(0));
    let focus_window_w = Arc::clone(&focus_window_calls);
    let topmost_events = Arc::new(Mutex::new(Vec::<bool>::new()));
    let topmost_w = Arc::clone(&topmost_events);

    let callbacks = LauncherCallbacks {
        on_focus_window: Arc::new(move || {
            focus_window_w.fetch_add(1, Ordering::SeqCst);
        }),
        on_always_on_top_change: Arc::new(move |enabled| {
            topmost_w.lock().unwrap().push(enabled);
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Hotkey recorder cancel -> second Esc closes Settings cleanly -> typing works immediately.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-hotkey-recorder", cx);
        swin.render_frame(cx);
        swin.press("escape", cx);
        swin.render_frame(cx);
        assert!(launcher.read(cx).is_settings_open());
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_settings_open()));

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("hi", cx);
        assert_eq!(launcher.read(cx).query(cx), "hi");

        // 2. Metadata editor blocks middle-click backdrop and restores search input on Left-click close.
        window.press("escape", cx);
        window.press("ctrl-e", cx);
        window.render_frame(cx);
        assert!(window.try_find("metadata-modal-card").is_some());
        window.click_with_options(
            "metadata-modal-backdrop",
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
        window.render_frame(cx);
        assert!(
            window.try_find("metadata-modal-card").is_some(),
            "middle click on metadata backdrop must not dismiss or steal focus"
        );
        window.click_at(
            "metadata-modal-backdrop",
            gpui_kit::point(px(8.0), px(8.0)),
            cx,
        );
        window.render_frame(cx);
        assert!(window.try_find("metadata-modal-card").is_none());
        window.input("ok", cx);
        assert_eq!(launcher.read(cx).query(cx), "ok");

        // 3. Cancelled native uninstall dialog reclaims OS window focus + restores search typing.
        window.press("escape", cx);
        window.render_frame(cx);
        window.press("ctrl-shift-delete", cx);
    })
    .unwrap();

    cx.run_until_parked();
    assert!(
        focus_window_calls.load(Ordering::SeqCst) >= 1,
        "returning from cancelled native uninstall dialog must reclaim Win32 keyboard focus"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(launcher.read(cx).is_search_input_focused(window, cx));
        window.input("after", cx);
        assert_eq!(launcher.read(cx).query(cx), "after");

        // 4. Launching an external uninstaller in OnDemand mode must NOT reclaim focus on top of
        // the uninstaller or immediately restore HWND_TOPMOST over it.
        window.press("escape", cx);
        launcher.update(cx, |l, cx| {
            l.set_residency_mode(sling_core::ResidencyMode::OnDemand, cx);
        });
        executor
            .external_next_uninstall
            .store(true, Ordering::SeqCst);
        window.render_frame(cx);
        window.press("ctrl-shift-delete", cx);
    })
    .unwrap();

    let focus_calls_before_external = focus_window_calls.load(Ordering::SeqCst);
    cx.run_until_parked();
    assert_eq!(
        focus_window_calls.load(Ordering::SeqCst),
        focus_calls_before_external,
        "external uninstaller in OnDemand mode must not have focus stolen back by Sling"
    );
    assert_eq!(
        topmost_events.lock().unwrap().last().copied(),
        Some(false),
        "external uninstaller in OnDemand mode must keep HWND_TOPMOST suspended until Sling reactivates"
    );
}

struct DuplicateWeChatDiscoverer;

impl AppDiscoverer for DuplicateWeChatDiscoverer {
    fn source_name(&self) -> &'static str {
        "dup-wechat"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        Ok(vec![
            AppEntry {
                id: AppId::new("lnk::wechat"),
                name: "微信".into(),
                subtitle: r"Start Menu · C:\Program Files\Tencent\WeChat\WeChat.exe".into(),
                description: "Tencent WeChat desktop client".into(),
                source: SourceKind::Installed,
                target_path: PathBuf::from(r"C:\Program Files\Tencent\WeChat\WeChat.exe"),
                working_dir: PathBuf::from(r"C:\Program Files\Tencent\WeChat"),
                version: None,
                category: Some("Installed".into()),
                aliases: vec!["wechat".into()],
                tags: vec!["installed".into(), "start-menu".into()],
                icon_key: None,
                usb_relative: false,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
            AppEntry {
                id: AppId::new("portable::usb::wechat/wechat.exe"),
                name: "WeChat".into(),
                subtitle: r"D:\Portable\WeChat\WeChat.exe".into(),
                description: "Portable WeChat".into(),
                source: SourceKind::Portable,
                target_path: PathBuf::from(r"D:\Portable\WeChat\WeChat.exe"),
                working_dir: PathBuf::from(r"D:\Portable\WeChat"),
                version: Some("3.9.10".into()),
                category: Some("Portable".into()),
                aliases: Vec::new(),
                tags: vec!["portable".into()],
                icon_key: None,
                usb_relative: true,
                score: None,
                resolved_target: None,
                distinct_instance: false,
            },
        ])
    }
}

#[gpui_kit::test]
fn deduplication_policy_selector_persists_triggers_rescan_and_collapses_live_duplicates(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
    let engine = Arc::new(SlingEngine::bootstrap(paths.clone()).unwrap());
    engine.refresh_from(&[&DuplicateWeChatDiscoverer]).unwrap();

    let executor = Arc::new(RecordingExecutor::default());
    let rescan_calls = Arc::new(AtomicUsize::new(0));
    let rescan_flag = Arc::clone(&rescan_calls);
    let callbacks = LauncherCallbacks {
        on_rescan: Arc::new(move || {
            rescan_flag.fetch_add(1, Ordering::SeqCst);
        }),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Default PortableFirst shows 1 deduplicated WeChat (Portable winner) searchable by `wx`.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            launcher.read(cx).deduplication_policy(),
            sling_core::DeduplicationPolicy::PortableFirst
        );
        window.input("wx", cx);
        window.render_frame(cx);
        let non_cmd_hits: Vec<_> = engine
            .search("wx")
            .into_iter()
            .filter(|h| !h.app_id.as_str().starts_with("cmd::"))
            .collect();
        assert_eq!(non_cmd_hits.len(), 1);
        assert_eq!(
            non_cmd_hits[0].app_id.as_str(),
            "portable::usb::wechat/wechat.exe"
        );
        assert_eq!(
            engine
                .snapshot()
                .entries
                .iter()
                .filter(|e| e.entry.source != SourceKind::Command)
                .count(),
            1
        );

        // 2. Open Settings directly on Sources page and scroll down to reveal Deduplication Policy.
        window.press("escape", cx);
        launcher.update(cx, |l, cx| l.open_settings_at_roots(window, cx));
    })
    .unwrap();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.scroll(
            "settings-sources-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.render_frame(cx);
        assert!(swin.try_find("dedup-portable-first").is_some());
        assert!(swin.try_find("dedup-installed-first").is_some());
        assert!(swin.try_find("dedup-exact-path").is_some());

        // Switch to InstalledFirst -> triggers rescan & updates in-memory policy immediately.
        swin.click("dedup-installed-first", cx);
        swin.render_frame(cx);
        assert_eq!(
            launcher.read(cx).deduplication_policy(),
            sling_core::DeduplicationPolicy::InstalledFirst
        );
    })
    .unwrap();

    cx.run_until_parked();
    assert_eq!(rescan_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        sling_core::SlingConfig::load_or_default(&paths.config_file)
            .unwrap()
            .deduplication_policy,
        sling_core::DeduplicationPolicy::InstalledFirst
    );

    // Apply refreshed snapshot and confirm Start Menu now wins, then switch to ExactPathOnly.
    let snap_inst = engine.refresh_from(&[&DuplicateWeChatDiscoverer]).unwrap();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.apply_snapshot(snap_inst, cx));
        window.render_frame(cx);
        let hits = engine.search("wechat");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].app_id.as_str(), "lnk::wechat");
    })
    .unwrap();
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("dedup-exact-path", cx);
        swin.render_frame(cx);
        assert_eq!(
            launcher.read(cx).deduplication_policy(),
            sling_core::DeduplicationPolicy::ExactPathOnly
        );
    })
    .unwrap();

    cx.run_until_parked();
    assert_eq!(rescan_calls.load(Ordering::SeqCst), 2);
    let snap_exact = engine.refresh_from(&[&DuplicateWeChatDiscoverer]).unwrap();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.apply_snapshot(snap_exact, cx));
        window.render_frame(cx);
        assert_eq!(engine.search("wechat").len(), 2);
    })
    .unwrap();
    cx.update_window(settings_handle, |_, swin, cx| {
        // Switching back to PortableFirst collapses duplicates again.
        swin.click("dedup-portable-first", cx);
        swin.render_frame(cx);
        assert_eq!(
            launcher.read(cx).deduplication_policy(),
            sling_core::DeduplicationPolicy::PortableFirst
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(rescan_calls.load(Ordering::SeqCst), 3);
}

struct MockEverythingBackend {
    available: bool,
}
impl sling_core::FileSearchBackend for MockEverythingBackend {
    fn search_files(&self, query: &str, _max_results: usize) -> sling_core::FileSearchOutcome {
        if !self.available {
            return sling_core::FileSearchOutcome {
                available: false,
                total_count: 0,
                items: Vec::new(),
            };
        }
        sling_core::FileSearchOutcome {
            available: true,
            total_count: 24,
            items: vec![
                sling_core::FileSearchItem {
                    name: format!("{query}_summary.pdf"),
                    path: PathBuf::from(format!(r"D:\Docs\{query}_summary.pdf")),
                    is_folder: false,
                    size_bytes: Some(18_432),
                },
                sling_core::FileSearchItem {
                    name: format!("{query}_folder"),
                    path: PathBuf::from(format!(r"D:\Projects\{query}_folder")),
                    is_folder: true,
                    size_bytes: None,
                },
            ],
        }
    }
}

#[gpui_kit::test]
fn web_search_shortcuts_direct_urls_and_extensions_tab_flow(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Built-in `gh sling` opens GitHub search URL in default browser.
    cx.update_window(handle, |_, window, cx| {
        window.input("gh sling launcher", cx);
        window.render_frame(cx);
        assert!(window.try_find("provider-card-web::gh").is_some());
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    {
        let launched = executor.launched.lock().unwrap();
        assert_eq!(launched.len(), 1);
        assert_eq!(
            launched[0].target_path,
            PathBuf::from("https://github.com/search?q=sling%20launcher")
        );
    }

    // 2. Direct `https://` URL opens directly and Extensions tab allows adding custom prefixes.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.input("https://rust-lang.org", cx);
        window.render_frame(cx);
        assert!(window.try_find("provider-card-web::direct").is_some());
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        executor.launched.lock().unwrap()[1].target_path,
        PathBuf::from("https://rust-lang.org")
    );

    // 3. Open standalone Settings -> Extensions tab -> verify controls render & custom shortcut works live.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-extensions", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-toggle-everything").is_some());
        assert!(swin.try_find("settings-toggle-web-shortcuts").is_some());
        assert!(swin.try_find("settings-add-web-shortcut").is_some());
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(launcher.read(cx).is_search_input_focused(window, cx));
    })
    .unwrap();

    engine
        .upsert_web_shortcut(sling_core::WebShortcut {
            keyword: "mdn".into(),
            name: "MDN".into(),
            url_template: "https://developer.mozilla.org/search?q={query}".into(),
            enabled: true,
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.input("mdn grid", cx);
        window.render_frame(cx);
        assert!(window.try_find("provider-card-web::mdn").is_some());
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        executor.launched.lock().unwrap()[2].target_path,
        PathBuf::from("https://developer.mozilla.org/search?q=grid")
    );
}

#[gpui_kit::test]
fn everything_async_file_search_navigation_actions_and_unavailable_state(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            file_search_backend: Some(Arc::new(MockEverythingBackend { available: true })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Typing `f report` triggers async debounced file search and renders file + folder rows.
    cx.update_window(handle, |_, window, cx| {
        window.input("f report", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(80));
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("file-hit-0").is_some());
        assert!(window.try_find("file-hit-1").is_some());

        // Move down to the second item (folder), press Ctrl+K (must NOT stick actions menu),
        // copy its path, reveal folder, then open it.
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        window.press("down", cx);
        window.render_frame(cx);
        window.press("ctrl-shift-c", cx);
        window.render_frame(cx);
        window.press("ctrl-o", cx);
        window.render_frame(cx);
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(r"D:\Projects\report_folder")
    );
    assert_eq!(
        executor.opened_folders.lock().unwrap().as_slice(),
        &[PathBuf::from(r"D:\Projects\report_folder")]
    );
    {
        let launched = executor.launched.lock().unwrap();
        assert_eq!(
            launched.len(),
            1,
            "pressing Enter must launch the selected file exactly once"
        );
        assert_eq!(
            launched[0].target_path,
            PathBuf::from(r"D:\Projects\report_folder")
        );
    }

    // 2. When Everything is not running, a clean notice renders without blocking or crashing.
    let (_tmp2, engine2) = setup_engine();
    let executor2 = Arc::new(RecordingExecutor::default());
    let (handle2, _) = open_launcher(
        cx,
        engine2,
        executor2 as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            file_search_backend: Some(Arc::new(MockEverythingBackend { available: false })),
            ..LauncherCallbacks::default()
        },
    );
    cx.update_window(handle2, |_, window, cx| {
        window.input("f invoice", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(80));
    cx.run_until_parked();
    cx.update_window(handle2, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("file-search-notice").is_some());
    })
    .unwrap();

    // Ensure `launcher` stays live through both checks.
    let _ = launcher;
}

#[gpui_kit::test]
fn dedup_merge_audit_renders_in_settings(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
    let engine = Arc::new(SlingEngine::bootstrap(paths).unwrap());
    engine.refresh_from(&[&DuplicateWeChatDiscoverer]).unwrap();

    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            ..LauncherCallbacks::default()
        },
    );

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-sources", cx);
        swin.render_frame(cx);
        // Scroll down to verify the deduplication merge audit list is rendered.
        swin.scroll(
            "settings-sources-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-720.0))),
            cx,
        );
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-dedup-merges").is_some(),
            "merged duplicates audit list must render in Settings -> Sources"
        );
    })
    .unwrap();
    cx.run_until_parked();
}

struct MockUpdateHttpClient {
    calls: Arc<AtomicUsize>,
    payload: Mutex<Result<String, String>>,
}

impl sling_core::JsonHttpClient for MockUpdateHttpClient {
    fn post_json(&self, _: &str, _: Option<&str>, _: &str, _: u32) -> SlingResult<String> {
        unreachable!("update check must issue GET")
    }

    fn get_json(&self, url: &str, _timeout_ms: u32) -> SlingResult<String> {
        assert_eq!(url, sling_core::GITHUB_RELEASES_LATEST_API);
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.payload
            .lock()
            .unwrap()
            .clone()
            .map_err(sling_core::SlingError::Platform)
    }
}

#[gpui_kit::test]
fn about_update_check_low_frequency_download_and_skip_flow(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let config_file = engine.paths().config_file.clone();

    let executor = Arc::new(RecordingExecutor::default());
    let get_calls = Arc::new(AtomicUsize::new(0));
    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::clone(&get_calls),
        // Intentionally inject an untrusted html_url to verify strict GitHub repo sanitization.
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.9.0",
            "html_url": "https://evil.example/dropper.exe",
            "published_at": "2026-12-08T10:00:00Z",
            "draft": false,
            "prerelease": false
        }"#
        .to_string())),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            update_http_client: Some(Arc::clone(&http) as Arc<dyn sling_core::JsonHttpClient>),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Opening Settings triggers one quiet low-frequency check (since last_checked == 0)
    // without blocking boot or requiring any background daemon.
    assert_eq!(
        get_calls.load(Ordering::SeqCst),
        0,
        "booting launcher must never make background update HTTP requests"
    );
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(get_calls.load(Ordering::SeqCst), 1);

    // 2. About tab shows subtle update badge; switching to About renders banner and Download opens
    // the sanitized canonical GitHub Releases tag URL (never the malicious html_url).
    let sh1 = settings_window_handle(cx, &launcher);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-tab-about-badge").is_some(),
            "About tab must show subtle update indicator dot when a newer version is available"
        );
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-banner").is_some());
        swin.click("settings-update-download", cx);
    })
    .unwrap();
    cx.run_until_parked();

    {
        let launched = executor.launched.lock().unwrap();
        assert_eq!(launched.len(), 1);
        assert_eq!(
            launched[0].target_path,
            PathBuf::from("https://github.com/Naza3/Sling/releases/tag/v9.9.0")
        );
    }

    // 3. Reopening Settings within 7 days must NOT re-query GitHub API.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.close_settings(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let sh2 = settings_window_handle(cx, &launcher);
    cx.update_window(sh2, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        get_calls.load(Ordering::SeqCst),
        1,
        "low-frequency auto-check must throttle for 7 days after a completed check"
    );

    // 4. Clicking Skip persists skipped_version and clears both banner and About tab dot;
    // scroll to the Updates card below diagnostics, toggle 7d auto-check, and verify persistence.
    cx.update_window(sh2, |_, swin, cx| {
        swin.click("settings-update-skip", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-banner").is_none());
        assert!(swin.try_find("settings-tab-about-badge").is_none());

        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-auto-toggle", cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    let saved = sling_core::SlingConfig::load_or_default(&config_file).unwrap();
    assert!(!saved.update.auto_check_enabled);
    assert_eq!(saved.update.skipped_version.as_deref(), Some("9.9.0"));
    assert!(saved.update.last_checked_epoch_secs > 0);

    // 5. Manual "Check Now" on a skipped version still surfaces the release immediately,
    // and closing + reopening Settings clears transient state so the skipped version stays quiet.
    cx.update_window(sh2, |_, swin, cx| {
        swin.click("settings-update-check-now", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(get_calls.load(Ordering::SeqCst), 2);
    cx.update_window(sh2, |_, swin, cx| {
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(220.0))),
            cx,
        );
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-banner").is_some(),
            "manual check must show latest release even if previously skipped"
        );
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.close_settings(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let sh3 = settings_window_handle(cx, &launcher);
    cx.update_window(sh3, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-tab-about-badge").is_none(),
            "reopening Settings must keep skipped version quiet"
        );
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-banner").is_none());
    })
    .unwrap();

    // 6. HTTP 404 (NoReleasePublished) clears stale cached `last_seen_version`, and UpToDate works.
    *http.payload.lock().unwrap() = Err("HTTP 404: Not Found".to_string());
    cx.update_window(sh3, |_, swin, cx| {
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(get_calls.load(Ordering::SeqCst), 3);
    let after_404 = sling_core::SlingConfig::load_or_default(&config_file).unwrap();
    assert!(
        after_404.update.last_seen_version.is_none(),
        "NoReleasePublished must clear stale cached last_seen_version"
    );

    *http.payload.lock().unwrap() = Ok(format!(
        r#"{{"tag_name":"v{}","html_url":"https://github.com/Naza3/Sling/releases/tag/v{}"}}"#,
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_VERSION")
    ));
    cx.update_window(sh3, |_, swin, cx| {
        swin.click("settings-update-check-now", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(get_calls.load(Ordering::SeqCst), 4);
    cx.update_window(sh3, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-banner").is_none());
        assert!(swin.try_find("settings-update-status").is_some());
        // Clicking update controls must keep Esc alive on the Settings window.
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_settings_open()));
}

#[gpui_kit::test]
fn about_update_in_flight_promotion_en_22px_and_overflow_timestamp_safety(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    // Seed an extreme i64::MAX timestamp (Windows FILETIME overflow safety + forward-skew recovery)
    // and pre-skip v9.8.0: a passive check would stay silent, whereas promoting the queued in-flight
    // check to manual must surface the v9.8.0 banner with only a single HTTP GET.
    engine
        .update_config(|cfg| {
            cfg.update.auto_check_enabled = true;
            cfg.update.last_checked_epoch_secs = i64::MAX;
            cfg.update.skipped_version = Some("v9.8.0".into());
        })
        .unwrap();

    let executor = Arc::new(RecordingExecutor::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::clone(&calls),
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.8.0",
            "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.8.0",
            "published_at": "2026-12-08T00:00:00Z"
        }"#
        .to_string())),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Open Settings (queues passive check on deterministic background executor without completing yet).
    // Switch to About and click "Check Now" while passive check is queued -> promotes to manual
    // without spawning a duplicate request, and rendering i64::MAX never panics.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-status").is_some());
    })
    .unwrap();

    cx.run_until_parked();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "clicking Check Now during an in-flight passive check must promote, not duplicate"
    );

    // 2. Verify promotion surfaced v9.8.0 (despite skipped_version) AND English 22px max font size
    // keeps all 7 sidebar tabs, badge dot, Done button, and update banner within Settings bounds.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_font_size_px(22, window, cx));
    })
    .unwrap();
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(220.0))),
            cx,
        );
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-tab-about-badge").is_some(),
            "promoted manual check must display v9.8.0 update badge"
        );
        assert!(
            swin.try_find("settings-update-banner").is_some(),
            "promoted manual check must display v9.8.0 update banner"
        );

        let root_bounds = swin
            .try_find("settings-window-root")
            .expect("settings-window-root")
            .bounds();
        for id in [
            "settings-tab-general",
            "settings-tab-appearance",
            "settings-tab-sources",
            "settings-tab-categories",
            "settings-tab-extensions",
            "settings-tab-ai",
            "settings-tab-about",
            "settings-tab-about-badge",
            "settings-close-btn",
            "settings-update-banner",
        ] {
            let b = swin.try_find(id).expect(id).bounds();
            assert!(
                b.right() <= root_bounds.right() + px(1.0),
                "{id} overflowed Settings window at 22px English with badge: b={b:?}, root={root_bounds:?}"
            );
        }
    })
    .unwrap();
}

struct MockUpdateInstaller {
    managed: Option<sling_core::PackageManagerKind>,
    can_update: bool,
    download_calls: Arc<AtomicUsize>,
    download_portable_flags: Arc<Mutex<Vec<bool>>>,
    apply_calls: Arc<AtomicUsize>,
    fail_download: Arc<AtomicBool>,
    fail_apply: Arc<AtomicBool>,
}

impl sling_core::UpdateInstaller for MockUpdateInstaller {
    fn managed_by(&self) -> Option<sling_core::PackageManagerKind> {
        self.managed
    }

    fn can_self_update(&self) -> bool {
        self.can_update
    }

    fn download_and_stage(
        &self,
        version: &str,
        portable_mode: bool,
        staging_dir: &std::path::Path,
    ) -> SlingResult<sling_core::StagedUpdate> {
        self.download_calls.fetch_add(1, Ordering::SeqCst);
        self.download_portable_flags
            .lock()
            .unwrap()
            .push(portable_mode);
        if self.fail_download.load(Ordering::SeqCst) {
            return Err(sling_core::SlingError::Platform(
                "simulated SHA-256 mismatch".into(),
            ));
        }
        Ok(sling_core::StagedUpdate {
            version: version.to_string(),
            staged_exe: staging_dir.join(format!("v{version}")).join("sling.exe"),
            sha256_hex: "a".repeat(64),
        })
    }

    fn launch_apply_on_exit(&self, _staged: &sling_core::StagedUpdate) -> SlingResult<()> {
        self.apply_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_apply.load(Ordering::SeqCst) {
            return Err(sling_core::SlingError::Platform(
                "simulated staged binary missing".into(),
            ));
        }
        Ok(())
    }
}

#[gpui_kit::test]
fn portable_auto_downloads_update_and_prompts_quit_to_install(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine(); // StorageMode::Portable
    let executor = Arc::new(RecordingExecutor::default());
    let http_calls = Arc::new(AtomicUsize::new(0));
    let download_calls = Arc::new(AtomicUsize::new(0));
    let portable_flags = Arc::new(Mutex::new(Vec::<bool>::new()));
    let apply_calls = Arc::new(AtomicUsize::new(0));
    let quit_calls = Arc::new(AtomicUsize::new(0));
    let quit_w = Arc::clone(&quit_calls);

    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::clone(&http_calls),
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.7.0",
            "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.7.0",
            "published_at": "2026-12-08T12:00:00Z"
        }"#
        .to_string())),
    });
    let installer = Arc::new(MockUpdateInstaller {
        managed: None,
        can_update: true,
        download_calls: Arc::clone(&download_calls),
        download_portable_flags: Arc::clone(&portable_flags),
        apply_calls: Arc::clone(&apply_calls),
        fail_download: Arc::new(AtomicBool::new(false)),
        fail_apply: Arc::new(AtomicBool::new(false)),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            on_quit_for_update: Some(Arc::new(move || {
                quit_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Opening Settings in Portable mode checks GitHub Releases, then automatically downloads
    // & stages the portable archive in the background without blocking the UI thread.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(http_calls.load(Ordering::SeqCst), 1);
    assert_eq!(download_calls.load(Ordering::SeqCst), 1);
    assert_eq!(portable_flags.lock().unwrap().as_slice(), &[true]);

    // 2. Closing Settings reveals the subtle non-intrusive footer pill; clicking it opens About
    // directly to the verified "Quit & Install" banner, and clicking Quit & Install launches the
    // apply helper and requests clean process exit.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.close_settings(window, cx));
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("footer-update-ready-pill").is_some(),
            "footer must show non-intrusive ready-to-install pill after portable auto-download"
        );
        window.click("footer-update-ready-pill", cx);
    })
    .unwrap();

    let about_win = settings_window_handle(cx, &launcher);
    cx.update_window(about_win, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-install").is_some());
        swin.click("settings-update-install", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(apply_calls.load(Ordering::SeqCst), 1);
    assert_eq!(quit_calls.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn standard_mode_manual_stage_and_scoop_package_manager_fallback(cx: &mut TestAppContext) {
    // Part A: Standard mode does NOT auto-download; user clicks Download Update explicitly,
    // handles retry after failure, and then reaches Quit & Install.
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Standard, tmp.path().join("Sling"));
    let engine = Arc::new(SlingEngine::bootstrap(paths).unwrap());

    let http_calls = Arc::new(AtomicUsize::new(0));
    let download_calls = Arc::new(AtomicUsize::new(0));
    let portable_flags = Arc::new(Mutex::new(Vec::<bool>::new()));
    let fail_download = Arc::new(AtomicBool::new(true));

    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::clone(&http_calls),
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.6.0",
            "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.6.0"
        }"#
        .to_string())),
    });
    let installer = Arc::new(MockUpdateInstaller {
        managed: None,
        can_update: true,
        download_calls: Arc::clone(&download_calls),
        download_portable_flags: Arc::clone(&portable_flags),
        apply_calls: Arc::new(AtomicUsize::new(0)),
        fail_download: Arc::clone(&fail_download),
        fail_apply: Arc::new(AtomicBool::new(false)),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::new(RecordingExecutor::default()) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            ..LauncherCallbacks::default()
        },
    );

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        download_calls.load(Ordering::SeqCst),
        0,
        "Standard mode must wait for explicit Download click instead of auto-downloading"
    );

    // Click Download -> fails -> Retry button appears -> flip failure off -> succeeds to Quit & Install.
    let sh1 = settings_window_handle(cx, &launcher);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-stage").is_some());
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(download_calls.load(Ordering::SeqCst), 1);

    fail_download.store(false, Ordering::SeqCst);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-stage").is_some());
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(download_calls.load(Ordering::SeqCst), 2);
    assert_eq!(portable_flags.lock().unwrap().as_slice(), &[false, false]);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-install").is_some());
    })
    .unwrap();

    // Part B: Scoop-managed installation must NEVER self-download or overwrite; shows Scoop copy button.
    let (_tmp2, engine2) = setup_engine();
    let scoop_dl_calls = Arc::new(AtomicUsize::new(0));
    let scoop_installer = Arc::new(MockUpdateInstaller {
        managed: Some(sling_core::PackageManagerKind::Scoop),
        can_update: false,
        download_calls: Arc::clone(&scoop_dl_calls),
        download_portable_flags: Arc::new(Mutex::new(Vec::new())),
        apply_calls: Arc::new(AtomicUsize::new(0)),
        fail_download: Arc::new(AtomicBool::new(false)),
        fail_apply: Arc::new(AtomicBool::new(false)),
    });
    let scoop_http = Arc::new(MockUpdateHttpClient {
        calls: Arc::new(AtomicUsize::new(0)),
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.6.0",
            "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.6.0"
        }"#
        .to_string())),
    });

    let (handle2, launcher2) = open_launcher(
        cx,
        engine2,
        Arc::new(RecordingExecutor::default()) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            update_http_client: Some(scoop_http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(scoop_installer as Arc<dyn sling_core::UpdateInstaller>),
            ..LauncherCallbacks::default()
        },
    );

    cx.update_window(handle2, |_, window, cx| {
        launcher2.update(cx, |l, cx| l.open_settings(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(scoop_dl_calls.load(Ordering::SeqCst), 0);

    let sh2 = settings_window_handle(cx, &launcher2);
    cx.update_window(sh2, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-copy-cmd").is_some());
        assert!(swin.try_find("settings-update-stage").is_none());
        assert!(swin.try_find("settings-update-install").is_none());
        swin.click("settings-update-copy-cmd", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn self_update_edge_cases_apply_failure_recovery_skip_hides_footer_and_auto_off_respects_toggle(
    cx: &mut TestAppContext,
) {
    // 1. Portable mode with `auto_check_enabled = false` must NOT auto-download even when a cached
    // update exists; clicking Download -> apply failure transitions cleanly back to Retry and hides
    // the footer ready pill; UpToDate clears ReadyToInstall.
    let (_tmp, engine) = setup_engine();
    engine
        .update_config(|cfg| {
            cfg.update.auto_check_enabled = false;
            cfg.update.last_checked_epoch_secs = 1_765_000_000;
            cfg.update.last_seen_version = Some("9.5.0".into());
            cfg.update.last_seen_release_url =
                Some("https://github.com/Naza3/Sling/releases/tag/v9.5.0".into());
        })
        .unwrap();

    let download_calls = Arc::new(AtomicUsize::new(0));
    let apply_calls = Arc::new(AtomicUsize::new(0));
    let quit_calls = Arc::new(AtomicUsize::new(0));
    let quit_w = Arc::clone(&quit_calls);
    let fail_apply = Arc::new(AtomicBool::new(true));

    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::new(AtomicUsize::new(0)),
        payload: Mutex::new(Ok(format!(
            r#"{{"tag_name":"v{}","html_url":"https://github.com/Naza3/Sling/releases/tag/v{}"}}"#,
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_VERSION")
        ))),
    });
    let installer = Arc::new(MockUpdateInstaller {
        managed: None,
        can_update: true,
        download_calls: Arc::clone(&download_calls),
        download_portable_flags: Arc::new(Mutex::new(Vec::new())),
        apply_calls: Arc::clone(&apply_calls),
        fail_download: Arc::new(AtomicBool::new(false)),
        fail_apply: Arc::clone(&fail_apply),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::new(RecordingExecutor::default()) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            on_quit_for_update: Some(Arc::new(move || {
                quit_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // Cached v9.5.0 with auto_check_enabled = false -> zero auto-download!
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_about(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        download_calls.load(Ordering::SeqCst),
        0,
        "Portable mode with auto_check_enabled=false must never auto-download"
    );

    // Manually stage v9.5.0 -> Quit & Install fails -> must recover to Retry Download (not trapped)
    // and never leave a phantom footer-update-ready-pill.
    let sh1 = settings_window_handle(cx, &launcher);
    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-stage").is_some());
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(download_calls.load(Ordering::SeqCst), 1);

    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-install").is_some());
        swin.click("settings-update-install", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(apply_calls.load(Ordering::SeqCst), 1);
    assert_eq!(quit_calls.load(Ordering::SeqCst), 0);

    cx.update_window(sh1, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-stage").is_some(),
            "apply failure must transition back to Retry Download button"
        );
        assert!(swin.try_find("settings-update-install").is_none());
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(window.try_find("footer-update-ready-pill").is_none());
    })
    .unwrap();

    // Stage again, then manual Check Now returns UpToDate -> must clear ReadyToInstall & footer pill.
    fail_apply.store(false, Ordering::SeqCst);
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_about(window, cx));
    })
    .unwrap();
    let sh2 = settings_window_handle(cx, &launcher);
    cx.update_window(sh2, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(sh2, |_, swin, cx| {
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(sh2, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("footer-update-ready-pill").is_none(),
            "UpToDate must clear ReadyToInstall and hide footer update pill"
        );
    })
    .unwrap();
}

struct ManyAppsDiscoverer(usize);

impl AppDiscoverer for ManyAppsDiscoverer {
    fn source_name(&self) -> &'static str {
        "many-apps"
    }

    fn discover(&self) -> SlingResult<Vec<AppEntry>> {
        Ok((0..self.0)
            .map(|i| AppEntry {
                id: AppId::portable("bulk", &format!("app-{i:03}/app-{i:03}.exe")),
                source: SourceKind::Portable,
                name: format!("Bulk App {i:03}"),
                subtitle: format!(r"D:\Portable\app-{i:03}\app-{i:03}.exe"),
                description: format!("Bulk virtualized entry {i:03}"),
                target_path: PathBuf::from(format!(r"D:\Portable\app-{i:03}\app-{i:03}.exe")),
                working_dir: PathBuf::from(format!(r"D:\Portable\app-{i:03}")),
                version: Some("1.0".into()),
                aliases: vec![format!("bulk{i:03}")],
                category: Some("Tools".into()),
                tags: vec!["portable".into()],
                icon_key: None,
                score: None,
                usb_relative: false,
                resolved_target: None,
                distinct_instance: false,
            })
            .collect())
    }
}

#[gpui_kit::test]
fn virtual_list_only_requests_icons_for_visible_rows_and_skips_offscreen_items(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
    let engine = Arc::new(SlingEngine::bootstrap(paths).unwrap());
    engine.refresh_from(&[&ManyAppsDiscoverer(60)]).unwrap();
    engine.shrink_memory();

    let requested = Arc::new(Mutex::new(Vec::<AppId>::new()));
    let req_w = Arc::clone(&requested);
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            on_request_icons: Arc::new(move |ids| {
                req_w.lock().unwrap().extend(ids);
            }),
            ..LauncherCallbacks::default()
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("results-scroll").is_some());
        // First visible row must be present while deep off-screen row 55 is NOT instantiated.
        assert!(
            window
                .try_find("portable::bulk::app-000/app-000.exe")
                .is_some(),
            "first visible row must render in virtual list"
        );
        assert!(
            window
                .try_find("portable::bulk::app-055/app-055.exe")
                .is_none(),
            "off-screen row 55 must stay virtualized and unmounted"
        );
    })
    .unwrap();

    let count = requested.lock().unwrap().len();
    assert!(
        count > 0 && count < 25,
        "virtual list should request lazy icons strictly for the visible viewport (< 25), got {count}"
    );

    // Switch to the Portable filter tab so `app-059` is deterministically the tail item
    // independent of the built-in system command count, then wrap to bottom (ArrowUp from index 0)
    // and back to top (ArrowDown).
    cx.update_window(handle, |_, window, cx| {
        window.press("tab", cx);
        window.render_frame(cx);
        window.press("up", cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find("portable::bulk::app-059/app-059.exe")
                .is_some(),
            "wrapping to bottom must mount tail row inside virtual list"
        );
        window.press("down", cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find("portable::bulk::app-000/app-000.exe")
                .is_some(),
            "wrapping back to top must mount first row cleanly"
        );
        // Empty-state roundtrip: zero matches -> clear query -> virtual list restores cleanly.
        window.input("zzz_no_such_app_999", cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find("portable::bulk::app-000/app-000.exe")
                .is_none()
        );
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find("portable::bulk::app-000/app-000.exe")
                .is_some(),
            "clearing empty query must restore virtualized rows"
        );
    })
    .unwrap();
    let after_scroll_count = requested.lock().unwrap().len();
    assert!(
        after_scroll_count > count,
        "scrolling to off-screen tail must request lazy icons for newly visible rows ({after_scroll_count} <= {count})"
    );

    // Switching to Category Grid (Ctrl+G) must trigger lazy icon requests for uncached grid items.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.enter_grid_mode(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let after_grid_count = requested.lock().unwrap().len();
    assert!(
        after_grid_count > after_scroll_count,
        "CategoryGrid must request lazy icons beyond scrolled SearchList viewport ({after_grid_count} <= {after_scroll_count})"
    );
    let _ = launcher;
}

struct MultiProviderCards;

impl sling_core::ResultProvider for MultiProviderCards {
    fn name(&self) -> &'static str {
        "multi-cards"
    }

    fn query(&self, input: &str) -> Vec<sling_core::ProviderResult> {
        if !input.starts_with("multi ") {
            return Vec::new();
        }
        (0..6)
            .map(|i| {
                sling_core::ProviderResult::copy(
                    format!("mc::{i}"),
                    format!("Provider Result {i}"),
                    format!("Subtitle {i}"),
                    format!("payload-{i}"),
                )
            })
            .collect()
    }
}

#[gpui_kit::test]
fn six_provider_cards_at_22px_scroll_inside_virtual_list_and_prepare_for_hide_cleans_state(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Portable, tmp.path().join("data"));
    let engine = Arc::new(SlingEngine::bootstrap(paths.clone()).unwrap());
    engine.refresh_from(&[&ManyAppsDiscoverer(12)]).unwrap();
    engine.register_provider(Arc::new(MultiProviderCards));

    let suspended = Arc::new(Mutex::new(Vec::<bool>::new()));
    let susp_w = Arc::clone(&suspended);
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            on_hotkey_suspend: Arc::new(move |s| susp_w.lock().unwrap().push(s)),
            ..LauncherCallbacks::default()
        },
    );

    // 1. At 22px font size, 6 provider cards live inside the unified virtual list so the list
    //    viewport stays non-zero and keyboard navigation reaches app rows smoothly.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_font_size_px(22, window, cx));
        window.input("multi ", cx);
        window.render_frame(cx);
        let bounds = window.find("results-scroll").bounds();
        assert!(
            f32::from(bounds.size.height) > 200.0,
            "virtual list must not be squashed by 6 provider cards at 22px (got {:?})",
            bounds.size.height
        );
        assert!(window.try_find("provider-card-mc::0").is_some());
    })
    .unwrap();

    // 2. Opening standalone Settings, arming hotkey recorder, then closing Settings must destroy
    //    the standalone window, resume the global hotkey, and persist config cleanly.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings(window, cx));
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-window-root").is_some());
        swin.click("settings-hotkey-recorder", cx);
        swin.render_frame(cx);
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "closing standalone Settings window must drop its handle so hidden residency stays lean"
    );

    assert_eq!(
        suspended.lock().unwrap().last().copied(),
        Some(false),
        "prepare_for_hide must restore suspended global hotkey"
    );
    assert_eq!(
        sling_core::SlingConfig::load_or_default(&paths.config_file)
            .unwrap()
            .font_size_px,
        22
    );
}

#[gpui_kit::test]
fn ai_probe_custom_categories_and_category_grid_sidebar_flow(cx: &mut TestAppContext) {
    struct ProbeAndAiHttp;
    impl sling_core::JsonHttpClient for ProbeAndAiHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            _body_json: &str,
            _timeout_ms: u32,
        ) -> sling_core::SlingResult<String> {
            Ok(r#"{"choices":[{"message":{"content":"{\"items\":[{\"idx\":0,\"category\":\"dev\",\"summary\":\"十六进制查看工具\",\"keywords\":[\"十六进制\"],\"confidence\":\"high\"}]}"}}]}"#.into())
        }

        fn get_json(&self, _url: &str, _timeout_ms: u32) -> sling_core::SlingResult<String> {
            Ok(r#"{"data":[{"id":"workbuddy/deepseek-v4.1-flash","display_name":"DeepSeek V4.1 Flash","reasoning":true,"reasoning_levels":["none","low","high"]},{"id":"qwen2.5:7b"}]}"#.into())
        }
    }

    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let callbacks = LauncherCallbacks {
        ai_http_client: Some(Arc::new(ProbeAndAiHttp)),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(cx, Arc::clone(&engine), executor, callbacks);

    // 1. Open standalone Settings -> AI tab -> apply Magpie preset -> probe /models -> pick model,
    //    reasoning effort, web lookup mode, then switch to Categories tab to add a custom group.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-ai", cx);
        swin.click("ai-preset-magpie", cx);
        swin.click("ai-probe-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(engine.config().ai.base_url, "http://127.0.0.1:3425/v1");

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("ai-probe-status").is_some(),
            "probe status banner must appear after /models probe"
        );
        assert!(
            swin.try_find("ai-model-pick-0").is_some(),
            "discovered models must render as clickable chips"
        );
        swin.click("ai-model-pick-1", cx);
        swin.click("ai-effort-Low", cx);
        swin.click("ai-lookup-GitHubThenBing", cx);

        swin.click("settings-tab-categories", cx);
        swin.render_frame(cx);
        swin.scroll(
            "settings-categories-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-600.0))),
            cx,
        );
        swin.click("cat-name-box", cx);
        swin.input("AI 工具", cx);
        swin.click("cat-add-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let cfg = engine.config();
    assert_eq!(cfg.ai.model, "workbuddy/deepseek-v4.1-flash");
    assert_eq!(cfg.ai.reasoning_effort, sling_core::AiReasoningEffort::Low);
    assert_eq!(
        cfg.ai.web_lookup,
        sling_core::AiWebLookupMode::GitHubThenBing
    );
    let custom_cat = cfg
        .categories
        .iter()
        .find(|c| c.name_zh == "AI 工具")
        .cloned()
        .expect("custom category must be added to config.categories");

    // 2. Delete the custom category cleanly, close Settings, switch to Category Grid (`Ctrl+G`),
    //    verify sidebar renders and category filtering + Esc step-back work smoothly.
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click(
            gpui_kit::SharedString::from(format!("cat-del-{}", custom_cat.id)),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !engine
            .config()
            .categories
            .iter()
            .any(|c| c.id == custom_cat.id),
        "deleted custom category must be removed from config"
    );

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-g", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("grid-sidebar").is_some(),
            "Category Grid must render the left category navigation sidebar"
        );
        // Click a sidebar nav item, then step back to All via Esc.
        window.click(("grid-nav", 1usize), cx);
        window.render_frame(cx);
        window.press("escape", cx);
        window.render_frame(cx);
        // Open `Ctrl+E` metadata editor, quick-pick category pill #0 (`dev`), and save!
        window.press("ctrl-e", cx);
        window.render_frame(cx);
        window.click(("meta-cat-pill", 0usize), cx);
        window.click("meta-save-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        engine
            .snapshot()
            .entries
            .iter()
            .any(|a| a.custom_category.as_deref() == Some("dev")),
        "quick-pick category pill in Ctrl+E must persist manual category override"
    );
}

#[gpui_kit::test]
fn m69_review_hardening_22px_bounds_enter_category_english_errors_and_alias_lock(
    cx: &mut TestAppContext,
) {
    struct FailingCloudHttp;
    impl sling_core::JsonHttpClient for FailingCloudHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            _body_json: &str,
            _timeout_ms: u32,
        ) -> sling_core::SlingResult<String> {
            Err(sling_core::SlingError::Platform("HTTP 500: boom".into()))
        }

        fn get_json(&self, _url: &str, _timeout_ms: u32) -> sling_core::SlingResult<String> {
            Err(sling_core::SlingError::Platform("HTTP 500: boom".into()))
        }
    }

    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let saved_keys = Arc::new(Mutex::new(Vec::<String>::new()));
    let saved_keys_w = Arc::clone(&saved_keys);
    let callbacks = LauncherCallbacks {
        system_locale: "en-US".to_string(),
        ai_http_client: Some(Arc::new(FailingCloudHttp)),
        save_ai_key: Arc::new(move |k| {
            saved_keys_w.lock().unwrap().push(k.to_string());
            Ok(())
        }),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(cx, Arc::clone(&engine), executor, callbacks);

    // 1. At max 22px font size, Ctrl+K popover, cursor-anchored right-click popover, and Ctrl+E
    //    metadata editor Save/Cancel footer must all remain inside viewport bounds.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_font_size_px(22, window, cx));
        window.render_frame(cx);
        let vp = window.viewport_size();

        // Ctrl+K bottom-docked actions popover
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        let pop = window.find("actions-popover").bounds();
        assert!(
            f32::from(pop.top()) >= 0.0 && pop.bottom() <= vp.height && pop.right() <= vp.width,
            "Ctrl+K popover clipped viewport at 22px: pop={pop:?}, vp={vp:?}"
        );
        window.press("escape", cx);
        window.render_frame(cx);

        // Right-click anchored near y=110px
        launcher.update(cx, |l, cx| {
            l.open_context_menu_for(0, Some(gpui_kit::point(px(200.0), px(110.0))), cx);
        });
        window.render_frame(cx);
        let rc_pop = window.find("actions-popover").bounds();
        assert!(
            f32::from(rc_pop.top()) >= 0.0 && rc_pop.bottom() <= vp.height,
            "Right-click popover clipped viewport at 22px: pop={rc_pop:?}, vp={vp:?}"
        );
        // 1-click quick category pill in actions popover must move the app into `dev`.
        window.click(("act-quick-cat", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        engine
            .snapshot()
            .entries
            .iter()
            .any(|a| a.custom_category.as_deref() == Some("dev")),
        "1-click act-quick-cat pill must persist manual category override"
    );

    // 2. Ctrl+E at 22px keeps Save & Cancel visible, and alias-only edit on an AI/catalog-categorized
    //    (non-manual) app must NOT lock its category into user_overrides.category.
    let pot_before = engine
        .snapshot()
        .entries
        .iter()
        .find(|a| a.entry.name.contains("PotPlayer"))
        .cloned()
        .expect("PotPlayer fixture");
    assert!(
        pot_before.custom_category.is_none(),
        "PotPlayer fixture should start with no manual category override"
    );

    cx.update_window(handle, |_, window, cx| {
        window.input("potplayer", cx);
        window.render_frame(cx);
        let vp = window.viewport_size();
        window.press("ctrl-e", cx);
        window.render_frame(cx);
        let save_bounds = window.find("meta-save-btn").bounds();
        let cancel_bounds = window.find("meta-cancel-btn").bounds();
        assert!(
            save_bounds.bottom() <= vp.height && cancel_bounds.bottom() <= vp.height,
            "Ctrl+E footer buttons clipped at 22px: save={save_bounds:?}, vp={vp:?}"
        );
        // Aliases input is auto-focused: append an alias without touching category, then Save.
        window.input("potvid", cx);
        window.click("meta-save-btn", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    let pot_mid = engine
        .snapshot()
        .entries
        .iter()
        .find(|a| a.entry.id == pot_before.entry.id)
        .cloned()
        .expect("PotPlayer entry");
    assert!(
        pot_mid.custom_aliases.iter().any(|a| a == "potvid"),
        "alias edit must be persisted"
    );
    assert!(
        pot_mid.custom_category.is_none(),
        "alias-only Ctrl+E edit must NOT lock AI/catalog category as manual override (got {:?})",
        pot_mid.custom_category
    );

    // Typing reserved name "未分类" in Ctrl+E must NOT persist "未分类" into user_overrides.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-e", cx);
        window.render_frame(cx);
        window.click("meta-category-box", cx);
        window.press("ctrl-a", cx);
        window.input("未分类", cx);
        window.click("meta-save-btn", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let snap_after = engine.snapshot();
    let pot_after = snap_after
        .entries
        .iter()
        .find(|a| a.entry.id == pot_before.entry.id)
        .unwrap();
    assert!(
        pot_after.custom_category.is_none(),
        "boilerplate category name must never be stored in user_overrides"
    );

    // 3. Standalone Settings -> AI & Categories in English mode:
    //    - Enabling web lookup while local_only is on shows `ai-web-lookup-local-warn`.
    //    - Probing a cloud endpoint with local_only=true + newly typed key yields an English error
    //      (zero CJK characters) AND still marks `has_ai_key = true` (revealing `ai-clear-key-btn`).
    //    - Pressing Enter in `cat-name-box` on Categories tab adds the category.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx); // clear search query
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-ai", cx);
        swin.click("ai-preset-openai", cx);
        swin.click("ai-toggle-local-only", cx); // re-lock LLM local-only while URL is api.openai.com
        swin.scroll(
            "settings-ai-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-220.0))),
            cx,
        );
        swin.click("ai-lookup-GitHubOnly", cx);
        swin.render_frame(cx);
        assert!(engine.config().ai.local_only);
        assert_eq!(
            engine.config().ai.web_lookup,
            sling_core::AiWebLookupMode::GitHubOnly
        );
        assert!(
            swin.try_find("ai-web-lookup-local-warn").is_some(),
            "local_only + network web_lookup must render explicit warning banner"
        );
        swin.click("ai-api-key-box", cx);
        swin.input("sk-test-persist-on-fail", cx);
        swin.scroll(
            "settings-ai-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(220.0))),
            cx,
        );
        swin.click("ai-probe-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        let err_text = launcher
            .read(cx)
            .ai_probe_error_text()
            .expect("probe must fail against cloud URL when local_only is on");
        assert!(
            !err_text
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
            "English UI probe error must not leak Chinese text: {err_text}"
        );
        swin.scroll(
            "settings-ai-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-260.0))),
            cx,
        );
        assert!(
            swin.try_find("ai-clear-key-btn").is_some(),
            "successfully saved API key must surface Clear Key button even when subsequent probe fails"
        );

        swin.click("settings-tab-categories", cx);
        swin.render_frame(cx);
        swin.scroll(
            "settings-categories-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-900.0))),
            cx,
        );
        swin.click("cat-name-box", cx);
        swin.input("Audio Lab", cx);
        swin.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert!(
        engine
            .config()
            .categories
            .iter()
            .any(|c| c.name_en == "Audio Lab"),
        "pressing Enter inside cat-name-box must add the category group"
    );
    assert!(
        saved_keys
            .lock()
            .unwrap()
            .iter()
            .any(|k| k == "sk-test-persist-on-fail")
    );

    // 4. Category Grid (`Ctrl+G`): selecting a category and then searching for a zero-hit query
    //    must keep that active category visible in the sidebar (never vanish while active).
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-g", cx);
        window.render_frame(cx);
        // Click a specific category entry (index 1 is after All, or 2 if Pinned exists).
        window.click(("grid-nav", 1usize), cx);
        window.render_frame(cx);
        window.input("zzz_no_such_app_xyz", cx);
        window.render_frame(cx);
        assert!(
            window.try_find(("grid-nav", 1usize)).is_some(),
            "active category entry must stay visible in Ctrl+G sidebar during 0-hit search"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn probe_cancelled_by_save_does_not_wedge_probe_button(cx: &mut TestAppContext) {
    struct GatedProbeHttp {
        calls: AtomicUsize,
        gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    }

    impl sling_core::JsonHttpClient for GatedProbeHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            _body_json: &str,
            _timeout_ms: u32,
        ) -> sling_core::SlingResult<String> {
            Ok("{}".into())
        }

        fn get_json(&self, _url: &str, _timeout_ms: u32) -> sling_core::SlingResult<String> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                // First probe waits until the test clicks Save while Probing, then returns stale data.
                let mut released = self.gate.0.lock().unwrap();
                while !*released {
                    released = self.gate.1.wait(released).unwrap();
                }
                Ok(r#"{"data":[{"id":"stale-model"}]}"#.into())
            } else {
                Ok(r#"{"data":[{"id":"fresh-model"}]}"#.into())
            }
        }
    }

    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let http = Arc::new(GatedProbeHttp {
        calls: AtomicUsize::new(0),
        gate: Arc::clone(&gate),
    });
    let callbacks = LauncherCallbacks {
        ai_http_client: Some(Arc::clone(&http) as Arc<dyn sling_core::JsonHttpClient>),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(cx, Arc::clone(&engine), executor, callbacks);

    // 1. Start slow probe #1, then click Save while probe #1 is still in flight.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-ai", cx);
        swin.click("ai-preset-magpie", cx);
        swin.click("ai-probe-btn", cx);
        swin.render_frame(cx);
        swin.click("ai-save-btn", cx);
        swin.render_frame(cx);
    })
    .unwrap();

    // Release slow probe #1 and drain tasks: stale probe must NOT overwrite model or wedge state.
    {
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
    }
    cx.run_until_parked();
    assert_ne!(
        engine.config().ai.model,
        "stale-model",
        "stale probe superseded by Save must not write its model"
    );

    // 2. Clicking Probe again must work immediately (not stuck in AiProbeUiState::Probing).
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("ai-probe-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(
        engine.config().ai.model,
        "fresh-model",
        "second probe after Save-cancel must execute and auto-select discovered model"
    );
    assert!(http.calls.load(Ordering::SeqCst) >= 2);
}

#[gpui_kit::test]
fn fullscreen_launchpad_default_mode_f11_toggle_spotlight_and_backdrop_dismiss(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let hide_count = Arc::new(AtomicUsize::new(0));
    let hide_w = Arc::clone(&hide_count);
    let enter_fs_count = Arc::new(AtomicUsize::new(0));
    let enter_w = Arc::clone(&enter_fs_count);
    let exit_fs_count = Arc::new(AtomicUsize::new(0));
    let exit_w = Arc::clone(&exit_fs_count);

    let callbacks = LauncherCallbacks {
        on_hide: Arc::new(move || {
            hide_w.fetch_add(1, Ordering::SeqCst);
        }),
        on_enter_fullscreen: Some(Arc::new(move || {
            enter_w.fetch_add(1, Ordering::SeqCst);
        })),
        on_exit_fullscreen: Some(Arc::new(move |_, _, _, _| {
            exit_w.fetch_add(1, Ordering::SeqCst);
        })),
        ..LauncherCallbacks::default()
    };
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Default floating launch -> F11 expands into Fullscreen Launchpad with hero search
    //    capsule, horizontal category dock, source dock, utility dock, and bottom bar.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
        assert!(window.try_find("btn-fullscreen").is_some());
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        for id in [
            "launchpad-canvas",
            "launchpad-search-capsule",
            "launchpad-category-dock",
            "launchpad-source-dock",
            "launchpad-utility-dock",
            "launchpad-footer",
        ] {
            assert!(
                window.try_find(id).is_some(),
                "Fullscreen Launchpad must render `{id}`"
            );
        }

        // 2. Typing a calculation in Fullscreen surfaces the Spotlight glass panel and Enter copies.
        window.input("6*7", cx);
        window.render_frame(cx);
        assert!(window.try_find("launchpad-spotlight-panel").is_some());
        assert!(window.try_find("calc-card").is_some());
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(enter_fs_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("42")
    );

    // 3. Esc clears Spotlight back to Launchpad gallery; clicking a category pill filters;
    //    clicking empty canvas dismisses via on_hide.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("launchpad-category-dock").is_some());
        window.click(("grid-nav", 1usize), cx);
        window.render_frame(cx);
        // Click top-left empty margin of launchpad-canvas to dismiss like macOS Launchpad.
        window.click_at("launchpad-canvas", gpui_kit::point(px(12.0), px(240.0)), cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        hide_count.load(Ordering::SeqCst) >= 1,
        "clicking empty backdrop in Fullscreen Launchpad must dismiss the window"
    );

    // 4. Configure default startup mode to Fullscreen in Settings -> persists to config.toml,
    //    and prepare_for_show opens directly in Fullscreen Launchpad.
    cx.update_window(handle, |_, window, cx| {
        window.press("f11", cx); // exit fullscreen back to floating
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
    })
    .unwrap();
    cx.run_until_parked();
    assert!(exit_fs_count.load(Ordering::SeqCst) >= 1);

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("layout-fullscreen", cx);
        swin.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        // Re-prepare for show: must respect persisted Fullscreen default mode!
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        assert_eq!(
            launcher.read(cx).view_mode(),
            sling_core::ViewMode::CategoryGrid
        );
    })
    .unwrap();
    cx.run_until_parked();

    assert!(enter_fs_count.load(Ordering::SeqCst) >= 2);
    let saved_cfg = sling_core::SlingConfig::load_or_default(&engine.paths().config_file).unwrap();
    assert_eq!(
        saved_cfg.layout_mode,
        sling_core::LauncherLayoutMode::Fullscreen
    );
}

struct MultiCardTestProvider;

impl sling_core::ResultProvider for MultiCardTestProvider {
    fn name(&self) -> &'static str {
        "multi-card-test"
    }

    fn query(&self, query: &str) -> Vec<sling_core::ProviderResult> {
        let Some(rest) = query.trim().strip_prefix("prov ") else {
            return Vec::new();
        };
        (0..6)
            .map(|i| {
                sling_core::ProviderResult::copy(
                    format!("prov::{i}"),
                    format!("Provider Result {i}: {rest}"),
                    "Fullscreen Spotlight Scroll Check",
                    format!("copied-{i}-{rest}"),
                )
            })
            .collect()
    }
}

#[gpui_kit::test]
fn fullscreen_launchpad_everything_spotlight_providers_and_topmost_yield(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    engine.update_config_in_memory(|cfg| {
        cfg.always_on_top = false;
        cfg.font_size_px = 22;
    });
    engine.register_provider(Arc::new(MultiCardTestProvider));
    let executor = Arc::new(RecordingExecutor::default());
    let topmost_events = Arc::new(Mutex::new(Vec::<bool>::new()));
    let tm_w = Arc::clone(&topmost_events);
    let http = Arc::new(MockUpdateHttpClient {
        calls: Arc::new(AtomicUsize::new(0)),
        payload: Mutex::new(Ok(r#"{
            "tag_name": "v9.9.0",
            "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.9.0"
        }"#
        .to_string())),
    });
    let installer = Arc::new(MockUpdateInstaller {
        managed: None,
        can_update: true,
        download_calls: Arc::new(AtomicUsize::new(0)),
        download_portable_flags: Arc::new(Mutex::new(Vec::new())),
        apply_calls: Arc::new(AtomicUsize::new(0)),
        fail_download: Arc::new(AtomicBool::new(false)),
        fail_apply: Arc::new(AtomicBool::new(false)),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            file_search_backend: Some(Arc::new(MockEverythingBackend { available: true })),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            on_always_on_top_change: Arc::new(move |enabled| {
                tm_w.lock().unwrap().push(enabled);
            }),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Enter Fullscreen Launchpad and verify Everything file search renders with bounded height,
    //    `Ctrl+O` opens folder & yields HWND_TOPMOST even when `always_on_top == false`, and
    //    clearing the query leaves no stale Everything results when exiting to floating SearchList.
    cx.update_window(handle, |_, window, cx| {
        window.resize(size(px(1280.0), px(720.0)));
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        window.input("f report", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(80));
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let panel = window
            .try_find("launchpad-spotlight-panel")
            .expect("Everything Spotlight panel must render in Fullscreen Launchpad");
        assert!(
            f32::from(panel.bounds().size.height) >= 120.0
                && f32::from(panel.bounds().bottom()) <= 720.0,
            "bounded file-search Spotlight must have non-collapsed height within viewport: {:?}",
            panel.bounds()
        );
        assert!(
            window.try_find("file-hit-0").is_some(),
            "Everything result row must be visible inside Fullscreen Spotlight"
        );
        window.press("ctrl-o", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !executor.opened_folders.lock().unwrap().is_empty(),
        "Ctrl+O in Fullscreen Everything search must reveal containing folder"
    );
    assert!(
        topmost_events.lock().unwrap().contains(&false),
        "Ctrl+O in Fullscreen must yield HWND_TOPMOST so Explorer surfaces in front"
    );

    // Clear query inside Fullscreen -> exit via F11 -> floating SearchList must NOT show stale file hits.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.render_frame(cx);
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
        assert!(
            window.try_find("file-hit-0").is_none(),
            "clearing f query in Fullscreen must reset Everything state without leaking to SearchList"
        );
    })
    .unwrap();
    cx.run_until_parked();

    // 2. Re-enter Fullscreen at 22px font on 1280x720: 6-card custom ResultProvider fits within
    //    viewport via scroll, `Ctrl+K` does NOT open ghost app actions on Provider or Calc,
    //    and `Enter` activates the selected provider cleanly.
    cx.update_window(handle, |_, window, cx| {
        window.press("f11", cx);
        window.render_frame(cx);
        window.input("prov demo", cx);
        window.render_frame(cx);
        let panel = window
            .try_find("launchpad-spotlight-panel")
            .expect("custom provider Spotlight panel must render");
        assert!(
            f32::from(panel.bounds().bottom()) <= 720.0,
            "6-card provider Spotlight at 22px font must stay bounded inside 720p viewport: {:?}",
            panel.bounds()
        );
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("actions-popover").is_none(),
            "Ctrl+K must not open ghost app actions while Provider Spotlight is active"
        );
        window.press("down", cx);
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("copied-1-demo")
    );

    // Calc query that also fuzzy-matches "7-Zip" ("7-2") must not latch ghost actions on Ctrl+K.
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.render_frame(cx);
        window.input("7-2", cx);
        window.render_frame(cx);
        assert!(window.try_find("calc-card").is_some());
        window.press("ctrl-k", cx);
        window.render_frame(cx);
        assert!(window.try_find("actions-popover").is_none());
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("5"),
        "Enter after Ctrl+K on Calc Spotlight must copy calc answer instead of launching a hidden app"
    );

    // 3. Staged update in Portable Fullscreen surfaces `footer-update-ready-pill` and
    //    `open_release_url` yields HWND_TOPMOST even with `always_on_top == false`.
    topmost_events.lock().unwrap().clear();
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.press("ctrl-,", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let settings_handle = settings_window_handle(cx, &launcher);
    cx.update_window(settings_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-tab-about", cx);
        swin.render_frame(cx);
        swin.click("settings-update-download", cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        topmost_events.lock().unwrap().contains(&false),
        "open_release_url in Fullscreen must yield HWND_TOPMOST even when always_on_top is false"
    );

    cx.update_window(settings_handle, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        // Clear toast so footer shows the ready-to-install update pill in Fullscreen Launchpad.
        launcher.update(cx, |l, cx| {
            l.prepare_for_show(window, cx);
            l.toggle_fullscreen(window, cx);
        });
        window.render_frame(cx);
        assert!(
            window.try_find("footer-update-ready-pill").is_some(),
            "Fullscreen Launchpad footer must surface staged update-ready pill"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn fullscreen_launchpad_roundtrip_2d_nav_inspector_and_focus_hygiene(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let hide_count = Arc::new(AtomicUsize::new(0));
    let hide_w = Arc::clone(&hide_count);
    let enter_fs_count = Arc::new(AtomicUsize::new(0));
    let enter_w = Arc::clone(&enter_fs_count);

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            on_hide: Arc::new(move || {
                hide_w.fetch_add(1, Ordering::SeqCst);
            }),
            on_enter_fullscreen: Some(Arc::new(move || {
                enter_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Standard (SearchList) -> F11 -> F11 must restore SearchList (not CategoryGrid).
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(launcher.read(cx).view_mode(), ViewMode::SearchList);
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
        assert_eq!(
            launcher.read(cx).view_mode(),
            ViewMode::SearchList,
            "F11 round-trip from Standard SearchList must restore SearchList"
        );
    })
    .unwrap();
    cx.run_until_parked();

    // 2. Compact mode -> F11 -> F11 must restore collapsed Compact bar (`is_compact_collapsed`).
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.set_layout_mode(sling_core::LauncherLayoutMode::Compact, window, cx);
        });
        window.render_frame(cx);
        assert!(launcher.read(cx).is_compact_collapsed(cx));
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
        assert!(
            launcher.read(cx).is_compact_collapsed(cx),
            "F11 round-trip from Compact must restore collapsed single search bar"
        );
    })
    .unwrap();
    cx.run_until_parked();

    // 3. Multi-section 2D vertical navigation, Ctrl+I Inspector toggle, focus hygiene on
    //    `grid-nav` / `btn-inspector`, and prepare_for_hide cancelling queued fullscreen enter.
    cx.update_window(handle, |_, window, cx| {
        window.resize(size(px(1440.0), px(900.0)));
        window.press("f11", cx);
        window.render_frame(cx);
        // FixtureDiscoverer spans multiple 1-2 item sections; Down must step cleanly across sections.
        window.press("down", cx);
        window.render_frame(cx);
        window.press("ctrl-i", cx);
        window.render_frame(cx);
        let vp_w = window.viewport_size().width;
        let drawer_bounds = window
            .try_find("launchpad-inspector-drawer")
            .expect("Ctrl+I in Fullscreen Launchpad must mount floating Inspector drawer")
            .bounds();
        let card_bounds = window
            .try_find("launchpad-inspector-card")
            .expect("Ctrl+I in Fullscreen Launchpad must mount floating glass Inspector card")
            .bounds();
        let panel_bounds = window
            .try_find("inspector-panel")
            .expect("Inspector root panel must render inside Launchpad card")
            .bounds();
        let scroll_bounds = window
            .try_find("inspector-scroll")
            .expect("Ctrl+I in Fullscreen Launchpad must mount floating glass Inspector")
            .bounds();
        let expected_drawer_w = px((328.0_f32).min(f32::from(vp_w) * 0.36));
        assert!(
            (drawer_bounds.size.width - expected_drawer_w).abs() <= px(2.0),
            "Fullscreen Launchpad Inspector drawer width mismatch at viewport {vp_w:?}: expected ~{expected_drawer_w:?}, got {:?}",
            drawer_bounds.size.width
        );
        assert!(
            panel_bounds.size.width >= card_bounds.size.width - px(4.0),
            "Inspector panel must fill its Launchpad card rather than self-squishing to 38%: panel={:?} card={:?}",
            panel_bounds.size.width,
            card_bounds.size.width
        );
        assert!(
            scroll_bounds.size.width >= card_bounds.size.width * 0.85,
            "Inspector scroll viewport must span the full card width: scroll={:?} card={:?}",
            scroll_bounds.size.width,
            card_bounds.size.width
        );
        for btn_id in ["insp-launch", "insp-pin", "insp-folder"] {
            let b = window
                .try_find(btn_id)
                .unwrap_or_else(|| panic!("expected `{btn_id}` inside Fullscreen Inspector"))
                .bounds();
            assert!(
                b.size.width > px(40.0)
                    && b.left() >= card_bounds.left()
                    && b.right() <= card_bounds.right()
                    && b.bottom() <= card_bounds.bottom(),
                "Fullscreen Inspector button `{btn_id}` clipped or squished: btn={b:?} card={card_bounds:?}"
            );
        }

        // Empty-match Inspector state inside Fullscreen Launchpad must also fill its card cleanly.
        window.input("zzzz_no_such_app", cx);
        window.render_frame(cx);
        let empty_card = window
            .try_find("launchpad-inspector-card")
            .expect("empty-state card")
            .bounds();
        let empty_panel = window
            .try_find("inspector-panel")
            .expect("empty-state panel")
            .bounds();
        assert!(
            empty_panel.size.width >= empty_card.size.width - px(4.0),
            "empty-state Launchpad Inspector must also fill its card cleanly: panel={:?} card={:?}",
            empty_panel.size.width,
            empty_card.size.width
        );
        window.press("escape", cx);
        window.render_frame(cx);

        window.click("btn-inspector", cx);
        window.render_frame(cx);
        assert!(window.try_find("inspector-scroll").is_none());
        assert!(
            launcher.read(cx).is_search_input_focused(window, cx),
            "clicking btn-inspector must keep search input focused"
        );
        window.click(("launchpad-sec-head", 0usize), cx);
        window.render_frame(cx);
        assert_eq!(
            hide_count.load(Ordering::SeqCst),
            0,
            "clicking a Launchpad section heading must not accidentally dismiss Sling"
        );
        window.click(("grid-nav", 1usize), cx);
        window.render_frame(cx);
        assert!(
            launcher.read(cx).is_search_input_focused(window, cx),
            "clicking category ribbon pill must keep search input focused"
        );
        assert_eq!(hide_count.load(Ordering::SeqCst), 0);
    })
    .unwrap();
    cx.run_until_parked();

    // Verify prepare_for_hide cancels a queued deferred on_enter_fullscreen before it fires.
    let before_enter = enter_fs_count.load(Ordering::SeqCst);
    cx.update_window(handle, |_, window, cx| {
        window.press("f11", cx); // exit fullscreen
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.press("f11", cx); // queues deferred on_enter_fullscreen
        launcher.update(cx, |l, cx| l.prepare_for_hide(cx)); // cancels via resize_gen bump
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        enter_fs_count.load(Ordering::SeqCst),
        before_enter,
        "prepare_for_hide must cancel queued deferred on_enter_fullscreen to prevent hidden VRAM expansion"
    );

    // 4. Desktop-resolution (1440x900) Fullscreen Launchpad must render the full uncapped 296px
    //    Inspector card and fill 100% of its inner width with zero self-squishing.
    let (wide_handle, _) = cx.update(|cx| {
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(1440.0), px(900.0)),
        };
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |window, cx| {
                let view = cx.new(|cx| {
                    SlingLauncher::new(
                        Arc::clone(&engine),
                        Arc::clone(&executor) as Arc<dyn AppExecutor>,
                        LauncherCallbacks::default(),
                        window,
                        cx,
                    )
                });
                view.update(cx, |l, cx| l.set_scanning(false, cx));
                view
            },
        )
        .expect("open 1440x900 fullscreen test window")
    });
    cx.update_window(wide_handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("f11", cx);
        window.render_frame(cx);
        window.press("ctrl-i", cx);
        window.render_frame(cx);
        let card = window
            .try_find("launchpad-inspector-card")
            .expect("1440x900 Inspector card")
            .bounds();
        let panel = window
            .try_find("inspector-panel")
            .expect("1440x900 Inspector panel")
            .bounds();
        let scroll = window
            .try_find("inspector-scroll")
            .expect("1440x900 Inspector scroll")
            .bounds();
        assert!(
            (card.size.width - px(296.0)).abs() <= px(2.0),
            "1440x900 Launchpad Inspector card must render at 296px, got {:?}",
            card.size.width
        );
        assert!(
            panel.size.width >= card.size.width - px(4.0)
                && scroll.size.width >= card.size.width * 0.85,
            "1440x900 Launchpad Inspector content must fill full card: card={:?} panel={:?} scroll={:?}",
            card.size.width,
            panel.size.width,
            scroll.size.width
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn m611_category_reorder_inline_edit_and_live_propagation(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Open standalone Settings directly at Categories tab, move category #0 down and #1 up,
    //    then add a custom category, promote it to top, and edit it in place.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_categories(window, cx));
    })
    .unwrap();

    let swin_handle = settings_window_handle(cx, &launcher);
    let initial_ids: Vec<String> = engine
        .config()
        .categories
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert!(initial_ids.len() >= 3);

    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-categories-body").is_some());
        assert!(swin.try_find(("cat-row", 0usize)).is_some());

        // Move index 0 ("dev") down to index 1.
        swin.click(("cat-down", 0usize), cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let after_down: Vec<String> = engine
        .config()
        .categories
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(after_down[0], initial_ids[1]);
    assert_eq!(after_down[1], initial_ids[0]);

    // Move index 1 back up to index 0, then add a custom category "下载管理".
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.click(("cat-up", 1usize), cx);
        swin.render_frame(cx);
        swin.scroll(
            "settings-categories-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-800.0))),
            cx,
        );
        swin.click("cat-name-box", cx);
        swin.input("下载管理", cx);
        swin.click("cat-hint-box", cx);
        swin.input("aria2, IDM", cx);
        swin.click("cat-add-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let added = engine
        .config()
        .categories
        .iter()
        .find(|c| c.name_zh == "下载管理")
        .cloned()
        .expect("custom category must be created");
    let added_idx = engine
        .config()
        .categories
        .iter()
        .position(|c| c.id == added.id)
        .unwrap();

    // Assign PotPlayer to this custom category so we verify in-place edit preserves its mapping.
    engine
        .set_app_category(
            &AppId::new("portable::usb::potplayer/potplayermini64.exe"),
            Some(&added.id),
        )
        .unwrap();
    let snap = engine.snapshot();
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.apply_snapshot(snap, cx));
        window.render_frame(cx);
    })
    .unwrap();

    // Open in-place editor for the custom category -> Esc must cancel editing WITHOUT closing Settings.
    let edit_btn_id = gpui_kit::SharedString::from(format!("cat-edit-{}", added.id));
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click(edit_btn_id.clone(), cx);
        swin.render_frame(cx);
        assert!(swin.try_find(("cat-edit-row", added_idx)).is_some());
        swin.press("escape", cx);
        swin.render_frame(cx);
        assert!(
            launcher.read(cx).is_settings_open(),
            "Esc while editing a category must cancel edit without closing Settings"
        );
        assert!(swin.try_find(("cat-edit-row", added_idx)).is_none());

        // Re-open editor, rename to "下载中心" + new AI hint, and save via cat-edit-save.
        swin.click(edit_btn_id.clone(), cx);
        swin.render_frame(cx);
        swin.click("cat-edit-name-box", cx);
        swin.press("ctrl-a", cx);
        swin.input("下载中心", cx);
        swin.click("cat-edit-hint-box", cx);
        swin.press("ctrl-a", cx);
        swin.input("下载器、BT、网盘", cx);
        swin.click("cat-edit-save", cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    let updated = engine
        .config()
        .categories
        .iter()
        .find(|c| c.id == added.id)
        .cloned()
        .expect("in-place edit must preserve stable CategoryDef.id");
    assert_eq!(updated.name_zh, "下载中心");
    assert_eq!(updated.hint, "下载器、BT、网盘");
    assert!(
        engine
            .snapshot()
            .entries
            .iter()
            .any(|e| e.custom_category.as_deref() == Some(added.id.as_str())),
        "in-place category edit must preserve existing app manual category overrides"
    );

    // Promote custom category straight to position 0 via engine reorder, verify case-only rename
    // (P2-4), duplicate-draft preservation (P3-2), and P1-3 focus recovery when reorder drops edit.
    let new_idx = engine
        .config()
        .categories
        .iter()
        .position(|c| c.id == added.id)
        .unwrap();
    engine.reorder_category(new_idx, 0).unwrap();
    engine
        .update_category(&added.id, "ai tools", "下载器、BT、网盘")
        .unwrap();
    engine
        .update_category(&added.id, "AI Tools", "下载器、BT、网盘")
        .unwrap();
    let persisted = sling_core::SlingConfig::load_or_default(&engine.paths().config_file).unwrap();
    assert_eq!(persisted.categories[0].id, added.id);
    assert_eq!(
        persisted.categories[0].name_zh, "AI Tools",
        "case-only rename must persist cleanly"
    );

    // Re-open inline edit, attempt duplicate name ("dev") -> draft must stay open (P3-2),
    // then click ("cat-down", 1) while editing row 0 -> drops editing_category and restores
    // container focus so pressing Esc closes Settings immediately (P1-3).
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.scroll(
            "settings-categories-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(800.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click(edit_btn_id.clone(), cx);
        swin.render_frame(cx);
        swin.click("cat-edit-name-box", cx);
        swin.press("ctrl-a", cx);
        swin.input("dev", cx);
        swin.click("cat-edit-save", cx);
        swin.render_frame(cx);
        assert!(
            swin.try_find(("cat-edit-row", 0usize)).is_some(),
            "duplicate/invalid category edit must keep inline edit draft open"
        );

        // Reorder another row while editing row 0 -> must recover container focus so Esc works!
        swin.click(("cat-down", 1usize), cx);
        swin.render_frame(cx);
        assert!(swin.try_find(("cat-edit-row", 0usize)).is_none());
        swin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !cx.read(|cx| launcher.read(cx).is_settings_open()),
        "Esc must close Settings after reorder drops an active inline category editor"
    );

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-g", cx);
        window.render_frame(cx);
        assert!(window.try_find("grid-sidebar").is_some());
        assert!(window.try_find(("grid-nav", 1usize)).is_some());
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(window.try_find("launchpad-category-dock").is_some());
        assert!(window.try_find(("grid-nav", 1usize)).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn m611_standalone_settings_window_bounds_persistence_single_instance_and_22px_layout(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let hide_count = Arc::new(AtomicUsize::new(0));
    let hide_w = Arc::clone(&hide_count);
    let focus_settings_count = Arc::new(AtomicUsize::new(0));
    let focus_w = Arc::clone(&focus_settings_count);
    let closed_settings_count = Arc::new(AtomicUsize::new(0));
    let closed_w = Arc::clone(&closed_settings_count);
    let sw_backdrop_count = Arc::new(AtomicUsize::new(0));
    let sw_backdrop_w = Arc::clone(&sw_backdrop_count);
    let reveal_launcher_count = Arc::new(AtomicUsize::new(0));
    let reveal_w = Arc::clone(&reveal_launcher_count);

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            on_hide: Arc::new(move || {
                hide_w.fetch_add(1, Ordering::SeqCst);
            }),
            on_settings_window_focus: Some(Arc::new(move || {
                focus_w.fetch_add(1, Ordering::SeqCst);
            })),
            on_settings_window_backdrop: Some(Arc::new(move |_, _| {
                sw_backdrop_w.fetch_add(1, Ordering::SeqCst);
                true
            })),
            on_settings_window_closed: Some(Arc::new(move || {
                closed_w.fetch_add(1, Ordering::SeqCst);
            })),
            on_reveal_launcher: Some(Arc::new(move || {
                reveal_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Opening Settings auto-hides the main Launcher window.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-,", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        hide_count.load(Ordering::SeqCst),
        1,
        "opening standalone Settings window must auto-hide the main Launcher window"
    );
    let first_handle = settings_window_handle(cx, &launcher);

    // 2. Requesting Settings a second time (at Categories) reuses the exact same window handle,
    //    invokes on_settings_window_focus, and navigates straight to Categories without duplicating.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_categories(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        settings_window_handle(cx, &launcher),
        first_handle,
        "reopening Settings while open must reuse single-instance window handle"
    );
    assert_eq!(focus_settings_count.load(Ordering::SeqCst), 1);

    // 3. Switch to Appearance (verify Light theme & scale sync back to Launcher live with a single
    //    coalesced Settings backdrop sync), and check 680x500 @ 22px sidebar non-overlap + forms.
    sw_backdrop_count.store(0, Ordering::SeqCst);
    cx.update_window(first_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-categories-body").is_some());
        swin.click("settings-tab-appearance", cx);
        swin.render_frame(cx);
        swin.click("theme-light-chip", cx);
        swin.click("scale-110", cx);
        swin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| launcher.read(cx).ui_scale_percent()), 110);
    assert_eq!(engine.config().theme, sling_core::ThemePreference::Light);
    assert_eq!(
        sw_backdrop_count.load(Ordering::SeqCst),
        1,
        "theme change in Settings must schedule a single coalesced Settings backdrop sync"
    );

    // Check 22px layout at minimum width 680x500 across Sidebar + AI/Extensions/Categories/Sources.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.set_font_size_px(22, window, cx));
    })
    .unwrap();
    cx.update_window(first_handle, |_, swin, cx| {
        swin.resize(size(px(680.0), px(500.0)));
        swin.render_frame(cx);
        let root = swin.find("settings-window-root").bounds();
        let nav_box = swin.find("settings-sidebar-nav").bounds();
        let storage_box = swin.find("settings-storage-card").bounds();
        assert!(
            nav_box.bottom() <= storage_box.top() + px(1.0),
            "sidebar nav list must never overlap bottom storage card at 680x500 @ 22px: nav={nav_box:?}, storage={storage_box:?}"
        );
        for tab_id in [
            "settings-tab-general",
            "settings-tab-appearance",
            "settings-tab-sources",
            "settings-tab-categories",
            "settings-tab-extensions",
            "settings-tab-ai",
            "settings-tab-about",
            "settings-close-btn",
        ] {
            let b = swin.find(tab_id).bounds();
            assert!(
                b.right() <= root.right() + px(1.0) && b.bottom() <= root.bottom() + px(1.0),
                "{tab_id} clipped at 680x500 with 22px font: b={b:?}, root={root:?}"
            );
        }

        // Verify wrapped inner form rows keep usable width (>= 48px) and stay inside 680px right edge.
        swin.click("settings-tab-ai", cx);
        swin.render_frame(cx);
        for id in ["ai-base-url-box", "ai-model-box", "ai-probe-btn"] {
            let b = swin.find(id).bounds();
            assert!(
                f32::from(b.size.width) >= 48.0 && b.right() <= root.right() + px(1.0),
                "AI form control `{id}` squashed or clipped at 680x500 @ 22px: b={b:?}, root={root:?}"
            );
        }
        swin.click("settings-tab-extensions", cx);
        swin.render_frame(cx);
        swin.scroll(
            "settings-extensions-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-900.0))),
            cx,
        );
        swin.render_frame(cx);
        for id in ["ext-web-url-box", "settings-add-web-shortcut"] {
            let b = swin.find(id).bounds();
            assert!(
                f32::from(b.size.width) >= 48.0 && b.right() <= root.right() + px(1.0),
                "Extensions form control `{id}` squashed or clipped at 680x500 @ 22px: b={b:?}, root={root:?}"
            );
        }
        swin.click("settings-tab-categories", cx);
        swin.render_frame(cx);
        swin.scroll(
            "settings-categories-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-900.0))),
            cx,
        );
        swin.render_frame(cx);
        for id in ["cat-name-box", "cat-add-btn"] {
            let b = swin.find(id).bounds();
            assert!(
                f32::from(b.size.width) >= 48.0 && b.right() <= root.right() + px(1.0),
                "Categories form control `{id}` squashed or clipped at 680x500 @ 22px: b={b:?}, root={root:?}"
            );
        }
        swin.click("settings-tab-sources", cx);
        swin.render_frame(cx);
        for id in ["sources-root-path-box", "settings-add-root"] {
            let b = swin.find(id).bounds();
            assert!(
                f32::from(b.size.width) >= 48.0 && b.right() <= root.right() + px(1.0),
                "Sources form control `{id}` squashed or clipped at 680x500 @ 22px: b={b:?}, root={root:?}"
            );
        }

        swin.resize(size(px(1020.0), px(700.0)));
        swin.render_frame(cx);
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // 4. Verify zero-residue destruction and persisted 1020x700 bounds in config.toml.
    assert!(!cx.read(|cx| launcher.read(cx).is_settings_open()));
    assert!(cx.read(|cx| launcher.read(cx).settings_window_handle().is_none()));
    assert_eq!(closed_settings_count.load(Ordering::SeqCst), 1);

    let saved = sling_core::SlingConfig::load_or_default(&engine.paths().config_file)
        .expect("reload config.toml");
    let bounds = saved
        .settings_window
        .expect("closing Settings must persist window bounds to config.toml");
    assert_eq!(bounds.width, 1020);
    assert_eq!(bounds.height, 700);

    // 5. Reopening Settings restores persisted 1020x700 dimensions; in OnDemand mode, pressing
    //    Esc on the main Launcher while Settings is open hides Launcher WITHOUT killing Settings
    //    (P2-1), and closing Settings afterwards runs prepare_for_show BEFORE on_reveal_launcher (P1-2).
    cx.update_window(handle, |_, window, cx| {
        window.input("pot", cx);
        window.press("ctrl-,", cx);
    })
    .unwrap();
    let reopened = settings_window_handle(cx, &launcher);
    cx.update_window(reopened, |_, swin, cx| {
        swin.render_frame(cx);
        let vp = swin.viewport_size();
        assert_eq!(f32::from(vp.width).round() as u32, 1020);
        assert_eq!(f32::from(vp.height).round() as u32, 700);
        swin.click("residency-ondemand", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        // Re-summoned Launcher dismissed with Esc in OnDemand while Settings is open must NOT quit.
        window.press("escape", cx); // clears "pot"
        window.press("escape", cx); // hides Launcher while Settings remains open
        window.input("pot", cx);
    })
    .unwrap();
    assert!(
        cx.read(|cx| launcher.read(cx).is_settings_open()),
        "dismissing Launcher in OnDemand mode while Settings is open must keep Settings alive"
    );
    cx.update_window(reopened, |_, swin, cx| {
        swin.click("settings-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        reveal_launcher_count.load(Ordering::SeqCst),
        1,
        "closing Settings in OnDemand mode must reveal Launcher cleanly"
    );
    assert_eq!(
        cx.read(|cx| launcher.read(cx).query(cx)),
        "",
        "OnDemand restore must run prepare_for_show to clear stale query before revealing Launcher"
    );
}

fn welcome_window_handle(
    cx: &mut TestAppContext,
    launcher: &gpui_kit::Entity<SlingLauncher>,
) -> gpui_kit::AnyWindowHandle {
    cx.read(|cx| {
        launcher
            .read(cx)
            .welcome_window_handle()
            .expect("standalone Welcome Studio window must be open")
    })
}

#[gpui_kit::test]
fn compact_mode_clears_search_placeholder_and_restores_in_standard_and_fullscreen(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            ..LauncherCallbacks::default()
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            !launcher.read(cx).search_input_placeholder().is_empty(),
            "Standard mode must display localized search placeholder"
        );

        // Switching to Compact mode clears placeholder completely.
        launcher.update(cx, |l, cx| {
            l.set_layout_mode(sling_core::LauncherLayoutMode::Compact, window, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            launcher.read(cx).search_input_placeholder(),
            "",
            "Compact mode must remove the search input placeholder"
        );

        // Switching UI language while in Compact must keep placeholder empty.
        launcher.update(cx, |l, cx| {
            l.set_language_preference(sling_core::LanguagePreference::EnUs, window, cx);
        });
        assert_eq!(
            launcher.read(cx).search_input_placeholder(),
            "",
            "Changing language in Compact mode must keep placeholder blank"
        );

        // F11 into Fullscreen Launchpad restores localized placeholder, and F11 back clears it.
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(launcher.read(cx).is_fullscreen());
        assert!(
            !launcher.read(cx).search_input_placeholder().is_empty(),
            "Fullscreen Launchpad must show localized search placeholder"
        );
        window.press("f11", cx);
        window.render_frame(cx);
        assert!(!launcher.read(cx).is_fullscreen());
        assert_eq!(
            launcher.read(cx).search_input_placeholder(),
            "",
            "Exiting F11 back to Compact mode must clear search placeholder again"
        );

        // Switching back to Standard restores placeholder.
        launcher.update(cx, |l, cx| {
            l.set_layout_mode(sling_core::LauncherLayoutMode::Standard, window, cx);
        });
        assert!(
            !launcher.read(cx).search_input_placeholder().is_empty(),
            "Returning to Standard mode must restore search placeholder"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn m612_welcome_studio_5_step_flow_skip_reopen_and_live_sync(cx: &mut TestAppContext) {
    let (tmp, engine) = setup_engine();
    let portable_dir = tmp.path().join("MyPortableTools");
    std::fs::create_dir_all(&portable_dir).unwrap();
    let executor = Arc::new(RecordingExecutor::default());

    let hide_count = Arc::new(AtomicUsize::new(0));
    let hide_w = Arc::clone(&hide_count);
    let focus_welcome_count = Arc::new(AtomicUsize::new(0));
    let focus_w = Arc::clone(&focus_welcome_count);
    let welcome_backdrop_count = Arc::new(AtomicUsize::new(0));
    let backdrop_w = Arc::clone(&welcome_backdrop_count);
    let welcome_closed_count = Arc::new(AtomicUsize::new(0));
    let closed_w = Arc::clone(&welcome_closed_count);
    let reveal_launcher_count = Arc::new(AtomicUsize::new(0));
    let reveal_w = Arc::clone(&reveal_launcher_count);

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            on_hide: Arc::new(move || {
                hide_w.fetch_add(1, Ordering::SeqCst);
            }),
            on_welcome_window_focus: Some(Arc::new(move || {
                focus_w.fetch_add(1, Ordering::SeqCst);
            })),
            on_welcome_window_backdrop: Some(Arc::new(move |_, _| {
                backdrop_w.fetch_add(1, Ordering::SeqCst);
                true
            })),
            on_welcome_window_closed: Some(Arc::new(move || {
                closed_w.fetch_add(1, Ordering::SeqCst);
            })),
            on_reveal_launcher: Some(Arc::new(move || {
                reveal_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Open Welcome Studio (auto-hides Launcher); second call reuses single-instance window.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_welcome(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(hide_count.load(Ordering::SeqCst), 1);
    let wwin_handle = welcome_window_handle(cx, &launcher);

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_welcome(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(welcome_window_handle(cx, &launcher), wwin_handle);
    assert_eq!(focus_welcome_count.load(Ordering::SeqCst), 1);

    // 2. Walk through all 5 steps verifying live sync & non-clipping layout at 800x540.
    let portable_str = portable_dir.display().to_string();
    cx.update_window(wwin_handle, |_, wwin, cx| {
        wwin.render_frame(cx);
        let root = wwin.find("welcome-window-root").bounds();
        let footer = wwin.find("welcome-footer-dock").bounds();
        assert!(
            footer.bottom() <= root.bottom() + px(1.0),
            "Welcome footer must fit cleanly inside 800x540 root: footer={footer:?}, root={root:?}"
        );
        assert!(wwin.try_find("welcome-step-welcome").is_some());

        // Step 1: toggle language to English and back via quick toggle, then advance via Next.
        wwin.click("welcome-lang-en", cx);
        wwin.render_frame(cx);
        assert_eq!(
            launcher.read(cx).resolved_language(),
            sling_core::UiLanguage::EnUs
        );
        wwin.click("welcome-quick-lang", cx);
        wwin.render_frame(cx);
        assert_eq!(
            launcher.read(cx).resolved_language(),
            sling_core::UiLanguage::ZhCn
        );
        wwin.click("welcome-next-btn", cx);
        wwin.render_frame(cx);

        // Step 2: switch to Light theme + Mica backdrop -> live sync on Launcher & Welcome.
        assert!(wwin.try_find("welcome-step-appearance").is_some());
        wwin.click("welcome-theme-light", cx);
        wwin.click("welcome-mat-mica", cx);
        wwin.render_frame(cx);
        wwin.press("right", cx);
        wwin.render_frame(cx);

        // Step 3: choose Compact layout & Silent residency -> clears Compact search placeholder!
        assert!(wwin.try_find("welcome-step-layout").is_some());
        wwin.click("welcome-layout-compact", cx);
        wwin.click("welcome-residency-silent", cx);
        wwin.render_frame(cx);
        wwin.click("welcome-next-btn", cx);
        wwin.render_frame(cx);

        // Step 4: add a real portable root + switch dedup policy -> advance to Ready.
        assert!(wwin.try_find("welcome-step-sources").is_some());
        wwin.click("welcome-root-path-input", cx);
        wwin.input(&portable_str, cx);
        wwin.click("welcome-add-root-btn", cx);
        wwin.click("welcome-dedup-installed", cx);
        wwin.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(engine.config().theme, sling_core::ThemePreference::Light);
    assert_eq!(engine.config().backdrop, sling_core::BackdropStyle::Mica);
    assert_eq!(
        engine.config().layout_mode,
        sling_core::LauncherLayoutMode::Compact
    );
    assert_eq!(
        engine.config().residency_mode,
        sling_core::ResidencyMode::BackgroundSilent
    );
    assert_eq!(
        engine.config().deduplication_policy,
        sling_core::DeduplicationPolicy::InstalledFirst
    );
    assert_eq!(engine.config().portable_roots.len(), 1);
    assert_eq!(
        cx.read(|cx| launcher.read(cx).search_input_placeholder().to_string()),
        ""
    );
    assert!(welcome_backdrop_count.load(Ordering::SeqCst) >= 1);

    // Step 5: finish Welcome Studio -> persists onboarding_completed=true & reveals Launcher!
    cx.update_window(wwin_handle, |_, wwin, cx| {
        wwin.render_frame(cx);
        assert!(wwin.try_find(("welcome-root-row", 0usize)).is_some());
        wwin.click("welcome-next-btn", cx);
        wwin.render_frame(cx);
        assert!(wwin.try_find("welcome-step-ready").is_some());
        wwin.click("welcome-finish-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert!(!cx.read(|cx| launcher.read(cx).is_welcome_open()));
    assert_eq!(welcome_closed_count.load(Ordering::SeqCst), 1);
    assert_eq!(reveal_launcher_count.load(Ordering::SeqCst), 1);
    let saved = sling_core::SlingConfig::load_or_default(&engine.paths().config_file).unwrap();
    assert!(
        saved.onboarding_completed,
        "completing Welcome Studio must persist onboarding_completed = true"
    );

    // 3. Reopen manually from Settings ("Reopen Welcome Guide"), then skip immediately via Esc.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-,", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let swin = settings_window_handle(cx, &launcher);
    cx.update_window(swin, |_, swin, cx| {
        swin.render_frame(cx);
        swin.scroll(
            "settings-general-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-800.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-reopen-welcome-general", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_settings_open()));
    let wwin2 = welcome_window_handle(cx, &launcher);
    cx.update_window(wwin2, |_, wwin, cx| {
        wwin.render_frame(cx);
        wwin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_welcome_open()));

    // 4. Reopen via built-in Launcher command (`welcome`), jump to Step 5 dot, open full Settings.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.input("welcome", cx);
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let wwin3 = welcome_window_handle(cx, &launcher);
    cx.update_window(wwin3, |_, wwin, cx| {
        wwin.render_frame(cx);
        wwin.click("welcome-step-dot-4", cx);
        wwin.render_frame(cx);
        assert!(wwin.try_find("welcome-step-ready").is_some());
        wwin.click("welcome-open-full-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_welcome_open()));
    assert!(
        cx.read(|cx| launcher.read(cx).is_settings_open()),
        "clicking 'Open Full Settings' on Step 5 must transition directly into Settings"
    );
}

#[gpui_kit::test]
fn m612_welcome_studio_22px_scroll_hotkey_input_blur_ondemand_and_handoff(cx: &mut TestAppContext) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let hotkey_suspended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hk_w = Arc::clone(&hotkey_suspended);
    let reveal_launcher_count = Arc::new(AtomicUsize::new(0));
    let reveal_w = Arc::clone(&reveal_launcher_count);

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            on_hotkey_suspend: Arc::new(move |suspended| {
                hk_w.store(suspended, Ordering::SeqCst);
            }),
            on_reveal_launcher: Some(Arc::new(move || {
                reveal_w.fetch_add(1, Ordering::SeqCst);
            })),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Set 22px font size before opening Welcome Studio -> initial viewport must scale up
    //    above 800x540, and even when forced to compact 800x540 all 5 steps stay horizontally
    //    unclipped with a scrollable stage & intact footer dock.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.set_font_size_px(22, window, cx);
            l.open_welcome(window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let wwin_handle = welcome_window_handle(cx, &launcher);

    cx.update_window(wwin_handle, |_, wwin, cx| {
        wwin.render_frame(cx);
        let scaled_vp = wwin.viewport_size();
        assert!(
            f32::from(scaled_vp.width) > 850.0 && f32::from(scaled_vp.height) > 580.0,
            "Welcome Studio at 22px font must open scaled up above 800x540: {scaled_vp:?}"
        );

        // Stress-test compact 800x540 bounds at 22px across all 5 steps.
        wwin.resize(size(px(800.0), px(540.0)));
        wwin.render_frame(cx);
        let root = wwin.find("welcome-window-root").bounds();
        assert!(wwin.try_find("welcome-stage-scroll").is_some());

        let assert_chrome = |w: &gpui_kit::Window, step_name: &str| {
            let top = w.find("welcome-top-bar").bounds();
            let footer = w.find("welcome-footer-dock").bounds();
            assert!(
                top.top() >= root.top() - px(1.0) && top.right() <= root.right() + px(1.0),
                "{step_name}: top bar clipped at 800x540 @ 22px: top={top:?}, root={root:?}"
            );
            assert!(
                footer.bottom() <= root.bottom() + px(1.0)
                    && footer.right() <= root.right() + px(1.0),
                "{step_name}: footer clipped at 800x540 @ 22px: footer={footer:?}, root={root:?}"
            );
        };

        // Step 1: Welcome (check both language pills and rightmost storage badge in ZH & EN)
        assert_chrome(wwin, "step-1-welcome");
        for id in [
            "welcome-lang-zh",
            "welcome-lang-en",
            "welcome-storage-badge",
        ] {
            let b = wwin.find(id).bounds();
            assert!(
                b.top() >= root.top() && b.right() <= root.right() + px(1.0),
                "Step 1 `{id}` clipped horizontally at 800x540 @ 22px: b={b:?}, root={root:?}"
            );
        }

        // Step 2: Appearance
        wwin.click("welcome-step-dot-1", cx);
        wwin.render_frame(cx);
        assert_chrome(wwin, "step-2-appearance");
        for id in [
            "welcome-theme-dark",
            "welcome-theme-light",
            "welcome-mat-mica",
        ] {
            let b = wwin.find(id).bounds();
            assert!(
                b.right() <= root.right() + px(1.0),
                "Step 2 `{id}` clipped horizontally at 22px: b={b:?}, root={root:?}"
            );
        }

        // Step 3: LaunchStyle + Hotkey Recorder cancel via Esc
        wwin.click("welcome-step-dot-2", cx);
        wwin.render_frame(cx);
        assert_chrome(wwin, "step-3-layout");
        wwin.scroll(
            "welcome-stage-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-600.0))),
            cx,
        );
        wwin.render_frame(cx);
        for id in [
            "welcome-hotkey-recorder",
            "welcome-toggle-autostart",
            "welcome-residency-ondemand",
        ] {
            let b = wwin.find(id).bounds();
            assert!(
                b.right() <= root.right() + px(1.0),
                "Step 3 `{id}` clipped horizontally at 22px: b={b:?}, root={root:?}"
            );
        }

        // Start recording hotkey -> Esc must cancel recording WITHOUT closing Welcome Studio.
        wwin.click("welcome-hotkey-recorder", cx);
        wwin.render_frame(cx);
        assert!(hotkey_suspended.load(Ordering::SeqCst));
        wwin.press("escape", cx);
        wwin.render_frame(cx);
        assert!(
            !hotkey_suspended.load(Ordering::SeqCst),
            "Esc during Welcome hotkey recording must restore global hotkey"
        );
        assert!(
            launcher.read(cx).is_welcome_open(),
            "Esc during Welcome hotkey recording must NOT close Welcome Studio"
        );

        // Start recording again so single-instance reuse test below proves recording cancels.
        wwin.click("welcome-hotkey-recorder", cx);
        wwin.render_frame(cx);
        assert!(hotkey_suspended.load(Ordering::SeqCst));
    })
    .unwrap();

    // 2. Single-instance reopen while recording must cancel recording and un-suspend hotkey.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_welcome(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(welcome_window_handle(cx, &launcher), wwin_handle);
    assert!(
        !hotkey_suspended.load(Ordering::SeqCst),
        "single-instance Welcome reuse must cancel active hotkey recording"
    );

    // 3. Step 4 input empty Enter stays on Step 4; outside click blurs input so Right advances.
    cx.update_window(wwin_handle, |_, wwin, cx| {
        let root = wwin.find("welcome-window-root").bounds();
        wwin.click("welcome-step-dot-3", cx);
        wwin.render_frame(cx);
        wwin.scroll(
            "welcome-stage-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-600.0))),
            cx,
        );
        wwin.render_frame(cx);
        for id in ["welcome-add-root-btn", "welcome-dedup-portable"] {
            let b = wwin.find(id).bounds();
            assert!(
                b.right() <= root.right() + px(1.0),
                "Step 4 `{id}` clipped horizontally at 22px: b={b:?}, root={root:?}"
            );
        }
        wwin.scroll(
            "welcome-stage-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(600.0))),
            cx,
        );
        wwin.render_frame(cx);
        wwin.click("welcome-root-path-input", cx);
        wwin.press("enter", cx);
        wwin.render_frame(cx);
        assert!(
            wwin.try_find("welcome-step-sources").is_some(),
            "pressing Enter inside empty Step 4 input must NOT skip to Step 5"
        );
        // Click outside input onto dropzone -> blurs text input so Right arrow advances cleanly.
        wwin.click("welcome-dropzone", cx);
        wwin.render_frame(cx);
        wwin.press("right", cx);
        wwin.render_frame(cx);
        assert!(
            wwin.try_find("welcome-step-ready").is_some(),
            "clicking outside Step 4 input must blur it and restore Right-arrow step navigation"
        );
        wwin.scroll(
            "welcome-stage-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-600.0))),
            cx,
        );
        wwin.render_frame(cx);
        let open_settings_b = wwin.find("welcome-open-full-settings").bounds();
        assert!(open_settings_b.right() <= root.right() + px(1.0));
    })
    .unwrap();

    // 4. Rapid Welcome -> Settings -> Welcome handoff must never clobber the newly opened window.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.open_settings(window, cx);
            l.open_welcome(window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        cx.read(|cx| launcher.read(cx).is_welcome_open()),
        "rapid Welcome -> Settings -> Welcome handoff must keep the fresh Welcome window open"
    );
    assert!(!cx.read(|cx| launcher.read(cx).is_settings_open()));

    // 5. Switch to OnDemand residency inside Welcome Studio and close via Esc -> reveals Launcher.
    let wwin_after_handoff = welcome_window_handle(cx, &launcher);
    reveal_launcher_count.store(0, Ordering::SeqCst);
    cx.update_window(wwin_after_handoff, |_, wwin, cx| {
        wwin.render_frame(cx);
        wwin.click("welcome-step-dot-2", cx);
        wwin.render_frame(cx);
        wwin.click("welcome-residency-ondemand", cx);
        wwin.render_frame(cx);
        wwin.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.read(|cx| launcher.read(cx).is_welcome_open()));
    assert_eq!(
        reveal_launcher_count.load(Ordering::SeqCst),
        1,
        "closing Welcome Studio in OnDemand mode must reveal Launcher cleanly"
    );
}

#[gpui_kit::test]
fn update_progress_bar_mini_ring_cancel_and_direct_retry_recover_from_proxy_stall(
    cx: &mut TestAppContext,
) {
    use sling_core::{
        NetworkRouteInfo, StagedUpdate, TransferProgressTracker, UpdateProxyMode,
        UpdateTransferError, UpdateTransferStage,
    };

    struct ProxyRecoverHttp {
        seen_modes: Arc<Mutex<Vec<UpdateProxyMode>>>,
        observed_cancel: Arc<AtomicBool>,
    }

    impl sling_core::JsonHttpClient for ProxyRecoverHttp {
        fn post_json(&self, _: &str, _: Option<&str>, _: &str, _: u32) -> SlingResult<String> {
            unreachable!()
        }

        fn inspect_proxy_route(
            &self,
            _https: bool,
            proxy_mode: UpdateProxyMode,
        ) -> NetworkRouteInfo {
            match proxy_mode {
                UpdateProxyMode::Auto => NetworkRouteInfo::system_proxy("127.0.0.1:7897"),
                UpdateProxyMode::Direct => NetworkRouteInfo::direct(),
            }
        }

        fn get_json_with_options(
            &self,
            _url: &str,
            _timeout_ms: u32,
            proxy_mode: UpdateProxyMode,
            cancel: Option<&AtomicBool>,
        ) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                self.observed_cancel.store(true, Ordering::SeqCst);
                return Err(UpdateTransferError::Cancelled);
            }
            self.seen_modes.lock().unwrap().push(proxy_mode);
            match proxy_mode {
                UpdateProxyMode::Auto => Err(UpdateTransferError::Timeout {
                    route: NetworkRouteInfo::system_proxy("127.0.0.1:7897")
                        .with_active_host("api.github.com"),
                }),
                UpdateProxyMode::Direct => Ok((
                    r#"{
                        "tag_name": "v9.9.0",
                        "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.9.0",
                        "published_at": "2026-12-23T08:00:00Z"
                    }"#
                    .to_string(),
                    NetworkRouteInfo::direct().with_active_host("api.github.com"),
                )),
            }
        }
    }

    struct InteractiveProgressInstaller {
        seen_modes: Arc<Mutex<Vec<UpdateProxyMode>>>,
        observed_cancel: Arc<AtomicBool>,
    }

    impl sling_core::UpdateInstaller for InteractiveProgressInstaller {
        fn can_self_update(&self) -> bool {
            true
        }

        fn inspect_proxy_route(&self, proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
            match proxy_mode {
                UpdateProxyMode::Auto => NetworkRouteInfo::system_proxy("127.0.0.1:7897"),
                UpdateProxyMode::Direct => NetworkRouteInfo::direct(),
            }
        }

        fn download_and_stage(
            &self,
            _: &str,
            _: bool,
            _: &std::path::Path,
        ) -> SlingResult<StagedUpdate> {
            unreachable!("UI must invoke download_and_stage_with_progress")
        }

        fn download_and_stage_with_progress(
            &self,
            version: &str,
            _portable_mode: bool,
            staging_dir: &std::path::Path,
            proxy_mode: UpdateProxyMode,
            tracker: Option<&TransferProgressTracker>,
        ) -> Result<StagedUpdate, UpdateTransferError> {
            if tracker.is_some_and(TransferProgressTracker::is_cancelled) {
                self.observed_cancel.store(true, Ordering::SeqCst);
                return Err(UpdateTransferError::Cancelled);
            }
            self.seen_modes.lock().unwrap().push(proxy_mode);
            if let Some(t) = tracker {
                t.set_route(self.inspect_proxy_route(proxy_mode));
                t.set_stage(UpdateTransferStage::Downloading);
                t.set_total_bytes(Some(10 * 1024 * 1024));
                t.record_chunk(4 * 1024 * 1024);
            }
            if proxy_mode == UpdateProxyMode::Auto {
                return Err(UpdateTransferError::Stalled {
                    waited_secs: 20,
                    downloaded_bytes: 4 * 1024 * 1024,
                    total_bytes: Some(10 * 1024 * 1024),
                    route: NetworkRouteInfo::system_proxy("127.0.0.1:7897")
                        .with_active_host("release-assets.githubusercontent.com"),
                });
            }
            Ok(StagedUpdate {
                version: version.to_string(),
                staged_exe: staging_dir.join(format!("v{version}")).join("sling.exe"),
                sha256_hex: "b".repeat(64),
            })
        }

        fn launch_apply_on_exit(&self, _: &StagedUpdate) -> SlingResult<()> {
            Ok(())
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Standard, tmp.path().join("standard"));
    let engine = Arc::new(SlingEngine::bootstrap(paths).unwrap());
    engine
        .update_config(|cfg| {
            cfg.update.auto_check_enabled = false;
        })
        .unwrap();
    let executor = Arc::new(RecordingExecutor::default());
    let http_modes = Arc::new(Mutex::new(Vec::new()));
    let http_cancel = Arc::new(AtomicBool::new(false));
    let dl_modes = Arc::new(Mutex::new(Vec::new()));
    let dl_cancel = Arc::new(AtomicBool::new(false));

    let http = Arc::new(ProxyRecoverHttp {
        seen_modes: Arc::clone(&http_modes),
        observed_cancel: Arc::clone(&http_cancel),
    });
    let installer = Arc::new(InteractiveProgressInstaller {
        seen_modes: Arc::clone(&dl_modes),
        observed_cancel: Arc::clone(&dl_cancel),
    });

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "zh-CN".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Open About, start manual check, verify spinner + immediate Cancel propagates cancel flag.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_about(window, cx));
    })
    .unwrap();
    let swin_handle = settings_window_handle(cx, &launcher);
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-check-spinner").is_some(),
            "manual check must render micro progress ring spinner while in flight"
        );
        assert!(swin.try_find("settings-update-check-cancel").is_some());
        swin.click("settings-update-check-cancel", cx);
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-check-now").is_some(),
            "cancelling check must restore Check Now button immediately"
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        http_cancel.load(Ordering::SeqCst),
        "cancelling check must propagate cooperative cancellation flag to HTTP worker"
    );

    // 2. Run check again -> proxy Timeout surfaces Direct Retry -> clicking discovers v9.9.0.
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.click("settings-update-check-now", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-check-retry-direct")
                .is_some(),
            "proxy check timeout must expose one-click Direct Retry"
        );
        swin.click("settings-update-check-retry-direct", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        http_modes.lock().unwrap().as_slice(),
        &[UpdateProxyMode::Auto, UpdateProxyMode::Direct]
    );

    // 3. Start download -> verify hairline linear progress bar, telemetry row, sidebar mini ring,
    // main Launcher footer downloading pill + ring, and immediate Cancel propagation.
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-stage").is_some());
        swin.click("settings-update-stage", cx);
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-progress-bar").is_some(),
            "About banner must render hairline linear progress bar during download"
        );
        assert!(
            swin.try_find("settings-update-progress-meta").is_some(),
            "About banner must render live download telemetry"
        );
        assert!(
            swin.try_find("settings-tab-about-badge").is_some(),
            "Sidebar About tab must render mini circular progress ring during download"
        );
        assert!(swin.try_find("settings-update-cancel").is_some());
    })
    .unwrap();

    // Main Launcher footer shows the compact downloading pill with mini circular ring.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("footer-update-downloading-pill").is_some(),
            "Launcher footer must surface downloading pill while download runs"
        );
        assert!(window.try_find("footer-update-progress-ring").is_some());
    })
    .unwrap();

    // Cancel immediately restores stage button and signals background worker.
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.click("settings-update-cancel", cx);
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-stage").is_some(),
            "Cancel must restore download action immediately without waiting for dead socket"
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        dl_cancel.load(Ordering::SeqCst),
        "Cancel must propagate cooperative cancellation flag to installer worker"
    );

    // 4. Retry over proxy hits Stalled -> exposes Direct Retry -> clicking succeeds to ReadyToInstall.
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-retry-direct").is_some(),
            "proxy stall failure must expose one-click Direct Retry"
        );
        swin.click("settings-update-retry-direct", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-install").is_some(),
            "Direct Retry must stage verified update and surface Quit & Install"
        );
    })
    .unwrap();
    assert_eq!(
        dl_modes.lock().unwrap().as_slice(),
        &[UpdateProxyMode::Auto, UpdateProxyMode::Direct]
    );
}

#[gpui_kit::test]
fn update_edge_cases_newer_release_mid_download_check_error_preservation_and_22px_narrow_layout(
    cx: &mut TestAppContext,
) {
    use sling_core::{
        NetworkRouteInfo, StagedUpdate, TransferProgressTracker, UpdateProxyMode,
        UpdateTransferError,
    };

    struct SequenceHttp {
        responses: Mutex<Vec<Result<(String, NetworkRouteInfo), UpdateTransferError>>>,
    }

    impl sling_core::JsonHttpClient for SequenceHttp {
        fn post_json(&self, _: &str, _: Option<&str>, _: &str, _: u32) -> SlingResult<String> {
            unreachable!()
        }

        fn get_json_with_options(
            &self,
            _url: &str,
            _timeout_ms: u32,
            _proxy_mode: UpdateProxyMode,
            _cancel: Option<&AtomicBool>,
        ) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
            self.responses.lock().unwrap().remove(0)
        }
    }

    struct EdgeCaseInstaller {
        started_versions: Arc<Mutex<Vec<String>>>,
        apply_calls: Arc<AtomicUsize>,
        fail_apply: Arc<AtomicBool>,
    }

    impl sling_core::UpdateInstaller for EdgeCaseInstaller {
        fn can_self_update(&self) -> bool {
            true
        }

        fn download_and_stage(
            &self,
            _: &str,
            _: bool,
            _: &std::path::Path,
        ) -> SlingResult<StagedUpdate> {
            unreachable!()
        }

        fn download_and_stage_with_progress(
            &self,
            version: &str,
            _portable_mode: bool,
            staging_dir: &std::path::Path,
            _proxy_mode: UpdateProxyMode,
            tracker: Option<&TransferProgressTracker>,
        ) -> Result<StagedUpdate, UpdateTransferError> {
            if tracker.is_some_and(TransferProgressTracker::is_cancelled) {
                return Err(UpdateTransferError::Cancelled);
            }
            self.started_versions
                .lock()
                .unwrap()
                .push(version.to_string());
            Ok(StagedUpdate {
                version: version.to_string(),
                staged_exe: staging_dir.join(format!("v{version}")).join("sling.exe"),
                sha256_hex: "c".repeat(64),
            })
        }

        fn launch_apply_on_exit(&self, _: &StagedUpdate) -> SlingResult<()> {
            self.apply_calls.fetch_add(1, Ordering::SeqCst);
            if self.fail_apply.load(Ordering::SeqCst) {
                return Err(sling_core::SlingError::Platform(
                    "access denied spawning helper".into(),
                ));
            }
            Ok(())
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::from_root(StorageMode::Standard, tmp.path().join("standard"));
    let engine = Arc::new(SlingEngine::bootstrap(paths).unwrap());
    engine
        .update_config(|cfg| {
            cfg.language = sling_core::LanguagePreference::EnUs;
            cfg.font_size_px = 22;
            cfg.layout_mode = sling_core::LauncherLayoutMode::Fullscreen;
            cfg.update.auto_check_enabled = false;
            cfg.update.last_seen_version = Some("9.8.0".into());
            cfg.update.last_seen_release_url =
                Some("https://github.com/Naza3/Sling/releases/tag/v9.8.0".into());
            // Exercise minimum 680x500 Settings bounds at 22px English font (P1-8 regression).
            cfg.settings_window = Some(sling_core::SettingsWindowBounds {
                x: 40,
                y: 40,
                width: 680,
                height: 500,
                maximized: false,
            });
        })
        .unwrap();

    let proxy_route =
        NetworkRouteInfo::system_proxy("127.0.0.1:7897").with_active_host("api.github.com");
    let http = Arc::new(SequenceHttp {
        responses: Mutex::new(vec![
            // 1. Check while downloading v9.8.0 hits proxy Timeout (P1-2 + P1-8).
            Err(UpdateTransferError::Timeout {
                route: proxy_route.clone(),
            }),
            // 2. Check discovers newer v9.9.1 while v9.8.0 is downloading (P1-1).
            Ok((
                r#"{
                    "tag_name": "v9.9.1",
                    "html_url": "https://github.com/Naza3/Sling/releases/tag/v9.9.1",
                    "published_at": "2026-12-23T09:00:00Z"
                }"#
                .to_string(),
                NetworkRouteInfo::direct().with_active_host("api.github.com"),
            )),
        ]),
    });
    let started_versions = Arc::new(Mutex::new(Vec::new()));
    let apply_calls = Arc::new(AtomicUsize::new(0));
    let fail_apply = Arc::new(AtomicBool::new(true));
    let installer = Arc::new(EdgeCaseInstaller {
        started_versions: Arc::clone(&started_versions),
        apply_calls: Arc::clone(&apply_calls),
        fail_apply: Arc::clone(&fail_apply),
    });
    let executor = Arc::new(RecordingExecutor::default());

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        executor as Arc<dyn AppExecutor>,
        LauncherCallbacks {
            system_locale: "en-US".to_string(),
            update_http_client: Some(http as Arc<dyn sling_core::JsonHttpClient>),
            update_installer: Some(installer as Arc<dyn sling_core::UpdateInstaller>),
            ..LauncherCallbacks::default()
        },
    );

    // 1. Open About (cached v9.8.0) and start downloading v9.8.0.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.open_settings_at_about(window, cx));
    })
    .unwrap();
    cx.run_until_parked();

    let swin_handle = settings_window_handle(cx, &launcher);
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        swin.click("settings-update-stage", cx);
        swin.render_frame(cx);
        assert!(swin.try_find("settings-update-progress-bar").is_some());
        // Scroll updates card into view at 680x500 / 22px font, then click "Check Now"
        // while v9.8.0 is actively downloading -> banner MUST remain visible (P1-2)!
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-240.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(240.0))),
            cx,
        );
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-progress-bar").is_some(),
            "clicking Check Now during download must keep progress bar & Cancel visible"
        );
    })
    .unwrap();

    // Verify Fullscreen Launchpad footer also surfaces the downloading pill while download runs.
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| l.prepare_for_show(window, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("footer-update-downloading-pill").is_some(),
            "Fullscreen Launchpad footer must surface downloading pill while download runs"
        );
    })
    .unwrap();

    // Let check #1 hit proxy Timeout (and v9.8.0 stage to ReadyToInstall) -> verify P1-2, P1-6 & P1-8!
    cx.run_until_parked();
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        // P1-2: Even after check error, ReadyToInstall banner stays visible (never orphaned).
        assert!(
            swin.try_find("settings-update-install").is_some(),
            "verified update banner must stay visible after check error"
        );
        // Center the banner action row inside the 500px-tall 22px viewport before clicking.
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-120.0))),
            cx,
        );
        swin.render_frame(cx);
        // P1-6: Click Quit & Install -> local launch_apply_on_exit failure transitions to
        // InstallLaunchFailed (must show Retry Download, NOT Retry Direct).
        swin.click("settings-update-install", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(apply_calls.load(Ordering::SeqCst), 1);
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-stage").is_some(),
            "expected settings-update-stage after InstallLaunchFailed"
        );
        assert!(
            swin.try_find("settings-update-retry-direct").is_none(),
            "local InstallLaunchFailed must never offer network Retry Direct"
        );

        // P1-8: Scroll to updates card at 680px min width + 22px English font with 3 buttons
        // (Check Now + Retry Direct + View Releases): status text must not be crushed and no
        // button may overflow the right edge of the card.
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-240.0))),
            cx,
        );
        swin.render_frame(cx);
        let card = swin.find("settings-update-card").bounds();
        let status = swin.find("settings-update-status").bounds();
        assert!(
            status.size.width >= px(200.0),
            "settings-update-status must not be crushed beside action buttons: status={status:?}, card={card:?}"
        );
        for btn_id in [
            "settings-update-check-now",
            "settings-update-check-retry-direct",
            "settings-update-open-releases",
        ] {
            let b = swin.find(btn_id).bounds();
            assert!(
                b.right() <= card.right() + px(1.0),
                "{btn_id} overflowed right edge of card at 680px/22px: b={b:?}, card={card:?}"
            );
        }
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(240.0))),
            cx,
        );
        swin.render_frame(cx);
    })
    .unwrap();

    // P1-1: Queue check returning newer v9.9.1, then immediately start downloading v9.8.0 so
    // v9.9.1 arrives while install_state == Downloading(v9.8.0) -> must cancel v9.8.0 cleanly
    // and allow downloading v9.9.1 without deadlocking.
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-240.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-check-now", cx);
        swin.scroll(
            "settings-about-body",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(240.0))),
            cx,
        );
        swin.render_frame(cx);
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();

    fail_apply.store(false, Ordering::SeqCst);
    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-install").is_none(),
            "stale v9.8.0 completion must not resurrect ReadyToInstall after newer v9.9.1 arrived"
        );
        assert!(
            swin.try_find("settings-update-stage").is_some(),
            "newer v9.9.1 must reset stale v9.8.0 Downloading state back to Download Update"
        );
        swin.click("settings-update-stage", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(swin_handle, |_, swin, cx| {
        swin.render_frame(cx);
        assert!(
            swin.try_find("settings-update-install").is_some(),
            "clicking Download Update for newer v9.9.1 must not deadlock on stale v9.8.0 state"
        );
    })
    .unwrap();
    assert_eq!(
        started_versions.lock().unwrap().last().map(String::as_str),
        Some("9.9.1"),
        "v9.9.1 download must run after superseded v9.8.0 download is reset"
    );
}

#[gpui_kit::test]
fn uninstall_guard_blocks_running_portable_escalates_graceful_to_force_and_supports_installed_service_escape_hatch(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    let executor = Arc::new(RecordingExecutor::default());
    let rescanned = Arc::new(AtomicBool::new(false));
    let rescanned_w = Arc::clone(&rescanned);
    let hidden = Arc::new(AtomicBool::new(false));
    let hidden_w = Arc::clone(&hidden);

    let callbacks = LauncherCallbacks {
        on_rescan: Arc::new(move || rescanned_w.store(true, Ordering::Relaxed)),
        on_hide: Arc::new(move || hidden_w.store(true, Ordering::Relaxed)),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Portable app running with visible window -> pre-flight opens guard modal, never trashes yet.
    *executor.running_procs.lock().unwrap() = vec![sling_core::RunningProcessInfo {
        pid: 4242,
        creation_time: 1000,
        image_name: "PotPlayerMini64.exe".into(),
        exe_path: PathBuf::from(r"D:\Portable\PotPlayer\PotPlayerMini64.exe"),
        has_visible_window: true,
        can_terminate: true,
        is_external_lock: false,
    }];
    executor
        .stubborn_graceful_close
        .store(true, Ordering::SeqCst);

    cx.update_window(handle, |_, window, cx| {
        window.input("pot", cx);
        window.render_frame(cx);
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_some(),
            "running portable app must open the in-app uninstall guard modal"
        );
        assert!(
            window.try_find("uninstall-guard-close-btn").is_some(),
            "visible user window must offer gentle Close & Continue first"
        );
        assert!(
            window.try_find("uninstall-guard-force-btn").is_none(),
            "force stop must stay hidden before graceful escalation"
        );
        assert!(
            window.try_find("uninstall-guard-delegate-btn").is_none(),
            "portable apps must never offer official uninstaller bypass"
        );
        assert!(
            executor.uninstalled.lock().unwrap().is_empty(),
            "portable app must not be trashed while running"
        );

        // Click gentle Close & Continue -> app stays open (stubborn tray / unsaved prompt) -> escalates.
        window.click("uninstall-guard-close-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_some(),
            "stubborn running process must keep modal open in escalated state"
        );
        assert!(
            window.try_find("uninstall-guard-status-banner").is_some(),
            "escalated state must explain why the process is still running"
        );
        assert!(
            window.try_find("uninstall-guard-force-btn").is_some(),
            "user-terminable stubborn process must now expose explicit Force Stop & Continue"
        );
        assert!(executor.uninstalled.lock().unwrap().is_empty());

        // Click explicit Force Stop & Continue -> clears process and proceeds to Recycle Bin + rescan.
        window.click("uninstall-guard-force-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_none(),
            "guard modal must close once processes clear and trash executes"
        );
    })
    .unwrap();

    assert_eq!(
        executor.close_calls.lock().unwrap().as_slice(),
        &[
            sling_core::ProcessCloseMode::Graceful,
            sling_core::ProcessCloseMode::Force,
        ]
    );
    assert_eq!(executor.uninstalled.lock().unwrap().len(), 1);
    assert!(rescanned.load(Ordering::Relaxed));

    // 2. Installed app with elevated/service process -> opens directly in privilege-blocked state,
    //    never offers Force Stop, and lets user delegate to official uninstaller.
    *executor.running_procs.lock().unwrap() = vec![sling_core::RunningProcessInfo {
        pid: 8888,
        creation_time: 2000,
        image_name: "cloudmusic_service.exe".into(),
        exe_path: PathBuf::from(r"C:\Apps\CloudMusic\cloudmusic_service.exe"),
        has_visible_window: false,
        can_terminate: false,
        is_external_lock: false,
    }];
    hidden.store(false, Ordering::Relaxed);

    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.input("cloudmusic", cx);
        window.render_frame(cx);
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("uninstall-guard-card").is_some());
        assert!(
            window.try_find("uninstall-guard-close-btn").is_none(),
            "elevated headless service must not show ineffective WM_CLOSE button"
        );
        assert!(
            window.try_find("uninstall-guard-force-btn").is_none(),
            "elevated/service process must never expose Force Stop button"
        );
        assert!(
            window.try_find("uninstall-guard-delegate-btn").is_some(),
            "installed app must offer official uninstaller escape hatch for services"
        );
        assert!(
            !hidden.load(Ordering::Relaxed),
            "opening uninstall guard must not hide the launcher"
        );

        // Escape dismisses modal cleanly without uninstalling.
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("uninstall-guard-card").is_none());
        assert_eq!(executor.uninstalled.lock().unwrap().len(), 1);

        // Re-trigger and click Delegate to Official Uninstaller.
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("uninstall-guard-delegate-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let opts = executor.uninstall_options.lock().unwrap();
    assert_eq!(opts.len(), 2);
    assert!(
        opts[1].allow_running_installed_uninstaller,
        "delegate button must pass allow_running_installed_uninstaller = true"
    );

    // 3. TOCTOU race defense-in-depth: pre-flight empty, backend detects late-started process ->
    //    must NOT hide launcher, and must open the guard modal immediately.
    executor.running_procs.lock().unwrap().clear();
    *executor.block_next_uninstall_toctou.lock().unwrap() =
        Some(vec![sling_core::RunningProcessInfo {
            pid: 9999,
            creation_time: 3000,
            image_name: "PotPlayerMini64.exe".into(),
            exe_path: PathBuf::from(r"D:\Portable\PotPlayer\PotPlayerMini64.exe"),
            has_visible_window: false,
            can_terminate: true,
            is_external_lock: false,
        }]);
    hidden.store(false, Ordering::Relaxed);

    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.input("pot", cx);
        window.render_frame(cx);
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_some(),
            "backend BlockedRunning TOCTOU race must open the guard modal"
        );
        assert!(
            window.try_find("uninstall-guard-force-btn").is_some(),
            "headless tray-only user process must surface Force Stop directly alongside Re-check"
        );
        assert!(
            !hidden.load(Ordering::Relaxed),
            "BlockedRunning must never be misclassified as an external uninstaller handoff"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn uninstall_guard_suspends_topmost_handles_recheck_fail_closed_shortcuts_and_22px_bounds(
    cx: &mut TestAppContext,
) {
    let (_tmp, engine) = setup_engine();
    engine.update_config_in_memory(|cfg| {
        cfg.always_on_top = true;
        cfg.font_size_px = 22;
    });
    let executor = Arc::new(RecordingExecutor::default());
    let topmost_events = Arc::new(Mutex::new(Vec::<bool>::new()));
    let topmost_w = Arc::clone(&topmost_events);
    let rescanned = Arc::new(AtomicBool::new(false));
    let rescanned_w = Arc::clone(&rescanned);

    let callbacks = LauncherCallbacks {
        on_always_on_top_change: Arc::new(move |val| topmost_w.lock().unwrap().push(val)),
        on_rescan: Arc::new(move || rescanned_w.store(true, Ordering::Relaxed)),
        ..LauncherCallbacks::default()
    };

    let (handle, launcher) = open_launcher(
        cx,
        Arc::clone(&engine),
        Arc::clone(&executor) as Arc<dyn AppExecutor>,
        callbacks,
    );

    // 1. Pre-flight inspection failure must fail closed (never execute trash/uninstall).
    executor.fail_inspect_running.store(true, Ordering::SeqCst);
    cx.update_window(handle, |_, window, cx| {
        window.input("pot", cx);
        window.render_frame(cx);
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        executor.uninstalled.lock().unwrap().is_empty(),
        "inspection error must fail closed without executing uninstall"
    );
    executor.fail_inspect_running.store(false, Ordering::SeqCst);

    // 2. Open guard modal with 10 diverse process groups (including external Restart Manager lock)
    //    at 22px font size -> must suspend HWND_TOPMOST, stay inside viewport bounds, and block
    //    background shortcuts (Ctrl+K, Ctrl+G, F11, Ctrl+E, Enter, Ctrl+,).
    let mut many_procs = vec![sling_core::RunningProcessInfo {
        pid: 500,
        creation_time: 500,
        image_name: "explorer.exe".into(),
        exe_path: PathBuf::from(r"C:\Windows\explorer.exe"),
        has_visible_window: false,
        can_terminate: false,
        is_external_lock: true,
    }];
    for i in 0..9u32 {
        many_procs.push(sling_core::RunningProcessInfo {
            pid: 600 + i,
            creation_time: 600 + u64::from(i),
            image_name: format!("worker_{i}_long_process_name.exe"),
            exe_path: PathBuf::from(format!(r"D:\Portable\PotPlayer\worker_{i}.exe")),
            has_visible_window: i == 0,
            can_terminate: true,
            is_external_lock: false,
        });
    }
    *executor.running_procs.lock().unwrap() = many_procs;
    topmost_events.lock().unwrap().clear();

    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let card = window
            .try_find("uninstall-guard-card")
            .expect("guard card rendered");
        let vp = window.viewport_size();
        assert!(
            card.bounds().right() <= vp.width && card.bounds().bottom() <= vp.height,
            "22px guard card with 10 process rows must fit inside viewport ({:?} vs {:?})",
            card.bounds(),
            vp
        );
        for btn_id in [
            "uninstall-guard-cancel-btn",
            "uninstall-guard-recheck-btn",
            "uninstall-guard-close-btn",
        ] {
            let btn = window.try_find(btn_id).expect("guard button visible");
            assert!(
                btn.bounds().right() <= card.bounds().right()
                    && btn.bounds().bottom() <= card.bounds().bottom(),
                "button {btn_id} must stay inside modal card bounds at 22px font"
            );
        }

        // Background shortcuts must stay blocked while modal is active.
        window.press("ctrl-k", cx);
        window.press("ctrl-g", cx);
        window.press("f11", cx);
        window.press("ctrl-e", cx);
        window.press("ctrl-,", cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(window.try_find("actions-popover").is_none());
        assert!(window.try_find("metadata-modal-card").is_none());
        assert!(!launcher.read(cx).is_settings_open());
        assert!(!launcher.read(cx).is_fullscreen());
        assert!(executor.launched.lock().unwrap().is_empty());
    })
    .unwrap();

    assert_eq!(
        topmost_events.lock().unwrap().last().copied(),
        Some(false),
        "opening uninstall guard must suspend HWND_TOPMOST so external dialogs and tray stay reachable"
    );

    // 3. Transient Re-check failure in Prompt phase must restore Prompt (never jump to Escalated
    //    or prematurely expose Force Stop); successful Re-check while running keeps modal open.
    executor.fail_inspect_running.store(true, Ordering::SeqCst);
    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-guard-recheck-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-close-btn").is_some(),
            "transient Re-check failure must preserve Prompt phase and Close & Continue button"
        );
        assert!(
            window.try_find("uninstall-guard-force-btn").is_none(),
            "transient Re-check failure must not prematurely expose Force Stop"
        );
    })
    .unwrap();
    executor.fail_inspect_running.store(false, Ordering::SeqCst);

    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-guard-recheck-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_some(),
            "re-check with processes still running must keep guard modal open"
        );
    })
    .unwrap();

    // Middle-click on backdrop must NOT dismiss; Left-click on backdrop outside card dismisses
    // modal and restores HWND_TOPMOST.
    cx.update_window(handle, |_, window, cx| {
        window.click_with_options(
            "uninstall-guard-backdrop",
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
        window.render_frame(cx);
        assert!(
            window.try_find("uninstall-guard-card").is_some(),
            "middle-click on uninstall guard backdrop must not dismiss modal"
        );
        window.click_at(
            "uninstall-guard-backdrop",
            gpui_kit::point(px(8.0), px(8.0)),
            cx,
        );
        window.render_frame(cx);
        assert!(window.try_find("uninstall-guard-card").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        topmost_events.lock().unwrap().last().copied(),
        Some(true),
        "dismissing uninstall guard must restore HWND_TOPMOST"
    );

    // Re-open with external locker only -> verify Force Stop hidden; then clear & click Re-check -> trashes.
    *executor.running_procs.lock().unwrap() = vec![sling_core::RunningProcessInfo {
        pid: 500,
        creation_time: 500,
        image_name: "explorer.exe".into(),
        exe_path: PathBuf::from(r"C:\Windows\explorer.exe"),
        has_visible_window: false,
        can_terminate: false,
        is_external_lock: true,
    }];
    cx.update_window(handle, |_, window, cx| {
        launcher.update(cx, |l, cx| {
            l.run_action_kind(sling_ui::AppActionKind::UninstallOrTrash, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("uninstall-guard-card").is_some());
        assert!(
            window.try_find("uninstall-guard-force-btn").is_none(),
            "external Restart Manager locker must never offer Force Stop"
        );
    })
    .unwrap();

    executor.running_procs.lock().unwrap().clear();
    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-guard-recheck-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("uninstall-guard-card").is_none());
    })
    .unwrap();
    assert_eq!(executor.uninstalled.lock().unwrap().len(), 1);
    assert!(rescanned.load(Ordering::Relaxed));
    assert_eq!(
        topmost_events.lock().unwrap().last().copied(),
        Some(true),
        "completing trash after re-check must restore HWND_TOPMOST"
    );
}

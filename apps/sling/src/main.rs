use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::{
    AppContext as _, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use sling_core::{AppExecutor, StorageMode, StoragePaths};
use sling_engine::{IndexSnapshot, SlingEngine};
use sling_ui::{SlingAssets, SlingLauncher};
use sling_win::WindowsPlatform;

const ICON_PREFETCH_BATCH_SIZE: usize = 12;

fn main() {
    let paths = StoragePaths::detect()
        .unwrap_or_else(|_| StoragePaths::from_root(StorageMode::Portable, "data".into()));
    let engine = Arc::new(SlingEngine::bootstrap(paths).expect("failed to bootstrap SlingEngine"));
    let platform = Arc::new(WindowsPlatform::new());
    let rescan_flag = Arc::new(AtomicBool::new(true));

    // Debounced filesystem watcher for live Start Menu, Scoop, and Portable root changes.
    let watcher_flag = Arc::clone(&rescan_flag);
    let _watcher = engine
        .start_watcher(platform.watched_system_dirs(), move || {
            watcher_flag.store(true, Ordering::SeqCst);
        })
        .ok();

    let engine_for_app = Arc::clone(&engine);
    let platform_for_app = Arc::clone(&platform);
    let rescan_for_app = Arc::clone(&rescan_flag);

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
                focus: true,
                show: true,
                ..Default::default()
            };

            let trigger_flag = Arc::clone(&rescan_for_app);
            let on_rescan: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                trigger_flag.store(true, Ordering::SeqCst);
            });

            let engine_for_view = Arc::clone(&engine_for_app);
            let executor_for_view: Arc<dyn AppExecutor> = platform_for_app.clone();
            let (_window, view) = gpui_kit::open_window(options, cx, |window, cx| {
                Theme::change(ThemeMode::Dark, Some(window), cx);
                cx.new(|cx| {
                    SlingLauncher::new(engine_for_view, executor_for_view, on_rescan, window, cx)
                })
            })
            .expect("failed to open Sling window");

            // Background reconciliation + incremental native PNG icon cache warm-up.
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
                            .spawn(async move { eng.refresh_from(&[plat.as_ref()]) })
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
        .filter(|app| !app.hidden && engine.cached_icon_path(&app.entry).is_none())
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

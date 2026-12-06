use gpui_kit::{
    AppContext as _, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use sling_core::{StorageMode, StoragePaths};
use sling_engine::SlingEngine;
use sling_ui::{SlingAssets, SlingLauncher};
use sling_win::WindowsPlatform;

fn main() {
    let storage_mode = match StoragePaths::detect().and_then(SlingEngine::bootstrap) {
        Ok(mut engine) => {
            let platform = WindowsPlatform::new();
            let _ = engine.refresh_from(&[&platform]);
            engine.paths().mode
        }
        Err(_) => StorageMode::Standard,
    };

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

            gpui_kit::open_window(options, cx, |window, cx| {
                Theme::change(ThemeMode::Dark, Some(window), cx);
                cx.new(|cx| SlingLauncher::new(storage_mode, window, cx))
            })
            .expect("failed to open Sling window");
        });
}

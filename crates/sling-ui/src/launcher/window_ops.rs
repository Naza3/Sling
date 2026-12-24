use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{
    App, Context, Pixels, Point, ScrollStrategy, Window, component::Theme, point, px, size,
};
use sling_core::{AppId, LauncherLayoutMode, ResidencyMode, SlingConfig, UiLanguage, ViewMode};

use super::SlingLauncher;
use crate::{
    i18n::strings,
    model::FilterTab,
    theme::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, compact_bar_logical_height},
};

/// Synchronizes BOTH `gpui-component`'s global `Theme::font_size` (which `RootPlugin::prepare`
/// re-applies as `rem_size` every single frame) AND the immediate `Window::set_rem_size`.
pub(crate) fn apply_theme_font_size(
    font_size_px: u8,
    ui_scale_percent: u16,
    window: &mut Window,
    cx: &mut App,
) {
    let clamped_font =
        font_size_px.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
    let scale = f32::from(ui_scale_percent.clamp(
        SlingConfig::MIN_SCALE_PERCENT,
        SlingConfig::MAX_SCALE_PERCENT,
    )) / 100.0;
    let rem_px = px(f32::from(clamped_font) * scale);
    Theme::global_mut(cx).font_size = rem_px;
    window.set_rem_size(rem_px);
}

impl SlingLauncher {
    /// Returns the active search placeholder: intentionally blank in floating Compact mode for
    /// zen minimalism, and localized in Standard and Fullscreen Launchpad modes.
    pub fn effective_search_placeholder(&self) -> &'static str {
        if !self.is_fullscreen && self.layout_mode == LauncherLayoutMode::Compact {
            ""
        } else {
            strings(self.lang).search_placeholder
        }
    }

    /// Reads the live placeholder string currently applied to the main GPUI `search_input`.
    pub fn search_input_placeholder(&self) -> &str {
        self.active_search_placeholder.as_ref()
    }

    pub(super) fn sync_search_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ph = self.effective_search_placeholder();
        if self.active_search_placeholder.as_ref() == ph {
            return;
        }
        self.active_search_placeholder = gpui_kit::SharedString::new_static(ph);
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(ph, window, cx));
    }

    /// Returns `true` when Compact mode should render ONLY the single Raycast-style search bar.
    pub fn is_compact_collapsed(&self, cx: &App) -> bool {
        !self.is_fullscreen
            && self.layout_mode == LauncherLayoutMode::Compact
            && self.query(cx).trim().is_empty()
            && self.view_mode == ViewMode::SearchList
            && self.filter == FilterTab::All
            && !self.has_blocking_modal()
            && !self.show_actions
    }

    /// Returns `(target_logical_w, target_logical_h, full_expanded_logical_h)` for the current state.
    pub fn target_window_geometry(&self, cx: &App) -> (f32, f32, f32) {
        let scale = f32::from(self.ui_scale_percent) / 100.0;
        let target_w = BASE_WINDOW_WIDTH * scale;
        let full_h = BASE_WINDOW_HEIGHT * scale;
        let target_h = if self.is_compact_collapsed(cx) {
            compact_bar_logical_height(self.font_size_px, self.ui_scale_percent)
        } else {
            full_h
        };
        (target_w, target_h, full_h)
    }

    /// Records externally applied Win32 dimensions (e.g. `show_launcher_window` before reveal)
    /// and cancels any stale queued foreground resize so no redundant `SetWindowPos` fires.
    pub fn mark_window_size_synced(&mut self, logical_w: f32, logical_h: f32) {
        self.last_window_size = (logical_w.round() as u32, logical_h.round() as u32);
        self.resize_gen.fetch_add(1, Ordering::SeqCst);
    }

    /// Defers Win32 backdrop application onto the foreground executor outside GPUI's `&mut App`
    /// borrow with generation coalescing so rapid material switches execute only the final style
    /// and never re-enter `WndProc` while borrowed.
    pub(super) fn schedule_backdrop_sync(&self, cx: &Context<Self>) {
        let cb = Arc::clone(&self.callbacks.on_backdrop_change);
        let style = self.backdrop;
        let dark = self.dark_mode;
        let gen_counter = Arc::clone(&self.backdrop_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    let _ = (cb)(style, dark);
                }
            })
            .detach();
        self.schedule_settings_backdrop_sync_from_launcher(style, dark, cx);
        self.schedule_welcome_backdrop_sync_from_launcher(style, dark, cx);
    }

    /// Defers Win32 `HWND_TOPMOST` / `HWND_NOTOPMOST` z-order updates onto the foreground executor
    /// outside GPUI's `&mut App` borrow with generation coalescing.
    pub(super) fn schedule_always_on_top_sync(&self, enabled: bool, cx: &Context<Self>) {
        let cb = Arc::clone(&self.callbacks.on_always_on_top_change);
        let gen_counter = Arc::clone(&self.topmost_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    (cb)(enabled);
                }
            })
            .detach();
    }

    /// Resizes the launcher window whenever scale, font size (when collapsed), or Compact
    /// collapse/expand state changes, keeping the top edge anchored (`SWP_NOMOVE`).
    ///
    /// Native `SetWindowPos` is always deferred onto GPUI's foreground executor (outside `&mut App`
    /// borrow) with generation coalescing so synchronous `WM_SIZE` -> `window.bounds_changed(cx)`
    /// never fails `AppCell::try_borrow_mut()` and `viewport_size` stays 100% synced.
    pub(super) fn sync_window_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen {
            return;
        }
        let (target_w, target_h, _) = self.target_window_geometry(cx);
        let key = (target_w.round() as u32, target_h.round() as u32);
        if self.last_window_size == key {
            return;
        }
        self.last_window_size = key;
        if let Some(resize_native) = &self.callbacks.on_resize_client {
            let resize_cb = Arc::clone(resize_native);
            let gen_counter = Arc::clone(&self.resize_gen);
            let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
            cx.foreground_executor()
                .spawn(async move {
                    if gen_counter.load(Ordering::SeqCst) == my_gen {
                        (resize_cb)(target_w, target_h);
                    }
                })
                .detach();
        } else {
            window.resize(size(px(target_w), px(target_h)));
        }
    }

    pub fn toggle_view_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen {
            self.is_fullscreen = false;
            self.pre_fullscreen_view_mode = None;
            self.view_mode = ViewMode::SearchList;
            self.show_actions = false;
            self.actions_anchor = None;
            self.selected_idx = 0;
            self.apply_fullscreen_window_mode(window, cx);
            self.sync_search_placeholder(window, cx);
            self.reconcile_focus(window, cx);
            cx.notify();
            return;
        }
        self.view_mode = match self.view_mode {
            ViewMode::SearchList => ViewMode::CategoryGrid,
            ViewMode::CategoryGrid => ViewMode::SearchList,
        };
        self.show_actions = false;
        self.actions_anchor = None;
        self.selected_idx = 0;
        self.sync_window_size(window, cx);
        if self.layout_mode == LauncherLayoutMode::Standard {
            let next_view = self.view_mode;
            self.persist_config_change(|cfg| cfg.default_view = next_view, cx);
        }
        cx.notify();
    }

    pub fn set_source_filter(
        &mut self,
        tab: FilterTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter = tab;
        self.selected_idx = 0;
        self.reset_list_scroll();
        self.reset_inspector_scroll();
        self.sync_window_size(window, cx);
        self.focus_search_input(window, cx);
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        if self.is_fullscreen {
            self.fullscreen_show_inspector = !self.fullscreen_show_inspector;
            cx.notify();
            return;
        }
        self.show_inspector = !self.show_inspector;
        let show = self.show_inspector;
        self.persist_config_change(|cfg| cfg.show_inspector = show, cx);
        cx.notify();
    }

    pub fn select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.show_actions {
            return;
        }
        if self.selected_idx != idx {
            self.selected_idx = idx;
            self.reset_inspector_scroll();
            cx.notify();
        }
    }

    /// Selects a list item or grid card and opens the context actions menu directly (right-click).
    pub fn open_context_menu_for(
        &mut self,
        selectable_idx: usize,
        anchor: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.selected_idx != selectable_idx {
            self.selected_idx = selectable_idx;
            self.reset_inspector_scroll();
        }
        self.show_actions = true;
        self.actions_anchor = anchor;
        self.action_idx = 0;
        cx.notify();
    }

    pub(super) fn sync_rem_and_font_size(&self, window: &mut Window, cx: &mut Context<Self>) {
        apply_theme_font_size(self.font_size_px, self.ui_scale_percent, window, cx);
    }

    pub(super) fn reset_list_scroll(&self) {
        self.list_scroll_handle
            .scroll_to_item(0, ScrollStrategy::Top);
        self.file_scroll_handle.scroll_to_item(0);
    }

    /// Requests on-demand background icon extraction for uncached visible items (deduped per snapshot).
    pub(super) fn request_missing_icons(&mut self, ids: Vec<AppId>) {
        let fresh: Vec<AppId> = ids
            .into_iter()
            .filter(|id| self.requested_icons.insert(id.clone()))
            .collect();
        if !fresh.is_empty() {
            (self.callbacks.on_request_icons)(fresh);
        }
    }

    pub(super) fn reset_inspector_scroll(&self) {
        self.inspector_scroll_handle
            .set_offset(point(px(0.0), px(0.0)));
    }

    pub(super) fn flush_dirty_config_async(&mut self, cx: &mut Context<Self>) {
        if !self.config_dirty {
            return;
        }
        self.config_dirty = false;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.flush_config();
            })
            .detach();
    }

    pub fn prepare_for_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_dirty_config_async(cx);
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;
        self.uninstall_guard = None;
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        self.status_toast = None;
        self.filter = FilterTab::All;
        self.grid_category_filter = super::GridCategoryFilter::All;
        self.topmost_suspended_for_external = false;
        self.pre_fullscreen_view_mode = None;
        self.is_fullscreen = self.layout_mode.is_fullscreen();
        self.fullscreen_show_inspector = false;
        if self.is_fullscreen {
            self.view_mode = ViewMode::CategoryGrid;
        } else if self.layout_mode == LauncherLayoutMode::Compact {
            self.view_mode = ViewMode::SearchList;
        } else {
            self.view_mode = self.engine.config().default_view;
        }
        self.selected_idx = 0;
        self.file_search_gen.fetch_add(1, Ordering::SeqCst);
        self.file_search_state = super::file_search_ops::FileSearchUiState::Inactive;
        self.reset_list_scroll();
        self.reset_inspector_scroll();
        self.sync_search_placeholder(window, cx);
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus_search_input(window, cx);
        cx.notify();
    }

    /// Clears transient UI overlays/results and flushes pending config writes whenever the
    /// launcher hides via any path (`Esc`, blur, launch, tray toggle, or opening Settings).
    pub fn prepare_for_hide(&mut self, cx: &mut Context<Self>) {
        self.flush_dirty_config_async(cx);
        self.show_actions = false;
        self.actions_anchor = None;
        self.status_toast = None;
        self.metadata_editor = None;
        self.uninstall_guard = None;
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
        self.resize_gen.fetch_add(1, Ordering::SeqCst);
        self.file_search_gen.fetch_add(1, Ordering::SeqCst);
        self.file_search_state = super::file_search_ops::FileSearchUiState::Inactive;
    }

    /// Flushes config and truncates the SQLite WAL off the GPUI UI thread before exiting.
    pub(super) fn quit_cleanly(&mut self, cx: &mut Context<Self>) {
        self.cancel_active_update_check_handle();
        self.cancel_active_download_tracker();
        self.config_dirty = false;
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .spawn(async move {
                    let _ = engine.flush_config();
                    engine.checkpoint_wal();
                })
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// Hides the launcher window in resident modes (`Tray` / `BackgroundSilent`) or whenever the
    /// standalone Settings window is still open, and flushes config before exiting cleanly when
    /// configured for zero-residency `OnDemand` operation with no Settings window active.
    pub(crate) fn dismiss_or_quit(&mut self, cx: &mut Context<Self>) {
        if self.residency_mode == ResidencyMode::OnDemand
            && !self.is_settings_open()
            && !self.is_welcome_open()
        {
            self.quit_cleanly(cx);
        } else {
            self.prepare_for_hide(cx);
            let on_hide = Arc::clone(&self.callbacks.on_hide);
            cx.foreground_executor()
                .spawn(async move {
                    (on_hide)();
                })
                .detach();
        }
    }

    /// Toggles window always-on-top (`HWND_TOPMOST` / `HWND_NOTOPMOST`) live and persists.
    pub fn toggle_always_on_top(&mut self, cx: &mut Context<Self>) {
        let next = !self.always_on_top;
        self.always_on_top = next;
        // Fullscreen Launchpad remains topmost to cover the taskbar cleanly; sync immediately
        // when floating or enabling topmost.
        if !self.is_fullscreen || next {
            self.schedule_always_on_top_sync(next, cx);
        }
        self.persist_config_change(|cfg| cfg.always_on_top = next, cx);
        let t = strings(self.lang);
        self.status_toast = Some((
            if next {
                t.toast_topmost_on
            } else {
                t.toast_topmost_off
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Switches residency mode live (dynamically adding/removing the system tray icon).
    pub fn set_residency_mode(&mut self, mode: ResidencyMode, cx: &mut Context<Self>) {
        if self.residency_mode == mode {
            return;
        }
        self.residency_mode = mode;
        (self.callbacks.on_residency_change)(mode);

        self.persist_config_change(|cfg| cfg.residency_mode = mode, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("常驻形态已切换为 {}", mode.label(self.lang)),
                UiLanguage::EnUs => format!("Residency mode set to {}", mode.label(self.lang)),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Switches directly into Category Grid mode (used when summoned via tray "Grid" menu).
    pub fn enter_grid_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view_mode = sling_core::ViewMode::CategoryGrid;
        self.show_actions = false;
        self.actions_anchor = None;
        self.selected_idx = 0;
        self.sync_window_size(window, cx);
        cx.notify();
    }

    pub fn close_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_actions {
            self.show_actions = false;
            self.actions_anchor = None;
            self.reconcile_focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn quit_app_cleanly(&mut self, cx: &mut Context<Self>) {
        self.quit_cleanly(cx);
    }

    pub(crate) fn show_status_toast(
        &mut self,
        msg: impl Into<gpui_kit::SharedString>,
        ok: bool,
        cx: &mut Context<Self>,
    ) {
        self.status_toast = Some((msg.into(), ok));
        cx.notify();
    }
}

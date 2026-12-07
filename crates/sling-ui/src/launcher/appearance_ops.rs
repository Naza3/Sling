use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{App, Context, Window, component::Theme, px, size};
use sling_core::{BackdropStyle, LauncherLayoutMode, ResidencyMode, SlingConfig, ViewMode};

use super::SlingLauncher;
use crate::{
    model::FilterTab,
    theme::{
        BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, UI_SCALE_PRESETS, compact_bar_logical_height,
        gpui_backdrop,
    },
};

/// Synchronizes BOTH `gpui-component`'s global `Theme::font_size` (which `RootPlugin::prepare`
/// re-applies as `rem_size` every single frame) AND the immediate `Window::set_rem_size`.
pub(super) fn apply_theme_font_size(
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
    pub fn ui_scale_percent(&self) -> u16 {
        self.ui_scale_percent
    }

    pub fn font_size_px(&self) -> u8 {
        self.font_size_px
    }

    pub fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    pub fn backdrop(&self) -> BackdropStyle {
        self.backdrop
    }

    pub fn window_opacity_percent(&self) -> u8 {
        self.window_opacity_percent
    }

    pub fn residency_mode(&self) -> ResidencyMode {
        self.residency_mode
    }

    pub fn layout_mode(&self) -> LauncherLayoutMode {
        self.layout_mode
    }

    pub fn current_hotkey(&self) -> &str {
        &self.current_hotkey
    }

    /// Returns `true` when Compact mode should render ONLY the single Raycast-style search bar.
    pub fn is_compact_collapsed(&self, cx: &App) -> bool {
        self.layout_mode == LauncherLayoutMode::Compact
            && self.query(cx).trim().is_empty()
            && self.view_mode == ViewMode::SearchList
            && self.filter == FilterTab::All
            && self.settings_modal.is_none()
            && self.metadata_editor.is_none()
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
    /// borrow so `SetWindowPos(..., SWP_FRAMECHANGED)` never re-enters `WndProc` while borrowed.
    pub(super) fn schedule_backdrop_sync(&self, cx: &Context<Self>) {
        let cb = Arc::clone(&self.callbacks.on_backdrop_change);
        let style = self.backdrop;
        let dark = self.dark_mode;
        cx.foreground_executor()
            .spawn(async move {
                let _ = (cb)(style, dark);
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

    /// Switches between Standard detail mode and Raycast-style Compact single-bar mode.
    pub fn set_layout_mode(
        &mut self,
        mode: LauncherLayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.layout_mode == mode {
            return;
        }
        self.layout_mode = mode;
        if mode == LauncherLayoutMode::Compact {
            self.view_mode = ViewMode::SearchList;
            self.filter = FilterTab::All;
            self.show_actions = false;
            self.actions_anchor = None;
            self.selected_idx = 0;
        }
        self.sync_window_size(window, cx);
        self.persist_config_change(|cfg| cfg.layout_mode = mode, cx);
        self.status_toast = Some((
            format!("启动器形态已切换为 {}", mode.label_zh()).into(),
            true,
        ));
        cx.notify();
    }

    pub(super) fn sync_rem_and_font_size(&self, window: &mut Window, cx: &mut Context<Self>) {
        apply_theme_font_size(self.font_size_px, self.ui_scale_percent, window, cx);
    }

    /// Hides the launcher window in resident modes (`Tray` / `BackgroundSilent`), or flushes
    /// config and exits cleanly when configured for zero-residency `OnDemand` operation.
    pub(super) fn dismiss_or_quit(&mut self, cx: &mut Context<Self>) {
        if self.residency_mode == ResidencyMode::OnDemand {
            self.config_dirty = false;
            let _ = self.engine.flush_config();
            cx.quit();
        } else {
            self.flush_dirty_config_async(cx);
            let on_hide = Arc::clone(&self.callbacks.on_hide);
            cx.foreground_executor()
                .spawn(async move {
                    (on_hide)();
                })
                .detach();
        }
    }

    /// Applies proportional `rem` UI scaling and resizes the launcher frame cleanly.
    pub fn set_ui_scale_percent(
        &mut self,
        percent: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(
            SlingConfig::MIN_SCALE_PERCENT,
            SlingConfig::MAX_SCALE_PERCENT,
        );
        if self.ui_scale_percent == clamped {
            return;
        }
        self.ui_scale_percent = clamped;
        self.show_actions = false;
        self.actions_anchor = None;
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);

        self.persist_config_change(|cfg| cfg.ui_scale_percent = clamped, cx);
        self.status_toast = Some((format!("界面缩放已设为 {clamped}%").into(), true));
        cx.notify();
    }

    /// Updates typography base size live (`12–22px`) during slider drag without disk flush spam.
    pub(super) fn set_font_size_live(
        &mut self,
        px_val: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = px_val.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        if self.font_size_px == clamped {
            return;
        }
        self.font_size_px = clamped;
        self.config_dirty = true;
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);
        self.engine
            .update_config_in_memory(|cfg| cfg.font_size_px = clamped);
        cx.notify();
    }

    /// Updates typography base size (`12–22px`), syncs `Theme::font_size`, and persists to disk.
    pub fn set_font_size_px(&mut self, px_val: u8, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = px_val.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        self.font_size_px = clamped;
        if let Some(modal) = &self.settings_modal {
            let slider = modal.font_size_slider.clone();
            if (slider.read(cx).value().start().round() as u8) != clamped {
                slider.update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
            }
        }
        self.sync_rem_and_font_size(window, cx);
        self.sync_window_size(window, cx);
        self.persist_config_change(|cfg| cfg.font_size_px = clamped, cx);
        self.status_toast = Some((format!("字体大小已设为 {clamped}px").into(), true));
        cx.notify();
    }

    /// Toggles window always-on-top (`HWND_TOPMOST` / `HWND_NOTOPMOST`) live and persists.
    pub fn toggle_always_on_top(&mut self, cx: &mut Context<Self>) {
        let next = !self.always_on_top;
        self.always_on_top = next;
        (self.callbacks.on_always_on_top_change)(next);
        self.persist_config_change(|cfg| cfg.always_on_top = next, cx);
        self.status_toast = Some((
            if next {
                "已开启窗口始终置顶"
            } else {
                "已关闭窗口始终置顶"
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    /// Steps UI scale up (`+1`) or down (`-1`) across `UI_SCALE_PRESETS`.
    pub fn zoom_by_step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let next = if delta > 0 {
            UI_SCALE_PRESETS
                .iter()
                .copied()
                .find(|&p| p > self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.last().unwrap_or(&150))
        } else {
            UI_SCALE_PRESETS
                .iter()
                .rev()
                .copied()
                .find(|&p| p < self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.first().unwrap_or(&80))
        };
        self.set_ui_scale_percent(next, window, cx);
    }

    /// Switches Windows backdrop material live (GPUI + Win32 DWM/Composition) and persists to config.
    pub fn set_backdrop(
        &mut self,
        style: BackdropStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backdrop == style {
            return;
        }
        self.backdrop = style;
        window.set_background_appearance(gpui_backdrop(style));
        self.schedule_backdrop_sync(cx);

        self.persist_config_change(|cfg| cfg.backdrop = style, cx);
        self.status_toast = Some((
            format!("窗口材质已切换为 {}", style.label_zh()).into(),
            true,
        ));
        cx.notify();
    }

    /// Updates glass shell tint opacity (`10%–100%`) live during slider drag without disk flush spam.
    pub(super) fn set_window_opacity_live(&mut self, percent: u8, cx: &mut Context<Self>) {
        let clamped = percent.clamp(
            SlingConfig::MIN_OPACITY_PERCENT,
            SlingConfig::MAX_OPACITY_PERCENT,
        );
        if self.window_opacity_percent == clamped {
            return;
        }
        self.window_opacity_percent = clamped;
        self.config_dirty = true;
        self.engine
            .update_config_in_memory(|cfg| cfg.window_opacity_percent = clamped);
        cx.notify();
    }

    /// Updates glass shell tint opacity (`10%–100%`) live, syncs Settings slider, and persists.
    pub fn set_window_opacity_percent(
        &mut self,
        percent: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(
            SlingConfig::MIN_OPACITY_PERCENT,
            SlingConfig::MAX_OPACITY_PERCENT,
        );
        self.window_opacity_percent = clamped;
        if let Some(modal) = &self.settings_modal {
            let slider = modal.opacity_slider.clone();
            if (slider.read(cx).value().start().round() as u8) != clamped {
                slider.update(cx, |st, cx| st.set_value(f32::from(clamped), window, cx));
            }
        }
        self.persist_config_change(|cfg| cfg.window_opacity_percent = clamped, cx);
        self.status_toast = Some((format!("背景不透明度已设为 {clamped}%").into(), true));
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
        self.status_toast = Some((format!("常驻形态已切换为 {}", mode.label_zh()).into(), true));
        cx.notify();
    }
}

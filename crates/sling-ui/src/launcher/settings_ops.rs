use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, Styled as _, TitlebarOptions, Window,
    WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use sling_core::{AppId, BackdropStyle, SettingsWindowBounds, SourceKind};

use super::SlingLauncher;
use crate::{
    i18n::strings,
    settings_window::{SettingsRenderSnapshot, SettingsTab, SlingSettingsWindow},
    theme::{effective_settings_backdrop, gpui_backdrop},
};

impl SlingLauncher {
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(SettingsTab::General, window, cx);
    }

    pub fn open_settings_at_roots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(SettingsTab::Sources, window, cx);
    }

    pub fn open_settings_at_categories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(SettingsTab::Categories, window, cx);
    }

    pub fn open_settings_at_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(SettingsTab::About, window, cx);
    }

    pub fn open_settings_at_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_inner(SettingsTab::Ai, window, cx);
    }

    /// Opens the dedicated resizable native Settings window on demand (or focuses and navigates
    /// the existing one), automatically hiding the main Launcher window (Raycast behavior).
    pub fn open_settings_inner(
        &mut self,
        initial_tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;

        // Reuse already-open standalone Settings window (zero duplicate windows, zero re-entrancy).
        if let Some((handle, weak_view)) = self.settings_window.clone() {
            let mut was_recording = false;
            let reuse_snap = self.settings_render_snapshot();
            let has_native_focus = self.callbacks.on_settings_window_focus.is_some();
            let still_alive = handle
                .update(cx, |_, swin, cx| {
                    if let Some(view) = weak_view.upgrade() {
                        was_recording = view.update(cx, |s, cx| {
                            s.switch_tab_local(initial_tab, Some(reuse_snap), swin, cx)
                        });
                    }
                    if !has_native_focus {
                        swin.activate_window();
                    }
                })
                .is_ok();
            if still_alive {
                if was_recording {
                    self.set_hotkey_suspended(false);
                }
                if initial_tab == SettingsTab::About {
                    self.maybe_auto_check_updates(cx);
                }
                self.hide_for_settings(cx);
                if let Some(focus_cb) = &self.callbacks.on_settings_window_focus {
                    let cb = Arc::clone(focus_cb);
                    cx.foreground_executor()
                        .spawn(async move { (cb)() })
                        .detach();
                }
                cx.notify();
                return;
            }
            self.settings_window = None;
        }

        let cfg = self.engine.config();
        self.current_hotkey = cfg.hotkey.clone();
        self.deduplication_policy = cfg.deduplication_policy;
        let saved_bounds = cfg.settings_window.map(SettingsWindowBounds::sanitized);
        let title = strings(self.lang).settings_title;
        let has_native_reveal = self.callbacks.on_settings_window_reveal.is_some();
        let initial_bounds = if has_native_reveal {
            // Native Win32 reveal positions and maximizes using physical screen pixels after creation.
            WindowBounds::centered(
                None,
                size(
                    px(SettingsWindowBounds::DEFAULT_WIDTH as f32),
                    px(SettingsWindowBounds::DEFAULT_HEIGHT as f32),
                ),
                cx,
            )
        } else {
            saved_bounds.map_or_else(
                || {
                    WindowBounds::centered(
                        None,
                        size(
                            px(SettingsWindowBounds::DEFAULT_WIDTH as f32),
                            px(SettingsWindowBounds::DEFAULT_HEIGHT as f32),
                        ),
                        cx,
                    )
                },
                |b| {
                    let rect = Bounds {
                        origin: point(px(b.x as f32), px(b.y as f32)),
                        size: size(px(b.width as f32), px(b.height as f32)),
                    };
                    if b.maximized {
                        WindowBounds::Maximized(rect)
                    } else {
                        WindowBounds::Windowed(rect)
                    }
                },
            )
        };

        let options = WindowOptions {
            window_bounds: Some(initial_bounds),
            window_min_size: Some(size(
                px(SettingsWindowBounds::MIN_WIDTH as f32),
                px(SettingsWindowBounds::MIN_HEIGHT as f32),
            )),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: false,
                ..Default::default()
            }),
            window_background: gpui_backdrop(effective_settings_backdrop(
                self.backdrop,
                self.callbacks.settings_glass_supported,
            )),
            kind: WindowKind::Normal,
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            focus: !has_native_reveal,
            show: !has_native_reveal,
            ..Default::default()
        };

        let launcher_entity = cx.entity();
        let launcher_window = window.window_handle();
        let on_created = self.callbacks.on_settings_window_created.clone();
        let initial_snapshot = self.settings_render_snapshot();
        let mut built_settings = None;
        let Ok(settings_handle) = cx.open_window(options, |swin, cx| {
            if let Some(cb) = &on_created {
                (cb)(swin);
            }
            let view = cx.new(|cx| {
                SlingSettingsWindow::new(
                    launcher_entity,
                    launcher_window,
                    initial_tab,
                    initial_snapshot,
                    swin,
                    cx,
                )
            });
            built_settings = Some(view.downgrade());
            cx.new(|cx| gpui_kit::base::Root::new(view, swin, cx).bg(gpui_kit::transparent_black()))
        }) else {
            return;
        };

        if let Some(weak_view) = built_settings {
            let any_handle: AnyWindowHandle = settings_handle.into();
            self.settings_window = Some((any_handle, weak_view));
        }

        // Auto-hide Launcher window so Settings is never trapped behind Floating/Fullscreen palettes.
        self.hide_for_settings(cx);

        if let Some(reveal_cb) = &self.callbacks.on_settings_window_reveal {
            let cb = Arc::clone(reveal_cb);
            let style = self.backdrop;
            let dark = self.dark_mode;
            cx.foreground_executor()
                .spawn(async move {
                    (cb)(style, dark, saved_bounds);
                })
                .detach();
        }

        self.update_state.clear_transient_status();
        self.maybe_auto_check_updates(cx);
        self.refresh_ai_key_status_async(cx);

        let check_autostart = Arc::clone(&self.callbacks.is_autostart_enabled);
        cx.spawn(async move |this, cx| {
            let enabled = cx
                .background_executor()
                .spawn(async move { (check_autostart)() })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.autostart_enabled != enabled {
                    view.autostart_enabled = enabled;
                    cx.notify();
                }
            });
        })
        .detach();

        cx.notify();
    }

    /// Closes the standalone Settings window if open (destroying its native window & VRAM).
    pub fn close_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, weak)) = self.settings_window.clone() {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, swin, cx| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |s, cx| s.close_window(swin, cx));
                    } else {
                        swin.remove_window();
                    }
                });
            })
            .detach();
        }
    }

    /// Hides the main Launcher window when handing off to the standalone Settings window
    /// without terminating an `OnDemand` process while Settings is active.
    pub(super) fn hide_for_settings(&mut self, cx: &mut Context<Self>) {
        self.prepare_for_hide(cx);
        let on_hide = Arc::clone(&self.callbacks.on_hide);
        cx.foreground_executor()
            .spawn(async move {
                (on_hide)();
            })
            .detach();
    }

    pub(crate) fn save_settings_window_bounds(
        &mut self,
        bounds: SettingsWindowBounds,
        cx: &mut Context<Self>,
    ) {
        let clean = bounds.sanitized();
        if self.engine.config().settings_window == Some(clean) {
            return;
        }
        self.persist_config_change(|cfg| cfg.settings_window = Some(clean), cx);
    }

    pub(crate) fn settings_glass_supported(&self) -> bool {
        self.callbacks.settings_glass_supported
    }

    pub(crate) fn has_native_settings_bounds_reader(&self) -> bool {
        self.callbacks.on_settings_window_read_bounds.is_some()
    }

    pub(crate) fn read_native_settings_bounds(&self) -> Option<SettingsWindowBounds> {
        self.callbacks
            .on_settings_window_read_bounds
            .as_ref()
            .and_then(|reader| (reader)())
    }

    pub(crate) fn clear_settings_window_for_quit(&mut self) {
        self.settings_window = None;
        if let Some(cb) = &self.callbacks.on_settings_window_closed {
            (cb)();
        }
    }

    pub(super) fn schedule_settings_backdrop_sync_from_launcher(
        &self,
        style: BackdropStyle,
        dark: bool,
        cx: &Context<Self>,
    ) {
        let Some(cb) = self.callbacks.on_settings_window_backdrop.clone() else {
            return;
        };
        let gen_counter = Arc::clone(&self.settings_backdrop_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    let _ = (cb)(style, dark);
                }
            })
            .detach();
    }

    pub(crate) fn schedule_settings_backdrop_sync(
        &self,
        style: BackdropStyle,
        dark: bool,
        cx: &Context<SlingSettingsWindow>,
    ) {
        let Some(cb) = self.callbacks.on_settings_window_backdrop.clone() else {
            return;
        };
        let gen_counter = Arc::clone(&self.settings_backdrop_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    let _ = (cb)(style, dark);
                }
            })
            .detach();
    }

    pub(crate) fn on_settings_window_closed(
        &mut self,
        launcher_window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        self.settings_window = None;
        self.flush_dirty_config_async(cx);
        if self.topmost_suspended_for_external {
            self.topmost_suspended_for_external = false;
            if (self.always_on_top || self.is_fullscreen) && self.native_dialog_count == 0 {
                self.schedule_always_on_top_sync(true, cx);
            }
        }
        // Clear native Settings HWND slot & backdrop tracker synchronously so an immediate reopen
        // can never have its fresh handle wiped by a stale async close callback.
        if let Some(cb) = &self.callbacks.on_settings_window_closed {
            (cb)();
        }
        let reveal_cb = self.callbacks.on_reveal_launcher.clone();
        let launcher_entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let mut should_reveal_ondemand = false;
            let _ = launcher_window.update(cx, |_, lwin, cx| {
                if let Some(entity) = launcher_entity.upgrade() {
                    entity.update(cx, |l, cx| {
                        if l.is_settings_open() {
                            return;
                        }
                        if !l.residency_mode.stays_resident() {
                            l.prepare_for_show(lwin, cx);
                            if !l.is_fullscreen {
                                let (w, h, _) = l.target_window_geometry(cx);
                                l.mark_window_size_synced(w, h);
                            }
                            should_reveal_ondemand = true;
                        } else {
                            l.sync_window_size(lwin, cx);
                            l.reconcile_focus(lwin, cx);
                        }
                    });
                }
            });
            if should_reveal_ondemand && let Some(cb) = reveal_cb {
                (cb)();
            }
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn sync_ai_key_placeholder_in_settings(&self, cx: &mut Context<Self>) {
        if let Some((handle, weak)) = self.settings_window.clone() {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, swin, cx| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |s, cx| s.sync_ai_key_placeholder(swin, cx));
                    }
                });
            })
            .detach();
        }
    }

    pub(crate) fn sync_ai_model_in_settings(&self, model: String, cx: &mut Context<Self>) {
        if let Some((handle, weak)) = self.settings_window.clone() {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, swin, cx| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |s, cx| s.sync_ai_model_input(model, swin, cx));
                    }
                });
            })
            .detach();
        }
    }

    pub(crate) fn settings_render_snapshot(&self) -> SettingsRenderSnapshot {
        let cfg = self.engine.config();
        let paths = self.engine.paths();
        let mut category_counts: HashMap<String, usize> = HashMap::new();
        let mut hidden_items: Vec<(AppId, String)> = Vec::new();
        for item in &self.items {
            if item.hidden {
                hidden_items.push((item.id.clone(), item.name.to_string()));
            } else if item.source != SourceKind::Command {
                *category_counts
                    .entry(item.category_id.to_string())
                    .or_insert(0) += 1;
            }
        }
        let has_update_badge = self.update_state.resolved_available(&cfg.update).is_some();
        SettingsRenderSnapshot {
            config: cfg,
            storage_mode: paths.mode,
            storage_root: paths.root_dir.display().to_string(),
            log_file_path: paths.log_file().display().to_string(),
            indexed_count: self.items.len(),
            is_scanning: self.is_scanning,
            hidden_items,
            dedup_merges: self.snapshot.dedup_merges.clone(),
            category_counts,
            autostart_on: self.autostart_enabled,
            dark_mode: self.dark_mode,
            ui_scale_percent: self.ui_scale_percent,
            font_size_px: self.font_size_px,
            always_on_top: self.always_on_top,
            backdrop: self.backdrop,
            settings_glass_supported: self.callbacks.settings_glass_supported,
            window_opacity_percent: self.window_opacity_percent,
            residency_mode: self.residency_mode,
            layout_mode: self.layout_mode,
            deduplication_policy: self.deduplication_policy,
            language_pref: self.language_pref,
            lang: self.lang,
            current_hotkey: self.current_hotkey.clone(),
            has_ai_key: self.has_ai_key,
            ai_running: self.ai_running,
            ai_probe_state: self.ai_probe_state.clone(),
            update_state: self.update_state.clone(),
            has_update_badge,
            status_toast: self.status_toast.clone(),
        }
    }
}

use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Styled as _, TitlebarOptions, Window, WindowBounds,
    WindowKind, WindowOptions, px, size,
};
use sling_core::{BackdropStyle, SourceKind};

use super::SlingLauncher;
use crate::{
    i18n::strings,
    theme::gpui_backdrop,
    welcome_window::{
        SlingWelcomeWindow, WELCOME_WINDOW_HEIGHT, WELCOME_WINDOW_WIDTH, WelcomeRenderSnapshot,
    },
};

impl SlingLauncher {
    /// Opens the dedicated borderless glass Welcome Studio window on demand (or focuses the
    /// existing one), automatically hiding the main Launcher and closing Settings if open.
    pub fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;

        // Reuse already-open Welcome Studio window (zero duplicate windows).
        if let Some((handle, weak_view)) = self.welcome_window.clone() {
            let mut was_recording = false;
            let reuse_snap = self.welcome_render_snapshot();
            let has_native_focus = self.callbacks.on_welcome_window_focus.is_some();
            let still_alive = handle
                .update(cx, |_, wwin, cx| {
                    if let Some(view) = weak_view.upgrade() {
                        was_recording =
                            view.update(cx, |w, cx| w.refresh_snapshot_local(reuse_snap, cx));
                    }
                    if !has_native_focus {
                        wwin.activate_window();
                    }
                })
                .is_ok();
            if still_alive {
                if was_recording {
                    self.set_hotkey_suspended(false);
                }
                self.hide_for_settings(cx);
                if let Some(focus_cb) = &self.callbacks.on_welcome_window_focus {
                    let cb = Arc::clone(focus_cb);
                    cx.foreground_executor()
                        .spawn(async move { (cb)() })
                        .detach();
                }
                cx.notify();
                return;
            }
            self.welcome_window = None;
        }

        // Keep at most one studio auxiliary window active at a time: capture bounds & detach
        // Settings synchronously so a fast Welcome <-> Settings toggle can never kill the fresh window.
        if let Some((shandle, sweak)) = self.settings_window.take() {
            if let Some(bounds) = self.read_native_settings_bounds() {
                self.save_settings_window_bounds(bounds, cx);
            }
            if let Some(cb) = &self.callbacks.on_settings_window_closed {
                (cb)();
            }
            cx.spawn(async move |_, cx| {
                let _ = shandle.update(cx, |_, swin, cx| {
                    if let Some(view) = sweak.upgrade() {
                        view.update(cx, |s, cx| s.close_window(swin, cx));
                    } else {
                        swin.remove_window();
                    }
                });
            })
            .detach();
        }

        let cfg = self.engine.config();
        self.current_hotkey = cfg.hotkey.clone();
        self.deduplication_policy = cfg.deduplication_policy;
        let scale = f32::from(self.ui_scale_percent) / 100.0;
        let font_ratio = (f32::from(self.font_size_px) / 16.0).clamp(1.0, 1.22);
        let logical_w = WELCOME_WINDOW_WIDTH * scale * font_ratio;
        let logical_h = WELCOME_WINDOW_HEIGHT * scale * font_ratio;
        let title = strings(self.lang).welcome_title;
        let has_native_reveal = self.callbacks.on_welcome_window_reveal.is_some();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(
                None,
                size(px(logical_w), px(logical_h)),
                cx,
            )),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_background: gpui_backdrop(self.backdrop),
            kind: WindowKind::Normal,
            is_movable: true,
            is_resizable: false,
            is_minimizable: true,
            focus: !has_native_reveal,
            show: !has_native_reveal,
            ..Default::default()
        };

        let launcher_entity = cx.entity();
        let launcher_window = window.window_handle();
        let on_created = self.callbacks.on_welcome_window_created.clone();
        let initial_snapshot = self.welcome_render_snapshot();
        let mut built_welcome = None;
        let Ok(welcome_handle) = cx.open_window(options, |wwin, cx| {
            if let Some(cb) = &on_created {
                (cb)(wwin);
            }
            let view = cx.new(|cx| {
                SlingWelcomeWindow::new(
                    launcher_entity,
                    launcher_window,
                    initial_snapshot,
                    wwin,
                    cx,
                )
            });
            built_welcome = Some(view.downgrade());
            cx.new(|cx| gpui_kit::base::Root::new(view, wwin, cx).bg(gpui_kit::transparent_black()))
        }) else {
            return;
        };

        if let Some(weak_view) = built_welcome {
            let any_handle: AnyWindowHandle = welcome_handle.into();
            self.welcome_window = Some((any_handle, weak_view));
        }

        // Hide the main Launcher so the Welcome Studio owns focus cleanly.
        self.hide_for_settings(cx);

        if let Some(reveal_cb) = &self.callbacks.on_welcome_window_reveal {
            let cb = Arc::clone(reveal_cb);
            let style = self.backdrop;
            let dark = self.dark_mode;
            cx.foreground_executor()
                .spawn(async move {
                    (cb)(style, dark, logical_w, logical_h);
                })
                .detach();
        }

        self.refresh_autostart_status_async(cx);

        cx.notify();
    }

    pub(super) fn refresh_autostart_status_async(&self, cx: &mut Context<Self>) {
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
    }

    pub(crate) fn close_welcome_silently(&mut self, cx: &mut Context<Self>) {
        if let Some((handle, weak)) = self.welcome_window.take() {
            if let Some(cb) = &self.callbacks.on_welcome_window_closed {
                (cb)();
            }
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, wwin, cx| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |w, cx| w.close_silently(wwin, cx));
                    } else {
                        wwin.remove_window();
                    }
                });
            })
            .detach();
        }
    }

    pub(crate) fn focus_welcome_window(&self, cx: &Context<Self>) {
        if let Some(cb) = &self.callbacks.on_welcome_window_focus {
            let cb = Arc::clone(cb);
            cx.foreground_executor()
                .spawn(async move { (cb)() })
                .detach();
        }
    }

    pub(crate) fn mark_onboarding_completed(&mut self, cx: &mut Context<Self>) {
        if self.engine.config().onboarding_completed {
            return;
        }
        self.persist_config_change(|cfg| cfg.onboarding_completed = true, cx);
    }

    pub(crate) fn clear_welcome_window_for_quit(&mut self) {
        self.welcome_window = None;
        if let Some(cb) = &self.callbacks.on_welcome_window_closed {
            (cb)();
        }
    }

    pub(super) fn schedule_welcome_backdrop_sync_from_launcher(
        &self,
        style: BackdropStyle,
        dark: bool,
        cx: &Context<Self>,
    ) {
        let Some(cb) = self.callbacks.on_welcome_window_backdrop.clone() else {
            return;
        };
        let gen_counter = Arc::clone(&self.welcome_backdrop_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    let _ = (cb)(style, dark);
                }
            })
            .detach();
    }

    pub(crate) fn schedule_welcome_backdrop_sync(
        &self,
        style: BackdropStyle,
        dark: bool,
        cx: &Context<SlingWelcomeWindow>,
    ) {
        let Some(cb) = self.callbacks.on_welcome_window_backdrop.clone() else {
            return;
        };
        let gen_counter = Arc::clone(&self.welcome_backdrop_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    let _ = (cb)(style, dark);
                }
            })
            .detach();
    }

    pub(crate) fn on_welcome_window_closed(
        &mut self,
        closing_handle: AnyWindowHandle,
        launcher_window: AnyWindowHandle,
        open_settings_after: bool,
        reveal_launcher_after: bool,
        cx: &mut Context<Self>,
    ) {
        let is_active_instance = self
            .welcome_window
            .as_ref()
            .is_some_and(|(h, _)| *h == closing_handle);
        if is_active_instance {
            self.welcome_window = None;
            if let Some(cb) = &self.callbacks.on_welcome_window_closed {
                (cb)();
            }
        }
        self.flush_dirty_config_async(cx);
        if !is_active_instance && !open_settings_after {
            return;
        }
        let reveal_cb = self.callbacks.on_reveal_launcher.clone();
        let launcher_entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let mut should_reveal = false;
            let _ = launcher_window.update(cx, |_, lwin, cx| {
                if let Some(entity) = launcher_entity.upgrade() {
                    entity.update(cx, |l, cx| {
                        if l.is_welcome_open() || l.is_settings_open() {
                            return;
                        }
                        if open_settings_after {
                            l.open_settings(lwin, cx);
                            return;
                        }
                        if reveal_launcher_after || !l.residency_mode.stays_resident() {
                            l.prepare_for_show(lwin, cx);
                            if !l.is_fullscreen {
                                let (w, h, _) = l.target_window_geometry(cx);
                                l.mark_window_size_synced(w, h);
                            }
                            should_reveal = true;
                        } else {
                            l.sync_window_size(lwin, cx);
                            l.reconcile_focus(lwin, cx);
                        }
                    });
                }
            });
            if should_reveal && let Some(cb) = reveal_cb {
                (cb)();
            }
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn welcome_render_snapshot(&self) -> WelcomeRenderSnapshot {
        let cfg = self.engine.config();
        let paths = self.engine.paths();
        let app_count = self
            .items
            .iter()
            .filter(|i| !i.hidden && i.source != SourceKind::Command)
            .count();
        WelcomeRenderSnapshot {
            storage_mode: paths.mode,
            portable_roots: cfg.portable_roots,
            indexed_app_count: app_count,
            is_scanning: self.is_scanning,
            autostart_on: self.autostart_enabled,
            dark_mode: self.dark_mode,
            ui_scale_percent: self.ui_scale_percent,
            font_size_px: self.font_size_px,
            backdrop: self.backdrop,
            window_opacity_percent: self.window_opacity_percent,
            residency_mode: self.residency_mode,
            layout_mode: self.layout_mode,
            deduplication_policy: self.deduplication_policy,
            language_pref: self.language_pref,
            lang: self.lang,
            current_hotkey: self.current_hotkey.clone(),
            status_toast: self.status_toast.clone(),
        }
    }
}

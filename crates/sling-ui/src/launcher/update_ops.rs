use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Context;
use sling_core::{
    GITHUB_RELEASES_PAGE_URL, LaunchSpec, SemVer, UiLanguage, UpdateCheckError, UpdateCheckOutcome,
    UpdateProxyMode, UpdateTransferError, current_unix_epoch_secs, is_trusted_release_url,
    is_update_check_due, log_warn,
};
use sling_engine::check_github_latest_release_with_options;

use super::SlingLauncher;
use super::update_state::{
    ActiveUpdateCheck, UpdateCheckStatus, UpdateInstallState, format_update_error,
    is_version_skipped,
};
use crate::i18n::strings;

/// Minimum cooldown (12 hours) between failed passive update check attempts during long tray uptime.
const PASSIVE_RETRY_BACKOFF_SECS: i64 = 12 * 60 * 60;

/// Heartbeat period for live elapsed/route feedback while checking for updates.
const CHECK_HEARTBEAT_MS: u64 = 500;

impl SlingLauncher {
    pub(super) fn cancel_active_update_check_handle(&mut self) {
        if let Some(active) = self.active_update_check.take() {
            active.cancel();
        }
    }

    /// Returns `true` when an unskipped newer version is known (drives the subtle dot on Settings → About).
    pub fn has_pending_update_badge(&self) -> bool {
        let cfg = self.engine.config();
        self.update_state.resolved_available(&cfg.update).is_some()
    }

    /// Quietly runs a low-frequency (7-day) update check when Settings / About opens.
    /// Never runs a resident background service, never pops dialogs, backs off 12h after an
    /// offline failure, and resumes checking after 7 days in long-running tray sessions.
    pub fn maybe_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        // If an unskipped newer version is already cached on disk, probe staged status (and in
        // Portable mode, auto-download in background if not yet staged).
        let cfg = self.engine.config();
        if let Some(cached) = self.update_state.resolved_available(&cfg.update) {
            self.reconcile_staged_or_auto_download(cached, true, cx);
        }

        if self.update_state.in_flight || self.callbacks.update_http_client.is_none() {
            return;
        }
        let now = current_unix_epoch_secs();
        if let Some(last_attempt) = self.update_state.last_passive_attempt_epoch
            && now >= last_attempt
            && now.saturating_sub(last_attempt) < PASSIVE_RETRY_BACKOFF_SECS
        {
            return;
        }
        if !is_update_check_due(now, &cfg.update) {
            return;
        }
        self.update_state.last_passive_attempt_epoch = Some(now);
        self.spawn_update_check(false, UpdateProxyMode::Auto, cx);
    }

    /// Runs an explicit user-initiated GitHub Releases check from Settings → About.
    /// If a passive check is already in flight, promotes it to manual so the user immediately
    /// sees its real elapsed time, route, and completion feedback without issuing a duplicate request.
    pub fn check_for_updates_manual(&mut self, cx: &mut Context<Self>) {
        self.check_for_updates_with_mode(UpdateProxyMode::Auto, cx);
    }

    /// Retries GitHub Releases check bypassing Windows system and environment proxies.
    pub fn retry_update_check_direct(&mut self, cx: &mut Context<Self>) {
        if self.update_state.in_flight {
            self.cancel_update_check_inner(false, cx);
        }
        self.check_for_updates_with_mode(UpdateProxyMode::Direct, cx);
    }

    /// Cancels an active update check immediately on the UI thread and signals the worker.
    pub fn cancel_update_check(&mut self, cx: &mut Context<Self>) {
        self.cancel_update_check_inner(true, cx);
    }

    fn cancel_update_check_inner(&mut self, show_toast: bool, cx: &mut Context<Self>) {
        self.cancel_active_update_check_handle();
        if !self.update_state.in_flight
            && !matches!(self.update_state.status, UpdateCheckStatus::Checking { .. })
        {
            return;
        }
        self.update_state.check_gen = self.update_state.check_gen.wrapping_add(1);
        self.update_state.in_flight = false;
        self.update_state.in_flight_manual = false;
        self.update_state.status = UpdateCheckStatus::Idle;
        if show_toast {
            self.status_toast =
                Some((strings(self.lang).toast_update_check_cancelled.into(), true));
        }
        cx.notify();
    }

    fn check_for_updates_with_mode(&mut self, proxy_mode: UpdateProxyMode, cx: &mut Context<Self>) {
        if self.callbacks.update_http_client.is_none() {
            self.status_toast = Some((strings(self.lang).toast_ai_no_http.into(), false));
            cx.notify();
            return;
        }
        if self.update_state.in_flight {
            if !self.update_state.in_flight_manual {
                self.update_state.in_flight_manual = true;
                let (elapsed_secs, route) = self
                    .active_update_check
                    .as_ref()
                    .map_or((0, None), ActiveUpdateCheck::snapshot);
                self.update_state.status = UpdateCheckStatus::Checking {
                    elapsed_secs,
                    route,
                };
                cx.notify();
            }
            return;
        }
        self.update_state.last_passive_attempt_epoch = Some(current_unix_epoch_secs());
        self.update_state.status = UpdateCheckStatus::Checking {
            elapsed_secs: 0,
            route: None,
        };
        cx.notify();
        self.spawn_update_check(true, proxy_mode, cx);
    }

    fn spawn_update_check(
        &mut self,
        manual: bool,
        proxy_mode: UpdateProxyMode,
        cx: &mut Context<Self>,
    ) {
        let Some(http) = self.callbacks.update_http_client.as_ref().map(Arc::clone) else {
            return;
        };
        self.cancel_active_update_check_handle();
        let active = ActiveUpdateCheck::new();
        let cancel = Arc::clone(&active.cancel);
        let route_for_bg = Arc::clone(&active.route);
        let route_for_tick = Arc::clone(&active.route);
        let started_at = active.started_at;
        self.active_update_check = Some(active);

        self.update_state.check_gen = self.update_state.check_gen.wrapping_add(1);
        let my_gen = self.update_state.check_gen;
        self.update_state.in_flight = true;
        self.update_state.in_flight_manual = manual;
        let current_version = env!("CARGO_PKG_VERSION");

        // Lightweight 2 Hz elapsed/route heartbeat active ONLY while the check is in flight.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(CHECK_HEARTBEAT_MS))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.update_state.check_gen != my_gen || !view.update_state.in_flight {
                            return false;
                        }
                        if view.update_state.in_flight_manual {
                            let elapsed_secs = started_at.elapsed().as_secs();
                            let route = route_for_tick.lock().ok().and_then(|g| g.clone());
                            let next = UpdateCheckStatus::Checking {
                                elapsed_secs,
                                route,
                            };
                            if view.update_state.status != next {
                                view.update_state.status = next;
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let route = http.inspect_proxy_route(true, proxy_mode);
                    if let Ok(mut guard) = route_for_bg.lock() {
                        *guard = Some(route);
                    }
                    check_github_latest_release_with_options(
                        http.as_ref(),
                        current_version,
                        proxy_mode,
                        Some(&cancel),
                    )
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.update_state.check_gen != my_gen {
                    return;
                }
                let manual = view.update_state.in_flight_manual;
                view.update_state.in_flight = false;
                view.update_state.in_flight_manual = false;
                view.active_update_check = None;
                let now = current_unix_epoch_secs();
                match result {
                    Ok(UpdateCheckOutcome::UpdateAvailable(info)) => {
                        let seen_ver = info.version.clone();
                        let seen_url = info.release_url.clone();
                        let seen_date = info.published_date.clone();
                        let skipped_same =
                            is_version_skipped(&seen_ver, &view.engine.config().update);

                        view.persist_config_change(
                            |cfg| {
                                cfg.update.last_checked_epoch_secs = now;
                                cfg.update.last_seen_version = Some(seen_ver);
                                cfg.update.last_seen_release_url = Some(seen_url);
                                cfg.update.last_seen_published_date = seen_date;
                            },
                            cx,
                        );

                        if manual || !skipped_same {
                            let ver_label = info.version.clone();
                            let info_for_stage = info.clone();
                            view.update_state.status = UpdateCheckStatus::Available(info);
                            view.reconcile_staged_or_auto_download(
                                info_for_stage,
                                !skipped_same,
                                cx,
                            );
                            if manual {
                                let msg = match view.lang {
                                    UiLanguage::ZhCn => format!("发现新版本 v{ver_label}"),
                                    UiLanguage::EnUs => {
                                        format!("New version v{ver_label} available")
                                    }
                                };
                                view.status_toast = Some((msg.into(), true));
                            }
                        } else {
                            view.update_state.status = UpdateCheckStatus::Idle;
                        }
                        cx.notify();
                    }
                    Ok(UpdateCheckOutcome::UpToDate { latest_version }) => {
                        view.persist_config_change(
                            |cfg| {
                                cfg.update.last_checked_epoch_secs = now;
                                cfg.update.last_seen_version = None;
                                cfg.update.last_seen_release_url = None;
                                cfg.update.last_seen_published_date = None;
                                cfg.update.skipped_version = None;
                            },
                            cx,
                        );
                        view.cancel_active_download_tracker();
                        view.update_state.reconcile_gen =
                            view.update_state.reconcile_gen.wrapping_add(1);
                        view.update_state.install_state = UpdateInstallState::Idle;
                        if manual {
                            view.update_state.status =
                                UpdateCheckStatus::UpToDate { latest_version };
                            view.status_toast =
                                Some((strings(view.lang).toast_update_up_to_date.into(), true));
                        } else {
                            view.update_state.status = UpdateCheckStatus::Idle;
                        }
                        cx.notify();
                    }
                    Ok(UpdateCheckOutcome::NoReleasePublished) => {
                        view.persist_config_change(
                            |cfg| {
                                cfg.update.last_checked_epoch_secs = now;
                                cfg.update.last_seen_version = None;
                                cfg.update.last_seen_release_url = None;
                                cfg.update.last_seen_published_date = None;
                                cfg.update.skipped_version = None;
                            },
                            cx,
                        );
                        view.cancel_active_download_tracker();
                        view.update_state.reconcile_gen =
                            view.update_state.reconcile_gen.wrapping_add(1);
                        view.update_state.install_state = UpdateInstallState::Idle;
                        if manual {
                            view.update_state.status = UpdateCheckStatus::NoReleasePublished;
                            view.status_toast =
                                Some((strings(view.lang).about_update_no_release.into(), true));
                        } else {
                            view.update_state.status = UpdateCheckStatus::Idle;
                        }
                        cx.notify();
                    }
                    Err(UpdateCheckError::Transfer(UpdateTransferError::Cancelled)) => {
                        view.update_state.status = UpdateCheckStatus::Idle;
                        cx.notify();
                    }
                    Err(err) => {
                        if manual {
                            let msg = format_update_error(&err, view.lang);
                            view.update_state.status = UpdateCheckStatus::Error(err);
                            view.status_toast = Some((msg.into(), false));
                            cx.notify();
                        } else {
                            log_warn(&format!("passive GitHub update check skipped: {err:?}"));
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// Opens a validated GitHub Releases URL in the system default browser off the UI thread.
    pub fn open_release_url(&mut self, url: String, cx: &mut Context<Self>) {
        let safe_url = if is_trusted_release_url(&url) {
            url
        } else {
            GITHUB_RELEASES_PAGE_URL.to_string()
        };
        let executor = Arc::clone(&self.executor);
        cx.spawn(async move |this, cx| {
            let launch_url = safe_url.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    executor.launch(&LaunchSpec {
                        target_path: PathBuf::from(launch_url),
                        working_dir: None,
                        args: Vec::new(),
                        run_as_admin: false,
                    })
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let lang = view.lang;
                view.status_toast = Some(match res {
                    Ok(()) => {
                        if (view.always_on_top || view.is_fullscreen)
                            && view.native_dialog_count == 0
                        {
                            view.topmost_suspended_for_external = true;
                            view.schedule_always_on_top_sync(false, cx);
                        }
                        (strings(lang).toast_update_opened.into(), true)
                    }
                    Err(err) => (
                        match lang {
                            UiLanguage::ZhCn => format!("无法打开下载页面: {err}"),
                            UiLanguage::EnUs => format!("Failed to open releases page: {err}"),
                        }
                        .into(),
                        false,
                    ),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Dismisses passive notifications for `version` until a newer release is published.
    pub fn skip_available_update(&mut self, version: String, cx: &mut Context<Self>) {
        let normalized = SemVer::parse(&version)
            .map(|v| v.to_string())
            .unwrap_or(version);
        let skipped = normalized.clone();
        self.persist_config_change(
            |cfg| {
                cfg.update.skipped_version = Some(skipped);
            },
            cx,
        );
        self.cancel_active_download_tracker();
        self.update_state.reconcile_gen = self.update_state.reconcile_gen.wrapping_add(1);
        self.update_state.status = UpdateCheckStatus::Idle;
        self.update_state.install_state = UpdateInstallState::Idle;
        let msg = match self.lang {
            UiLanguage::ZhCn => format!("已忽略 v{normalized} 更新提示"),
            UiLanguage::EnUs => format!("Skipped update prompt for v{normalized}"),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }

    /// Toggles low-frequency (7-day) passive update checks in `config.toml`.
    pub fn toggle_auto_update_check(&mut self, cx: &mut Context<Self>) {
        let next = !self.engine.config().update.auto_check_enabled;
        self.persist_config_change(|cfg| cfg.update.auto_check_enabled = next, cx);
        let t = strings(self.lang);
        self.status_toast = Some((
            if next {
                t.toast_update_auto_on
            } else {
                t.toast_update_auto_off
            }
            .into(),
            true,
        ));
        cx.notify();
    }
}

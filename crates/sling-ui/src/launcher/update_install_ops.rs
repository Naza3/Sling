use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{ClipboardItem, Context};
use sling_core::{
    PackageManagerKind, ReleaseInfo, SpeedMeter, StorageMode, TransferProgressTracker, UiLanguage,
    UpdateDownloadProgress, UpdateProxyMode, UpdateTransferError, log_warn,
};

use super::update_state::is_version_skipped;
use super::{SlingLauncher, UpdateInstallState};
use crate::i18n::strings;
use crate::settings_window::format_transfer_error;

/// Bounded UI polling period (5 Hz max) reading the lock-free `TransferProgressTracker`.
const DOWNLOAD_HEARTBEAT_MS: u64 = 200;

impl SlingLauncher {
    pub(super) fn cancel_active_download_tracker(&mut self) {
        if let Some(tracker) = self.update_download_tracker.take() {
            tracker.cancel();
        }
    }

    /// Probes installer capability (`can_self_update`, `managed_by`) and checks for any
    /// already-staged binary on disk off the UI thread. When running in Portable mode with
    /// auto-check enabled, automatically starts background download + SHA-256 verification.
    pub(super) fn reconcile_staged_or_auto_download(
        &mut self,
        info: ReleaseInfo,
        allow_auto_download: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(installer) = self.callbacks.update_installer.as_ref().map(Arc::clone) else {
            return;
        };
        if matches!(
            &self.update_state.install_state,
            UpdateInstallState::Downloading { version, .. } if version == &info.version
        ) || matches!(
            &self.update_state.install_state,
            UpdateInstallState::ReadyToInstall(staged) if staged.version == info.version
        ) {
            return;
        }

        // If a newer release arrived while an older version was downloading, cancel and reset
        // the superseded download cleanly before advancing `reconcile_gen`.
        if matches!(
            self.update_state.install_state,
            UpdateInstallState::Downloading { .. }
        ) {
            self.cancel_active_download_tracker();
            self.update_state.install_state = UpdateInstallState::Idle;
        }

        self.update_state.reconcile_gen = self.update_state.reconcile_gen.wrapping_add(1);
        let probe_gen = self.update_state.reconcile_gen;
        let version = info.version.clone();
        let updates_dir = self.engine.paths().updates_dir();
        let portable_mode = self.engine.paths().mode == StorageMode::Portable;

        cx.spawn(async move |this, cx| {
            let probe = cx
                .background_executor()
                .spawn(async move {
                    let managed = installer.managed_by();
                    let can_update = installer.can_self_update();
                    let staged = if can_update {
                        installer.find_staged_update(&version, &updates_dir)
                    } else {
                        None
                    };
                    (managed, can_update, staged)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.update_state.reconcile_gen != probe_gen {
                    return;
                }
                let (managed, can_update, staged) = probe;
                view.update_state.managed_by = managed;
                view.update_state.self_update_capable = Some(can_update);

                let update_cfg = view.engine.config().update;
                let skipped = is_version_skipped(&info.version, &update_cfg);
                if allow_auto_download && skipped {
                    return;
                }

                if let Some(ready) = staged {
                    view.update_state.install_state = UpdateInstallState::ReadyToInstall(ready);
                    cx.notify();
                    return;
                }

                // In Portable mode, auto-download & verify in the background when enabled, then
                // surface a non-intrusive "Quit & Install" prompt (matching modern portable apps).
                let already_tried_auto =
                    view.update_state.auto_download_attempted_version.as_deref()
                        == Some(info.version.as_str());
                if allow_auto_download
                    && portable_mode
                    && update_cfg.auto_check_enabled
                    && can_update
                    && !skipped
                    && !already_tried_auto
                {
                    view.update_state.auto_download_attempted_version = Some(info.version.clone());
                    view.start_update_download(info.version, false, UpdateProxyMode::Auto, cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Explicitly downloads, SHA-256 verifies, and stages the matching release archive off the UI thread.
    pub fn download_and_stage_update(&mut self, version: String, cx: &mut Context<Self>) {
        self.start_update_download(version, true, UpdateProxyMode::Auto, cx);
    }

    /// Cancels any active/stalled download and immediately retries bypassing Windows/env proxies.
    pub fn retry_update_download_direct(&mut self, version: String, cx: &mut Context<Self>) {
        self.cancel_active_download_tracker();
        self.update_state.install_state = UpdateInstallState::Idle;
        self.start_update_download(version, true, UpdateProxyMode::Direct, cx);
    }

    /// Cancels an active download immediately on the UI thread and signals the WinHTTP worker.
    pub fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        self.cancel_active_download_tracker();
        if !matches!(
            self.update_state.install_state,
            UpdateInstallState::Downloading { .. }
        ) {
            return;
        }
        self.update_state.reconcile_gen = self.update_state.reconcile_gen.wrapping_add(1);
        self.update_state.install_state = UpdateInstallState::Idle;
        self.status_toast = Some((
            strings(self.lang).toast_update_download_cancelled.into(),
            true,
        ));
        cx.notify();
    }

    fn start_update_download(
        &mut self,
        version: String,
        manual: bool,
        proxy_mode: UpdateProxyMode,
        cx: &mut Context<Self>,
    ) {
        let Some(installer) = self.callbacks.update_installer.as_ref().map(Arc::clone) else {
            return;
        };
        if matches!(
            &self.update_state.install_state,
            UpdateInstallState::Downloading { version: active, .. } if active == &version
        ) {
            return;
        }
        // Clear `skipped_version` when the user explicitly requests downloading a skipped release
        // so reopening Settings never hides their active download or staged update.
        if manual && is_version_skipped(&version, &self.engine.config().update) {
            self.persist_config_change(|cfg| cfg.update.skipped_version = None, cx);
        }
        self.cancel_active_download_tracker();
        self.update_state.reconcile_gen = self.update_state.reconcile_gen.wrapping_add(1);
        let dl_gen = self.update_state.reconcile_gen;
        let portable_mode = self.engine.paths().mode == StorageMode::Portable;
        let updates_dir = self.engine.paths().updates_dir();
        let ver_for_bg = version.clone();

        let tracker = Arc::new(TransferProgressTracker::new(None));
        self.update_download_tracker = Some(Arc::clone(&tracker));

        let initial_progress = UpdateDownloadProgress::default();
        self.update_state.install_state = UpdateInstallState::Downloading {
            version: version.clone(),
            progress: initial_progress,
        };
        cx.notify();

        // Bounded 5 Hz UI heartbeat computing sliding-window speed & stall warnings even when
        // WinHTTP is blocked inside a synchronous socket read on a stalled proxy.
        let tick_tracker = Arc::clone(&tracker);
        let tick_version = version.clone();
        cx.spawn(async move |this, cx| {
            let mut meter = SpeedMeter::new();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(DOWNLOAD_HEARTBEAT_MS))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.update_state.reconcile_gen != dl_gen {
                            return false;
                        }
                        if !matches!(
                            &view.update_state.install_state,
                            UpdateInstallState::Downloading { .. }
                        ) {
                            return false;
                        }
                        let raw = tick_tracker.snapshot();
                        let next_progress = meter.observe(&raw);
                        let changed = match &view.update_state.install_state {
                            UpdateInstallState::Downloading { progress, .. } => {
                                progress != &next_progress
                            }
                            _ => true,
                        };
                        if changed {
                            view.update_state.install_state = UpdateInstallState::Downloading {
                                version: tick_version.clone(),
                                progress: next_progress,
                            };
                            cx.notify();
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
            let bg_tracker = Arc::clone(&tracker);
            let res = cx
                .background_executor()
                .spawn(async move {
                    installer.download_and_stage_with_progress(
                        &ver_for_bg,
                        portable_mode,
                        &updates_dir,
                        proxy_mode,
                        Some(bg_tracker.as_ref()),
                    )
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.update_state.reconcile_gen != dl_gen {
                    return;
                }
                view.update_download_tracker = None;
                let skipped = is_version_skipped(&version, &view.engine.config().update);
                if skipped && !manual {
                    view.update_state.install_state = UpdateInstallState::Idle;
                    cx.notify();
                    return;
                }
                match res {
                    Ok(staged) => {
                        let ready_ver = staged.version.clone();
                        view.update_state.install_state = UpdateInstallState::ReadyToInstall(staged);
                        if view.is_settings_open() || manual {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => {
                                    format!(
                                        "新版本 v{ready_ver} 已下载并校验完成，可点击「退出并安装」"
                                    )
                                }
                                UiLanguage::EnUs => {
                                    format!(
                                        "Version v{ready_ver} verified and ready — click Quit & Install"
                                    )
                                }
                            };
                            view.status_toast = Some((msg.into(), true));
                        }
                        cx.notify();
                    }
                    Err(UpdateTransferError::Cancelled) => {
                        view.update_state.install_state = UpdateInstallState::Idle;
                        cx.notify();
                    }
                    Err(err) => {
                        log_warn(&format!(
                            "failed to download/stage Sling update v{version}: {err:?}"
                        ));
                        let toast_msg = format_transfer_error(&err, view.lang);
                        view.update_state.install_state = UpdateInstallState::Failed {
                            version,
                            error: err,
                        };
                        if manual {
                            view.status_toast = Some((toast_msg.into(), false));
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Launches the staged `sling.exe --apply-update` helper and exits Sling immediately so
    /// the binary can be atomically swapped and relaunched without touching `data/`.
    pub fn apply_staged_update_and_quit(&mut self, cx: &mut Context<Self>) {
        let UpdateInstallState::ReadyToInstall(staged) = self.update_state.install_state.clone()
        else {
            return;
        };
        let Some(installer) = self.callbacks.update_installer.as_ref().map(Arc::clone) else {
            return;
        };
        if self.update_state.applying_update {
            return;
        }
        self.update_state.applying_update = true;
        self.config_dirty = false;
        let failed_ver = staged.version.clone();
        let engine = Arc::clone(&self.engine);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _ = engine.flush_config();
                    engine.checkpoint_wal();
                    installer.launch_apply_on_exit(&staged)
                })
                .await;

            let _ = this.update(cx, |view, cx| match res {
                Ok(()) => {
                    if let Some(hook) = view.callbacks.on_quit_for_update.as_ref() {
                        (hook)();
                    } else {
                        cx.quit();
                    }
                }
                Err(err) => {
                    view.update_state.applying_update = false;
                    // Transition out of `ReadyToInstall` so the user gets "Retry Download" instead of
                    // being trapped on a broken "Quit & Install" button / phantom footer pill.
                    view.update_state.install_state = UpdateInstallState::Failed {
                        version: failed_ver,
                        error: UpdateTransferError::InstallLaunchFailed(err.to_string()),
                    };
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("启动更新安装失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to start update installer: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Copies the Scoop or WinGet upgrade command to the clipboard for package-manager installs.
    pub fn copy_package_manager_upgrade_cmd(
        &mut self,
        pm: PackageManagerKind,
        cx: &mut Context<Self>,
    ) {
        let cmd = pm.upgrade_command();
        cx.write_to_clipboard(ClipboardItem::new_string(cmd.to_string()));
        let msg = match self.lang {
            UiLanguage::ZhCn => format!("已复制升级命令：{cmd}"),
            UiLanguage::EnUs => format!("Copied upgrade command: {cmd}"),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }
}

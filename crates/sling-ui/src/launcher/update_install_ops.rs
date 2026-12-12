use std::sync::Arc;

use gpui_kit::{ClipboardItem, Context};
use sling_core::{PackageManagerKind, ReleaseInfo, StorageMode, UiLanguage, log_warn};

use super::update_ops::is_version_skipped;
use super::{SlingLauncher, UpdateInstallState};
use crate::i18n::strings;

impl SlingLauncher {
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
            UpdateInstallState::Downloading { version } if version == &info.version
        ) || matches!(
            &self.update_state.install_state,
            UpdateInstallState::ReadyToInstall(staged) if staged.version == info.version
        ) {
            return;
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
                    view.start_update_download(info.version, false, cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Explicitly downloads, SHA-256 verifies, and stages the matching release archive off the UI thread.
    pub fn download_and_stage_update(&mut self, version: String, cx: &mut Context<Self>) {
        self.start_update_download(version, true, cx);
    }

    fn start_update_download(&mut self, version: String, manual: bool, cx: &mut Context<Self>) {
        let Some(installer) = self.callbacks.update_installer.as_ref().map(Arc::clone) else {
            return;
        };
        if matches!(
            &self.update_state.install_state,
            UpdateInstallState::Downloading { .. }
        ) {
            return;
        }
        self.update_state.reconcile_gen = self.update_state.reconcile_gen.wrapping_add(1);
        let dl_gen = self.update_state.reconcile_gen;
        let portable_mode = self.engine.paths().mode == StorageMode::Portable;
        let updates_dir = self.engine.paths().updates_dir();
        let ver_for_bg = version.clone();

        self.update_state.install_state = UpdateInstallState::Downloading {
            version: version.clone(),
        };
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    installer.download_and_stage(&ver_for_bg, portable_mode, &updates_dir)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.update_state.reconcile_gen != dl_gen {
                    return;
                }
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
                        if view.settings_modal.is_some() || manual {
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
                    Err(err) => {
                        log_warn(&format!(
                            "failed to download/stage Sling update v{version}: {err}"
                        ));
                        view.update_state.install_state = UpdateInstallState::Failed { version };
                        if manual {
                            view.status_toast = Some((
                                strings(view.lang).toast_update_download_failed.into(),
                                false,
                            ));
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

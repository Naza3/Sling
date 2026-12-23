use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{StorageMode, TransferHealth, UiLanguage, UpdateConfig};

use super::{
    SlingSettingsWindow,
    about::diag_action_btn,
    update_progress::{format_download_telemetry, format_transfer_error, hairline_progress_bar},
};
use crate::{
    i18n::strings,
    launcher::{UpdateInstallState, UpdateUiState},
    theme::{Palette, s},
    widgets::flag_chip,
};

pub(super) fn render_update_banner_if_available(
    storage_mode: StorageMode,
    update_cfg: &UpdateConfig,
    update_state: &UpdateUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> Option<impl IntoElement + use<>> {
    let info = update_state.resolved_available(update_cfg)?;
    let t = strings(lang);
    let dl_url = info.release_url;
    let ver_str = info.version;
    let skip_ver = ver_str.clone();
    let stage_ver = ver_str.clone();
    let direct_ver = ver_str.clone();

    let is_ready = matches!(
        &update_state.install_state,
        UpdateInstallState::ReadyToInstall(staged) if staged.version == ver_str
    );
    let active_progress = match &update_state.install_state {
        UpdateInstallState::Downloading { version, progress } if version == &ver_str => {
            Some(progress)
        }
        _ => None,
    };
    let failed_error = match &update_state.install_state {
        UpdateInstallState::Failed { version, error } if version == &ver_str => Some(error),
        _ => None,
    };
    let is_downloading = active_progress.is_some();
    let is_failed = failed_error.is_some();
    let is_stalled =
        active_progress.is_some_and(|prog| matches!(prog.health, TransferHealth::Stalled { .. }));
    let is_slow = active_progress.is_some_and(|prog| matches!(prog.health, TransferHealth::Slow));
    let managed_pm = update_state.managed_by;
    let can_stage = update_state.self_update_capable == Some(true) && managed_pm.is_none();

    let headline = match (lang, is_ready, is_downloading, is_stalled) {
        (UiLanguage::ZhCn, true, _, _) => format!("新版本 v{ver_str} 已下载就绪"),
        (UiLanguage::EnUs, true, _, _) => format!("Version v{ver_str} ready to install"),
        (UiLanguage::ZhCn, false, true, true) => format!("下载 v{ver_str} 已停滞"),
        (UiLanguage::EnUs, false, true, true) => format!("Download of v{ver_str} stalled"),
        (UiLanguage::ZhCn, false, true, false) => format!("正在准备 v{ver_str}"),
        (UiLanguage::EnUs, false, true, false) => format!("Preparing v{ver_str}"),
        (UiLanguage::ZhCn, false, false, _) => format!("发现新版本 v{ver_str}"),
        (UiLanguage::EnUs, false, false, _) => format!("New version v{ver_str} available"),
    };

    let banner_bg = if is_stalled {
        p.warning_bg
    } else {
        p.accent_soft
    };
    let banner_border = if is_stalled {
        p.warning_border
    } else {
        p.accent_border
    };
    let headline_color = if is_stalled { p.warning } else { p.accent_text };

    let mut title_row = h_flex()
        .flex_wrap()
        .items_center()
        .gap(s(6.0))
        .child(
            Icon::new(IconName::Sparkles)
                .size(s(12.5))
                .text_color(headline_color),
        )
        .child(
            div()
                .text_size(s(11.5))
                .font_semibold()
                .text_color(headline_color)
                .child(headline),
        );
    if is_ready {
        title_row = title_row.child(flag_chip("SHA-256", p));
    }
    if let Some(route) = active_progress.and_then(|prog| prog.route.as_ref()) {
        title_row = title_row.child(flag_chip(route.format_label(lang), p));
    }
    if let Some(date) = info.published_date.as_deref() {
        title_row = title_row.child(flag_chip(date, p));
    }

    let progress_block = active_progress.map(|prog| {
        let (telemetry, hint) = format_download_telemetry(prog, lang);
        let meta_color = if is_stalled {
            p.warning
        } else {
            p.text_secondary
        };
        v_flex()
            .gap(s(4.5))
            .child(hairline_progress_bar(
                "settings-update-progress-bar",
                prog.percent,
                is_stalled,
                p,
            ))
            .child(
                div()
                    .id("settings-update-progress-meta")
                    .test_support()
                    .text_size(s(10.5))
                    .line_height(s(14.5))
                    .text_color(meta_color)
                    .child(telemetry),
            )
            .when_some(hint, |col, msg| {
                col.child(
                    div()
                        .id("settings-update-stall-hint")
                        .test_support()
                        .text_size(s(10.0))
                        .line_height(s(14.0))
                        .text_color(if is_stalled || is_slow {
                            p.warning
                        } else {
                            p.text_muted
                        })
                        .child(msg),
                )
            })
    });

    let detail_hint = if is_downloading {
        None
    } else if is_ready {
        Some(t.about_update_ready_hint.to_string())
    } else if let Some(err) = failed_error {
        Some(format_transfer_error(err, lang))
    } else if let Some(pm) = managed_pm {
        Some(match lang {
            UiLanguage::ZhCn => format!(
                "当前由 {} 托管，推荐使用 `{}` 升级以保持清单同步",
                pm.display_name(),
                pm.upgrade_command()
            ),
            UiLanguage::EnUs => format!(
                "Managed by {} — run `{}` to upgrade cleanly",
                pm.display_name(),
                pm.upgrade_command()
            ),
        })
    } else {
        Some(match storage_mode {
            StorageMode::Portable => t.about_update_hint_portable.to_string(),
            StorageMode::Standard => t.about_update_hint_standard.to_string(),
        })
    };

    let show_direct_retry = (is_stalled
        && active_progress
            .and_then(|prog| prog.route.as_ref())
            .is_some_and(sling_core::NetworkRouteInfo::uses_proxy))
        || failed_error.is_some_and(|err| err.can_retry_direct());

    let mut actions = h_flex().flex_wrap().gap(s(6.0));
    if is_ready {
        actions = actions.child(diag_action_btn(
            "settings-update-install",
            IconName::Power,
            t.about_update_install_btn,
            true,
            p,
            cx.listener(|this, _, _, cx| {
                this.apply_staged_update_and_quit(cx);
            }),
        ));
    } else if let Some(pm) = managed_pm {
        let copy_label = match lang {
            UiLanguage::ZhCn => match pm {
                sling_core::PackageManagerKind::Scoop => "复制 Scoop 升级命令",
                sling_core::PackageManagerKind::WinGet => "复制 WinGet 升级命令",
            },
            UiLanguage::EnUs => match pm {
                sling_core::PackageManagerKind::Scoop => "Copy Scoop Upgrade",
                sling_core::PackageManagerKind::WinGet => "Copy WinGet Upgrade",
            },
        };
        actions = actions.child(diag_action_btn(
            "settings-update-copy-cmd",
            IconName::Copy,
            copy_label,
            true,
            p,
            cx.listener(move |this, _, _, cx| {
                this.copy_package_manager_upgrade_cmd(pm, cx);
            }),
        ));
    } else if is_downloading {
        if show_direct_retry {
            let v = direct_ver.clone();
            actions = actions.child(diag_action_btn(
                "settings-update-retry-direct",
                IconName::Zap,
                t.about_update_retry_direct_btn,
                true,
                p,
                cx.listener(move |this, _, _, cx| {
                    this.retry_update_download_direct(v.clone(), cx);
                }),
            ));
        }
        actions = actions.child(diag_action_btn(
            "settings-update-cancel",
            IconName::X,
            t.about_update_cancel_btn,
            false,
            p,
            cx.listener(|this, _, _, cx| {
                this.cancel_update_download(cx);
            }),
        ));
    } else if can_stage {
        actions = actions.child(diag_action_btn(
            "settings-update-stage",
            IconName::Rocket,
            if is_failed {
                t.about_update_retry_btn
            } else {
                t.about_update_stage_btn
            },
            !show_direct_retry,
            p,
            cx.listener(move |this, _, _, cx| {
                this.download_and_stage_update(stage_ver.clone(), cx);
            }),
        ));
        if show_direct_retry {
            actions = actions.child(diag_action_btn(
                "settings-update-retry-direct",
                IconName::Zap,
                t.about_update_retry_direct_btn,
                true,
                p,
                cx.listener(move |this, _, _, cx| {
                    this.retry_update_download_direct(direct_ver.clone(), cx);
                }),
            ));
        }
    }

    let release_btn_primary =
        !is_ready && managed_pm.is_none() && (!can_stage || (is_downloading && !show_direct_retry));
    actions = actions
        .child(diag_action_btn(
            "settings-update-download",
            IconName::Globe,
            t.about_update_download_btn,
            release_btn_primary,
            p,
            cx.listener(move |this, _, _, cx| {
                this.open_release_url(dl_url.clone(), cx);
            }),
        ))
        .child(diag_action_btn(
            "settings-update-skip",
            IconName::X,
            t.about_update_skip_btn,
            false,
            p,
            cx.listener(move |this, _, _, cx| {
                this.skip_available_update(skip_ver.clone(), cx);
            }),
        ));

    Some(
        v_flex()
            .id("settings-update-banner")
            .test_support()
            .gap(s(6.5))
            .p(s(12.0))
            .rounded(s(10.0))
            .bg(banner_bg)
            .border_1()
            .border_color(banner_border)
            .child(title_row)
            .when_some(progress_block, |col, block| col.child(block))
            .when_some(detail_hint, |col, hint| {
                col.child(
                    div()
                        .text_size(s(10.5))
                        .line_height(s(15.0))
                        .text_color(if is_failed {
                            p.danger
                        } else {
                            p.text_secondary
                        })
                        .child(hint),
                )
            })
            .child(actions),
    )
}

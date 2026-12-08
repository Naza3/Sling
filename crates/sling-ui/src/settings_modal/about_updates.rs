use std::time::{Duration, UNIX_EPOCH};

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
};
use sling_core::{
    GITHUB_RELEASES_PAGE_URL, StorageMode, UiLanguage, UpdateConfig, format_utc_timestamp,
};

use super::about::diag_action_btn;
use crate::{
    i18n::strings,
    launcher::{
        SlingLauncher, UpdateCheckStatus, UpdateInstallState, UpdateUiState, format_update_error,
    },
    theme::{Palette, s},
    widgets::flag_chip,
};

/// Renders the highlighted "New version available / Ready to install" banner right under the
/// About header when an unskipped update (or explicit manual check result) is available.
pub(super) fn render_update_banner_if_available(
    storage_mode: StorageMode,
    update_cfg: &UpdateConfig,
    update_state: &UpdateUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> Option<impl IntoElement + use<>> {
    let info = update_state.resolved_available(update_cfg)?;
    let t = strings(lang);
    let dl_url = info.release_url;
    let ver_str = info.version;
    let skip_ver = ver_str.clone();
    let stage_ver = ver_str.clone();

    let is_ready = matches!(
        &update_state.install_state,
        UpdateInstallState::ReadyToInstall(staged) if staged.version == ver_str
    );
    let is_downloading = matches!(
        &update_state.install_state,
        UpdateInstallState::Downloading { version } if version == &ver_str
    );
    let is_failed = matches!(
        &update_state.install_state,
        UpdateInstallState::Failed { version } if version == &ver_str
    );
    let managed_pm = update_state.managed_by;
    let can_stage = update_state.self_update_capable == Some(true) && managed_pm.is_none();

    let headline = match (lang, is_ready) {
        (UiLanguage::ZhCn, true) => format!("新版本 v{ver_str} 已下载就绪"),
        (UiLanguage::EnUs, true) => format!("Version v{ver_str} ready to install"),
        (UiLanguage::ZhCn, false) => format!("发现新版本 v{ver_str}"),
        (UiLanguage::EnUs, false) => format!("New version v{ver_str} available"),
    };

    let detail_hint = if is_ready {
        t.about_update_ready_hint.to_string()
    } else if is_downloading {
        t.about_update_downloading.to_string()
    } else if is_failed {
        t.about_update_download_failed.to_string()
    } else if let Some(pm) = managed_pm {
        match lang {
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
        }
    } else {
        match storage_mode {
            StorageMode::Portable => t.about_update_hint_portable.to_string(),
            StorageMode::Standard => t.about_update_hint_standard.to_string(),
        }
    };

    let mut title_row = h_flex()
        .flex_wrap()
        .items_center()
        .gap(s(6.0))
        .child(
            Icon::new(IconName::Sparkles)
                .size(s(12.5))
                .text_color(p.accent_text),
        )
        .child(
            div()
                .text_size(s(11.5))
                .font_semibold()
                .text_color(p.accent_text)
                .child(headline),
        );
    if is_ready {
        title_row = title_row.child(flag_chip("SHA-256", p));
    }
    if let Some(date) = info.published_date.as_deref() {
        title_row = title_row.child(flag_chip(date, p));
    }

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
    } else if can_stage && !is_downloading {
        actions = actions.child(diag_action_btn(
            "settings-update-stage",
            IconName::Rocket,
            if is_failed {
                t.about_update_retry_btn
            } else {
                t.about_update_stage_btn
            },
            true,
            p,
            cx.listener(move |this, _, _, cx| {
                this.download_and_stage_update(stage_ver.clone(), cx);
            }),
        ));
    }

    let release_btn_primary = !is_ready && managed_pm.is_none() && (!can_stage || is_downloading);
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
            .gap(s(6.0))
            .p(s(9.0))
            .rounded(s(8.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .child(title_row)
            .child(
                div()
                    .text_size(s(10.0))
                    .line_height(s(14.5))
                    .text_color(if is_failed {
                        p.danger
                    } else {
                        p.text_secondary
                    })
                    .child(detail_hint),
            )
            .child(actions),
    )
}

/// Renders the compact, non-intrusive Updates control card below the primary diagnostics row.
pub(super) fn render_updates_card(
    update_cfg: &UpdateConfig,
    update_state: &UpdateUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let is_checking = matches!(update_state.status, UpdateCheckStatus::Checking);
    let auto_on = update_cfg.auto_check_enabled;
    let hover_bg = p.pill_hover_bg;

    let (status_text, status_color) = match &update_state.status {
        UpdateCheckStatus::Checking => (t.about_update_checking.to_string(), p.accent_text),
        UpdateCheckStatus::UpToDate { latest_version } => (
            match lang {
                UiLanguage::ZhCn => format!("当前已是最新版本（v{latest_version}）"),
                UiLanguage::EnUs => format!("Up to date (v{latest_version})"),
            },
            p.success,
        ),
        UpdateCheckStatus::NoReleasePublished => {
            (t.about_update_no_release.to_string(), p.text_muted)
        }
        UpdateCheckStatus::Error(err) => (format_update_error(err, lang), p.danger),
        UpdateCheckStatus::Available(info) => (
            match lang {
                UiLanguage::ZhCn => format!("检测到新版本 v{}（上方可下载或安装）", info.version),
                UiLanguage::EnUs => {
                    format!("Version v{} available (see banner above)", info.version)
                }
            },
            p.accent_text,
        ),
        UpdateCheckStatus::Idle => (format_last_checked(update_cfg, lang), p.text_muted),
    };

    v_flex()
        .id("settings-update-card")
        .test_support()
        .gap(s(6.0))
        .p(s(9.0))
        .rounded(s(8.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .child(
            h_flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(s(11.0))
                        .font_semibold()
                        .text_color(p.text_secondary)
                        .child(t.about_update_heading),
                )
                .child(
                    div()
                        .id("settings-update-auto-toggle")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(8.0))
                        .py(s(2.5))
                        .rounded(s(6.0))
                        .cursor_pointer()
                        .border_1()
                        .text_size(s(10.0))
                        .bg(if auto_on { p.accent_soft } else { p.card_bg })
                        .border_color(if auto_on {
                            p.accent_border
                        } else {
                            p.card_border
                        })
                        .text_color(if auto_on { p.accent_text } else { p.text_muted })
                        .hover(move |st| st.bg(if auto_on { p.accent_soft } else { hover_bg }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_auto_update_check(cx);
                        }))
                        .child(if auto_on {
                            t.about_update_auto_on
                        } else {
                            t.about_update_auto_off
                        }),
                ),
        )
        .child(
            h_flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(s(6.0))
                .child(
                    div()
                        .id("settings-update-status")
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .text_size(s(10.0))
                        .line_height(s(14.0))
                        .text_color(status_color)
                        .child(status_text),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .flex_wrap()
                        .gap(s(6.0))
                        .child(diag_action_btn(
                            "settings-update-check-now",
                            IconName::Zap,
                            if is_checking {
                                t.about_update_checking
                            } else {
                                t.about_update_check_btn
                            },
                            false,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.check_for_updates_manual(cx);
                            }),
                        ))
                        .child(diag_action_btn(
                            "settings-update-open-releases",
                            IconName::Globe,
                            t.about_update_open_releases,
                            false,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.open_release_url(GITHUB_RELEASES_PAGE_URL.to_string(), cx);
                            }),
                        )),
                ),
        )
}

fn format_last_checked(cfg: &UpdateConfig, lang: UiLanguage) -> String {
    if cfg.last_checked_epoch_secs <= 0 {
        return strings(lang).about_update_never.to_string();
    }
    let Some(checked_time) =
        UNIX_EPOCH.checked_add(Duration::from_secs(cfg.last_checked_epoch_secs as u64))
    else {
        return strings(lang).about_update_never.to_string();
    };
    let ts = format_utc_timestamp(checked_time);
    let date = ts.split('T').next().unwrap_or(&ts);
    match lang {
        UiLanguage::ZhCn => format!("上次检查：{date}（UTC）· 无后台常驻更新服务"),
        UiLanguage::EnUs => format!("Last checked: {date} UTC · No background updater service"),
    }
}

use std::time::{Duration, UNIX_EPOCH};

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{
    CHECK_SLOW_WARN_SECS, GITHUB_RELEASES_PAGE_URL, UiLanguage, UpdateConfig, format_utc_timestamp,
};

use super::{
    SlingSettingsWindow,
    about::diag_action_btn,
    update_progress::{format_checking_status, mini_progress_ring},
};
use crate::{
    i18n::strings,
    launcher::{UpdateCheckStatus, UpdateUiState, format_update_error},
    theme::{Palette, s},
};

pub(super) fn render_updates_card(
    update_cfg: &UpdateConfig,
    update_state: &UpdateUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let checking_info = match &update_state.status {
        UpdateCheckStatus::Checking {
            elapsed_secs,
            route,
        } => Some((*elapsed_secs, route.as_ref())),
        _ => None,
    };
    let is_checking = checking_info.is_some();
    let is_check_slow = checking_info.is_some_and(|(secs, _)| secs >= CHECK_SLOW_WARN_SECS);
    let can_direct_check_retry = match &update_state.status {
        UpdateCheckStatus::Checking {
            elapsed_secs,
            route,
        } => {
            *elapsed_secs >= CHECK_SLOW_WARN_SECS
                && route
                    .as_ref()
                    .is_some_and(sling_core::NetworkRouteInfo::uses_proxy)
        }
        UpdateCheckStatus::Error(err) => err.can_retry_direct(),
        _ => false,
    };
    let auto_on = update_cfg.auto_check_enabled;
    let hover_bg = p.pill_hover_bg;

    let (status_text, status_color) = match &update_state.status {
        UpdateCheckStatus::Checking {
            elapsed_secs,
            route,
        } => (
            format_checking_status(*elapsed_secs, route.as_ref(), lang),
            if *elapsed_secs >= CHECK_SLOW_WARN_SECS {
                p.warning
            } else {
                p.accent_text
            },
        ),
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

    let mut card_actions = h_flex().w_full().flex_wrap().gap(s(6.0));
    if is_checking {
        card_actions = card_actions.child(diag_action_btn(
            "settings-update-check-cancel",
            IconName::X,
            t.about_update_cancel_btn,
            false,
            p,
            cx.listener(|this, _, _, cx| {
                this.cancel_update_check(cx);
            }),
        ));
    } else {
        card_actions = card_actions.child(diag_action_btn(
            "settings-update-check-now",
            IconName::Zap,
            t.about_update_check_btn,
            false,
            p,
            cx.listener(|this, _, _, cx| {
                this.check_for_updates_manual(cx);
            }),
        ));
    }
    if can_direct_check_retry {
        card_actions = card_actions.child(diag_action_btn(
            "settings-update-check-retry-direct",
            IconName::Zap,
            t.about_update_retry_direct_btn,
            true,
            p,
            cx.listener(|this, _, _, cx| {
                this.retry_update_check_direct(cx);
            }),
        ));
    }
    card_actions = card_actions.child(diag_action_btn(
        "settings-update-open-releases",
        IconName::Globe,
        t.about_update_open_releases,
        false,
        p,
        cx.listener(|this, _, _, cx| {
            this.open_release_url(GITHUB_RELEASES_PAGE_URL.to_string(), cx);
        }),
    ));

    v_flex()
        .id("settings-update-card")
        .test_support()
        .gap(s(8.0))
        .p(s(12.0))
        .rounded(s(10.0))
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
                        .text_size(s(11.5))
                        .font_semibold()
                        .text_color(p.text_primary)
                        .child(t.about_update_heading),
                )
                .child(
                    div()
                        .id("settings-update-auto-toggle")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(8.5))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .cursor_pointer()
                        .border_1()
                        .text_size(s(10.0))
                        .bg(if auto_on { p.accent_soft } else { p.kbd_bg })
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
            v_flex()
                .w_full()
                .gap(s(8.0))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(s(6.0))
                        .when(is_checking, |row| {
                            row.child(mini_progress_ring(
                                "settings-update-check-spinner",
                                None,
                                false,
                                if is_check_slow { p.warning } else { p.accent },
                                12.0,
                            ))
                        })
                        .child(
                            div()
                                .id("settings-update-status")
                                .test_support()
                                .flex_1()
                                .min_w_0()
                                .text_size(s(10.5))
                                .line_height(s(14.5))
                                .text_color(status_color)
                                .child(status_text),
                        ),
                )
                .child(card_actions),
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

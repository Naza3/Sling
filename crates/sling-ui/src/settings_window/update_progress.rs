use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    Styled, TestSupportExt as _, component::progress::ProgressCircle, div, ease_in_out, relative,
};
use sling_core::{
    CHECK_SLOW_WARN_SECS, NetworkRouteInfo, TransferHealth, UiLanguage, UpdateDownloadProgress,
    UpdateTransferError, UpdateTransferStage, format_bytes_compact, format_eta_compact,
    format_speed_compact,
};

use crate::{
    i18n::strings,
    theme::{Palette, s},
};

/// Compact circular progress ring (`ProgressCircle`) for tight micro-surfaces:
/// Settings sidebar About tab (`14px`), checking spinner (`12px`), and Launcher footer (`12px`).
pub(crate) fn mini_progress_ring(
    id: &'static str,
    percent: Option<f32>,
    stalled: bool,
    color: Hsla,
    size_px: f32,
) -> impl IntoElement + use<> {
    let inner_id = format!("{id}-arc");
    let a11y_label = match (percent, stalled) {
        (Some(pct), true) => format!("Update download stalled at {:.0}%", pct.clamp(0.0, 100.0)),
        (Some(pct), false) => format!("Update download {:.0}%", pct.clamp(0.0, 100.0)),
        (None, true) => "Update transfer stalled".to_string(),
        (None, false) => "Update in progress".to_string(),
    };
    let circle = match (percent, stalled) {
        (Some(pct), _) => ProgressCircle::new(inner_id)
            .value(pct.clamp(4.0, 100.0))
            .color(color)
            .accessibility_label(a11y_label)
            .size(s(size_px)),
        (None, true) => ProgressCircle::new(inner_id)
            .value(28.0)
            .color(color)
            .accessibility_label(a11y_label)
            .size(s(size_px)),
        (None, false) => ProgressCircle::new(inner_id)
            .loading(true)
            .color(color)
            .accessibility_label(a11y_label)
            .size(s(size_px)),
    };

    div()
        .id(id)
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(s(size_px))
        .child(circle)
}

/// Linear × Raycast hairline (`4px`) progress bar for the Settings → About update banner.
/// Uses determinate fill when `Content-Length` is known, smooth GPU sliding indicator while
/// connecting/verifying, and freezes to a static amber indicator (`0 FPS`) when stalled.
pub(crate) fn hairline_progress_bar(
    id: &'static str,
    percent: Option<f32>,
    stalled: bool,
    p: &Palette,
) -> impl IntoElement + use<> {
    let fill_color = if stalled { p.warning } else { p.accent };
    let track_bg = if stalled {
        p.warning_border
    } else {
        p.card_border
    };

    let track = div()
        .id(id)
        .test_support()
        .relative()
        .w_full()
        .h(s(4.0))
        .rounded_full()
        .overflow_hidden()
        .bg(track_bg);

    if let Some(pct) = percent {
        let ratio = (pct / 100.0).clamp(0.0, 1.0);
        track
            .child(
                div()
                    .h_full()
                    .rounded_full()
                    .w(relative(ratio))
                    .bg(fill_color),
            )
            .into_any_element()
    } else if stalled {
        track
            .child(
                div()
                    .h_full()
                    .rounded_full()
                    .w(relative(0.28))
                    .bg(p.warning),
            )
            .into_any_element()
    } else {
        let anim_id = format!("{id}-indeterminate");
        track
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(relative(0.32))
                    .rounded_full()
                    .bg(fill_color)
                    .with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(1_350))
                            .repeat()
                            .with_easing(ease_in_out),
                        |this, delta| this.left(relative(-0.32 + 1.32 * delta)),
                    ),
            )
            .into_any_element()
    }
}

/// Formats the live checking status text, surfacing route and elapsed seconds once past `3s`.
pub(crate) fn format_checking_status(
    elapsed_secs: u64,
    route: Option<&NetworkRouteInfo>,
    lang: UiLanguage,
) -> String {
    if elapsed_secs < CHECK_SLOW_WARN_SECS {
        return strings(lang).about_update_checking.to_string();
    }
    match (route.map(|r| r.format_label(lang)), lang) {
        (Some(route_label), UiLanguage::ZhCn) => {
            format!("正在等待 GitHub 响应（已等待 {elapsed_secs} 秒 · {route_label}）…")
        }
        (Some(route_label), UiLanguage::EnUs) => {
            format!("Waiting for GitHub ({elapsed_secs}s · {route_label})...")
        }
        (None, UiLanguage::ZhCn) => {
            format!("正在等待 GitHub 响应（已等待 {elapsed_secs} 秒）…")
        }
        (None, UiLanguage::EnUs) => {
            format!("Waiting for GitHub ({elapsed_secs}s)...")
        }
    }
}

/// Formats the 1-line download telemetry + optional slow/stall diagnostic guidance.
pub(crate) fn format_download_telemetry(
    progress: &UpdateDownloadProgress,
    lang: UiLanguage,
) -> (String, Option<String>) {
    let route_label = progress
        .route
        .as_ref()
        .map(|r| r.format_label(lang))
        .unwrap_or_else(|| match lang {
            UiLanguage::ZhCn => "网络通道".to_string(),
            UiLanguage::EnUs => "active route".to_string(),
        });
    let host_suffix = progress
        .route
        .as_ref()
        .and_then(|r| r.active_host.as_deref())
        .filter(|h| !h.is_empty())
        .map(|h| format!(" ({h})"))
        .unwrap_or_default();

    match progress.stage {
        UpdateTransferStage::FetchingChecksums => match progress.health {
            TransferHealth::Stalled { waited_secs } => (
                match lang {
                    UiLanguage::ZhCn => format!("等待校验文件响应 · 已等待 {waited_secs} 秒"),
                    UiLanguage::EnUs => format!("Waiting for checksums · {waited_secs}s"),
                },
                Some(format_stall_hint(&route_label, &host_suffix, lang)),
            ),
            _ => (strings(lang).about_update_stage_checksums.to_string(), None),
        },
        UpdateTransferStage::Connecting => match progress.health {
            TransferHealth::Stalled { waited_secs } => (
                match lang {
                    UiLanguage::ZhCn => {
                        format!("连接下载节点无响应 · 已等待 {waited_secs} 秒")
                    }
                    UiLanguage::EnUs => {
                        format!("Waiting for download host · {waited_secs}s")
                    }
                },
                Some(format_stall_hint(&route_label, &host_suffix, lang)),
            ),
            _ => (
                if host_suffix.is_empty() {
                    strings(lang).about_update_stage_connecting.to_string()
                } else {
                    match lang {
                        UiLanguage::ZhCn => format!("正在连接下载节点{host_suffix}…"),
                        UiLanguage::EnUs => format!("Connecting to download host{host_suffix}..."),
                    }
                },
                None,
            ),
        },
        UpdateTransferStage::Verifying => {
            (strings(lang).about_update_stage_verifying.to_string(), None)
        }
        UpdateTransferStage::Downloading => {
            let size_part = match (progress.total_bytes, progress.percent) {
                (Some(total), Some(pct)) => format!(
                    "{} / {} ({:.0}%)",
                    format_bytes_compact(progress.downloaded_bytes),
                    format_bytes_compact(total),
                    pct
                ),
                _ => format_bytes_compact(progress.downloaded_bytes),
            };
            let speed_part = format_speed_compact(progress.speed_bps);

            match progress.health {
                TransferHealth::Stalled { waited_secs } => (
                    match lang {
                        UiLanguage::ZhCn => {
                            format!("{size_part} · 0 KB/s · 已停滞 {waited_secs} 秒")
                        }
                        UiLanguage::EnUs => {
                            format!("{size_part} · 0 KB/s · stalled {waited_secs}s")
                        }
                    },
                    Some(format_stall_hint(&route_label, &host_suffix, lang)),
                ),
                TransferHealth::Slow => {
                    let eta = progress
                        .eta_secs
                        .map(|s| format!(" · {}", format_eta_compact(s, lang)))
                        .unwrap_or_default();
                    let hint = match lang {
                        UiLanguage::ZhCn => {
                            format!("当前通过「{route_label}」下载较慢，可继续等待或改用浏览器下载")
                        }
                        UiLanguage::EnUs => {
                            format!("Slow transfer via {route_label} — wait or download in browser")
                        }
                    };
                    (format!("{size_part} · {speed_part}{eta}"), Some(hint))
                }
                TransferHealth::Healthy => {
                    let eta = progress
                        .eta_secs
                        .map(|s| format!(" · {}", format_eta_compact(s, lang)))
                        .unwrap_or_default();
                    (format!("{size_part} · {speed_part}{eta}"), None)
                }
            }
        }
    }
}

fn format_stall_hint(route_label: &str, host_suffix: &str, lang: UiLanguage) -> String {
    match lang {
        UiLanguage::ZhCn => format!(
            "当前通道「{route_label}」无数据返回{host_suffix}，可能是代理节点超时或分流异常，可取消、直连重试或改用浏览器下载"
        ),
        UiLanguage::EnUs => format!(
            "No data via {route_label}{host_suffix} — proxy node or routing may be stalled; cancel, retry direct, or download in browser"
        ),
    }
}

/// Translates typed [`UpdateTransferError`] into concise, actionable bilingual diagnostics.
pub(crate) fn format_transfer_error(err: &UpdateTransferError, lang: UiLanguage) -> String {
    match err {
        UpdateTransferError::Cancelled => match lang {
            UiLanguage::ZhCn => "操作已取消".to_string(),
            UiLanguage::EnUs => "Operation cancelled".to_string(),
        },
        UpdateTransferError::Timeout { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("连接超时（通道：{r}）— 请检查网络或代理节点，或尝试直连/浏览器下载")
                }
                UiLanguage::EnUs => {
                    format!("Connection timed out ({r}) — check network/proxy, retry direct, or use browser")
                }
            }
        }
        UpdateTransferError::Stalled {
            waited_secs, route, ..
        } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => format!(
                    "下载停滞超 {waited_secs} 秒无速度（通道：{r}）— 可能是代理节点无响应"
                ),
                UiLanguage::EnUs => format!(
                    "Download stalled with 0 KB/s for {waited_secs}s ({r}) — proxy or upstream unresponsive"
                ),
            }
        }
        UpdateTransferError::ProxyUnreachable { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("无法连接代理（{r}）— 请确认代理软件已运行，或点击「直连重试」")
                }
                UiLanguage::EnUs => {
                    format!("Proxy unreachable ({r}) — ensure your proxy is running or click Retry Direct")
                }
            }
        }
        UpdateTransferError::ProxyAuthRequired { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("代理需要身份验证（{r}）— 建议点击「查看发布页」改用浏览器下载")
                }
                UiLanguage::EnUs => {
                    format!("Proxy authentication required ({r}) — download via browser instead")
                }
            }
        }
        UpdateTransferError::DnsFailed { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => format!("无法解析 GitHub 域名（通道：{r}）— 请检查 DNS 或代理"),
                UiLanguage::EnUs => {
                    format!("DNS resolution failed ({r}) — check network DNS or proxy settings")
                }
            }
        }
        UpdateTransferError::TlsFailed { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("HTTPS 证书校验失败（通道：{r}）— 可能是代理抓包证书未受信任")
                }
                UiLanguage::EnUs => {
                    format!("HTTPS TLS verification failed ({r}) — proxy certificate may be untrusted")
                }
            }
        }
        UpdateTransferError::ConnectionReset { route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("连接被中途重置（通道：{r}）— 代理或网络波动导致断开，可重试")
                }
                UiLanguage::EnUs => {
                    format!("Connection reset mid-transfer ({r}) — retry or download in browser")
                }
            }
        }
        UpdateTransferError::HttpStatus { code, route } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => format!("远端返回 HTTP {code}（通道：{r}），请稍后重试"),
                UiLanguage::EnUs => format!("Remote server returned HTTP {code} ({r}) — retry later"),
            }
        }
        UpdateTransferError::ChecksumMismatch => match lang {
            UiLanguage::ZhCn => "更新包 SHA-256 校验未通过，已丢弃文件，请重试或前往 Releases 获取"
                .to_string(),
            UiLanguage::EnUs => {
                "SHA-256 verification failed and file was discarded — retry or download from Releases"
                    .to_string()
            }
        },
        UpdateTransferError::InvalidPayload(_) => match lang {
            UiLanguage::ZhCn => "发布包元数据或压缩包格式异常，请稍后重试或前往 Releases 查看"
                .to_string(),
            UiLanguage::EnUs => {
                "Unexpected release archive or metadata — retry or open GitHub Releases".to_string()
            }
        },
        UpdateTransferError::InstallLaunchFailed(detail) => match lang {
            UiLanguage::ZhCn => {
                format!("启动本地更新安装失败：{detail} — 可重试下载或前往 Releases 手动覆盖")
            }
            UiLanguage::EnUs => {
                format!(
                    "Failed to launch update installer: {detail} — retry or install manually from Releases"
                )
            }
        },
        UpdateTransferError::Other { route, .. } => {
            let r = route.format_label(lang);
            match lang {
                UiLanguage::ZhCn => {
                    format!("无法连接 GitHub（通道：{r}），请检查网络或代理后重试")
                }
                UiLanguage::EnUs => {
                    format!("Could not reach GitHub ({r}) — check network/proxy and retry")
                }
            }
        }
    }
}

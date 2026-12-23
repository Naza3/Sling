use std::collections::VecDeque;

use crate::{
    NetworkRouteInfo, RawTransferSnapshot, TransferHealth, UiLanguage, UpdateTransferStage,
};

/// Elapsed seconds before an update check warns the user that GitHub is responding slowly.
pub const CHECK_SLOW_WARN_SECS: u64 = 3;

/// Seconds with zero incoming bytes (or waiting on response headers) before showing amber stall state.
pub const DOWNLOAD_STALL_WARN_SECS: u64 = 6;

/// Sustained slow-speed seconds before showing a non-intrusive slow-network hint.
pub const DOWNLOAD_SLOW_WARN_SECS: u64 = 8;

/// Initial warm-up grace in `Downloading` before flagging a connection as sustained-slow.
const DOWNLOAD_SLOW_GRACE_MS: u64 = 5_000;

/// Throughput ceiling (30 KiB/s) below which a flowing download is considered slow.
pub const DOWNLOAD_SLOW_THRESHOLD_BPS: u64 = 30 * 1024;

/// Idle duration (2.0 s) after the last chunk before displayed speed drops honestly to `0 KB/s`.
pub const DOWNLOAD_SPEED_ZERO_IDLE_MS: u64 = 2_000;

/// Sliding window width (3.0 s) used to compute responsive instantaneous transfer speed.
pub const DOWNLOAD_SPEED_WINDOW_MS: u64 = 3_000;

/// UI-ready download progress snapshot computed by [`SpeedMeter`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateDownloadProgress {
    pub stage: UpdateTransferStage,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<f32>,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub health: TransferHealth,
    pub route: Option<NetworkRouteInfo>,
}

/// Pure deterministic sliding-window speed & stall evaluator (zero wall-clock syscalls).
#[derive(Clone, Debug, Default)]
pub struct SpeedMeter {
    samples: VecDeque<(u64, u64)>,
    low_speed_since_ms: Option<u64>,
    last_stage: Option<UpdateTransferStage>,
}

impl SpeedMeter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.samples.clear();
        self.low_speed_since_ms = None;
        self.last_stage = None;
    }

    pub fn observe(&mut self, raw: &RawTransferSnapshot) -> UpdateDownloadProgress {
        let now_ms = raw.elapsed_ms;
        if self.last_stage != Some(raw.stage) {
            self.samples.clear();
            self.low_speed_since_ms = None;
            self.last_stage = Some(raw.stage);
        }

        match raw.stage {
            UpdateTransferStage::FetchingChecksums | UpdateTransferStage::Connecting => {
                let waited_ms = now_ms.saturating_sub(raw.stage_started_ms);
                let health = if waited_ms >= DOWNLOAD_STALL_WARN_SECS * 1_000 {
                    TransferHealth::Stalled {
                        waited_secs: waited_ms / 1_000,
                    }
                } else {
                    TransferHealth::Healthy
                };
                UpdateDownloadProgress {
                    stage: raw.stage,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    percent: None,
                    speed_bps: 0,
                    eta_secs: None,
                    health,
                    route: raw.route.clone(),
                }
            }
            UpdateTransferStage::Verifying => UpdateDownloadProgress {
                stage: raw.stage,
                downloaded_bytes: raw.downloaded_bytes,
                total_bytes: raw.total_bytes,
                percent: Some(100.0),
                speed_bps: 0,
                eta_secs: None,
                health: TransferHealth::Healthy,
                route: raw.route.clone(),
            },
            UpdateTransferStage::Downloading => {
                // Reset sliding window if a fallback retry restarted bytes from 0 without an
                // intervening non-Downloading stage observed by the heartbeat.
                if self
                    .samples
                    .back()
                    .is_some_and(|&(_, prev)| raw.downloaded_bytes < prev)
                {
                    self.samples.clear();
                    self.low_speed_since_ms = None;
                }
                if self.samples.back().is_none_or(|&(t, _)| now_ms > t) {
                    self.samples.push_back((now_ms, raw.downloaded_bytes));
                } else if let Some(last) = self.samples.back_mut() {
                    last.1 = raw.downloaded_bytes;
                }
                while self.samples.len() > 2
                    && self.samples[1].0.saturating_add(DOWNLOAD_SPEED_WINDOW_MS) <= now_ms
                {
                    self.samples.pop_front();
                }

                let (speed_bps, health) = match raw.last_byte_ms {
                    None => {
                        let waited_ms = now_ms.saturating_sub(raw.stage_started_ms);
                        let h = if waited_ms >= DOWNLOAD_STALL_WARN_SECS * 1_000 {
                            TransferHealth::Stalled {
                                waited_secs: waited_ms / 1_000,
                            }
                        } else {
                            TransferHealth::Healthy
                        };
                        (0, h)
                    }
                    Some(last_byte_ms) => {
                        let idle_ms = now_ms.saturating_sub(last_byte_ms);
                        let speed = if idle_ms >= DOWNLOAD_SPEED_ZERO_IDLE_MS {
                            0
                        } else {
                            compute_window_bps(&self.samples)
                        };
                        let health = if idle_ms >= DOWNLOAD_STALL_WARN_SECS * 1_000 {
                            self.low_speed_since_ms = None;
                            TransferHealth::Stalled {
                                waited_secs: idle_ms / 1_000,
                            }
                        } else if speed > 0 && speed < DOWNLOAD_SLOW_THRESHOLD_BPS {
                            let since = *self.low_speed_since_ms.get_or_insert(now_ms);
                            let in_dl_ms = now_ms.saturating_sub(raw.stage_started_ms);
                            if in_dl_ms >= DOWNLOAD_SLOW_GRACE_MS
                                && now_ms.saturating_sub(since) >= DOWNLOAD_SLOW_WARN_SECS * 1_000
                            {
                                TransferHealth::Slow
                            } else {
                                TransferHealth::Healthy
                            }
                        } else {
                            if speed >= DOWNLOAD_SLOW_THRESHOLD_BPS {
                                self.low_speed_since_ms = None;
                            }
                            TransferHealth::Healthy
                        };
                        (speed, health)
                    }
                };

                let percent = raw.total_bytes.filter(|&t| t > 0).map(|total| {
                    ((raw.downloaded_bytes as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
                });
                let eta_secs = raw
                    .total_bytes
                    .filter(|&total| speed_bps > 0 && total > raw.downloaded_bytes)
                    .map(|total| (total - raw.downloaded_bytes).div_ceil(speed_bps));

                UpdateDownloadProgress {
                    stage: raw.stage,
                    downloaded_bytes: raw.downloaded_bytes,
                    total_bytes: raw.total_bytes,
                    percent,
                    speed_bps,
                    eta_secs,
                    health,
                    route: raw.route.clone(),
                }
            }
        }
    }
}

fn compute_window_bps(samples: &VecDeque<(u64, u64)>) -> u64 {
    let (Some(&(t0, b0)), Some(&(t1, b1))) = (samples.front(), samples.back()) else {
        return 0;
    };
    let dt_ms = t1.saturating_sub(t0);
    let db = b1.saturating_sub(b0);
    if dt_ms == 0 || db == 0 {
        return 0;
    }
    let bps = (db as u128).saturating_mul(1_000) / (dt_ms as u128);
    u64::try_from(bps).unwrap_or(u64::MAX)
}

/// Formats a byte size concisely (`512 B`, `14.2 KB`, `3.8 MB`).
pub fn format_bytes_compact(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / KIB)
    } else {
        format!("{:.1} MB", bytes as f64 / MIB)
    }
}

/// Formats throughput concisely (`0 KB/s`, `420 KB/s`, `1.8 MB/s`).
pub fn format_speed_compact(bps: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bps == 0 {
        "0 KB/s".to_string()
    } else if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{:.0} KB/s", bps as f64 / KIB)
    } else {
        format!("{:.1} MB/s", bps as f64 / MIB)
    }
}

/// Formats remaining transfer time concisely for bilingual telemetry lines.
pub fn format_eta_compact(secs: u64, lang: UiLanguage) -> String {
    let secs = secs.max(1);
    if secs < 60 {
        match lang {
            UiLanguage::ZhCn => format!("约 {secs} 秒"),
            UiLanguage::EnUs => format!("~{secs}s"),
        }
    } else {
        let mins = secs / 60;
        let rem = secs % 60;
        match lang {
            UiLanguage::ZhCn => {
                if rem == 0 {
                    format!("约 {mins} 分钟")
                } else {
                    format!("约 {mins} 分 {rem} 秒")
                }
            }
            UiLanguage::EnUs => {
                if rem == 0 {
                    format!("~{mins}m")
                } else {
                    format!("~{mins}m {rem}s")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UpdateTransferError;

    fn dl_snap(
        elapsed_ms: u64,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        last_byte_ms: Option<u64>,
    ) -> RawTransferSnapshot {
        RawTransferSnapshot {
            stage: UpdateTransferStage::Downloading,
            downloaded_bytes,
            total_bytes,
            stage_started_ms: 0,
            last_byte_ms,
            elapsed_ms,
            route: Some(NetworkRouteInfo::system_proxy("127.0.0.1:7897")),
        }
    }

    #[test]
    fn speed_meter_drops_honestly_to_zero_and_detects_stall_and_recovery() {
        let mut meter = SpeedMeter::new();
        let total = Some(10 * 1024 * 1024);

        let _ = meter.observe(&dl_snap(0, 0, total, None));
        let p1 = meter.observe(&dl_snap(1_000, 1024 * 1024, total, Some(1_000)));
        assert_eq!(p1.speed_bps, 1024 * 1024);
        assert_eq!(p1.health, TransferHealth::Healthy);
        assert_eq!(p1.eta_secs, Some(9));

        let p_zero = meter.observe(&dl_snap(3_000, 1024 * 1024, total, Some(1_000)));
        assert_eq!(p_zero.speed_bps, 0);
        assert_eq!(p_zero.eta_secs, None);
        assert_eq!(p_zero.health, TransferHealth::Healthy);

        let p_stall = meter.observe(&dl_snap(7_000, 1024 * 1024, total, Some(1_000)));
        assert_eq!(p_stall.speed_bps, 0);
        assert_eq!(p_stall.health, TransferHealth::Stalled { waited_secs: 6 });

        let p_recover = meter.observe(&dl_snap(8_000, 1536 * 1024, total, Some(8_000)));
        assert_eq!(p_recover.health, TransferHealth::Healthy);
        assert!(p_recover.speed_bps > 0);
    }

    #[test]
    fn speed_meter_resets_window_on_non_monotonic_retry_and_clamps_overflow() {
        let mut meter = SpeedMeter::new();
        let total = Some(10 * 1024 * 1024);
        let _ = meter.observe(&dl_snap(0, 0, total, None));
        let _ = meter.observe(&dl_snap(1_000, 2 * 1024 * 1024, total, Some(1_000)));

        // Simulated fallback restart drops downloaded_bytes back to 0 -> must clear old 2 MiB sample.
        let _ = meter.observe(&dl_snap(1_500, 0, total, None));
        let retry_p = meter.observe(&dl_snap(2_500, 512 * 1024, total, Some(2_500)));
        assert_eq!(retry_p.speed_bps, 512 * 1024);

        // Huge byte delta over 1 ms clamps cleanly to u64::MAX without wrapping/truncating.
        let mut huge = VecDeque::new();
        huge.push_back((0, 0));
        huge.push_back((1, u64::MAX));
        assert_eq!(compute_window_bps(&huge), u64::MAX);
    }

    #[test]
    fn speed_meter_detects_sustained_slow_trickle_and_connecting_stall() {
        let mut meter = SpeedMeter::new();
        let conn_ok = meter.observe(&RawTransferSnapshot {
            stage: UpdateTransferStage::Connecting,
            stage_started_ms: 1_000,
            elapsed_ms: 6_500,
            ..RawTransferSnapshot::default()
        });
        assert_eq!(conn_ok.health, TransferHealth::Healthy);
        let conn_stall = meter.observe(&RawTransferSnapshot {
            stage: UpdateTransferStage::Connecting,
            stage_started_ms: 1_000,
            elapsed_ms: 7_000,
            ..RawTransferSnapshot::default()
        });
        assert_eq!(
            conn_stall.health,
            TransferHealth::Stalled { waited_secs: 6 }
        );

        let total = Some(5 * 1024 * 1024);
        let mut last = UpdateDownloadProgress::default();
        for sec in 0..=14 {
            let ms = sec * 1_000;
            let bytes = sec * 10 * 1024;
            last = meter.observe(&dl_snap(ms, bytes, total, (sec > 0).then_some(ms)));
        }
        assert_eq!(last.health, TransferHealth::Slow);
        assert!(last.speed_bps >= 9 * 1024 && last.speed_bps <= 11 * 1024);

        let verify = meter.observe(&RawTransferSnapshot {
            stage: UpdateTransferStage::Verifying,
            downloaded_bytes: 5 * 1024 * 1024,
            total_bytes: total,
            elapsed_ms: 15_000,
            ..RawTransferSnapshot::default()
        });
        assert_eq!(verify.percent, Some(100.0));
        assert_eq!(verify.health, TransferHealth::Healthy);
    }

    #[test]
    fn direct_retry_eligibility_and_compact_formatters_behave_cleanly() {
        let proxy_route = NetworkRouteInfo::system_proxy("127.0.0.1:7897");
        let direct_route = NetworkRouteInfo::direct();

        assert!(
            UpdateTransferError::Timeout {
                route: proxy_route.clone()
            }
            .can_retry_direct()
        );
        for gateway_code in [502, 503, 504] {
            assert!(
                UpdateTransferError::HttpStatus {
                    code: gateway_code,
                    route: proxy_route.clone()
                }
                .can_retry_direct()
            );
        }
        assert!(
            !UpdateTransferError::Timeout {
                route: direct_route
            }
            .can_retry_direct()
        );
        assert!(
            !UpdateTransferError::HttpStatus {
                code: 404,
                route: proxy_route.clone()
            }
            .can_retry_direct()
        );
        assert!(!UpdateTransferError::ChecksumMismatch.can_retry_direct());
        assert!(!UpdateTransferError::InstallLaunchFailed("denied".into()).can_retry_direct());
        assert!(!UpdateTransferError::Cancelled.can_retry_direct());

        assert_eq!(
            proxy_route.format_label(UiLanguage::ZhCn),
            "系统代理 (127.0.0.1:7897)"
        );
        assert_eq!(
            proxy_route.format_label(UiLanguage::EnUs),
            "System Proxy (127.0.0.1:7897)"
        );
        assert_eq!(format_bytes_compact(512), "512 B");
        assert_eq!(format_bytes_compact(1536), "1.5 KB");
        assert_eq!(format_bytes_compact(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(format_speed_compact(0), "0 KB/s");
        assert_eq!(format_speed_compact(512 * 1024), "512 KB/s");
        assert_eq!(format_speed_compact(2 * 1024 * 1024), "2.0 MB/s");
        assert_eq!(format_eta_compact(5, UiLanguage::ZhCn), "约 5 秒");
        assert_eq!(format_eta_compact(125, UiLanguage::EnUs), "~2m 5s");
    }
}

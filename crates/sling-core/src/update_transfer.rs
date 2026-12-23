use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::Instant;

use crate::UiLanguage;

const NO_BYTE_MS: u64 = u64::MAX;

/// User-selectable network routing policy for a single update check or download attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateProxyMode {
    /// Follow Windows system proxy / PAC with `HTTPS_PROXY` / `HTTP_PROXY` transport fallback.
    #[default]
    Auto,
    /// Explicitly bypass Windows system and environment proxies (`WINHTTP_ACCESS_TYPE_NO_PROXY`).
    Direct,
}

/// Active proxy/transport route observed for an update network request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProxyRouteKind {
    #[default]
    Direct,
    SystemProxy,
    AutoConfigPac,
    AutoDetectWpad,
    EnvProxy,
}

/// Sanitized description of the network route & remote host for user-facing stall diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkRouteInfo {
    pub kind: ProxyRouteKind,
    /// Sanitized `host:port` for explicit system or env HTTP proxies (never contains credentials).
    pub endpoint: Option<String>,
    /// Remote host currently contacted (e.g. `api.github.com` or `release-assets.githubusercontent.com`).
    pub active_host: Option<String>,
}

impl NetworkRouteInfo {
    pub fn direct() -> Self {
        Self {
            kind: ProxyRouteKind::Direct,
            endpoint: None,
            active_host: None,
        }
    }

    pub fn system_proxy(endpoint: impl Into<String>) -> Self {
        Self {
            kind: ProxyRouteKind::SystemProxy,
            endpoint: Some(endpoint.into()),
            active_host: None,
        }
    }

    pub fn env_proxy(endpoint: impl Into<String>) -> Self {
        Self {
            kind: ProxyRouteKind::EnvProxy,
            endpoint: Some(endpoint.into()),
            active_host: None,
        }
    }

    pub fn with_active_host(mut self, host: impl Into<String>) -> Self {
        self.active_host = Some(host.into());
        self
    }

    pub fn uses_proxy(&self) -> bool {
        !matches!(self.kind, ProxyRouteKind::Direct)
    }

    /// Returns `true` when an explicit proxy server or PAC script is configured (excluding
    /// Windows' default-enabled `AutoDetectWpad` which often has no WPAD server on home LANs).
    pub fn is_explicit_proxy(&self) -> bool {
        matches!(
            self.kind,
            ProxyRouteKind::SystemProxy | ProxyRouteKind::EnvProxy | ProxyRouteKind::AutoConfigPac
        )
    }

    /// Formats a compact localized route badge (e.g. `"系统代理 (127.0.0.1:7897)"` or `"Direct"`).
    pub fn format_label(&self, lang: UiLanguage) -> String {
        match (self.kind, self.endpoint.as_deref(), lang) {
            (ProxyRouteKind::Direct, _, UiLanguage::ZhCn) => "直连".to_string(),
            (ProxyRouteKind::Direct, _, UiLanguage::EnUs) => "Direct".to_string(),
            (ProxyRouteKind::SystemProxy, Some(ep), UiLanguage::ZhCn) => {
                format!("系统代理 ({ep})")
            }
            (ProxyRouteKind::SystemProxy, Some(ep), UiLanguage::EnUs) => {
                format!("System Proxy ({ep})")
            }
            (ProxyRouteKind::SystemProxy, None, UiLanguage::ZhCn) => "系统代理".to_string(),
            (ProxyRouteKind::SystemProxy, None, UiLanguage::EnUs) => "System Proxy".to_string(),
            (ProxyRouteKind::AutoConfigPac, _, UiLanguage::ZhCn) => "PAC 自动代理".to_string(),
            (ProxyRouteKind::AutoConfigPac, _, UiLanguage::EnUs) => "PAC Proxy".to_string(),
            (ProxyRouteKind::AutoDetectWpad, _, UiLanguage::ZhCn) => "自动检测代理".to_string(),
            (ProxyRouteKind::AutoDetectWpad, _, UiLanguage::EnUs) => "Auto Proxy".to_string(),
            (ProxyRouteKind::EnvProxy, Some(ep), UiLanguage::ZhCn) => {
                format!("环境变量代理 ({ep})")
            }
            (ProxyRouteKind::EnvProxy, Some(ep), UiLanguage::EnUs) => {
                format!("Env Proxy ({ep})")
            }
            (ProxyRouteKind::EnvProxy, None, UiLanguage::ZhCn) => "环境变量代理".to_string(),
            (ProxyRouteKind::EnvProxy, None, UiLanguage::EnUs) => "Env Proxy".to_string(),
        }
    }
}

/// Coarse lifecycle stage of a staged self-update download.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum UpdateTransferStage {
    #[default]
    FetchingChecksums = 0,
    Connecting = 1,
    Downloading = 2,
    Verifying = 3,
}

impl UpdateTransferStage {
    fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Connecting,
            2 => Self::Downloading,
            3 => Self::Verifying,
            _ => Self::FetchingChecksums,
        }
    }
}

/// Live responsiveness classification surfaced by [`crate::SpeedMeter`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferHealth {
    #[default]
    Healthy,
    /// Bytes are arriving slowly (`0 < speed < 30 KiB/s` sustained >= 8 s).
    Slow,
    /// Zero incoming bytes or headers pending for `>= 6 s`.
    Stalled { waited_secs: u64 },
}

/// Typed, localized-ready failure classification for update checks, downloads, and install handoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateTransferError {
    Cancelled,
    Timeout {
        route: NetworkRouteInfo,
    },
    Stalled {
        waited_secs: u64,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        route: NetworkRouteInfo,
    },
    ProxyUnreachable {
        route: NetworkRouteInfo,
    },
    ProxyAuthRequired {
        route: NetworkRouteInfo,
    },
    DnsFailed {
        route: NetworkRouteInfo,
    },
    TlsFailed {
        route: NetworkRouteInfo,
    },
    ConnectionReset {
        route: NetworkRouteInfo,
    },
    HttpStatus {
        code: u16,
        route: NetworkRouteInfo,
    },
    ChecksumMismatch,
    InvalidPayload(String),
    /// Local OS/integrity failure when spawning the staged `--apply-update` helper.
    InstallLaunchFailed(String),
    Other {
        detail: String,
        route: NetworkRouteInfo,
    },
}

impl UpdateTransferError {
    pub fn route(&self) -> Option<&NetworkRouteInfo> {
        match self {
            Self::Timeout { route }
            | Self::Stalled { route, .. }
            | Self::ProxyUnreachable { route }
            | Self::ProxyAuthRequired { route }
            | Self::DnsFailed { route }
            | Self::TlsFailed { route }
            | Self::ConnectionReset { route }
            | Self::HttpStatus { route, .. }
            | Self::Other { route, .. } => Some(route),
            Self::Cancelled
            | Self::ChecksumMismatch
            | Self::InvalidPayload(_)
            | Self::InstallLaunchFailed(_) => None,
        }
    }

    /// Returns `true` when this failure happened over a proxy route and retrying directly
    /// (`UpdateProxyMode::Direct`) is a meaningful recovery option.
    pub fn can_retry_direct(&self) -> bool {
        let is_transport_or_proxy_gateway = matches!(
            self,
            Self::Timeout { .. }
                | Self::Stalled { .. }
                | Self::ProxyUnreachable { .. }
                | Self::ProxyAuthRequired { .. }
                | Self::DnsFailed { .. }
                | Self::TlsFailed { .. }
                | Self::ConnectionReset { .. }
                | Self::HttpStatus {
                    code: 502..=504,
                    ..
                }
                | Self::Other { .. }
        );
        is_transport_or_proxy_gateway && self.route().is_some_and(NetworkRouteInfo::uses_proxy)
    }
}

/// Raw atomic telemetry snapshot produced by [`TransferProgressTracker`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawTransferSnapshot {
    pub stage: UpdateTransferStage,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub stage_started_ms: u64,
    pub last_byte_ms: Option<u64>,
    pub elapsed_ms: u64,
    pub route: Option<NetworkRouteInfo>,
}

/// Lock-free hot-path progress tracker + cancellation token shared between the background
/// download worker and the UI heartbeat poller.
pub struct TransferProgressTracker {
    started_at: Instant,
    stage: AtomicU8,
    downloaded_bytes: AtomicU64,
    total_bytes: AtomicU64,
    stage_started_ms: AtomicU64,
    last_byte_ms: AtomicU64,
    cancelled: AtomicBool,
    route: Mutex<Option<NetworkRouteInfo>>,
}

impl TransferProgressTracker {
    pub fn new(initial_route: Option<NetworkRouteInfo>) -> Self {
        Self {
            started_at: Instant::now(),
            stage: AtomicU8::new(UpdateTransferStage::FetchingChecksums as u8),
            downloaded_bytes: AtomicU64::new(0),
            total_bytes: AtomicU64::new(0),
            stage_started_ms: AtomicU64::new(0),
            last_byte_ms: AtomicU64::new(NO_BYTE_MS),
            cancelled: AtomicBool::new(false),
            route: Mutex::new(initial_route),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancelled
    }

    pub fn set_route(&self, route: NetworkRouteInfo) {
        if let Ok(mut guard) = self.route.lock() {
            *guard = Some(route);
        }
    }

    pub fn set_stage(&self, stage: UpdateTransferStage) {
        let now = self.elapsed_ms();
        if stage == UpdateTransferStage::Downloading {
            self.begin_downloading(None);
            return;
        }
        self.stage_started_ms.store(now, Ordering::Relaxed);
        self.stage.store(stage as u8, Ordering::Release);
    }

    /// Atomically publishes `Downloading` together with `total` bytes so concurrent readers never
    /// observe a torn `Downloading + total_bytes=None` window before `Content-Length` is stored.
    pub fn begin_downloading(&self, total: Option<u64>) {
        let now = self.elapsed_ms();
        self.downloaded_bytes.store(0, Ordering::Relaxed);
        self.total_bytes
            .store(total.unwrap_or(0), Ordering::Relaxed);
        self.last_byte_ms.store(NO_BYTE_MS, Ordering::Relaxed);
        self.stage_started_ms.store(now, Ordering::Relaxed);
        self.stage
            .store(UpdateTransferStage::Downloading as u8, Ordering::Release);
    }

    pub fn set_total_bytes(&self, total: Option<u64>) {
        self.total_bytes
            .store(total.unwrap_or(0), Ordering::Release);
    }

    pub fn record_chunk(&self, bytes_added: u64) {
        if bytes_added == 0 {
            return;
        }
        self.downloaded_bytes
            .fetch_add(bytes_added, Ordering::Relaxed);
        // Release store pairs with `last_byte_ms.load(Acquire)` BEFORE `downloaded_bytes.load`
        // in `snapshot()` so any reader seeing the new timestamp observes the updated byte count.
        self.last_byte_ms
            .store(self.elapsed_ms(), Ordering::Release);
    }

    pub fn snapshot(&self) -> RawTransferSnapshot {
        // Acquire `stage` first (pairs with `begin_downloading` / `set_stage` Release), then
        // Acquire `last_byte_ms` BEFORE `downloaded_bytes` (pairs with `record_chunk` Release).
        let stage = UpdateTransferStage::from_u8(self.stage.load(Ordering::Acquire));
        let raw_last = self.last_byte_ms.load(Ordering::Acquire);
        let downloaded_bytes = self.downloaded_bytes.load(Ordering::Acquire);
        let raw_total = self.total_bytes.load(Ordering::Acquire);
        let stage_started_ms = self.stage_started_ms.load(Ordering::Acquire);
        let route = self.route.lock().ok().and_then(|g| g.clone());
        RawTransferSnapshot {
            stage,
            downloaded_bytes,
            total_bytes: (raw_total > 0).then_some(raw_total),
            stage_started_ms,
            last_byte_ms: (raw_last != NO_BYTE_MS).then_some(raw_last),
            elapsed_ms: self.elapsed_ms(),
            route,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_begin_downloading_publishes_total_and_resets_bytes_atomically() {
        let tracker = TransferProgressTracker::new(None);
        assert!(tracker.snapshot().route.is_none());

        tracker.set_route(NetworkRouteInfo::system_proxy("127.0.0.1:7897"));
        tracker.begin_downloading(Some(10_000));
        tracker.record_chunk(2_500);
        let s1 = tracker.snapshot();
        assert_eq!(s1.stage, UpdateTransferStage::Downloading);
        assert_eq!(s1.total_bytes, Some(10_000));
        assert_eq!(s1.downloaded_bytes, 2_500);
        assert!(s1.last_byte_ms.is_some());
        assert_eq!(
            s1.route.as_ref().and_then(|r| r.endpoint.as_deref()),
            Some("127.0.0.1:7897")
        );

        // Starting a fresh download attempt resets bytes & last_byte_ms cleanly.
        tracker.begin_downloading(Some(20_000));
        let s2 = tracker.snapshot();
        assert_eq!(s2.stage, UpdateTransferStage::Downloading);
        assert_eq!(s2.total_bytes, Some(20_000));
        assert_eq!(s2.downloaded_bytes, 0);
        assert!(s2.last_byte_ms.is_none());
    }
}

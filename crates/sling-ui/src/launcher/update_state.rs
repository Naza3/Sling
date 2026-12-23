use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sling_core::{
    NetworkRouteInfo, PackageManagerKind, ReleaseInfo, SemVer, StagedUpdate, TransferHealth,
    UiLanguage, UpdateCheckError, UpdateConfig, UpdateDownloadProgress, UpdateTransferError,
    effective_cached_update,
};

use crate::i18n::strings;
use crate::settings_window::format_transfer_error;

/// Runtime handle for an active GitHub update check so passive-to-manual promotion reads
/// live elapsed seconds & active route immediately without flashing `0s / Direct`.
pub(crate) struct ActiveUpdateCheck {
    pub cancel: Arc<AtomicBool>,
    pub started_at: Instant,
    pub route: Arc<Mutex<Option<NetworkRouteInfo>>>,
}

impl ActiveUpdateCheck {
    pub fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            started_at: Instant::now(),
            route: Arc::new(Mutex::new(None)),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn snapshot(&self) -> (u64, Option<NetworkRouteInfo>) {
        let elapsed_secs = self.started_at.elapsed().as_secs();
        let route = self.route.lock().ok().and_then(|g| g.clone());
        (elapsed_secs, route)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum UpdateCheckStatus {
    #[default]
    Idle,
    Checking {
        elapsed_secs: u64,
        route: Option<NetworkRouteInfo>,
    },
    UpToDate {
        latest_version: String,
    },
    NoReleasePublished,
    Available(ReleaseInfo),
    Error(UpdateCheckError),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum UpdateInstallState {
    #[default]
    Idle,
    Downloading {
        version: String,
        progress: UpdateDownloadProgress,
    },
    ReadyToInstall(StagedUpdate),
    Failed {
        version: String,
        error: UpdateTransferError,
    },
}

/// Compact indicator shown in the Settings sidebar `About` navigation row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum SidebarAboutBadge {
    #[default]
    None,
    Dot,
    Ready,
    Downloading {
        percent: Option<f32>,
        stalled: bool,
    },
}

/// Compact non-intrusive update pill shown in both Floating and Fullscreen Launchpad footers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FooterUpdatePill {
    Ready {
        version: String,
    },
    Downloading {
        version: String,
        percent: Option<f32>,
        speed_bps: u64,
        stalled: bool,
    },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UpdateUiState {
    pub status: UpdateCheckStatus,
    pub install_state: UpdateInstallState,
    pub self_update_capable: Option<bool>,
    pub managed_by: Option<PackageManagerKind>,
    pub auto_download_attempted_version: Option<String>,
    pub check_gen: u64,
    pub reconcile_gen: u64,
    pub applying_update: bool,
    pub in_flight: bool,
    pub in_flight_manual: bool,
    pub last_passive_attempt_epoch: Option<i64>,
}

impl UpdateUiState {
    /// Clears transient per-visit status (`UpToDate` / `NoReleasePublished` / `Error` / one-off
    /// manual `Available` for a skipped version) when reopening Settings while preserving active
    /// in-flight checks. Unskipped updates still resolve automatically from `config.update`.
    pub(crate) fn clear_transient_status(&mut self) {
        if !matches!(self.status, UpdateCheckStatus::Checking { .. }) {
            self.status = UpdateCheckStatus::Idle;
        }
    }

    /// Resolves the release to display in the About banner: explicit live check results take
    /// priority, falling back to an unskipped cached release persisted in `config.toml` even
    /// while a fresh check is in flight or failed (so active downloads & staged installs never
    /// vanish or become orphaned in the UI).
    pub(crate) fn resolved_available(&self, update_cfg: &UpdateConfig) -> Option<ReleaseInfo> {
        match &self.status {
            UpdateCheckStatus::Available(info) => Some(info.clone()),
            UpdateCheckStatus::Idle
            | UpdateCheckStatus::Checking { .. }
            | UpdateCheckStatus::Error(_) => {
                effective_cached_update(env!("CARGO_PKG_VERSION"), update_cfg)
            }
            UpdateCheckStatus::UpToDate { .. } | UpdateCheckStatus::NoReleasePublished => None,
        }
    }

    /// Computes the micro-badge for Settings sidebar `About` (mini circular progress ring while
    /// downloading, green ready dot when verified, subtle accent dot when update is available).
    pub(crate) fn sidebar_badge(&self, update_cfg: &UpdateConfig) -> SidebarAboutBadge {
        let Some(avail) = self.resolved_available(update_cfg) else {
            return SidebarAboutBadge::None;
        };
        match &self.install_state {
            UpdateInstallState::Downloading { version, progress } if version == &avail.version => {
                SidebarAboutBadge::Downloading {
                    percent: progress.percent,
                    stalled: matches!(progress.health, TransferHealth::Stalled { .. }),
                }
            }
            UpdateInstallState::ReadyToInstall(staged) if staged.version == avail.version => {
                SidebarAboutBadge::Ready
            }
            _ => SidebarAboutBadge::Dot,
        }
    }

    /// Resolves the optional footer pill (verified ready-to-install or active background download).
    pub(crate) fn footer_pill(&self, update_cfg: &UpdateConfig) -> Option<FooterUpdatePill> {
        let avail = self.resolved_available(update_cfg)?;
        match &self.install_state {
            UpdateInstallState::ReadyToInstall(staged) if staged.version == avail.version => {
                Some(FooterUpdatePill::Ready {
                    version: staged.version.clone(),
                })
            }
            UpdateInstallState::Downloading { version, progress } if version == &avail.version => {
                Some(FooterUpdatePill::Downloading {
                    version: version.clone(),
                    percent: progress.percent,
                    speed_bps: progress.speed_bps,
                    stalled: matches!(progress.health, TransferHealth::Stalled { .. }),
                })
            }
            _ => None,
        }
    }
}

pub(crate) fn is_version_skipped(version: &str, cfg: &UpdateConfig) -> bool {
    let Some(parsed) = SemVer::parse(version) else {
        return false;
    };
    cfg.skipped_version
        .as_deref()
        .and_then(SemVer::parse)
        .is_some_and(|skipped| skipped == parsed)
}

pub(crate) fn format_update_error(err: &UpdateCheckError, lang: UiLanguage) -> String {
    let t = strings(lang);
    match err {
        UpdateCheckError::RateLimited => t.about_update_err_rate_limit.to_string(),
        UpdateCheckError::Network(_) => t.about_update_err_network.to_string(),
        UpdateCheckError::Transfer(transfer) => format_transfer_error(transfer, lang),
        UpdateCheckError::InvalidResponse(_) => t.about_update_err_invalid.to_string(),
    }
}

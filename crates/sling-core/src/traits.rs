use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::{
    AppEntry, AppId, IconKey, LaunchSpec, NetworkRouteInfo, PackageManagerKind, PortableRoot,
    SlingError, SlingResult, StagedUpdate, TransferProgressTracker, UpdateProxyMode,
    UpdateTransferError,
};

/// Discovers applications from a single source (Start Menu, UWP, Scoop, Portable roots, etc.).
pub trait AppDiscoverer: Send + Sync {
    fn source_name(&self) -> &'static str;
    fn discover(&self) -> SlingResult<Vec<AppEntry>>;
}

/// Extracts raw PNG/WebP icon bytes for a target path or UWP AUMID.
pub trait IconExtractor: Send + Sync {
    fn extract_png(&self, target: &Path, key: &IconKey) -> SlingResult<Option<Vec<u8>>>;
}

/// Structured classification of an uninstall / Recycle Bin action so the UI can render
/// fully localized status messages independent of the Win32 backend crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallKind {
    PortableTrashed { label: String },
    Cancelled,
    InstallerLaunched { app_name: String },
    AppsSettingsOpened { app_name: String },
    ScoopTerminalOpened { package: String, is_global: bool },
    ScoopFallbackSettings,
    Custom,
}

/// Structured outcome of an uninstall or Recycle Bin trash request so the UI can distinguish
/// actual removal (triggers rescan), user cancellation (no rescan), and external uninstaller launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallOutcome {
    pub kind: UninstallKind,
    pub message: String,
    pub removed: bool,
    pub cancelled: bool,
}

impl UninstallOutcome {
    pub fn portable_trashed(label: impl Into<String>) -> Self {
        let label = label.into();
        let message = format!("Moved {label} to Recycle Bin");
        Self {
            kind: UninstallKind::PortableTrashed { label },
            message,
            removed: true,
            cancelled: false,
        }
    }

    pub fn cancelled_by_user() -> Self {
        Self {
            kind: UninstallKind::Cancelled,
            message: "Deletion cancelled".into(),
            removed: false,
            cancelled: true,
        }
    }

    pub fn installer_launched(app_name: impl Into<String>) -> Self {
        let app_name = app_name.into();
        let message = format!("Launched official uninstaller for {app_name}");
        Self {
            kind: UninstallKind::InstallerLaunched { app_name },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn apps_settings_opened(app_name: impl Into<String>) -> Self {
        let app_name = app_name.into();
        let message = format!("Opened Windows Installed Apps to uninstall {app_name}");
        Self {
            kind: UninstallKind::AppsSettingsOpened { app_name },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn scoop_terminal_opened(package: impl Into<String>, is_global: bool) -> Self {
        let package = package.into();
        let flag = if is_global { " -g" } else { "" };
        let message = format!("Opened terminal to confirm scoop uninstall{flag} {package}");
        Self {
            kind: UninstallKind::ScoopTerminalOpened { package, is_global },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn scoop_fallback_settings() -> Self {
        Self {
            kind: UninstallKind::ScoopFallbackSettings,
            message: "Could not identify Scoop package; opened Windows Installed Apps".into(),
            removed: false,
            cancelled: false,
        }
    }

    pub fn removed(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: true,
            cancelled: false,
        }
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: false,
            cancelled: true,
        }
    }

    pub fn launched(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: false,
            cancelled: false,
        }
    }
}

/// Launches applications with Windows portable-safe CWD and optional elevation.
pub trait AppExecutor: Send + Sync {
    fn launch(&self, spec: &LaunchSpec) -> SlingResult<()>;
    fn open_containing_folder(&self, target: &Path) -> SlingResult<()>;

    /// Safely uninstalls an installed/UWP/Scoop app or sends a portable package to Recycle Bin.
    fn uninstall_or_trash(
        &self,
        _entry: &AppEntry,
        _portable_roots: &[PortableRoot],
    ) -> SlingResult<UninstallOutcome> {
        Err(SlingError::Platform(
            "uninstall/trash is not supported by the active executor".into(),
        ))
    }
}

/// Action performed when a user activates a [`ProviderResult`] card (Enter or click).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProviderAction {
    /// Copy `copy_text` (falling back to `title`) to the system clipboard.
    #[default]
    Copy,
    /// Open a validated `http://` or `https://` URL in the default browser.
    OpenUrl(String),
    /// Open a local file or directory path via the OS shell.
    OpenPath(PathBuf),
}

/// Lightweight extension point for built-in micro-tools (calculator, web search, system commands)
/// and V2 custom providers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderResult {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub copy_text: Option<String>,
    pub action: ProviderAction,
}

impl ProviderResult {
    pub fn copy(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        copy_text: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            copy_text: Some(copy_text.into()),
            action: ProviderAction::Copy,
        }
    }

    pub fn open_url(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        let url = url.into();
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            copy_text: Some(url.clone()),
            action: ProviderAction::OpenUrl(url),
        }
    }

    pub fn open_path(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        path: PathBuf,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            copy_text: Some(path.display().to_string()),
            action: ProviderAction::OpenPath(path),
        }
    }
}

pub trait ResultProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn query(&self, input: &str) -> Vec<ProviderResult>;
}

/// Single file or directory match returned by an external instant file-search backend (e.g. Everything IPC).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSearchItem {
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
    pub size_bytes: Option<u64>,
}

/// Result batch from a non-blocking external file search query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileSearchOutcome {
    pub available: bool,
    pub total_count: u32,
    pub items: Vec<FileSearchItem>,
}

/// Platform-isolated instant file search backend (implemented via pure-Win32 Everything IPC in `sling-win`).
pub trait FileSearchBackend: Send + Sync {
    fn search_files(&self, query: &str, max_results: usize) -> FileSearchOutcome;
}

/// Ranked search hit returned by `sling-search`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub app_id: AppId,
    pub score: i32,
    pub matched_indices: Vec<usize>,
}

/// Encrypted OS-bound secret storage (implemented via Windows DPAPI in `sling-win`).
pub trait SecretStore: Send + Sync {
    fn save_secret(&self, key: &str, value: &str) -> SlingResult<()>;
    fn load_secret(&self, key: &str) -> SlingResult<Option<String>>;
    fn delete_secret(&self, key: &str) -> SlingResult<()>;
}

/// Lightweight JSON HTTP transport (implemented via native WinHTTP in `sling-win`).
pub trait JsonHttpClient: Send + Sync {
    fn post_json(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        body_json: &str,
        timeout_ms: u32,
    ) -> SlingResult<String>;

    /// Issues an HTTPS/HTTP GET request expecting a JSON/text response body (no auth header, no redirects).
    fn get_json(&self, _url: &str, _timeout_ms: u32) -> SlingResult<String> {
        Err(SlingError::Platform(
            "HTTP GET transport is not supported by this client".into(),
        ))
    }

    /// Issues an HTTPS/HTTP GET request with an optional Bearer token (used by `/v1/models` probes).
    fn get_json_with_auth(
        &self,
        url: &str,
        _bearer_token: Option<&str>,
        timeout_ms: u32,
    ) -> SlingResult<String> {
        self.get_json(url, timeout_ms)
    }

    /// Inspects the effective proxy route (`Direct` / `SystemProxy` / `PAC` / `EnvProxy`) for
    /// diagnostic UI display before or during an update request.
    fn inspect_proxy_route(&self, _https: bool, _proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
        NetworkRouteInfo::direct()
    }

    /// Issues an HTTPS/HTTP GET request honoring `proxy_mode` and cooperative cancellation,
    /// returning typed transfer diagnostics and the active route.
    fn get_json_with_options(
        &self,
        url: &str,
        timeout_ms: u32,
        proxy_mode: UpdateProxyMode,
        cancel: Option<&AtomicBool>,
    ) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
            return Err(UpdateTransferError::Cancelled);
        }
        let https = url
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"));
        let route = self.inspect_proxy_route(https, proxy_mode);
        match self.get_json(url, timeout_ms) {
            Ok(body) => Ok((body, route)),
            Err(err) => {
                if let SlingError::Platform(ref msg) = err
                    && let Some(code) = parse_leading_http_status_code(msg)
                {
                    if code == 407 {
                        return Err(UpdateTransferError::ProxyAuthRequired { route });
                    }
                    return Err(UpdateTransferError::HttpStatus { code, route });
                }
                Err(UpdateTransferError::Other {
                    detail: err.to_string(),
                    route,
                })
            }
        }
    }
}

fn parse_leading_http_status_code(err_msg: &str) -> Option<u16> {
    let after_http = err_msg.trim_start().strip_prefix("HTTP ")?;
    let digits_end = after_http.bytes().take_while(u8::is_ascii_digit).count();
    if digits_end != 3 {
        return None;
    }
    let tail = &after_http[digits_end..];
    if !tail.is_empty() && !tail.starts_with(':') && !tail.starts_with(' ') {
        return None;
    }
    after_http[..digits_end].parse::<u16>().ok()
}

/// Platform-isolated self-update downloader, SHA-256 verifier, ZIP extractor, and exit-to-install handoff.
pub trait UpdateInstaller: Send + Sync {
    /// Returns the owning package manager if `sling.exe` is managed by Scoop or WinGet.
    fn managed_by(&self) -> Option<PackageManagerKind> {
        None
    }

    /// Returns `true` when in-place self-update is permitted (writable install dir, not package-manager owned).
    fn can_self_update(&self) -> bool;

    /// Inspects the effective proxy route for a release download attempt.
    fn inspect_proxy_route(&self, _proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
        NetworkRouteInfo::direct()
    }

    /// Returns an already-downloaded and integrity-verified staged update for `version`, if present.
    fn find_staged_update(&self, _version: &str, _staging_dir: &Path) -> Option<StagedUpdate> {
        None
    }

    /// Downloads the matching release ZIP + `SHA256SUMS.txt`, verifies SHA-256, extracts and checks
    /// `sling.exe` into `staging_dir/v<version>/sling.exe`, and returns the verified `StagedUpdate`.
    fn download_and_stage(
        &self,
        version: &str,
        portable_mode: bool,
        staging_dir: &Path,
    ) -> SlingResult<StagedUpdate>;

    /// Streaming, cancellable, route-aware variant of [`Self::download_and_stage`].
    fn download_and_stage_with_progress(
        &self,
        version: &str,
        portable_mode: bool,
        staging_dir: &Path,
        proxy_mode: UpdateProxyMode,
        tracker: Option<&TransferProgressTracker>,
    ) -> Result<StagedUpdate, UpdateTransferError> {
        if tracker.is_some_and(TransferProgressTracker::is_cancelled) {
            return Err(UpdateTransferError::Cancelled);
        }
        let route = self.inspect_proxy_route(proxy_mode);
        if let Some(t) = tracker {
            t.set_route(route.clone());
        }
        self.download_and_stage(version, portable_mode, staging_dir)
            .map_err(|err| {
                let text = err.to_string();
                let lower = text.to_ascii_lowercase();
                if lower.contains("sha-256")
                    && (lower.contains("mismatch")
                        || lower.contains("verification")
                        || lower.contains("integrity"))
                {
                    UpdateTransferError::ChecksumMismatch
                } else {
                    UpdateTransferError::Other {
                        detail: text,
                        route,
                    }
                }
            })
    }

    /// Launches the staged `sling.exe --apply-update ...` helper so the caller can exit immediately
    /// for atomic replacement and relaunch.
    fn launch_apply_on_exit(&self, staged: &StagedUpdate) -> SlingResult<()>;
}

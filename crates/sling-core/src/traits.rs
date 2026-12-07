use std::path::Path;

use crate::{AppEntry, AppId, IconKey, LaunchSpec, PortableRoot, SlingError, SlingResult};

/// Discovers applications from a single source (Start Menu, UWP, Scoop, Portable roots, etc.).
pub trait AppDiscoverer: Send + Sync {
    fn source_name(&self) -> &'static str;
    fn discover(&self) -> SlingResult<Vec<AppEntry>>;
}

/// Extracts raw PNG/WebP icon bytes for a target path or UWP AUMID.
pub trait IconExtractor: Send + Sync {
    fn extract_png(&self, target: &Path, key: &IconKey) -> SlingResult<Option<Vec<u8>>>;
}

/// Launches applications with Windows portable-safe CWD and optional elevation.
pub trait AppExecutor: Send + Sync {
    fn launch(&self, spec: &LaunchSpec) -> SlingResult<()>;
    fn open_containing_folder(&self, target: &Path) -> SlingResult<()>;

    /// Safely uninstalls an installed/UWP/Scoop app or sends a portable package to Recycle Bin.
    /// Returns a human-readable Chinese status message on success.
    fn uninstall_or_trash(
        &self,
        _entry: &AppEntry,
        _portable_roots: &[PortableRoot],
    ) -> SlingResult<String> {
        Err(SlingError::Platform(
            "当前执行器不支持卸载或删除操作".into(),
        ))
    }
}

/// Lightweight extension point for built-in micro-tools (calculator, system commands) and V2 providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderResult {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub copy_text: Option<String>,
}

pub trait ResultProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn query(&self, input: &str) -> Vec<ProviderResult>;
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

/// Lightweight JSON HTTP POST transport (implemented via native WinHTTP in `sling-win`).
pub trait JsonHttpClient: Send + Sync {
    fn post_json(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        body_json: &str,
        timeout_ms: u32,
    ) -> SlingResult<String>;
}

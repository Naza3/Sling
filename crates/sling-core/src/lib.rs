//! Pure Rust core domain models, platform traits, self-portable storage paths, and config schema.

mod config;
mod diagnostics;
mod error;
mod model;
mod storage;
mod traits;

pub use config::{
    AiConfig, BackdropStyle, LanguagePreference, LauncherLayoutMode, ResidencyMode, SlingConfig,
    ThemePreference, UiLanguage,
};
pub use diagnostics::{
    DiagnosticSummaryInput, MAX_LOG_BYTES, RollingFileLogger, format_diagnostic_summary,
    format_utc_timestamp, init_file_logger, install_panic_hook, log_error, log_info, log_warn,
};
pub use error::{SlingError, SlingResult};
pub use model::{
    AppEntry, AppId, IconKey, LaunchSpec, PortableRoot, ScoreBreakdown, SourceKind, UserOverride,
    ViewMode,
};
pub use storage::{StorageMode, StoragePaths};
pub use traits::{
    AppDiscoverer, AppExecutor, IconExtractor, JsonHttpClient, ProviderResult, ResultProvider,
    SearchHit, SecretStore, UninstallOutcome,
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn portable_app_id_normalizes_separators_and_case() {
        let id = AppId::portable("usb01", r"PotPlayer\PotPlayerMini64.EXE");
        assert_eq!(
            id.as_str(),
            "portable::usb01::potplayer/potplayermini64.exe"
        );
    }

    #[test]
    fn launch_spec_defaults_cwd_to_exe_parent() {
        let spec = LaunchSpec {
            target_path: PathBuf::from(r"D:\Portable\PotPlayer\PotPlayerMini64.exe"),
            working_dir: None,
            args: vec![],
            run_as_admin: false,
        };
        assert_eq!(
            spec.effective_working_dir(),
            Some(PathBuf::from(r"D:\Portable\PotPlayer"))
        );
    }

    #[test]
    fn score_breakdown_sums_all_components() {
        let s = ScoreBreakdown {
            pe_gui_points: 40,
            icon_points: 25,
            version_info_points: 10,
            name_affinity_points: 20,
            depth_points: 15,
            metadata_override_points: 0,
        };
        assert_eq!(s.total(), 110);
    }
}

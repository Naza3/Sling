//! Pure Rust core domain models, platform traits, self-portable storage paths, and config schema.

mod ai_config;
mod categories;
mod config;
mod config_types;
mod diagnostics;
mod error;
mod model;
mod storage;
mod traits;
mod uninstall;
mod update;
mod update_install;
mod update_speed;
mod update_transfer;
mod web_shortcuts;

pub use ai_config::{
    AI_GATEWAY_PRESETS, AiConfidence, AiConfig, AiGatewayPreset, AiReasoningEffort, AiWebLookupMode,
};
pub use categories::{
    CategoryDef, UNCATEGORIZED_ID, default_categories, is_boilerplate_category_name,
    legacy_synonyms_for_slug, normalize_category_id, resolve_category, uncategorized_label,
};
pub use config::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, ResidencyMode,
    SettingsWindowBounds, SlingConfig, ThemePreference, UiLanguage,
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
pub use storage::{
    StorageMode, StoragePaths, normalize_windows_path, path_has_prefix_normalized,
    push_normalized_path_variants,
};
pub use traits::{
    AppDiscoverer, AppExecutor, FileSearchBackend, FileSearchItem, FileSearchOutcome,
    IconExtractor, JsonHttpClient, ProviderAction, ProviderResult, ResultProvider, SearchHit,
    SecretStore, UpdateInstaller,
};
pub use uninstall::{
    CloseProcessOutcome, ProcessCloseMode, ProcessDisplayGroup, RunningProcessInfo, UninstallKind,
    UninstallOptions, UninstallOutcome, group_running_processes,
};
pub use update::{
    GITHUB_RELEASES_LATEST_API, GITHUB_RELEASES_PAGE_URL, GITHUB_REPO_SLUG, ReleaseInfo, SemVer,
    UPDATE_CHECK_INTERVAL_SECS, UpdateCheckError, UpdateCheckOutcome, UpdateConfig,
    current_unix_epoch_secs, effective_cached_update, extract_iso_date_prefix,
    is_trusted_release_url, is_update_check_due, sanitize_release_url,
};
pub use update_install::{
    PackageManagerKind, StagedUpdate, detect_package_manager_for_exe, is_safe_apply_update_target,
    is_trusted_github_cdn_url, is_trusted_release_asset_url, is_valid_sha256_hex,
    parse_sha256sums_for_asset, release_asset_download_url, release_asset_filename,
    release_checksums_url,
};
pub use update_speed::{
    CHECK_SLOW_WARN_SECS, DOWNLOAD_SLOW_THRESHOLD_BPS, DOWNLOAD_SLOW_WARN_SECS,
    DOWNLOAD_SPEED_WINDOW_MS, DOWNLOAD_SPEED_ZERO_IDLE_MS, DOWNLOAD_STALL_WARN_SECS, SpeedMeter,
    UpdateDownloadProgress, format_bytes_compact, format_eta_compact, format_speed_compact,
};
pub use update_transfer::{
    NetworkRouteInfo, ProxyRouteKind, RawTransferSnapshot, TransferHealth, TransferProgressTracker,
    UpdateProxyMode, UpdateTransferError, UpdateTransferStage,
};
pub use web_shortcuts::{
    EverythingConfig, ResolvedWebQuery, WebShortcut, WebShortcutError, default_web_shortcuts,
    is_safe_local_file_path, is_safe_web_url, match_everything_query, match_web_query,
    percent_encode_query, validate_web_shortcut,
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

    #[test]
    fn repo_deny_toml_and_winget_manifests_stay_valid_and_version_synced() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");

        // 1. Validate deny.toml parses cleanly as TOML with all required supply-chain tables.
        let deny_raw =
            std::fs::read_to_string(repo_root.join("deny.toml")).expect("read workspace deny.toml");
        let deny_val: toml::Value = toml::from_str(&deny_raw).expect("valid deny.toml");
        for section in ["graph", "advisories", "licenses", "bans", "sources"] {
            assert!(
                deny_val.get(section).is_some(),
                "deny.toml must configure [{section}]"
            );
        }
        assert_eq!(
            deny_val
                .get("advisories")
                .and_then(|a| a.get("unmaintained"))
                .and_then(toml::Value::as_str),
            Some("workspace"),
            "deny.toml must scope unmaintained checks to direct workspace crates"
        );
        assert_eq!(
            deny_val
                .get("licenses")
                .and_then(|l| l.get("private"))
                .and_then(|p| p.get("ignore"))
                .and_then(toml::Value::as_bool),
            Some(true),
            "deny.toml must skip unpublished workspace crates using custom LICENSE"
        );
        assert_eq!(
            deny_val
                .get("bans")
                .and_then(|b| b.get("allow-wildcard-paths"))
                .and_then(toml::Value::as_bool),
            Some(true),
            "deny.toml must allow private (publish = false) internal workspace path dependencies"
        );

        let license_text =
            std::fs::read_to_string(repo_root.join("LICENSE")).expect("read workspace LICENSE");
        assert!(
            license_text.contains("SPDX-License-Identifier: LicenseRef-MITNC-1.0"),
            "root LICENSE must carry MITNC-1.0 identifier"
        );
        assert!(
            !repo_root.join("LICENSE-MIT").exists() && !repo_root.join("LICENSE-APACHE").exists(),
            "legacy dual-license files must be removed"
        );
        assert_eq!(
            deny_val
                .get("sources")
                .and_then(|s| s.get("unknown-registry"))
                .and_then(toml::Value::as_str),
            Some("deny")
        );

        // 2. Validate WinGet multi-file manifests stay version-synced and use standard ZIP
        // (so `winget upgrade` never wipes self-portable `data/`).
        let ver = env!("CARGO_PKG_VERSION");
        let winget_dir = repo_root.join("packaging").join("winget");
        let expected_files = [
            ("Sling.Sling.yaml", "ManifestType: version"),
            ("Sling.Sling.installer.yaml", "ManifestType: installer"),
            (
                "Sling.Sling.locale.en-US.yaml",
                "ManifestType: defaultLocale",
            ),
            ("Sling.Sling.locale.zh-CN.yaml", "ManifestType: locale"),
        ];
        for (file, manifest_type) in expected_files {
            let body = std::fs::read_to_string(winget_dir.join(file))
                .unwrap_or_else(|e| panic!("read packaging/winget/{file}: {e}"));
            assert!(
                body.contains("PackageIdentifier: Sling.Sling"),
                "{file} missing PackageIdentifier"
            );
            assert!(
                body.contains(&format!("PackageVersion: {ver}")),
                "{file} must match Cargo workspace version {ver}"
            );
            assert!(
                body.contains(manifest_type),
                "{file} missing '{manifest_type}'"
            );
            assert!(
                body.contains("ManifestVersion: 1.10.0"),
                "{file} missing ManifestVersion 1.10.0"
            );
            if file.contains(".locale.") {
                assert!(
                    body.contains("License: MITNC-1.0"),
                    "{file} must declare MITNC-1.0 license"
                );
                assert!(
                    body.contains("LicenseUrl: https://github.com/Naza3/Sling/blob/main/LICENSE"),
                    "{file} LicenseUrl must point to root LICENSE"
                );
            }
        }

        let installer = std::fs::read_to_string(winget_dir.join("Sling.Sling.installer.yaml"))
            .expect("read installer manifest");
        assert!(installer.contains("InstallerType: zip"));
        assert!(installer.contains("NestedInstallerType: portable"));
        assert!(installer.contains("RelativeFilePath: sling.exe"));
        assert!(installer.contains("PortableCommandAlias: sling"));
        assert!(
            installer.contains(&format!("sling-v{ver}-windows-x64.zip")),
            "WinGet installer must target standard ZIP so upgrades preserve %LOCALAPPDATA%\\Sling"
        );
        assert!(
            !installer.contains("-portable.zip"),
            "WinGet installer must not point to -portable.zip"
        );
    }
}

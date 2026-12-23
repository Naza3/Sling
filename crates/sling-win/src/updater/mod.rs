pub mod apply;
pub mod cleanup;
pub mod sha256;
pub mod zip_extract;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use sling_core::{
    NetworkRouteInfo, PackageManagerKind, SemVer, SlingError, SlingResult, StagedUpdate,
    TransferProgressTracker, UpdateInstaller, UpdateProxyMode, UpdateTransferError,
    UpdateTransferStage, detect_package_manager_for_exe, is_safe_apply_update_target,
    is_trusted_github_cdn_url, is_trusted_release_asset_url, is_valid_sha256_hex,
    parse_sha256sums_for_asset, release_asset_download_url, release_asset_filename,
    release_checksums_url,
};

use self::apply::{APPLY_UPDATE_FLAG, current_process_creation_time_100ns};
use self::sha256::sha256_hex;
use self::zip_extract::{MAX_STAGED_EXE_BYTES, extract_sling_exe_from_zip, is_valid_host_pe};
use crate::http::{
    DownloadTimeouts, StreamDownloadOptions, download_bytes_streaming_with_cache,
    inspect_windows_proxy_route,
};
use crate::scoop::scoop_roots;

const MAX_CHECKSUMS_BYTES: usize = 64 * 1024;
const CHECKSUMS_TIMEOUTS: DownloadTimeouts = DownloadTimeouts {
    resolve_ms: 5_000,
    connect_ms: 8_000,
    send_ms: 8_000,
    receive_ms: 12_000,
};
const ASSET_TIMEOUTS: DownloadTimeouts = DownloadTimeouts {
    resolve_ms: 5_000,
    connect_ms: 8_000,
    send_ms: 10_000,
    receive_ms: 20_000,
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Native Windows self-update installer: downloads verified GitHub Release ZIP + `SHA256SUMS.txt`
/// via WinHTTP, verifies SHA-256 via Windows CNG (`bcrypt.dll`), extracts only `sling.exe` in
/// memory, and hands off exit-to-install to the staged `sling.exe --apply-update` self-helper.
#[derive(Clone, Debug, Default)]
pub struct WinUpdateInstaller;

impl WinUpdateInstaller {
    pub fn new() -> Self {
        Self
    }
}

impl UpdateInstaller for WinUpdateInstaller {
    fn managed_by(&self) -> Option<PackageManagerKind> {
        let exe = std::env::current_exe().ok()?;
        detect_package_manager_with_scoop_roots(&exe, &scoop_roots())
    }

    fn can_self_update(&self) -> bool {
        if self.managed_by().is_some() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if !is_safe_apply_update_target(&exe) {
            return false;
        }
        let Some(dir) = exe.parent() else {
            return false;
        };
        is_directory_writable(dir)
    }

    fn inspect_proxy_route(&self, proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
        inspect_windows_proxy_route(true, proxy_mode)
    }

    fn find_staged_update(&self, version: &str, staging_dir: &Path) -> Option<StagedUpdate> {
        let ver = SemVer::parse(version)?;
        let norm_ver = ver.to_string();
        let ver_dir = staging_dir.join(format!("v{norm_ver}"));
        let staged_exe = ver_dir.join("sling.exe");
        let hash_file = ver_dir.join("sha256.txt");

        let saved_hash = fs::read_to_string(&hash_file)
            .ok()?
            .trim()
            .to_ascii_lowercase();
        if !is_valid_sha256_hex(&saved_hash) {
            return None;
        }
        let exe_bytes = fs::read(&staged_exe).ok()?;
        if exe_bytes.len() > MAX_STAGED_EXE_BYTES || !is_valid_host_pe(&exe_bytes) {
            return None;
        }
        let actual_hash = sha256_hex(&exe_bytes).ok()?;
        if actual_hash != saved_hash {
            return None;
        }
        Some(StagedUpdate {
            version: norm_ver,
            staged_exe,
            sha256_hex: actual_hash,
        })
    }

    fn download_and_stage(
        &self,
        version: &str,
        portable_mode: bool,
        staging_dir: &Path,
    ) -> SlingResult<StagedUpdate> {
        self.download_and_stage_with_progress(
            version,
            portable_mode,
            staging_dir,
            UpdateProxyMode::Auto,
            None,
        )
        .map_err(|err| SlingError::Platform(format!("{err:?}")))
    }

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
        let ver = SemVer::parse(version).ok_or_else(|| {
            UpdateTransferError::InvalidPayload(format!("invalid target update version: {version}"))
        })?;
        let norm_ver = ver.to_string();
        if let Some(existing) = self.find_staged_update(&norm_ver, staging_dir) {
            return Ok(existing);
        }

        let asset_name = release_asset_filename(&norm_ver, portable_mode).ok_or_else(|| {
            UpdateTransferError::InvalidPayload("failed to resolve release asset name".into())
        })?;
        let asset_url = release_asset_download_url(&norm_ver, portable_mode).ok_or_else(|| {
            UpdateTransferError::InvalidPayload("failed to resolve release asset URL".into())
        })?;
        let sums_url = release_checksums_url(&norm_ver).ok_or_else(|| {
            UpdateTransferError::InvalidPayload("failed to resolve SHA256SUMS URL".into())
        })?;

        if !is_trusted_release_asset_url(&asset_url) || !is_trusted_release_asset_url(&sums_url) {
            return Err(UpdateTransferError::InvalidPayload(
                "release download URL failed allowlist validation".into(),
            ));
        }

        if let Some(t) = tracker {
            t.set_route(self.inspect_proxy_route(proxy_mode));
            t.set_stage(UpdateTransferStage::FetchingChecksums);
        }
        let sums_opts = StreamDownloadOptions {
            max_bytes: MAX_CHECKSUMS_BYTES,
            timeouts: CHECKSUMS_TIMEOUTS,
            proxy_mode,
            tracker,
            track_payload_progress: false,
        };
        let mut cached_env_proxy: Option<String> = None;
        let sums_bytes = download_bytes_streaming_with_cache(
            &sums_url,
            &sums_opts,
            &mut cached_env_proxy,
            is_allowed_release_redirect,
        )?;
        let sums_text = String::from_utf8_lossy(&sums_bytes);
        let expected_zip_hash =
            parse_sha256sums_for_asset(&sums_text, &asset_name).ok_or_else(|| {
                UpdateTransferError::InvalidPayload(format!(
                    "SHA256SUMS.txt does not contain a valid digest for {asset_name}"
                ))
            })?;

        if let Some(t) = tracker {
            t.set_stage(UpdateTransferStage::Connecting);
        }
        let asset_opts = StreamDownloadOptions {
            max_bytes: MAX_STAGED_EXE_BYTES,
            timeouts: ASSET_TIMEOUTS,
            proxy_mode,
            tracker,
            track_payload_progress: true,
        };
        let zip_bytes = download_bytes_streaming_with_cache(
            &asset_url,
            &asset_opts,
            &mut cached_env_proxy,
            is_allowed_release_redirect,
        )?;
        if tracker.is_some_and(TransferProgressTracker::is_cancelled) {
            return Err(UpdateTransferError::Cancelled);
        }

        if let Some(t) = tracker {
            t.set_stage(UpdateTransferStage::Verifying);
        }
        let actual_zip_hash = sha256_hex(&zip_bytes)
            .map_err(|e| UpdateTransferError::InvalidPayload(e.to_string()))?;
        if actual_zip_hash != expected_zip_hash {
            return Err(UpdateTransferError::ChecksumMismatch);
        }

        stage_verified_zip_bytes(&norm_ver, &zip_bytes, staging_dir)
            .map_err(|e| UpdateTransferError::InvalidPayload(e.to_string()))
    }

    fn launch_apply_on_exit(&self, staged: &StagedUpdate) -> SlingResult<()> {
        if self.managed_by().is_some() {
            return Err(SlingError::Platform(
                "package-manager installation cannot run in-place self-update".into(),
            ));
        }
        let current_exe = std::env::current_exe().map_err(|source| SlingError::IoPath {
            path: PathBuf::from("<current_exe>"),
            source,
        })?;
        if !is_safe_apply_update_target(&current_exe) {
            return Err(SlingError::Platform(
                "current executable location is not eligible for in-place self-update".into(),
            ));
        }

        // Re-verify staged binary PE + SHA-256 right before spawning (helper also re-verifies `--sha256`).
        let exe_bytes = fs::read(&staged.staged_exe).map_err(|source| SlingError::IoPath {
            path: staged.staged_exe.clone(),
            source,
        })?;
        if !is_valid_host_pe(&exe_bytes) {
            return Err(SlingError::Platform(
                "staged sling.exe failed host-architecture PE header verification".into(),
            ));
        }
        let actual_hash = sha256_hex(&exe_bytes)?;
        if actual_hash != staged.sha256_hex {
            return Err(SlingError::Platform(
                "staged sling.exe integrity check failed before install".into(),
            ));
        }

        let pid_str = std::process::id().to_string();
        let mut cmd = Command::new(&staged.staged_exe);
        cmd.args([APPLY_UPDATE_FLAG, "--pid", &pid_str, "--target"])
            .arg(&current_exe)
            .args(["--sha256", &staged.sha256_hex]);
        if let Some(created) = current_process_creation_time_100ns() {
            cmd.args(["--parent-created", &created.to_string()]);
        }
        if let Some(stage_dir) = staged.staged_exe.parent() {
            cmd.current_dir(stage_dir);
        }
        cmd.spawn().map_err(|source| SlingError::IoPath {
            path: staged.staged_exe.clone(),
            source,
        })?;
        Ok(())
    }
}

fn detect_package_manager_with_scoop_roots(
    exe: &Path,
    roots: &[PathBuf],
) -> Option<PackageManagerKind> {
    if let Some(pm) = detect_package_manager_for_exe(exe) {
        return Some(pm);
    }
    let canon_exe = fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let exe_norm = canon_exe
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    for root in roots {
        let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        let root_norm = canon_root
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if !root_norm.is_empty()
            && exe_norm
                .strip_prefix(&root_norm)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return Some(PackageManagerKind::Scoop);
        }
    }
    None
}

fn is_allowed_release_redirect(url: &str) -> bool {
    is_trusted_release_asset_url(url) || is_trusted_github_cdn_url(url)
}

fn is_directory_writable(dir: &Path) -> bool {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(".sling-write-probe-{}-{seq}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            // Explicitly close handle before deletion so FAT32/exFAT USB drives never fail with sharing violation.
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn stage_verified_zip_bytes(
    norm_ver: &str,
    zip_bytes: &[u8],
    staging_dir: &Path,
) -> SlingResult<StagedUpdate> {
    let exe_bytes = extract_sling_exe_from_zip(zip_bytes)?;
    let exe_hash = sha256_hex(&exe_bytes)?;

    let ver_dir = staging_dir.join(format!("v{norm_ver}"));
    fs::create_dir_all(&ver_dir).map_err(|source| SlingError::IoPath {
        path: ver_dir.clone(),
        source,
    })?;

    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_exe = ver_dir.join(format!("sling.exe.tmp.{pid}.{seq}"));
    let final_exe = ver_dir.join("sling.exe");
    let tmp_hash = ver_dir.join(format!("sha256.txt.tmp.{pid}.{seq}"));
    let hash_file = ver_dir.join("sha256.txt");

    let write_and_replace = |tmp: &Path, dst: &Path, content: &[u8]| -> SlingResult<()> {
        if let Err(source) = fs::write(tmp, content) {
            let _ = fs::remove_file(tmp);
            return Err(SlingError::IoPath {
                path: tmp.to_path_buf(),
                source,
            });
        }
        let _ = fs::remove_file(dst);
        if let Err(source) = fs::rename(tmp, dst) {
            let _ = fs::remove_file(tmp);
            return Err(SlingError::IoPath {
                path: dst.to_path_buf(),
                source,
            });
        }
        Ok(())
    };

    write_and_replace(&tmp_exe, &final_exe, &exe_bytes)?;
    write_and_replace(&tmp_hash, &hash_file, format!("{exe_hash}\n").as_bytes())?;

    Ok(StagedUpdate {
        version: norm_ver.to_string(),
        staged_exe: final_exe,
        sha256_hex: exe_hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::zip_extract::make_valid_host_pe_bytes;

    #[test]
    fn find_staged_update_verifies_on_disk_sha256_and_rejects_tampering() {
        let tmp = tempfile::tempdir().unwrap();
        let ver_dir = tmp.path().join("v0.2.0");
        fs::create_dir_all(&ver_dir).unwrap();

        let mut valid_pe = make_valid_host_pe_bytes(0x33);
        let hash = sha256_hex(&valid_pe).unwrap();
        fs::write(ver_dir.join("sling.exe"), &valid_pe).unwrap();
        fs::write(ver_dir.join("sha256.txt"), format!("{hash}\n")).unwrap();

        let installer = WinUpdateInstaller::new();
        let staged = installer
            .find_staged_update("0.2.0", tmp.path())
            .expect("valid staged update must be found");
        assert_eq!(staged.version, "0.2.0");
        assert_eq!(staged.sha256_hex, hash);

        // Tamper 1 byte -> must fail integrity re-verification.
        valid_pe[90] ^= 0xFF;
        fs::write(ver_dir.join("sling.exe"), &valid_pe).unwrap();
        assert!(installer.find_staged_update("0.2.0", tmp.path()).is_none());
    }

    #[test]
    fn writable_probe_leaves_no_files_and_custom_scoop_root_is_detected() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(is_directory_writable(tmp.path()));
        assert!(is_directory_writable(tmp.path()));
        let leftover: Vec<_> = fs::read_dir(tmp.path()).unwrap().collect();
        assert!(
            leftover.is_empty(),
            "write probe must leave zero files behind"
        );

        let custom_scoop = tmp.path().join("Tools");
        let exe = custom_scoop
            .join("apps")
            .join("sling")
            .join("current")
            .join("sling.exe");
        assert_eq!(
            detect_package_manager_with_scoop_roots(&exe, std::slice::from_ref(&custom_scoop)),
            Some(PackageManagerKind::Scoop)
        );
    }
}

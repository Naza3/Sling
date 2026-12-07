use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use sling_core::{SecretStore, SlingError, SlingResult};

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
const ENTROPY_BYTES: &[u8] = b"sling-dpapi-v1-secret-entropy";

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *mut c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;

    fn CryptUnprotectData(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *mut c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
}

/// RAII wrapper for a `LocalAlloc`-allocated DPAPI buffer; optionally zeroes memory before freeing.
struct LocalBlobGuard {
    blob: DataBlob,
    zero_on_drop: bool,
}

impl LocalBlobGuard {
    fn as_slice(&self) -> &[u8] {
        if self.blob.pb_data.is_null() || self.blob.cb_data == 0 {
            &[]
        } else {
            // SAFETY: `pb_data` was populated by `CryptProtectData`/`CryptUnprotectData`
            // with `cb_data` valid bytes and stays alive until `Drop` calls `LocalFree`.
            unsafe { std::slice::from_raw_parts(self.blob.pb_data, self.blob.cb_data as usize) }
        }
    }
}

impl Drop for LocalBlobGuard {
    fn drop(&mut self) {
        if !self.blob.pb_data.is_null() {
            if self.zero_on_drop && self.blob.cb_data > 0 {
                // SAFETY: `pb_data` points to `cb_data` writable bytes owned by this guard.
                unsafe {
                    ptr::write_bytes(self.blob.pb_data, 0, self.blob.cb_data as usize);
                }
            }
            // SAFETY: `pb_data` was allocated by Windows DPAPI via `LocalAlloc`.
            unsafe {
                LocalFree(self.blob.pb_data.cast());
            }
            self.blob.pb_data = ptr::null_mut();
            self.blob.cb_data = 0;
        }
    }
}

/// Encrypts secrets using Windows DPAPI (`CryptProtectData`) bound to the current Windows user
/// account and stores ciphertext blobs under `<data_root>/secrets/<key>.dpapi`.
#[derive(Clone, Debug)]
pub struct DpapiSecretStore {
    secrets_dir: PathBuf,
}

impl DpapiSecretStore {
    pub fn new(data_root: &Path) -> Self {
        Self {
            secrets_dir: data_root.join("secrets"),
        }
    }

    fn path_for(&self, key: &str) -> SlingResult<PathBuf> {
        let valid = !key.is_empty()
            && key.len() <= 64
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !valid {
            return Err(SlingError::Platform(format!(
                "invalid secret key identifier: {key}"
            )));
        }
        Ok(self.secrets_dir.join(format!("{key}.dpapi")))
    }

    pub fn has_secret(&self, key: &str) -> bool {
        self.path_for(key).is_ok_and(|p| p.is_file())
    }
}

impl SecretStore for DpapiSecretStore {
    fn save_secret(&self, key: &str, value: &str) -> SlingResult<()> {
        let path = self.path_for(key)?;
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return self.delete_secret(key);
        }
        let ciphertext = dpapi_protect(trimmed.as_bytes())?;
        fs::create_dir_all(&self.secrets_dir).map_err(|source| SlingError::IoPath {
            path: self.secrets_dir.clone(),
            source,
        })?;
        fs::write(&path, ciphertext).map_err(|source| SlingError::IoPath { path, source })
    }

    fn load_secret(&self, key: &str) -> SlingResult<Option<String>> {
        let path = self.path_for(key)?;
        if !path.is_file() {
            return Ok(None);
        }
        let encrypted = fs::read(&path).map_err(|source| SlingError::IoPath { path, source })?;
        if encrypted.is_empty() {
            return Ok(None);
        }
        let plain = dpapi_unprotect(&encrypted)?;
        let decoded = String::from_utf8(plain)
            .map_err(|e| SlingError::Platform(format!("DPAPI secret is not UTF-8: {e}")))?;
        Ok(Some(decoded))
    }

    fn delete_secret(&self, key: &str) -> SlingResult<()> {
        let path = self.path_for(key)?;
        if path.exists() {
            fs::remove_file(&path).map_err(|source| SlingError::IoPath { path, source })?;
        }
        Ok(())
    }
}

fn dpapi_protect(plaintext: &[u8]) -> SlingResult<Vec<u8>> {
    let mut entropy = ENTROPY_BYTES.to_vec();
    let mut input = plaintext.to_vec();
    let in_blob = DataBlob {
        cb_data: u32::try_from(input.len())
            .map_err(|_| SlingError::Platform("secret payload too large".into()))?,
        pb_data: input.as_mut_ptr(),
    };
    let entropy_blob = DataBlob {
        cb_data: entropy.len() as u32,
        pb_data: entropy.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: ptr::null_mut(),
    };

    // SAFETY: `in_blob` and `entropy_blob` point to valid initialized buffers for the duration
    // of the call; `out_blob` is immediately wrapped in `LocalBlobGuard` to guarantee `LocalFree`.
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            ptr::null(),
            &entropy_blob,
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    input.fill(0);
    if ok == 0 {
        return Err(SlingError::Platform("CryptProtectData failed".into()));
    }
    let guard = LocalBlobGuard {
        blob: out_blob,
        zero_on_drop: false,
    };
    Ok(guard.as_slice().to_vec())
}

fn dpapi_unprotect(ciphertext: &[u8]) -> SlingResult<Vec<u8>> {
    let mut entropy = ENTROPY_BYTES.to_vec();
    let mut input = ciphertext.to_vec();
    let in_blob = DataBlob {
        cb_data: u32::try_from(input.len())
            .map_err(|_| SlingError::Platform("encrypted payload too large".into()))?,
        pb_data: input.as_mut_ptr(),
    };
    let entropy_blob = DataBlob {
        cb_data: entropy.len() as u32,
        pb_data: entropy.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: ptr::null_mut(),
    };

    // SAFETY: `in_blob` and `entropy_blob` point to valid initialized buffers for the call;
    // `out_blob` is immediately wrapped in `LocalBlobGuard` (which zeroes and frees it on drop).
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            ptr::null_mut(),
            &entropy_blob,
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err(SlingError::Platform(
            "CryptUnprotectData failed (blob corrupted or created under another Windows user)"
                .into(),
        ));
    }
    let guard = LocalBlobGuard {
        blob: out_blob,
        zero_on_drop: true,
    };
    Ok(guard.as_slice().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_secret_store_encrypts_on_disk_and_roundtrips() {
        let tmp = tempfile::tempdir().unwrap();
        let store = DpapiSecretStore::new(tmp.path());

        assert_eq!(store.load_secret("ai_api_key").unwrap(), None);
        assert!(!store.has_secret("ai_api_key"));

        let secret = "sk-sling-test-9876543210-privacy";
        store.save_secret("ai_api_key", secret).unwrap();
        assert!(store.has_secret("ai_api_key"));

        // Verify raw file on disk does NOT contain plaintext secret bytes!
        let disk_bytes = fs::read(tmp.path().join("secrets").join("ai_api_key.dpapi")).unwrap();
        assert!(
            !disk_bytes
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "DPAPI blob on disk must never contain plaintext API key"
        );

        assert_eq!(
            store.load_secret("ai_api_key").unwrap().as_deref(),
            Some(secret)
        );

        store.delete_secret("ai_api_key").unwrap();
        assert_eq!(store.load_secret("ai_api_key").unwrap(), None);
    }

    #[test]
    fn dpapi_secret_store_rejects_path_traversal_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let store = DpapiSecretStore::new(tmp.path());
        assert!(store.save_secret("../evil", "abc").is_err());
        assert!(store.load_secret("a/b").is_err());
    }
}

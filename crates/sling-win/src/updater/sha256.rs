use std::ffi::c_void;
use std::ptr;

use sling_core::{SlingError, SlingResult};

type BcryptAlgHandle = *mut c_void;
type BcryptHashHandle = *mut c_void;
type NtStatus = i32;

const SHA256_DIGEST_LEN: usize = 32;
const HASH_CHUNK_BYTES: usize = 16 * 1024 * 1024;

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        ph_algorithm: *mut BcryptAlgHandle,
        psz_alg_id: *const u16,
        psz_implementation: *const u16,
        dw_flags: u32,
    ) -> NtStatus;

    fn BCryptCloseAlgorithmProvider(h_algorithm: BcryptAlgHandle, dw_flags: u32) -> NtStatus;

    fn BCryptCreateHash(
        h_algorithm: BcryptAlgHandle,
        ph_hash: *mut BcryptHashHandle,
        pb_hash_object: *mut u8,
        cb_hash_object: u32,
        pb_secret: *const u8,
        cb_secret: u32,
        dw_flags: u32,
    ) -> NtStatus;

    fn BCryptHashData(
        h_hash: BcryptHashHandle,
        pb_input: *const u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> NtStatus;

    fn BCryptFinishHash(
        h_hash: BcryptHashHandle,
        pb_output: *mut u8,
        cb_output: u32,
        dw_flags: u32,
    ) -> NtStatus;

    fn BCryptDestroyHash(h_hash: BcryptHashHandle) -> NtStatus;
}

struct AlgGuard(BcryptAlgHandle);

impl Drop for AlgGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned CNG algorithm handle returned by `BCryptOpenAlgorithmProvider`.
            unsafe {
                let _ = BCryptCloseAlgorithmProvider(self.0, 0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

struct HashGuard(BcryptHashHandle);

impl Drop for HashGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned CNG hash handle returned by `BCryptCreateHash`.
            unsafe {
                let _ = BCryptDestroyHash(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

/// Computes the lowercase 64-character hex SHA-256 digest of `data` using Windows native CNG (`bcrypt.dll`).
pub fn sha256_hex(data: &[u8]) -> SlingResult<String> {
    let alg_id: Vec<u16> = "SHA256\0".encode_utf16().collect();
    let mut alg_handle: BcryptAlgHandle = ptr::null_mut();
    // SAFETY: `alg_handle` is a writable out-pointer and `alg_id` is NUL-terminated UTF-16.
    let st =
        unsafe { BCryptOpenAlgorithmProvider(&mut alg_handle, alg_id.as_ptr(), ptr::null(), 0) };
    if st < 0 || alg_handle.is_null() {
        return Err(SlingError::Platform(format!(
            "BCryptOpenAlgorithmProvider(SHA256) failed: 0x{:08X}",
            st as u32
        )));
    }
    let alg = AlgGuard(alg_handle);

    let mut hash_handle: BcryptHashHandle = ptr::null_mut();
    // SAFETY: `alg.0` is valid; passing null hash-object buffer instructs CNG to manage its own buffer.
    let st = unsafe {
        BCryptCreateHash(
            alg.0,
            &mut hash_handle,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            0,
        )
    };
    if st < 0 || hash_handle.is_null() {
        return Err(SlingError::Platform(format!(
            "BCryptCreateHash(SHA256) failed: 0x{:08X}",
            st as u32
        )));
    }
    let hash = HashGuard(hash_handle);

    for chunk in data.chunks(HASH_CHUNK_BYTES) {
        // SAFETY: `hash.0` is valid and `chunk` stays valid for `chunk.len()` bytes.
        let st = unsafe { BCryptHashData(hash.0, chunk.as_ptr(), chunk.len() as u32, 0) };
        if st < 0 {
            return Err(SlingError::Platform(format!(
                "BCryptHashData failed: 0x{:08X}",
                st as u32
            )));
        }
    }

    let mut digest = [0u8; SHA256_DIGEST_LEN];
    // SAFETY: `hash.0` is valid and `digest` holds exact `SHA256_DIGEST_LEN` writable bytes.
    let st = unsafe { BCryptFinishHash(hash.0, digest.as_mut_ptr(), digest.len() as u32, 0) };
    if st < 0 {
        return Err(SlingError::Platform(format!(
            "BCryptFinishHash failed: 0x{:08X}",
            st as u32
        )));
    }

    let mut hex = String::with_capacity(SHA256_DIGEST_LEN * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_nist_sha256_test_vectors() {
        assert_eq!(
            sha256_hex(b"").unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").unwrap(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // NIST 1,000,000 'a' vector verifies large buffer continuity.
        let one_million_a = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256_hex(&one_million_a).unwrap(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }
}

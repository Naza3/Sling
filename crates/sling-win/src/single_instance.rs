use sling_core::{SlingError, SlingResult};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, RegisterWindowMessageW,
};
use windows::core::HSTRING;

const MUTEX_NAME: &str = "Local\\SlingLauncherSingleInstanceMutex";
pub const WAKE_MESSAGE_NAME: &str = "SlingLauncherWakeExistingInstance";

/// Holds the process-wide Windows named Mutex ensuring only one Sling instance runs.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

// SAFETY: Windows Mutex HANDLE is owned exclusively by this guard and closed only on Drop.
unsafe impl Send for SingleInstanceGuard {}
// SAFETY: No shared interior mutation occurs through &SingleInstanceGuard.
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    /// Acquires the single-instance Mutex.
    /// Returns `Ok(Some(guard))` if this is the primary instance, or `Ok(None)` after
    /// signaling the already-running instance to show its window.
    pub fn acquire_or_wake() -> SlingResult<Option<Self>> {
        let name = HSTRING::from(MUTEX_NAME);
        // SAFETY: Standard Win32 CreateMutexW call with valid UTF-16 HSTRING.
        let handle = unsafe {
            CreateMutexW(None, false, &name)
                .map_err(|e| SlingError::Platform(format!("CreateMutexW failed: {e}")))?
        };

        // SAFETY: Immediately read GetLastError following CreateMutexW.
        let already_exists = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
        if already_exists {
            // SAFETY: Close duplicate handle and broadcast wake message to primary instance.
            unsafe {
                let _ = CloseHandle(handle);
                let msg = wake_message_id();
                if msg != 0 {
                    let _ = PostMessageW(Some(HWND_BROADCAST), msg, WPARAM(0), LPARAM(0));
                }
            }
            return Ok(None);
        }

        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: Owns the Mutex HANDLE returned by CreateMutexW.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

pub fn wake_message_id() -> u32 {
    let name = HSTRING::from(WAKE_MESSAGE_NAME);
    // SAFETY: Standard Win32 RegisterWindowMessageW call.
    unsafe { RegisterWindowMessageW(&name) }
}

use std::os::windows::process::CommandExt;
use std::process::Command;

use sling_core::{SlingError, SlingResult};
use windows::Win32::Foundation::E_UNEXPECTED;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const CMD_LOCK: &str = "sling://cmd/lock";
pub const CMD_SLEEP: &str = "sling://cmd/sleep";
pub const CMD_RESTART_EXPLORER: &str = "sling://cmd/restart-explorer";
pub const CMD_EMPTY_RECYCLE_BIN: &str = "sling://cmd/empty-recycle-bin";

/// Executes a built-in `sling://cmd/*` Windows system command.
pub fn execute_system_command(uri: &str) -> SlingResult<()> {
    match uri {
        CMD_LOCK => {
            // SAFETY: Standard Win32 LockWorkStation call.
            unsafe {
                LockWorkStation()
                    .map_err(|e| SlingError::Platform(format!("LockWorkStation failed: {e}")))?;
            }
            Ok(())
        }
        CMD_SLEEP => {
            // SAFETY: Standard Win32 SetSuspendState(hibernate=false, force=false, disable_wake=false).
            let ok = unsafe { SetSuspendState(false, false, false) };
            if ok {
                Ok(())
            } else {
                Err(SlingError::Platform("SetSuspendState failed".into()))
            }
        }
        CMD_RESTART_EXPLORER => {
            let _ = Command::new("taskkill.exe")
                .args(["/F", "/IM", "explorer.exe"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            Command::new("explorer.exe")
                .spawn()
                .map_err(SlingError::Io)?;
            Ok(())
        }
        CMD_EMPTY_RECYCLE_BIN => {
            // SAFETY: Invokes Windows' native confirmation dialog (flags = 0) before emptying.
            match unsafe { SHEmptyRecycleBinW(None, None, 0) } {
                Ok(()) => Ok(()),
                // E_UNEXPECTED is returned by Shell when the Recycle Bin is already empty.
                Err(err) if err.code() == E_UNEXPECTED => Ok(()),
                Err(err) => Err(SlingError::Platform(format!(
                    "SHEmptyRecycleBinW failed: {err}"
                ))),
            }
        }
        other => Err(SlingError::Platform(format!(
            "unknown system command: {other}"
        ))),
    }
}

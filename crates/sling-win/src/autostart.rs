use std::path::Path;

use sling_core::{SlingError, SlingResult};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

const RUN_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const APP_VALUE_NAME: &str = "Sling";

pub fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(RUN_SUBKEY, KEY_READ) else {
        return false;
    };
    key.get_value::<String, _>(APP_VALUE_NAME)
        .is_ok_and(|v| !v.trim().is_empty())
}

pub fn set_autostart_enabled(enabled: bool) -> SlingResult<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey_with_flags(RUN_SUBKEY, KEY_READ | KEY_WRITE)
        .map_err(|e| SlingError::Platform(format!("failed to open Run key: {e}")))?;

    if enabled {
        let exe = std::env::current_exe().map_err(SlingError::Io)?;
        let cmd = format_autostart_command(&exe);
        key.set_value(APP_VALUE_NAME, &cmd)
            .map_err(|e| SlingError::Platform(format!("failed to set autostart value: {e}")))?;
    } else {
        let _ = key.delete_value(APP_VALUE_NAME);
    }
    Ok(())
}

pub(crate) fn format_autostart_command(exe_path: &Path) -> String {
    format!("\"{}\" --background", exe_path.display())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn quotes_executable_and_appends_background_flag() {
        let p = PathBuf::from(r"D:\Program Files\Sling\sling.exe");
        assert_eq!(
            format_autostart_command(&p),
            r#""D:\Program Files\Sling\sling.exe" --background"#
        );
    }
}

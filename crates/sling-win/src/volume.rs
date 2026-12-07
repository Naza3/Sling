use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows::core::HSTRING;

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

/// Queries the Windows hex volume serial (`XXXX-XXXX`) for a drive root (e.g. `C:\`) or any path on it.
pub fn volume_serial_for_path(path: &Path) -> Option<String> {
    let root = drive_root_for(path)?;
    volume_serial_for_root(&root)
}

/// Enumerates all mounted logical drive roots and their hex volume serial numbers.
pub fn enumerate_drive_volumes() -> Vec<(PathBuf, String)> {
    let mut buf = [0u16; 512];
    // SAFETY: Standard Win32 GetLogicalDriveStringsW into stack buffer.
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    if len == 0 || len > buf.len() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for slice in buf[..len].split(|&c| c == 0) {
        if slice.is_empty() {
            continue;
        }
        let root_str = String::from_utf16_lossy(slice);
        if let Some(serial) = volume_serial_for_root(&root_str) {
            out.push((PathBuf::from(root_str), serial));
        }
    }
    out
}

fn volume_serial_for_root(root_str: &str) -> Option<String> {
    let root = HSTRING::from(root_str);
    // SAFETY: Standard Win32 GetDriveTypeW query; skips offline network/optical drives to avoid stalls.
    let drive_type = unsafe { GetDriveTypeW(&root) };
    if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE {
        return None;
    }
    let mut serial: u32 = 0;
    // SAFETY: Standard Win32 GetVolumeInformationW querying volume serial number only.
    let ok =
        unsafe { GetVolumeInformationW(&root, None, Some(&mut serial), None, None, None).is_ok() };
    if !ok || serial == 0 {
        return None;
    }
    Some(format!("{:04X}-{:04X}", serial >> 16, serial & 0xFFFF))
}

fn drive_root_for(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:\\", bytes[0] as char))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_system_drive_volume_serial() {
        let serial = volume_serial_for_path(Path::new(r"C:\Windows"));
        assert!(
            serial.is_some(),
            "expected non-empty volume serial for C:\\"
        );
        let s = serial.unwrap();
        assert_eq!(s.len(), 9);
        assert_eq!(&s[4..5], "-");
    }
}

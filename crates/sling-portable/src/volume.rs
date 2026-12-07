use std::path::{Path, PathBuf};

use sling_core::PortableRoot;

/// Represents a currently mounted drive root (e.g. `F:\`) and its hex volume serial (`A1B2-C3D4`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeMount {
    pub drive_root: PathBuf,
    pub serial: String,
}

/// Resolves the live path of a [`PortableRoot`], automatically rebinding the Windows
/// drive letter when a USB / external drive moves (e.g. `E:\Tools` -> `F:\Tools`) and
/// its `volume_serial` matches a mounted volume.
///
/// When `volume_serial` is configured and matching mounts are supplied, serial matching
/// takes priority over a stale drive letter so another drive occupying the old letter
/// cannot hijack the portable root.
pub fn resolve_root_path(root: &PortableRoot, mounts: &[VolumeMount]) -> PathBuf {
    if let (Some(expected_serial), Some(rel_after_drive)) = (
        root.volume_serial.as_deref(),
        strip_windows_drive_prefix(&root.path),
    ) {
        for mount in mounts {
            if mount.serial.eq_ignore_ascii_case(expected_serial) {
                let candidate = mount.drive_root.join(&rel_after_drive);
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }

    root.path.clone()
}

fn strip_windows_drive_prefix(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let bytes = raw.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let rest = raw[2..].trim_start_matches(['\\', '/']);
        return Some(rest.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn rebinds_portable_root_when_usb_drive_letter_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let fake_f_drive = tmp.path().join("FakeF");
        let moved_dir = fake_f_drive.join("PortableTools");
        fs::create_dir_all(&moved_dir).unwrap();

        let root = PortableRoot {
            root_id: "usb-1".into(),
            label: "USB Tools".into(),
            path: PathBuf::from(r"Z:\PortableTools"), // non-existent old drive letter
            volume_serial: Some("A1B2-C3D4".into()),
            max_depth: 3,
            enabled: true,
        };
        let mounts = vec![VolumeMount {
            drive_root: fake_f_drive,
            serial: "a1b2-c3d4".into(),
        }];

        let resolved = resolve_root_path(&root, &mounts);
        assert_eq!(resolved, moved_dir);
    }

    #[test]
    fn prefers_matching_volume_serial_even_when_old_path_exists_on_another_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let other_drive = tmp.path().join("DriveE");
        let real_usb = tmp.path().join("DriveF");
        fs::create_dir_all(other_drive.join("Tools")).unwrap();
        fs::create_dir_all(real_usb.join("Tools")).unwrap();

        // Simulate configured path still existing on the original drive letter (C:\... exists),
        // while mounts report our USB serial is actually mounted at `real_usb`.
        let old_dir = other_drive.join("Tools");
        assert!(old_dir.is_dir());

        let root = PortableRoot {
            root_id: "usb-2".into(),
            label: "My USB".into(),
            path: PathBuf::from(format!(
                r"C:\{}",
                old_dir.strip_prefix(tmp.path()).unwrap().to_string_lossy()
            )),
            volume_serial: Some("DEAD-BEEF".into()),
            max_depth: 3,
            enabled: true,
        };
        let target_on_usb = real_usb.join(old_dir.strip_prefix(tmp.path()).unwrap());
        fs::create_dir_all(&target_on_usb).unwrap();

        let mounts = vec![
            VolumeMount {
                drive_root: other_drive,
                serial: "1111-2222".into(),
            },
            VolumeMount {
                drive_root: real_usb,
                serial: "DEAD-BEEF".into(),
            },
        ];

        assert_eq!(resolve_root_path(&root, &mounts), target_on_usb);
    }
}

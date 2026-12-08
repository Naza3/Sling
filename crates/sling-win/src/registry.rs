use std::path::PathBuf;

use sling_core::{AppEntry, AppId, SourceKind};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

use crate::start_menu::is_noise_shortcut;

const APP_PATHS_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";

/// Reads registered executables from `HKLM` and `HKCU` `App Paths` keys.
pub fn discover_app_paths() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for (hive, hive_label) in [(HKEY_LOCAL_MACHINE, "HKLM"), (HKEY_CURRENT_USER, "HKCU")] {
        let root = RegKey::predef(hive);
        let Ok(app_paths) = root.open_subkey_with_flags(APP_PATHS_SUBKEY, KEY_READ) else {
            continue;
        };

        for key_name in app_paths.enum_keys().flatten() {
            if !key_name.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            let Ok(sub) = app_paths.open_subkey_with_flags(&key_name, KEY_READ) else {
                continue;
            };
            let Ok(raw_path): Result<String, _> = sub.get_value("") else {
                continue;
            };
            let cleaned = clean_reg_path(&raw_path);
            if cleaned.is_empty() {
                continue;
            }
            let target_path = PathBuf::from(&cleaned);
            if !target_path.is_file() {
                continue;
            }

            let stem = key_name.trim_end_matches(".exe").trim_end_matches(".EXE");
            if stem.is_empty() || is_noise_shortcut(stem) {
                continue;
            }

            let working_dir = sub
                .get_value::<String, _>("Path")
                .ok()
                .map(|p| clean_reg_path(&p))
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .or_else(|| target_path.parent().map(PathBuf::from))
                .unwrap_or_default();

            entries.push(AppEntry {
                id: AppId::new(format!("apppath::{}", key_name.to_ascii_lowercase())),
                source: SourceKind::Installed,
                name: prettify_exe_name(stem),
                subtitle: format!("Registry {hive_label} · {}", target_path.display()),
                description: format!("Registered in Windows App Paths ({key_name})"),
                target_path,
                working_dir,
                version: None,
                aliases: vec![stem.to_ascii_lowercase()],
                category: Some("Installed".into()),
                tags: vec!["installed".into(), "registry".into()],
                icon_key: None,
                score: None,
                usb_relative: false,
                resolved_target: None,
                distinct_instance: false,
            });
        }
    }
    entries
}

pub(crate) fn clean_reg_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.contains('%') {
        expand_basic_env_vars(trimmed)
    } else {
        trimmed.to_string()
    }
}

fn expand_basic_env_vars(input: &str) -> String {
    let mut out = input.to_string();
    for var in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "APPDATA",
        "SystemRoot",
        "WINDIR",
    ] {
        let token = format!("%{var}%");
        if let Ok(val) = std::env::var(var)
            && out
                .to_ascii_lowercase()
                .contains(&token.to_ascii_lowercase())
        {
            // Case-insensitive replace for common Windows env prefixes.
            let lower = out.to_ascii_lowercase();
            let t_lower = token.to_ascii_lowercase();
            if let Some(pos) = lower.find(&t_lower) {
                out.replace_range(pos..pos + token.len(), &val);
            }
        }
    }
    out
}

fn prettify_exe_name(stem: &str) -> String {
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_quoted_registry_paths() {
        assert_eq!(
            clean_reg_path(r#" "C:\Program Files\App\app.exe" "#),
            r"C:\Program Files\App\app.exe"
        );
    }
}

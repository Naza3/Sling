mod filter;

use std::path::{Path, PathBuf};

use sling_core::{AppEntry, AppId, SourceKind, normalize_windows_path};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
use xxhash_rust::xxh3::xxh3_64;

pub(crate) use self::filter::extract_display_icon_exe;
use self::filter::{
    clean_uninstall_display_name, extract_uninstaller_exe, is_absolute_local_drive_path,
    is_blocked_path, is_noise_display_name, is_noise_exe_stem,
};

const UNINSTALL_HIVES: &[(winreg::HKEY, &str, u32, &str)] = &[
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ | KEY_WOW64_64KEY,
        "HKLM64",
    ),
    (
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
        "HKLM32",
    ),
    (
        HKEY_CURRENT_USER,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
        "HKCU",
    ),
    (
        HKEY_CURRENT_USER,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
        "HKCU32",
    ),
];

#[derive(Debug, Default)]
pub(crate) struct RawUninstallRecord<'a> {
    pub hive_label: &'a str,
    pub display_name: String,
    pub display_icon: Option<String>,
    pub display_version: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub system_component: u32,
    pub has_parent: bool,
    pub has_release_type: bool,
}

/// Discovers installed GUI applications from Windows `Uninstall` registry keys as a strict,
/// zero-noise fallback for installers that omit Start Menu shortcuts and `App Paths`
/// (e.g. desktop-only installers). Pure CLI/non-GUI binaries are further filtered in
/// `sling-engine::refresh` using the cached PE header inspector.
pub fn discover_uninstall_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for &(hive, subkey, flags, hive_label) in UNINSTALL_HIVES {
        let root = RegKey::predef(hive);
        let Ok(uninstall_root) = root.open_subkey_with_flags(subkey, flags) else {
            continue;
        };
        for key_name in uninstall_root.enum_keys().flatten() {
            let Ok(sub) = uninstall_root.open_subkey_with_flags(&key_name, KEY_READ) else {
                continue;
            };
            let display_name: String = sub.get_value("DisplayName").unwrap_or_default();
            if display_name.trim().is_empty() {
                continue;
            }
            let has_parent = sub
                .get_value::<String, _>("ParentKeyName")
                .is_ok_and(|s| !s.trim().is_empty())
                || sub
                    .get_value::<String, _>("ParentDisplayName")
                    .is_ok_and(|s| !s.trim().is_empty());
            let has_release_type = sub
                .get_value::<String, _>("ReleaseType")
                .is_ok_and(|s| !s.trim().is_empty());
            let record = RawUninstallRecord {
                hive_label,
                display_name,
                display_icon: sub.get_value::<String, _>("DisplayIcon").ok(),
                display_version: sub.get_value::<String, _>("DisplayVersion").ok(),
                uninstall_string: sub.get_value::<String, _>("UninstallString").ok(),
                quiet_uninstall_string: sub.get_value::<String, _>("QuietUninstallString").ok(),
                system_component: sub.get_value::<u32, _>("SystemComponent").unwrap_or(0),
                has_parent,
                has_release_type,
            };
            if let Some(entry) = evaluate_uninstall_record(&record, Path::is_file) {
                entries.push(entry);
            }
        }
    }
    entries
}

pub(crate) fn evaluate_uninstall_record<F>(
    rec: &RawUninstallRecord<'_>,
    file_exists: F,
) -> Option<AppEntry>
where
    F: Fn(&Path) -> bool,
{
    let raw_name = rec.display_name.trim();
    let has_uninstall_cmd = rec
        .uninstall_string
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || rec
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    if raw_name.is_empty()
        || !has_uninstall_cmd
        || rec.system_component != 0
        || rec.has_parent
        || rec.has_release_type
        || is_noise_display_name(raw_name)
    {
        return None;
    }

    let icon_exe = extract_display_icon_exe(rec.display_icon.as_deref()?)?;
    let stem = icon_exe.file_stem().and_then(|s| s.to_str())?.trim();
    let norm_icon = normalize_windows_path(&icon_exe);
    // Reject obvious blocked paths and noise stems purely in CPU before touching the filesystem.
    if stem.is_empty() || is_noise_exe_stem(stem) || is_blocked_path(&norm_icon) {
        return None;
    }
    if !file_exists(&icon_exe) {
        return None;
    }

    let canon_icon = std::fs::canonicalize(&icon_exe)
        .ok()
        .map(|p| normalize_windows_path(&p));
    if canon_icon.as_deref().is_some_and(is_blocked_path) {
        return None;
    }

    // Self-uninstaller invariant: if `DisplayIcon` points to the exact same `.exe` as
    // `UninstallString` or `QuietUninstallString` (unwrapping `cmd /c` and resolving local 8.3
    // paths when present on disk), it is an uninstaller/maintenance stub rather than the app.
    for cmd in [
        rec.uninstall_string.as_deref(),
        rec.quiet_uninstall_string.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(uninst_path) = extract_uninstaller_exe(cmd) {
            let norm_uninst = normalize_windows_path(&uninst_path);
            if norm_uninst == norm_icon {
                return None;
            }
            if let Some(ci) = canon_icon.as_deref()
                && (norm_uninst == ci
                    || (is_absolute_local_drive_path(&uninst_path)
                        && std::fs::canonicalize(&uninst_path)
                            .ok()
                            .is_some_and(|cu| normalize_windows_path(&cu) == ci)))
            {
                return None;
            }
        }
    }

    let version = rec
        .display_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(ToString::to_string);
    let clean_name = clean_uninstall_display_name(raw_name, version.as_deref());
    let working_dir = icon_exe.parent().map(PathBuf::from).unwrap_or_default();

    let mut aliases = Vec::new();
    if !stem.eq_ignore_ascii_case(&clean_name) {
        aliases.push(stem.to_ascii_lowercase());
    }

    let stable_key = canon_icon.as_deref().unwrap_or(norm_icon.as_str());
    let hash = xxh3_64(stable_key.as_bytes());
    Some(AppEntry {
        id: AppId::new(format!("uninstall::{hash:016x}")),
        source: SourceKind::Installed,
        name: clean_name,
        subtitle: format!(
            "Registry Uninstall ({}) · {}",
            rec.hive_label,
            icon_exe.display()
        ),
        description: format!(
            "Installed application registered in Windows Uninstall ({})",
            rec.hive_label
        ),
        target_path: icon_exe,
        working_dir,
        version,
        aliases,
        category: Some("Installed".into()),
        tags: vec![
            "installed".into(),
            "registry".into(),
            "uninstall-fallback".into(),
        ],
        icon_key: None,
        score: None,
        usb_relative: false,
        resolved_target: None,
        distinct_instance: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_rec(name: &str, icon: &str, uninst: &str) -> RawUninstallRecord<'static> {
        RawUninstallRecord {
            hive_label: "HKLM32",
            display_name: name.into(),
            display_icon: Some(icon.into()),
            display_version: Some("1.2.3".into()),
            uninstall_string: Some(uninst.into()),
            quiet_uninstall_string: None,
            system_component: 0,
            has_parent: false,
            has_release_type: false,
        }
    }

    #[test]
    fn parses_quoted_indexed_paths_and_rejects_unc_and_relative_paths() {
        assert_eq!(
            extract_display_icon_exe(r#""C:\Program Files\App\app.exe",0"#),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            extract_display_icon_exe(r#""C:\Program Files\App\app.exe,0""#),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            extract_display_icon_exe(r"C:\同花顺远航版\bin\happ.exe,-101"),
            Some(PathBuf::from(r"C:\同花顺远航版\bin\happ.exe"))
        );
        assert_eq!(
            extract_display_icon_exe(r"C:\Dir, Inc\app.exe,0"),
            Some(PathBuf::from(r"C:\Dir, Inc\app.exe"))
        );
        assert_eq!(extract_display_icon_exe(r"C:\App\icon.ico"), None);
        for bad in [
            r"\\192.0.2.10\share\App\app.exe,0",
            r"\\?\UNC\server\share\app.exe",
            r"\\.\C:\App\app.exe",
            r"app.exe,0",
            r"bin\app.exe",
            r"C:app.exe",
        ] {
            assert_eq!(
                extract_display_icon_exe(bad),
                None,
                "must reject non-local-absolute DisplayIcon `{bad}`"
            );
        }
    }

    #[test]
    fn keeps_desktop_only_gui_app_and_rejects_uninstallers_caches_drivers_services_and_bypasses() {
        let ths = mk_rec(
            "同花顺远航版",
            r"C:\同花顺远航版\bin\happ.exe,0",
            r"C:\同花顺远航版\uninst.exe",
        );
        let entry = evaluate_uninstall_record(&ths, |_| true)
            .expect("genuine GUI app with separate uninstaller must be discovered");
        assert_eq!(entry.name, "同花顺远航版");
        assert_eq!(
            entry.target_path,
            PathBuf::from(r"C:\同花顺远航版\bin\happ.exe")
        );
        assert!(entry.id.as_str().starts_with("uninstall::"));
        assert!(entry.tags.iter().any(|t| t == "uninstall-fallback"));
        assert!(entry.aliases.iter().any(|a| a == "happ"));

        for bad in [
            mk_rec(
                "福昕阅读器",
                r"C:\Program Files (x86)\Foxit\Uninst.exe,0",
                r#""C:\Program Files (x86)\Foxit\Uninst.exe" /S"#,
            ),
            mk_rec(
                "Vendor Suite",
                r"C:\Program Files\Vendor\\maint.exe,0",
                r#""C:\Program Files\Vendor\maint.exe" --remove"#,
            ),
            mk_rec(
                "Vendor DotDot",
                r"C:\Program Files\Vendor\bin\..\maint.exe",
                r#""C:\Program Files\Vendor\maint.exe" /u"#,
            ),
            mk_rec(
                "Cmd Wrapped",
                r"C:\Vendor\maint.exe",
                r#"cmd /c "C:\Vendor\maint.exe" /remove"#,
            ),
            mk_rec(
                "Cmd Double Quoted",
                r"C:\Program Files\Vendor\maint.exe",
                r#"cmd.exe /c ""C:\Program Files\Vendor\maint.exe" /remove""#,
            ),
            mk_rec(
                "Cmd PreSwitch",
                r"C:\Vendor\maint.exe",
                r#"cmd /d /q /c "C:\Vendor\maint.exe""#,
            ),
            mk_rec(
                "Cmd NoSpaceAfterC",
                r"C:\Vendor\maint.exe",
                r#"cmd /c"C:\Vendor\maint.exe""#,
            ),
            mk_rec(
                "Cmd SingleQuotedWithArgs",
                r"C:\Program Files\Vendor\maint.exe",
                r#"cmd /c "C:\Program Files\Vendor\maint.exe /remove""#,
            ),
            RawUninstallRecord {
                hive_label: "HKLM32",
                display_name: "Quiet Self".into(),
                display_icon: Some(r"C:\Vendor\maint.exe".into()),
                display_version: None,
                uninstall_string: None,
                quiet_uninstall_string: Some(r#""C:\Vendor\maint.exe" /quiet"#.into()),
                system_component: 0,
                has_parent: false,
                has_release_type: false,
            },
            RawUninstallRecord {
                hive_label: "HKLM64",
                display_name: "Orphan Stub".into(),
                display_icon: Some(r"C:\Vendor\app.exe".into()),
                display_version: None,
                uninstall_string: None,
                quiet_uninstall_string: None,
                system_component: 0,
                has_parent: false,
                has_release_type: false,
            },
            mk_rec(
                "Xperia Companion",
                r"C:\ProgramData\\Package Cache\{231}\XperiaCompanionBundle.exe",
                r"msiexec /x {231}",
            ),
            mk_rec(
                "Temp Stub",
                r"C:\Users\Alice\AppData\Local\Temp\demo\stub.exe",
                r"C:\Users\Alice\AppData\Local\Temp\demo\uninst.exe",
            ),
            mk_rec(
                "Armoury Crate Service",
                r"C:\Program Files\ASUS\Armoury Crate Service\ArmouryCrate.Service.exe",
                r"C:\Program Files\ASUS\uninst.exe",
            ),
            mk_rec(
                "Microsoft Edge WebView2 Runtime",
                r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\159\msedgewebview2.exe",
                r"C:\Program Files (x86)\Microsoft\EdgeWebView\setup.exe",
            ),
            mk_rec(
                "ASUS Framework Service",
                r"C:\Program Files (x86)\ASUS\ArmouryDevice\asus_framework.exe",
                r"C:\Program Files (x86)\ASUS\uninst.exe",
            ),
            mk_rec(
                "Realtek High Definition Audio Driver",
                r"C:\Program Files\Realtek\Audio\Drivers\RtlUpd64.exe",
                r"C:\Program Files\Realtek\uninst.exe",
            ),
        ] {
            assert!(
                evaluate_uninstall_record(&bad, |_| true).is_none(),
                "expected noise record `{}` to be filtered",
                bad.display_name
            );
        }

        let mut sys = mk_rec("App", r"C:\App\app.exe", r"C:\App\uninst.exe");
        sys.system_component = 2;
        assert!(evaluate_uninstall_record(&sys, |_| true).is_none());

        let mut child = mk_rec("Patch", r"C:\App\app.exe", r"C:\App\uninst.exe");
        child.has_parent = true;
        assert!(evaluate_uninstall_record(&child, |_| true).is_none());

        let mut hotfix = mk_rec("Update", r"C:\App\app.exe", r"C:\App\uninst.exe");
        hotfix.has_release_type = true;
        assert!(evaluate_uninstall_record(&hotfix, |_| true).is_none());
    }

    #[test]
    fn cleans_redundant_patch_versions_and_arch_tags_while_preserving_editions_and_empty_parens() {
        assert_eq!(
            clean_uninstall_display_name("PI-Desktop 0.18.0", Some("0.18.0")),
            "PI-Desktop"
        );
        assert_eq!(
            clean_uninstall_display_name("PI-Desktop 0.18.0 (x64)", Some("0.18.0")),
            "PI-Desktop"
        );
        assert_eq!(
            clean_uninstall_display_name("Mozilla Firefox 151.0.2 (x64 zh-CN)", Some("151.0.2")),
            "Mozilla Firefox"
        );
        assert_eq!(
            clean_uninstall_display_name("QMT Trader Studio WPF version 1.7.1", Some("1.7.1")),
            "QMT Trader Studio WPF"
        );
        assert_eq!(
            clean_uninstall_display_name("同花顺远航版 1.2.3", Some("1.2.3")),
            "同花顺远航版"
        );
        assert_eq!(
            clean_uninstall_display_name("Visual Studio Community 2026", Some("18.0.0")),
            "Visual Studio Community 2026"
        );
        assert_eq!(
            clean_uninstall_display_name("Python 3.12", Some("3.12")),
            "Python 3.12"
        );
        assert_eq!(
            clean_uninstall_display_name("7-Zip (x64) 24.08.0", Some("24.08.0")),
            "7-Zip"
        );
        assert_eq!(clean_uninstall_display_name("eval()", None), "eval()");
    }

    #[test]
    fn skips_filesystem_for_blocked_or_noise_entries_and_never_canonicalizes_unc_or_relative_uninstallers()
     {
        // Pure-CPU blocked path & noise stem rejection must short-circuit before `file_exists`.
        let blocked = mk_rec(
            "Cache App",
            r"C:\ProgramData\Package Cache\{1}\app.exe",
            r"msiexec /x {1}",
        );
        assert!(
            evaluate_uninstall_record(&blocked, |_| {
                panic!("blocked path must not touch filesystem")
            })
            .is_none()
        );
        let noise_stem = mk_rec("Good Name", r"C:\Vendor\unins000.exe", r"C:\Vendor\rm.exe");
        assert!(
            evaluate_uninstall_record(&noise_stem, |_| {
                panic!("noise stem must not touch filesystem")
            })
            .is_none()
        );

        // Real on-disk executable outside `%TEMP%` exercises `canon_icon = Some(...)`: UNC and
        // relative `UninstallString` commands must bypass `canonicalize` cleanly with zero SMB stall.
        let app_exe = std::env::current_exe().unwrap();
        let icon_str = format!("{},0", app_exe.display());

        let unc_uninst = mk_rec("MyApp", &icon_str, r"\\192.0.2.10\offline\uninst.exe /S");
        assert!(
            evaluate_uninstall_record(&unc_uninst, Path::is_file).is_some(),
            "UNC UninstallString must not stall or reject a valid local DisplayIcon"
        );

        let msi_uninst = mk_rec(
            "MyApp",
            &icon_str,
            "MsiExec.exe /X{11111111-1111-1111-1111-111111111111}",
        );
        assert!(
            evaluate_uninstall_record(&msi_uninst, Path::is_file).is_some(),
            "relative MsiExec.exe UninstallString must pass without CWD canonicalize"
        );

        let self_uninst = mk_rec("MyApp", &icon_str, &format!("\"{}\" /S", app_exe.display()));
        assert!(
            evaluate_uninstall_record(&self_uninst, Path::is_file).is_none(),
            "local self-uninstaller pointing to the same real executable must be rejected"
        );
    }
}

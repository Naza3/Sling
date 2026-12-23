use std::path::PathBuf;

use sling_core::{AppEntry, AppId, SourceKind};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::PWSTR;

use crate::start_menu::ComApartmentGuard;

/// Enumerates UWP / MSIX apps from `shell:AppsFolder`.
///
/// Only entries whose `SIGDN_PARENTRELATIVEPARSING` contains `!` (the standard
/// `PackageFamilyName!AppId` AUMID format) are emitted as `SourceKind::Uwp` to
/// avoid duplicating Win32 Start Menu shortcuts.
pub fn discover_uwp_apps() -> Vec<AppEntry> {
    let _com = ComApartmentGuard::enter();
    let mut entries = Vec::new();

    // SAFETY: Standard Shell COM enumeration over FOLDERID_AppsFolder with proper CoTaskMemFree.
    unsafe {
        let Ok(folder): windows::core::Result<IShellItem> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return entries;
        };

        let Ok(enumerator): windows::core::Result<IEnumShellItems> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return entries;
        };

        let mut batch: [Option<IShellItem>; 1] = [None];
        let mut fetched: u32 = 0;

        while enumerator.Next(&mut batch, Some(&mut fetched)).is_ok() && fetched > 0 {
            if let Some(item) = batch[0].take() {
                let name = read_display_name(&item, SIGDN_NORMALDISPLAY);
                let parsing = read_display_name(&item, SIGDN_PARENTRELATIVEPARSING);

                if let (Some(name), Some(aumid)) = (name, parsing)
                    && is_uwp_aumid(&aumid)
                    && !name.is_empty()
                {
                    let shell_target = format!("shell:AppsFolder\\{aumid}");
                    let short_pkg = aumid.split('_').next().unwrap_or(&aumid).to_string();

                    entries.push(AppEntry {
                        id: AppId::new(format!("uwp::{}", aumid.to_ascii_lowercase())),
                        source: SourceKind::Uwp,
                        name,
                        subtitle: format!("shell:AppsFolder · {short_pkg}"),
                        description: format!("Windows Store / MSIX packaged app ({aumid})"),
                        target_path: PathBuf::from(shell_target),
                        working_dir: PathBuf::new(),
                        version: None,
                        aliases: vec![short_pkg.to_ascii_lowercase()],
                        category: Some("Installed".into()),
                        tags: vec!["uwp".into(), "msix".into(), "store".into()],
                        icon_key: None,
                        score: None,
                        usb_relative: false,
                        resolved_target: None,
                        distinct_instance: false,
                    });
                }
            }
            fetched = 0;
        }
    }

    entries
}

/// Validates genuine Windows Store / MSIX Application User Model IDs (`<PackageFamilyName>!<AppId>`).
///
/// Rejects Win32 file paths, shell GUID paths, and Base85-encoded MSI Advertised Shortcut Darwin
/// descriptors (e.g. `*tVs5!bxI=pID7e^z8]\`>%,Y2Gwodi9dNLs71(f_0`) whose Base85 alphabet happens to
/// contain `!`.
pub(crate) fn is_uwp_aumid(parsing_name: &str) -> bool {
    let trimmed = parsing_name.trim();
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('/')
        || trimmed.contains(':')
    {
        return false;
    }
    let Some((pfn, app_id)) = trimmed.split_once('!') else {
        return false;
    };
    if pfn.is_empty() || app_id.is_empty() || app_id.contains('!') {
        return false;
    }
    let Some((pkg_name, publisher_id)) = pfn.rsplit_once('_') else {
        return false;
    };
    if pkg_name.is_empty()
        || publisher_id.len() != 13
        || !publisher_id.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return false;
    }
    let pkg_valid = pkg_name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && pkg_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    let app_valid = app_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    pkg_valid && app_valid
}

unsafe fn read_display_name(
    item: &IShellItem,
    sigdn: windows::Win32::UI::Shell::SIGDN,
) -> Option<String> {
    // SAFETY: Caller guarantees valid IShellItem; PWSTR returned by Shell is freed via CoTaskMemFree.
    let pwstr: PWSTR = unsafe { item.GetDisplayName(sigdn).ok()? };
    if pwstr.is_null() {
        return None;
    }
    // SAFETY: Non-null NUL-terminated UTF-16 buffer allocated by Shell COM; freed immediately below.
    let result = unsafe { pwstr.to_string().ok() };
    // SAFETY: Matches IShellItem::GetDisplayName's CoTaskMemAlloc allocation.
    unsafe {
        CoTaskMemFree(Some(pwstr.0 as *const _));
    }
    result
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_msix_aumid_format_and_rejects_msi_darwin_descriptors() {
        assert!(is_uwp_aumid("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
        assert!(is_uwp_aumid("Tencent.WeChat_8wekyb3d8bbwe!App"));
        assert!(is_uwp_aumid("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(is_uwp_aumid("Microsoft.ScreenSketch_8wekyb3d8bbwe!App.0"));
        assert!(!is_uwp_aumid(r"C:\Program Files\App\app.exe"));
        assert!(!is_uwp_aumid(
            "{6D809377-6AF0-444B-8957-A3773F02200E}\\foo.exe"
        ));
        // Base85 MSI Darwin descriptor from `shell:AppsFolder` contains `!` but is NOT a UWP AUMID.
        assert!(!is_uwp_aumid("*tVs5!bxI=pID7e^z8]`>%,Y2Gwodi9dNLs71(f_0"));
        assert!(!is_uwp_aumid("Short_12345!App"));
        assert!(!is_uwp_aumid("NoPublisher!App"));
        assert!(!is_uwp_aumid("Valid.Pkg_8wekyb3d8bbwe!Two!Bangs"));
    }
}

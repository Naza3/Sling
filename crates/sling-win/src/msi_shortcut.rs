use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, s, w};

pub(crate) const SLDF_HAS_DARWINID: u32 = 0x0000_1000;
const ERROR_SUCCESS_U32: u32 = 0;
const INSTALLSTATE_LOCAL: i32 = 3;
const INSTALLSTATE_SOURCE: i32 = 4;

type MsiGetShortcutTargetWFn = unsafe extern "system" fn(PCWSTR, PWSTR, PWSTR, PWSTR) -> u32;
type MsiGetComponentPathWFn = unsafe extern "system" fn(PCWSTR, PCWSTR, PWSTR, *mut u32) -> i32;

struct MsiApi {
    get_shortcut_target: MsiGetShortcutTargetWFn,
    get_component_path: MsiGetComponentPathWFn,
}

fn load_msi_api() -> Option<&'static MsiApi> {
    static API: OnceLock<Option<MsiApi>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: Restrict DLL loading strictly to `%SystemRoot%\System32` via
        // `LOAD_LIBRARY_SEARCH_SYSTEM32` so a planted `msi.dll` beside self-portable `sling.exe`
        // can never hijack DLL search order. Lazy-loaded once on demand for zero boot cost.
        unsafe {
            let module = LoadLibraryExW(w!("msi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let target_proc = GetProcAddress(module, s!("MsiGetShortcutTargetW"))?;
            let path_proc = GetProcAddress(module, s!("MsiGetComponentPathW"))?;
            Some(MsiApi {
                get_shortcut_target: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    MsiGetShortcutTargetWFn,
                >(target_proc),
                get_component_path: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    MsiGetComponentPathWFn,
                >(path_proc),
            })
        }
    })
    .as_ref()
}

/// Returns `true` when `path` points into Windows Installer's cached icon directory
/// (`\Windows\Installer\{GUID}\...` or `\Microsoft\Installer\{GUID}\...`).
pub(crate) fn is_msi_installer_icon_path(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    norm.contains(r"\windows\installer\{") || norm.contains(r"\microsoft\installer\{")
}

/// Returns `true` when `path` has a launchable executable extension (`.exe`, `.cmd`, `.bat`).
pub(crate) fn has_launchable_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("cmd")
                || ext.eq_ignore_ascii_case("bat")
        })
}

/// Pure decision output for an MSI advertised Start Menu `.lnk`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MsiShortcutPlan {
    pub launch_target: PathBuf,
    pub resolved_target: Option<PathBuf>,
    pub working_dir: PathBuf,
    pub subtitle_path: String,
    pub alias_stem: Option<String>,
    pub unresolved_stub: bool,
}

/// Resolves safe launch, dedup, and working-directory semantics for an MSI advertised `.lnk`.
///
/// - Rejects shortcuts whose resolved MSI component keypath is non-launchable (`.dll`, `.chm`, `.pdf`, `.ico`).
/// - Always keeps `lnk_path` as `launch_target` so Windows invokes the shortcut natively instead
///   of attempting to execute an `.ico` stub under `\Windows\Installer\{GUID}\`.
/// - Never derives `working_dir` from an installer icon stub folder (leaving it empty so
///   `ShellExecuteExW` passes `NULL`).
/// - Marks unresolved icon-stub shortcuts with `unresolved_stub = true` so dedup demotes them
///   below genuine installed `.exe` entries.
pub(crate) fn plan_msi_advertised_shortcut(
    lnk_path: &Path,
    raw_target: &Path,
    raw_target_is_file: bool,
    explicit_working_dir: Option<&Path>,
    msi_target: Option<&Path>,
    msi_target_is_file: bool,
) -> Option<MsiShortcutPlan> {
    let explicit_wd = explicit_working_dir
        .filter(|d| !d.as_os_str().is_empty())
        .map(PathBuf::from);

    if let Some(mt) = msi_target {
        if !msi_target_is_file || !has_launchable_ext(mt) {
            // Component keypath resolved to a non-launchable file (e.g. `.dll`/`.chm`/`.pdf`): skip.
            return None;
        }
        let working_dir = explicit_wd
            .or_else(|| mt.parent().map(PathBuf::from))
            .unwrap_or_default();
        let alias_stem = (!is_msi_installer_icon_path(mt))
            .then(|| mt.file_stem().and_then(|s| s.to_str()).map(str::to_string))
            .flatten();
        return Some(MsiShortcutPlan {
            launch_target: lnk_path.to_path_buf(),
            resolved_target: Some(mt.to_path_buf()),
            working_dir,
            subtitle_path: mt.display().to_string(),
            alias_stem,
            unresolved_stub: false,
        });
    }

    // Unresolved MSI shortcut: require raw target to be a launchable file on disk.
    if !raw_target_is_file || !has_launchable_ext(raw_target) {
        return None;
    }
    let raw_is_stub = is_msi_installer_icon_path(raw_target);
    let working_dir = explicit_wd
        .or_else(|| {
            (!raw_is_stub)
                .then(|| raw_target.parent().map(PathBuf::from))
                .flatten()
        })
        .unwrap_or_default();
    let alias_stem = (!raw_is_stub)
        .then(|| {
            raw_target
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .flatten();
    Some(MsiShortcutPlan {
        launch_target: lnk_path.to_path_buf(),
        resolved_target: None,
        working_dir,
        subtitle_path: lnk_path.display().to_string(),
        alias_stem,
        unresolved_stub: true,
    })
}

/// Resolves the true installed target path behind a Windows Installer (MSI) advertised `.lnk`
/// via `MsiGetShortcutTargetW` + `MsiGetComponentPathW`.
pub(crate) fn resolve_msi_shortcut_target(lnk_path: &Path) -> Option<PathBuf> {
    let api = load_msi_api()?;
    let wide_lnk = HSTRING::from(lnk_path.as_os_str());
    let mut product_code = [0u16; 40];
    let mut component_code = [0u16; 40];

    // SAFETY: Stack-allocated NUL-terminated UTF-16 buffers exceeding MSI's 39-char GUID limit;
    // `szFeatureId` is documented optional (`PWSTR::null()`).
    let rc = unsafe {
        (api.get_shortcut_target)(
            PCWSTR(wide_lnk.as_ptr()),
            PWSTR(product_code.as_mut_ptr()),
            PWSTR::null(),
            PWSTR(component_code.as_mut_ptr()),
        )
    };
    if rc != ERROR_SUCCESS_U32 || product_code[0] == 0 || component_code[0] == 0 {
        return None;
    }

    let mut path_buf = [0u16; 1024];
    let mut buf_len = path_buf.len() as u32;
    // SAFETY: `product_code` and `component_code` are NUL-terminated UTF-16 strings from
    // `MsiGetShortcutTargetW`, and `path_buf` has `buf_len` WCHAR capacity.
    let state = unsafe {
        (api.get_component_path)(
            PCWSTR(product_code.as_ptr()),
            PCWSTR(component_code.as_ptr()),
            PWSTR(path_buf.as_mut_ptr()),
            &mut buf_len,
        )
    };
    if state != INSTALLSTATE_LOCAL && state != INSTALLSTATE_SOURCE {
        return None;
    }

    let end = (buf_len as usize).min(path_buf.len()).min(
        path_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(path_buf.len()),
    );
    let resolved = String::from_utf16_lossy(&path_buf[..end])
        .trim()
        .to_string();
    if resolved.is_empty() {
        return None;
    }
    let path = PathBuf::from(resolved);
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_msi_installer_icon_paths() {
        assert!(is_msi_installer_icon_path(Path::new(
            r"C:\Windows\Installer\{379F6B6F-6C47-45B1-8B46-64BBB9190AAD}\CraftAnythingIcon.exe"
        )));
        assert!(is_msi_installer_icon_path(Path::new(
            r"C:\Users\me\AppData\Roaming\Microsoft\Installer\{394BE3D9-7F57-4638-A8D1-1D88671913B7}\_294823.exe"
        )));
        assert!(!is_msi_installer_icon_path(Path::new(
            r"C:\Program Files\Craft Anything\craft-anything.exe"
        )));
    }

    #[test]
    fn plans_msi_advertised_shortcuts_safely_across_resolved_non_launchable_and_unresolved_cases() {
        let lnk = Path::new(r"C:\ProgramData\Start Menu\Craft Anything.lnk");
        let stub = Path::new(
            r"C:\Windows\Installer\{379F6B6F-6C47-45B1-8B46-64BBB9190AAD}\CraftAnythingIcon.exe",
        );
        let real_exe = Path::new(r"C:\Program Files\Craft Anything\craft-anything.exe");

        // 1. Resolved to real `.exe` (even when `GetPath` was empty): launches `.lnk`, dedups via `real_exe`.
        let resolved_empty_raw =
            plan_msi_advertised_shortcut(lnk, Path::new(""), false, None, Some(real_exe), true)
                .expect("empty-GetPath Darwin shortcut with valid MSI exe must resolve");
        assert_eq!(resolved_empty_raw.launch_target, lnk);
        assert_eq!(
            resolved_empty_raw.resolved_target.as_deref(),
            Some(real_exe)
        );
        assert_eq!(
            resolved_empty_raw.working_dir,
            PathBuf::from(r"C:\Program Files\Craft Anything")
        );
        assert_eq!(
            resolved_empty_raw.alias_stem.as_deref(),
            Some("craft-anything")
        );
        assert!(!resolved_empty_raw.unresolved_stub);

        // 2. MSI resolved to non-launchable `.dll`/`.chm` while raw icon stub was `.exe` -> must skip!
        assert!(
            plan_msi_advertised_shortcut(
                lnk,
                stub,
                true,
                None,
                Some(Path::new(r"C:\Program Files\App\manual.chm")),
                true,
            )
            .is_none(),
            "non-launchable MSI component target must be skipped"
        );
        assert!(
            plan_msi_advertised_shortcut(
                lnk,
                stub,
                true,
                None,
                Some(Path::new(r"C:\Program Files\App\plugin.dll")),
                true,
            )
            .is_none()
        );

        // 3. Unresolved MSI installer icon stub with no explicit working dir -> empty CWD + `unresolved_stub`.
        let unresolved = plan_msi_advertised_shortcut(lnk, stub, true, None, None, false)
            .expect("unresolved icon stub .lnk remains launchable via .lnk");
        assert_eq!(unresolved.launch_target, lnk);
        assert!(unresolved.resolved_target.is_none());
        assert!(
            unresolved.working_dir.as_os_str().is_empty(),
            "must never derive CWD from \\Windows\\Installer\\{{GUID}}: got {:?}",
            unresolved.working_dir
        );
        assert!(unresolved.alias_stem.is_none());
        assert!(unresolved.unresolved_stub);
    }
}

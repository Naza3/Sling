use std::env;
use std::path::{Path, PathBuf};

use sling_core::{AppEntry, AppId, SourceKind};
use walkdir::WalkDir;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};
use xxhash_rust::xxh3::xxh3_64;

const NOISE_KEYWORDS: &[&str] = &[
    "uninstall",
    "卸载",
    "readme",
    "help",
    "帮助",
    "manual",
    "documentation",
    "website",
    "release notes",
    "changelog",
    "license",
];

/// Returns existing User + Common Start Menu Programs directories on Windows.
pub fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(appdata) = env::var("APPDATA") {
        let p = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if p.is_dir() {
            dirs.push(p);
        }
    }
    if let Ok(programdata) = env::var("PROGRAMDATA") {
        let p = PathBuf::from(programdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if p.is_dir() {
            dirs.push(p);
        }
    }
    dirs
}

pub fn discover_start_menu() -> Vec<AppEntry> {
    let dirs = start_menu_dirs();
    if dirs.is_empty() {
        return Vec::new();
    }

    let com_guard = ComApartmentGuard::enter();
    let mut entries = Vec::new();

    for root in dirs {
        for item in WalkDir::new(&root)
            .max_depth(4)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if !item.file_type().is_file() {
                continue;
            }
            let lnk_path = item.path();
            if !lnk_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let Some(name) = lnk_path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_noise_shortcut(name) {
                continue;
            }
            let Some(resolved) = resolve_lnk(lnk_path) else {
                continue;
            };
            if !is_launchable_target(&resolved.target_path) {
                continue;
            }
            let target_stem = resolved
                .target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if is_noise_shortcut(target_stem) {
                continue;
            }

            let id = lnk_app_id(lnk_path);
            let working_dir = resolved
                .working_dir
                .filter(|d| !d.as_os_str().is_empty())
                .or_else(|| resolved.target_path.parent().map(PathBuf::from))
                .unwrap_or_default();
            let description = if resolved.description.is_empty() {
                "Start Menu application".to_string()
            } else {
                resolved.description
            };

            let mut aliases = Vec::new();
            if !target_stem.is_empty() && !target_stem.eq_ignore_ascii_case(name) {
                aliases.push(target_stem.to_ascii_lowercase());
            }

            // When a shortcut specifies launch arguments (e.g. Chrome PWAs, Electron profiles),
            // launch the `.lnk` directly so Windows preserves its arguments and custom shortcut icon.
            let launch_target = if resolved.has_arguments {
                lnk_path.to_path_buf()
            } else {
                resolved.target_path.clone()
            };

            entries.push(AppEntry {
                id,
                source: SourceKind::Installed,
                name: name.to_string(),
                subtitle: format!("Start Menu · {}", resolved.target_path.display()),
                description,
                target_path: launch_target,
                working_dir,
                version: None,
                aliases,
                category: Some("Installed".into()),
                tags: vec!["installed".into(), "start-menu".into()],
                icon_key: None,
                score: None,
                usb_relative: false,
            });
        }
    }

    drop(com_guard);
    entries
}

pub(crate) fn is_noise_shortcut(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    NOISE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn is_launchable_target(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("cmd")
                || ext.eq_ignore_ascii_case("bat")
        })
}

fn lnk_app_id(lnk_path: &Path) -> AppId {
    let norm = lnk_path.to_string_lossy().to_ascii_lowercase();
    let hash = xxh3_64(norm.as_bytes());
    AppId::new(format!("lnk::{hash:016x}"))
}

struct ResolvedLink {
    target_path: PathBuf,
    working_dir: Option<PathBuf>,
    description: String,
    has_arguments: bool,
}

fn resolve_lnk(lnk_path: &Path) -> Option<ResolvedLink> {
    // SAFETY: Standard STA COM calls on valid UTF-16 buffers with stack-allocated bounds.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide_path = HSTRING::from(lnk_path.as_os_str());
        persist.Load(&wide_path, STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let mut find_data = WIN32_FIND_DATAW::default();
        link.GetPath(&mut target_buf, &mut find_data, 0).ok()?;
        let target_str = wide_to_string(&target_buf);
        if target_str.is_empty() {
            return None;
        }

        let mut wd_buf = [0u16; 1024];
        let working_dir = link
            .GetWorkingDirectory(&mut wd_buf)
            .ok()
            .map(|_| wide_to_string(&wd_buf))
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        let mut desc_buf = [0u16; 512];
        let description = link
            .GetDescription(&mut desc_buf)
            .ok()
            .map(|_| wide_to_string(&desc_buf))
            .unwrap_or_default();

        let mut args_buf = [0u16; 1024];
        let has_arguments = link
            .GetArguments(&mut args_buf)
            .ok()
            .is_some_and(|_| !wide_to_string(&args_buf).is_empty());

        Some(ResolvedLink {
            target_path: PathBuf::from(target_str),
            working_dir,
            description,
            has_arguments,
        })
    }
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub(crate) struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    pub fn enter() -> Self {
        // SAFETY: Balanced with CoUninitialize only when initialization succeeds.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches the successful CoInitializeEx call on the same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_uninstall_and_help_shortcuts() {
        assert!(is_noise_shortcut("Uninstall MyApp"));
        assert!(is_noise_shortcut("卸载软件"));
        assert!(is_noise_shortcut("App Documentation"));
        assert!(!is_noise_shortcut("Visual Studio Code"));
    }
}

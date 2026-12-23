use std::env;
use std::path::{Path, PathBuf};

use sling_core::{AppEntry, AppId, SourceKind};
use walkdir::WalkDir;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkDataList, IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};
use xxhash_rust::xxh3::xxh3_64;

use crate::msi_shortcut::{
    SLDF_HAS_DARWINID, has_launchable_ext, is_msi_installer_icon_path,
    plan_msi_advertised_shortcut, resolve_msi_shortcut_target,
};
pub(crate) use crate::shortcut_classify::is_noise_shortcut;
use crate::shortcut_classify::{extract_squirrel_target, is_distinct_shortcut};

/// Returns existing User + Common Start Menu Programs directories on Windows.
pub fn start_menu_dirs() -> Vec<PathBuf> {
    ["APPDATA", "PROGRAMDATA"]
        .into_iter()
        .filter_map(|key| env::var(key).ok())
        .map(|base| PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"))
        .filter(|p| p.is_dir())
        .collect()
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
            let is_msi_advertised =
                resolved.has_darwin_id || is_msi_installer_icon_path(&resolved.target_path);
            let description = if resolved.description.is_empty() {
                "Start Menu application".to_string()
            } else {
                resolved.description
            };

            let (
                launch_target,
                resolved_target,
                working_dir,
                subtitle_path,
                aliases,
                tags,
                distinct_instance,
            ) = if is_msi_advertised {
                let msi_target = resolve_msi_shortcut_target(lnk_path);
                let Some(plan) = plan_msi_advertised_shortcut(
                    lnk_path,
                    &resolved.target_path,
                    resolved.target_path.is_file(),
                    resolved.working_dir.as_deref(),
                    msi_target.as_deref(),
                    msi_target.as_deref().is_some_and(Path::is_file),
                ) else {
                    continue;
                };
                if plan.alias_stem.as_deref().is_some_and(is_noise_shortcut) {
                    continue;
                }
                let mut aliases = Vec::new();
                if let Some(stem) = plan.alias_stem
                    && !stem.is_empty()
                    && !stem.eq_ignore_ascii_case(name)
                {
                    aliases.push(stem.to_ascii_lowercase());
                }
                let mut tags = vec!["installed".into(), "start-menu".into()];
                if plan.unresolved_stub {
                    tags.push("msi-unresolved".into());
                }
                (
                    plan.launch_target,
                    plan.resolved_target,
                    plan.working_dir,
                    plan.subtitle_path,
                    aliases,
                    tags,
                    false,
                )
            } else {
                if !is_launchable_target(&resolved.target_path) {
                    continue;
                }
                let squirrel_target =
                    extract_squirrel_target(&resolved.target_path, &resolved.arguments);
                let effective_target = squirrel_target.as_ref().unwrap_or(&resolved.target_path);
                let target_stem = effective_target
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if is_noise_shortcut(target_stem) {
                    continue;
                }
                let working_dir = resolved
                    .working_dir
                    .filter(|d| !d.as_os_str().is_empty())
                    .or_else(|| effective_target.parent().map(PathBuf::from))
                    .unwrap_or_default();
                let has_arguments = !resolved.arguments.is_empty();
                let distinct_instance = squirrel_target.is_none()
                    && is_distinct_shortcut(&resolved.target_path, &resolved.arguments);
                let mut aliases = Vec::new();
                if !distinct_instance
                    && !target_stem.is_empty()
                    && !target_stem.eq_ignore_ascii_case(name)
                {
                    aliases.push(target_stem.to_ascii_lowercase());
                }
                let (launch_target, resolved_target) = if has_arguments {
                    (lnk_path.to_path_buf(), Some(effective_target.clone()))
                } else {
                    (resolved.target_path.clone(), None)
                };
                (
                    launch_target,
                    resolved_target,
                    working_dir,
                    effective_target.display().to_string(),
                    aliases,
                    vec!["installed".into(), "start-menu".into()],
                    distinct_instance,
                )
            };

            entries.push(AppEntry {
                id: lnk_app_id(lnk_path),
                source: SourceKind::Installed,
                name: name.to_string(),
                subtitle: format!("Start Menu · {subtitle_path}"),
                description,
                target_path: launch_target,
                working_dir,
                version: None,
                aliases,
                category: Some("Installed".into()),
                tags,
                icon_key: None,
                score: None,
                usb_relative: false,
                resolved_target,
                distinct_instance,
            });
        }
    }

    drop(com_guard);
    entries
}

fn is_launchable_target(path: &Path) -> bool {
    path.is_file() && has_launchable_ext(path)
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
    arguments: String,
    has_darwin_id: bool,
}

fn resolve_lnk(lnk_path: &Path) -> Option<ResolvedLink> {
    // SAFETY: Standard STA COM calls on valid UTF-16 buffers with stack-allocated bounds.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide_path = HSTRING::from(lnk_path.as_os_str());
        persist.Load(&wide_path, STGM_READ).ok()?;

        let has_darwin_id = link
            .cast::<IShellLinkDataList>()
            .ok()
            .and_then(|dl| dl.GetFlags().ok())
            .is_some_and(|flags| (flags & SLDF_HAS_DARWINID) != 0);

        let mut target_buf = [0u16; 1024];
        let mut find_data = WIN32_FIND_DATAW::default();
        let target_str = if link.GetPath(&mut target_buf, &mut find_data, 0).is_ok() {
            wide_to_string(&target_buf)
        } else {
            String::new()
        };
        if target_str.is_empty() && !has_darwin_id {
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
        let arguments = link
            .GetArguments(&mut args_buf)
            .ok()
            .map(|_| wide_to_string(&args_buf))
            .unwrap_or_default();

        Some(ResolvedLink {
            target_path: PathBuf::from(target_str),
            working_dir,
            description,
            arguments,
            has_darwin_id,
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

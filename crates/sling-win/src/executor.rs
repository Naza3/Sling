use std::mem::size_of;
use std::path::Path;
use std::process::Command;

use sling_core::{LaunchSpec, SlingError, SlingResult};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use crate::start_menu::ComApartmentGuard;
use crate::sys_commands;

/// Launches an application or validated `http(s)://` URL via `ShellExecuteExW`, guaranteeing
/// portable-safe working directory (`CWD = target parent`) unless explicitly overridden, and
/// supporting UWP (`shell:AppsFolder\...`) and UAC elevation (`runas`).
pub fn launch_app(spec: &LaunchSpec) -> SlingResult<()> {
    let target_str = spec.target_path.to_string_lossy();
    if target_str.is_empty() {
        return Err(SlingError::Platform("empty launch target".into()));
    }
    if target_str.starts_with("sling://cmd/") {
        return sys_commands::execute_system_command(&target_str);
    }

    let is_shell_uri = target_str.to_ascii_lowercase().starts_with("shell:");
    let is_web_url = sling_core::is_safe_web_url(&target_str);
    if !is_shell_uri && !is_web_url && !spec.target_path.exists() {
        return Err(SlingError::Platform(format!(
            "target does not exist: {}",
            spec.target_path.display()
        )));
    }

    let _com = ComApartmentGuard::enter();
    let verb = HSTRING::from(if spec.run_as_admin && !is_web_url {
        "runas"
    } else {
        "open"
    });
    let file = HSTRING::from(spec.target_path.as_os_str());
    let params_str = if is_web_url {
        String::new()
    } else {
        format_args(&spec.args)
    };
    let params = (!params_str.is_empty()).then(|| HSTRING::from(params_str));
    let cwd = if is_shell_uri || is_web_url {
        None
    } else {
        spec.effective_working_dir()
            .filter(|d| d.is_dir())
            .map(|d| HSTRING::from(d.as_os_str()))
    };

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: params
            .as_ref()
            .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
        lpDirectory: cwd.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: All HSTRING buffers remain alive for the duration of ShellExecuteExW.
    unsafe {
        ShellExecuteExW(&mut info)
            .map_err(|e| SlingError::Platform(format!("ShellExecuteExW failed: {e}")))?;
    }

    Ok(())
}

/// Opens Windows Explorer selecting the executable file (or opens the directory directly).
pub fn open_containing_folder(target: &Path) -> SlingResult<()> {
    let raw = target.to_string_lossy();
    if raw.to_ascii_lowercase().starts_with("shell:") {
        return Err(SlingError::Platform(
            "UWP / Store apps do not expose a direct folder path".into(),
        ));
    }

    if target.is_file() {
        let arg = format!("/select,\"{}\"", target.display());
        Command::new("explorer.exe")
            .raw_arg(arg)
            .spawn()
            .map_err(SlingError::Io)?;
        return Ok(());
    }

    let dir = if target.is_dir() {
        target
    } else {
        target.parent().ok_or_else(|| {
            SlingError::Platform(format!("folder does not exist: {}", target.display()))
        })?
    };

    if !dir.is_dir() {
        return Err(SlingError::Platform(format!(
            "folder does not exist: {}",
            dir.display()
        )));
    }

    Command::new("explorer.exe")
        .arg(dir)
        .spawn()
        .map_err(SlingError::Io)?;
    Ok(())
}

use std::os::windows::process::CommandExt;

/// Escapes arguments following Windows `CommandLineToArgvW` quoting rules (including
/// doubling backslashes immediately preceding embedded or closing quotes).
pub(crate) fn format_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
                return arg.clone();
            }
            let mut out = String::with_capacity(arg.len() + 4);
            out.push('"');
            let mut backslashes = 0usize;
            for ch in arg.chars() {
                match ch {
                    '\\' => backslashes += 1,
                    '"' => {
                        for _ in 0..(backslashes * 2 + 1) {
                            out.push('\\');
                        }
                        out.push('"');
                        backslashes = 0;
                    }
                    other => {
                        for _ in 0..backslashes {
                            out.push('\\');
                        }
                        out.push(other);
                        backslashes = 0;
                    }
                }
            }
            for _ in 0..(backslashes * 2) {
                out.push('\\');
            }
            out.push('"');
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_arguments_containing_spaces_or_quotes() {
        let args = vec![
            "--profile".into(),
            "My Profile".into(),
            "plain".into(),
            "say \"hi\"".into(),
            r"C:\My Dir\".into(),
        ];
        assert_eq!(
            format_args(&args),
            r#"--profile "My Profile" plain "say \"hi\"" "C:\My Dir\\""#
        );
    }

    #[test]
    fn rejects_non_http_url_schemes_as_missing_targets() {
        let spec = LaunchSpec {
            target_path: Path::new("javascript:alert(1)").to_path_buf(),
            working_dir: None,
            args: Vec::new(),
            run_as_admin: false,
        };
        assert!(launch_app(&spec).is_err());
    }
}

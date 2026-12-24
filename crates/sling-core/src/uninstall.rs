use std::collections::BTreeMap;
use std::path::PathBuf;

/// Live OS process detected inside an application's uninstall / Recycle Bin scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProcessInfo {
    /// OS process identifier (PID).
    pub pid: u32,
    /// Process creation timestamp (Windows 100ns FILETIME ticks, `0` when unavailable) used to
    /// guard against PID-reuse races before sending close or terminate signals.
    pub creation_time: u64,
    /// Display executable filename (e.g. `"FSViewer.exe"`).
    pub image_name: String,
    /// Normalized full executable path when available.
    pub exe_path: PathBuf,
    /// `true` when the process currently owns at least one visible top-level window.
    pub has_visible_window: bool,
    /// `false` for elevated (Administrator) processes, `SYSTEM` services, or protected/external
    /// lockers that Sling refuses or lacks privilege to terminate.
    pub can_terminate: bool,
    /// `true` when detected solely as an external file locker (e.g. Explorer or another app
    /// outside the target package via Restart Manager) rather than an elevated target process.
    pub is_external_lock: bool,
}

/// Aggregated UI display group collapsing multi-process trees (e.g. Electron / Chromium) into
/// a single concise row such as `Code.exe × 6` or `happ.exe (PID 18420)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessDisplayGroup {
    pub image_name: String,
    pub count: usize,
    pub single_pid: Option<u32>,
    pub has_visible_window: bool,
    pub any_elevated: bool,
    pub any_external_lock: bool,
}

/// Groups raw [`RunningProcessInfo`] records case-insensitively by executable image name in a
/// deterministic order (elevated/protected first, then visible windows, then instance count desc).
pub fn group_running_processes(processes: &[RunningProcessInfo]) -> Vec<ProcessDisplayGroup> {
    let mut by_key: BTreeMap<String, ProcessDisplayGroup> = BTreeMap::new();
    for proc in processes {
        let name = if proc.image_name.trim().is_empty() {
            proc.exe_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("process")
                .to_string()
        } else {
            proc.image_name.clone()
        };
        let key = name.to_lowercase();
        let entry = by_key.entry(key).or_insert_with(|| ProcessDisplayGroup {
            image_name: name,
            count: 0,
            single_pid: Some(proc.pid),
            has_visible_window: false,
            any_elevated: false,
            any_external_lock: false,
        });
        entry.count += 1;
        if entry.count > 1 {
            entry.single_pid = None;
        }
        entry.has_visible_window |= proc.has_visible_window;
        if proc.is_external_lock {
            entry.any_external_lock = true;
        } else if !proc.can_terminate {
            entry.any_elevated = true;
        }
    }

    let mut groups: Vec<ProcessDisplayGroup> = by_key.into_values().collect();
    groups.sort_by(|a, b| {
        b.any_elevated
            .cmp(&a.any_elevated)
            .then_with(|| b.any_external_lock.cmp(&a.any_external_lock))
            .then_with(|| b.has_visible_window.cmp(&a.has_visible_window))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| {
                a.image_name
                    .to_lowercase()
                    .cmp(&b.image_name.to_lowercase())
            })
    });
    groups
}

/// Strategy used when the user asks Sling to close detected running processes before uninstalling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessCloseMode {
    /// Send gentle `WM_CLOSE` to visible top-level windows and wait briefly for clean exit.
    Graceful,
    /// Explicitly terminate verified PIDs (`TerminateProcess`) after re-verifying PID identity.
    Force,
}

/// Result of attempting to close or force-terminate running processes in an app's uninstall scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloseProcessOutcome {
    /// Number of target processes that received a close or terminate request.
    pub signaled: usize,
    /// Processes still live inside the app's uninstall scope after waiting.
    pub remaining: Vec<RunningProcessInfo>,
    /// `true` when at least one remaining process is protected by UIPI / Admin / Service or
    /// external-locker isolation.
    pub privilege_blocked: bool,
}

/// Behavioral options for uninstall / Recycle Bin requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UninstallOptions {
    /// Explicit escape hatch honored **only** for `SourceKind::Installed` when delegating to an
    /// official external uninstaller (e.g. apps with `SYSTEM` services that only their elevated
    /// installer can stop). **Never** bypasses running-process safety for `Portable` or `Scoop`.
    pub allow_running_installed_uninstaller: bool,
}

/// Structured classification of an uninstall / Recycle Bin action so the UI can render
/// fully localized status messages independent of the Win32 backend crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallKind {
    PortableTrashed {
        label: String,
    },
    Cancelled,
    BlockedRunning {
        app_name: String,
        processes: Vec<RunningProcessInfo>,
        can_delegate_to_uninstaller: bool,
    },
    InstallerLaunched {
        app_name: String,
    },
    AppsSettingsOpened {
        app_name: String,
    },
    ScoopTerminalOpened {
        package: String,
        is_global: bool,
    },
    ScoopFallbackSettings,
    Custom,
}

/// Structured outcome of an uninstall or Recycle Bin trash request so the UI can distinguish
/// actual removal (triggers rescan), user cancellation (no rescan), running-process blocks,
/// and external uninstaller handoffs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallOutcome {
    pub kind: UninstallKind,
    pub message: String,
    pub removed: bool,
    pub cancelled: bool,
}

impl UninstallOutcome {
    pub fn portable_trashed(label: impl Into<String>) -> Self {
        let label = label.into();
        let message = format!("Moved {label} to Recycle Bin");
        Self {
            kind: UninstallKind::PortableTrashed { label },
            message,
            removed: true,
            cancelled: false,
        }
    }

    pub fn cancelled_by_user() -> Self {
        Self {
            kind: UninstallKind::Cancelled,
            message: "Deletion cancelled".into(),
            removed: false,
            cancelled: true,
        }
    }

    pub fn blocked_running(
        app_name: impl Into<String>,
        processes: Vec<RunningProcessInfo>,
        can_delegate_to_uninstaller: bool,
    ) -> Self {
        let app_name = app_name.into();
        let count = processes.len();
        let message = format!("Blocked uninstall: {app_name} has {count} running process(es)");
        Self {
            kind: UninstallKind::BlockedRunning {
                app_name,
                processes,
                can_delegate_to_uninstaller,
            },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn installer_launched(app_name: impl Into<String>) -> Self {
        let app_name = app_name.into();
        let message = format!("Launched official uninstaller for {app_name}");
        Self {
            kind: UninstallKind::InstallerLaunched { app_name },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn apps_settings_opened(app_name: impl Into<String>) -> Self {
        let app_name = app_name.into();
        let message = format!("Opened Windows Installed Apps to uninstall {app_name}");
        Self {
            kind: UninstallKind::AppsSettingsOpened { app_name },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn scoop_terminal_opened(package: impl Into<String>, is_global: bool) -> Self {
        let package = package.into();
        let flag = if is_global { " -g" } else { "" };
        let message = format!("Opened terminal to confirm scoop uninstall{flag} {package}");
        Self {
            kind: UninstallKind::ScoopTerminalOpened { package, is_global },
            message,
            removed: false,
            cancelled: false,
        }
    }

    pub fn scoop_fallback_settings() -> Self {
        Self {
            kind: UninstallKind::ScoopFallbackSettings,
            message: "Could not identify Scoop package; opened Windows Installed Apps".into(),
            removed: false,
            cancelled: false,
        }
    }

    pub fn removed(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: true,
            cancelled: false,
        }
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: false,
            cancelled: true,
        }
    }

    pub fn launched(message: impl Into<String>) -> Self {
        Self {
            kind: UninstallKind::Custom,
            message: message.into(),
            removed: false,
            cancelled: false,
        }
    }

    pub fn is_blocked_running(&self) -> bool {
        matches!(self.kind, UninstallKind::BlockedRunning { .. })
    }

    pub fn is_external_handoff(&self) -> bool {
        !self.removed && !self.cancelled && !self.is_blocked_running()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_proc(
        pid: u32,
        name: &str,
        visible: bool,
        can_terminate: bool,
        is_external_lock: bool,
    ) -> RunningProcessInfo {
        RunningProcessInfo {
            pid,
            creation_time: 100 + u64::from(pid),
            image_name: name.into(),
            exe_path: PathBuf::from(format!(r"D:\Portable\App\{name}")),
            has_visible_window: visible,
            can_terminate,
            is_external_lock,
        }
    }

    #[test]
    fn groups_multi_process_trees_and_prioritizes_elevated_external_and_visible() {
        let procs = vec![
            mk_proc(101, "Code.exe", true, true, false),
            mk_proc(102, "code.exe", false, true, false),
            mk_proc(103, "Code.exe", false, true, false),
            mk_proc(200, "helper.exe", false, true, false),
            mk_proc(250, "explorer.exe", true, false, true),
            mk_proc(300, "Service.exe", false, false, false),
        ];

        let groups = group_running_processes(&procs);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].image_name, "Service.exe");
        assert!(groups[0].any_elevated);
        assert!(!groups[0].any_external_lock);
        assert_eq!(groups[0].single_pid, Some(300));

        assert_eq!(groups[1].image_name, "explorer.exe");
        assert!(!groups[1].any_elevated);
        assert!(groups[1].any_external_lock);

        assert_eq!(groups[2].image_name, "Code.exe");
        assert_eq!(groups[2].count, 3);
        assert_eq!(groups[2].single_pid, None);
        assert!(groups[2].has_visible_window);

        assert_eq!(groups[3].image_name, "helper.exe");
        assert_eq!(groups[3].count, 1);
        assert_eq!(groups[3].single_pid, Some(200));
    }

    #[test]
    fn blocked_running_outcome_is_neither_removed_cancelled_nor_external_handoff() {
        let outcome = UninstallOutcome::blocked_running(
            "WizTree",
            vec![mk_proc(42, "WizTree64.exe", true, true, false)],
            false,
        );
        assert!(outcome.is_blocked_running());
        assert!(!outcome.removed);
        assert!(!outcome.cancelled);
        assert!(!outcome.is_external_handoff());
    }
}

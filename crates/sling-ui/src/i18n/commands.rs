use sling_core::{UiLanguage, UninstallKind, UninstallOutcome};
use sling_engine::{
    CMD_EMPTY_RECYCLE_ID, CMD_GRID_ID, CMD_LOCK_ID, CMD_RESCAN_ID, CMD_RESTART_EXPLORER_ID,
    CMD_SETTINGS_ID, CMD_SLEEP_ID, CMD_WELCOME_ID,
};

/// Formats a structured [`UninstallOutcome`] into the active UI language without leaking
/// hardcoded backend strings across locales.
pub fn format_uninstall_outcome(outcome: &UninstallOutcome, lang: UiLanguage) -> String {
    match (&outcome.kind, lang) {
        (UninstallKind::PortableTrashed { label }, UiLanguage::ZhCn) => {
            format!("已将 {label} 移入系统回收站")
        }
        (UninstallKind::PortableTrashed { label }, UiLanguage::EnUs) => {
            format!("Moved {label} to Recycle Bin")
        }
        (UninstallKind::Cancelled, UiLanguage::ZhCn) => "已取消删除操作".into(),
        (UninstallKind::Cancelled, UiLanguage::EnUs) => "Deletion cancelled".into(),
        (
            UninstallKind::BlockedRunning {
                app_name,
                processes,
                ..
            },
            UiLanguage::ZhCn,
        ) => format!(
            "已拦截卸载：{app_name} 仍有 {} 个进程正在运行",
            processes.len()
        ),
        (
            UninstallKind::BlockedRunning {
                app_name,
                processes,
                ..
            },
            UiLanguage::EnUs,
        ) => format!(
            "Blocked uninstall: {app_name} still has {} running process(es)",
            processes.len()
        ),
        (UninstallKind::InstallerLaunched { app_name }, UiLanguage::ZhCn) => {
            format!("已启动 {app_name} 的官方卸载程序")
        }
        (UninstallKind::InstallerLaunched { app_name }, UiLanguage::EnUs) => {
            format!("Launched official uninstaller for {app_name}")
        }
        (UninstallKind::AppsSettingsOpened { app_name }, UiLanguage::ZhCn) => {
            format!("已打开系统「已安装的应用」以卸载 {app_name}")
        }
        (UninstallKind::AppsSettingsOpened { app_name }, UiLanguage::EnUs) => {
            format!("Opened Windows Installed Apps to uninstall {app_name}")
        }
        (UninstallKind::ScoopTerminalOpened { package, is_global }, UiLanguage::ZhCn) => {
            let flag = if *is_global { " -g" } else { "" };
            format!("已打开终端确认卸载 scoop uninstall{flag} {package}")
        }
        (UninstallKind::ScoopTerminalOpened { package, is_global }, UiLanguage::EnUs) => {
            let flag = if *is_global { " -g" } else { "" };
            format!("Opened terminal to confirm scoop uninstall{flag} {package}")
        }
        (UninstallKind::ScoopFallbackSettings, UiLanguage::ZhCn) => {
            "未能识别 Scoop 包名，已打开系统应用设置".into()
        }
        (UninstallKind::ScoopFallbackSettings, UiLanguage::EnUs) => {
            "Could not identify Scoop package; opened Windows Installed Apps".into()
        }
        (UninstallKind::Custom, _) => outcome.message.clone(),
    }
}

/// Localized `(name, subtitle, description, category)` for built-in Sling & Windows system commands.
pub fn localized_command_meta(
    id: &str,
    lang: UiLanguage,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match (id, lang) {
        (CMD_LOCK_ID, UiLanguage::ZhCn) => Some((
            "Lock Workstation (锁屏)",
            "Windows System · 立即锁定当前电脑",
            "调用 LockWorkStation 锁定 Windows 桌面。",
            "系统命令",
        )),
        (CMD_LOCK_ID, UiLanguage::EnUs) => Some((
            "Lock Workstation",
            "Windows System · Lock this PC immediately",
            "Calls LockWorkStation to lock the active Windows desktop session.",
            "System Commands",
        )),
        (CMD_SLEEP_ID, UiLanguage::ZhCn) => Some((
            "Sleep PC (睡眠 / 休眠)",
            "Windows System · 进入低功耗睡眠状态",
            "调用 SetSuspendState 让系统进入睡眠模式。",
            "系统命令",
        )),
        (CMD_SLEEP_ID, UiLanguage::EnUs) => Some((
            "Sleep PC",
            "Windows System · Put this PC into low-power sleep",
            "Calls SetSuspendState to suspend Windows to sleep mode.",
            "System Commands",
        )),
        (CMD_RESTART_EXPLORER_ID, UiLanguage::ZhCn) => Some((
            "Restart Windows Explorer (重启资源管理器)",
            "Windows System · 修复任务栏或托盘无响应",
            "结束并重新启动 explorer.exe 桌面外壳进程。",
            "系统命令",
        )),
        (CMD_RESTART_EXPLORER_ID, UiLanguage::EnUs) => Some((
            "Restart Windows Explorer",
            "Windows System · Recover unresponsive taskbar or system tray",
            "Restarts the Windows explorer.exe desktop shell process.",
            "System Commands",
        )),
        (CMD_EMPTY_RECYCLE_ID, UiLanguage::ZhCn) => Some((
            "Empty Recycle Bin (清空回收站)",
            "Windows System · 清空所有驱动器回收站（弹出系统确认框）",
            "调用 SHEmptyRecycleBinW 弹出 Windows 原生确认框清空回收站。",
            "系统命令",
        )),
        (CMD_EMPTY_RECYCLE_ID, UiLanguage::EnUs) => Some((
            "Empty Recycle Bin",
            "Windows System · Empty Recycle Bin across drives (with confirmation)",
            "Calls SHEmptyRecycleBinW with Windows' native confirmation prompt.",
            "System Commands",
        )),
        (CMD_GRID_ID, UiLanguage::ZhCn) => Some((
            "Toggle Portable Category Grid (切换分类网格)",
            "Sling View · 在搜索流与便携分类网格 (Ctrl+G) 间切换",
            "展开便携软件分类网格抽屉，适合浏览记不住名字的便携工具。",
            "系统命令",
        )),
        (CMD_GRID_ID, UiLanguage::EnUs) => Some((
            "Toggle Portable Category Grid",
            "Sling View · Switch between search list and category grid (Ctrl+G)",
            "Opens the portable category grid drawer for visual browsing.",
            "System Commands",
        )),
        (CMD_SETTINGS_ID, UiLanguage::ZhCn) => Some((
            "Sling Settings (打开设置)",
            "Sling Preferences · 管理便携根目录、热键、主题与开机自启 (Ctrl+,)",
            "打开 Sling 可视化设置弹窗。",
            "系统命令",
        )),
        (CMD_SETTINGS_ID, UiLanguage::EnUs) => Some((
            "Sling Settings",
            "Sling Preferences · Manage portable roots, hotkey, theme & startup (Ctrl+,)",
            "Opens the built-in Sling preferences dialog.",
            "System Commands",
        )),
        (CMD_WELCOME_ID, UiLanguage::ZhCn) => Some((
            "Welcome Guide (欢迎向导)",
            "Sling Onboarding · 快速配置主题材质、启动形态、全局热键与便携目录",
            "重新打开 Sling 欢迎引导页，交互式预览并配置核心偏好。",
            "系统命令",
        )),
        (CMD_WELCOME_ID, UiLanguage::EnUs) => Some((
            "Welcome Guide",
            "Sling Onboarding · Configure theme, launch mode, global hotkey & portable folders",
            "Reopens the interactive Sling welcome guide to review or customize core preferences.",
            "System Commands",
        )),
        (CMD_RESCAN_ID, UiLanguage::ZhCn) => Some((
            "Rescan Applications & Portable Roots (重建索引)",
            "Sling Index · 增量刷新开始菜单 / UWP / Scoop 与全部便携目录",
            "立即在后台重新扫描全部已配置目录并刷新 SQLite 缓存（保留置顶与隐藏）。",
            "系统命令",
        )),
        (CMD_RESCAN_ID, UiLanguage::EnUs) => Some((
            "Rescan Applications & Portable Roots",
            "Sling Index · Refresh Start Menu, UWP, Scoop & portable roots",
            "Runs a background rescan of all configured sources while preserving pins and overrides.",
            "System Commands",
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains_hanzi(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    #[test]
    fn english_uninstall_outcomes_and_commands_contain_no_chinese_leakage() {
        let outcomes = [
            UninstallOutcome::portable_trashed("WizTree"),
            UninstallOutcome::cancelled_by_user(),
            UninstallOutcome::blocked_running("WizTree", Vec::new(), false),
            UninstallOutcome::installer_launched("7-Zip"),
            UninstallOutcome::apps_settings_opened("Calculator"),
            UninstallOutcome::scoop_terminal_opened("ripgrep", true),
            UninstallOutcome::scoop_fallback_settings(),
        ];
        for outcome in &outcomes {
            let en = format_uninstall_outcome(outcome, UiLanguage::EnUs);
            let zh = format_uninstall_outcome(outcome, UiLanguage::ZhCn);
            assert!(
                !contains_hanzi(&en),
                "English uninstall toast leaked CJK characters: {en}"
            );
            assert!(
                contains_hanzi(&zh),
                "Chinese uninstall toast missing localized text: {zh}"
            );
        }

        for id in [
            CMD_LOCK_ID,
            CMD_SLEEP_ID,
            CMD_RESTART_EXPLORER_ID,
            CMD_EMPTY_RECYCLE_ID,
            CMD_GRID_ID,
            CMD_SETTINGS_ID,
            CMD_WELCOME_ID,
            CMD_RESCAN_ID,
        ] {
            let (name, sub, desc, cat) =
                localized_command_meta(id, UiLanguage::EnUs).expect("English command meta");
            assert!(!contains_hanzi(name), "{id} English name leaked CJK");
            assert!(!contains_hanzi(sub), "{id} English subtitle leaked CJK");
            assert!(!contains_hanzi(desc), "{id} English description leaked CJK");
            assert!(!contains_hanzi(cat), "{id} English category leaked CJK");

            let (_, zh_sub, zh_desc, zh_cat) =
                localized_command_meta(id, UiLanguage::ZhCn).expect("Chinese command meta");
            assert!(contains_hanzi(zh_sub));
            assert!(contains_hanzi(zh_desc));
            assert!(contains_hanzi(zh_cat));
        }
    }
}

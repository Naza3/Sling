use std::path::PathBuf;

use sling_core::{AppEntry, AppId, ProviderAction, ProviderResult, ResultProvider, SourceKind};
use sling_search::eval_quick_calc;

pub const CMD_RESCAN_ID: &str = "cmd::rescan";
pub const CMD_SETTINGS_ID: &str = "cmd::settings";
pub const CMD_WELCOME_ID: &str = "cmd::welcome";
pub const CMD_GRID_ID: &str = "cmd::toggle-grid";
pub const CMD_LOCK_ID: &str = "cmd::lock";
pub const CMD_SLEEP_ID: &str = "cmd::sleep";
pub const CMD_RESTART_EXPLORER_ID: &str = "cmd::restart-explorer";
pub const CMD_EMPTY_RECYCLE_ID: &str = "cmd::empty-recycle-bin";

/// Built-in inline calculator implementing [`ResultProvider`].
#[derive(Clone, Debug, Default)]
pub struct CalculatorProvider;

impl ResultProvider for CalculatorProvider {
    fn name(&self) -> &'static str {
        "calculator"
    }

    fn query(&self, input: &str) -> Vec<ProviderResult> {
        let Some(ans) = eval_quick_calc(input) else {
            return Vec::new();
        };
        vec![ProviderResult {
            id: "calc::result".into(),
            title: format!("= {ans}"),
            subtitle: format!("即时计算 · {}", input.trim()),
            copy_text: Some(ans),
            action: ProviderAction::Copy,
        }]
    }
}

/// Built-in Windows system commands & Sling actions implementing [`ResultProvider`].
#[derive(Clone, Debug, Default)]
pub struct SystemCommandProvider;

impl SystemCommandProvider {
    pub fn catalog_entries() -> Vec<AppEntry> {
        vec![
            cmd_entry(
                CMD_LOCK_ID,
                "Lock Workstation (锁屏)",
                "Windows System · 立即锁定当前电脑",
                "调用 LockWorkStation 锁定 Windows 桌面。",
                "sling://cmd/lock",
                &["lock", "suoping", "sp", "锁屏", "锁定"],
            ),
            cmd_entry(
                CMD_SLEEP_ID,
                "Sleep PC (睡眠 / 休眠)",
                "Windows System · 进入低功耗睡眠状态",
                "调用 SetSuspendState 让系统进入睡眠模式。",
                "sling://cmd/sleep",
                &[
                    "sleep", "suspend", "xiumian", "shuimian", "sm", "休眠", "睡眠",
                ],
            ),
            cmd_entry(
                CMD_RESTART_EXPLORER_ID,
                "Restart Windows Explorer (重启资源管理器)",
                "Windows System · 修复任务栏或托盘无响应",
                "结束并重新启动 explorer.exe 桌面外壳进程。",
                "sling://cmd/restart-explorer",
                &[
                    "explorer",
                    "restart",
                    "chongqi",
                    "cq",
                    "重启资源管理器",
                    "资源管理器",
                ],
            ),
            cmd_entry(
                CMD_EMPTY_RECYCLE_ID,
                "Empty Recycle Bin (清空回收站)",
                "Windows System · 清空所有驱动器回收站（弹出系统确认框）",
                "调用 SHEmptyRecycleBinW 弹出 Windows 原生确认框清空回收站。",
                "sling://cmd/empty-recycle-bin",
                &[
                    "recycle",
                    "trash",
                    "empty",
                    "huishouzhan",
                    "hsz",
                    "qk",
                    "清空回收站",
                    "回收站",
                ],
            ),
            cmd_entry(
                CMD_GRID_ID,
                "Toggle Portable Category Grid (切换分类网格)",
                "Sling View · 在搜索流与便携分类网格 (Ctrl+G) 间切换",
                "展开便携软件分类网格抽屉，适合浏览记不住名字的便携工具。",
                "sling://ui/toggle-grid",
                &[
                    "grid", "drawer", "wangge", "wg", "fl", "分类", "网格", "抽屉",
                ],
            ),
            cmd_entry(
                CMD_SETTINGS_ID,
                "Sling Settings (打开设置)",
                "Sling Preferences · 管理便携根目录、热键、主题与开机自启 (Ctrl+,)",
                "打开 Sling 可视化设置弹窗。",
                "sling://ui/settings",
                &[
                    "settings",
                    "config",
                    "preferences",
                    "shezhi",
                    "sz",
                    "设置",
                    "配置",
                ],
            ),
            cmd_entry(
                CMD_WELCOME_ID,
                "Welcome Guide (欢迎向导)",
                "Sling Onboarding · 快速配置主题材质、启动形态、全局热键与便携目录",
                "重新打开 Sling 欢迎引导页，交互式预览并配置核心偏好。",
                "sling://ui/welcome",
                &[
                    "welcome",
                    "guide",
                    "onboarding",
                    "wizard",
                    "huanying",
                    "hy",
                    "xiangdao",
                    "xd",
                    "yindao",
                    "欢迎",
                    "向导",
                    "引导",
                ],
            ),
            cmd_entry(
                CMD_RESCAN_ID,
                "Rescan Applications & Portable Roots (重建索引)",
                "Sling Index · 增量刷新开始菜单 / UWP / Scoop 与全部便携目录",
                "立即在后台重新扫描全部已配置目录并刷新 SQLite 缓存（保留置顶与隐藏）。",
                "sling://ui/rescan",
                &[
                    "rescan", "scan", "refresh", "shuaxin", "sx", "扫描", "刷新", "索引",
                ],
            ),
        ]
    }
}

impl ResultProvider for SystemCommandProvider {
    fn name(&self) -> &'static str {
        "system-commands"
    }

    fn query(&self, input: &str) -> Vec<ProviderResult> {
        let q = input.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        Self::catalog_entries()
            .into_iter()
            .filter(|e| {
                e.name.to_lowercase().contains(&q)
                    || e.aliases.iter().any(|a| a.to_lowercase().contains(&q))
            })
            .map(|e| ProviderResult {
                id: e.id.0,
                title: e.name,
                subtitle: e.subtitle,
                copy_text: None,
                action: ProviderAction::Copy,
            })
            .collect()
    }
}

fn cmd_entry(
    id: &str,
    name: &str,
    subtitle: &str,
    description: &str,
    uri: &str,
    aliases: &[&str],
) -> AppEntry {
    AppEntry {
        id: AppId::new(id),
        source: SourceKind::Command,
        name: name.into(),
        subtitle: subtitle.into(),
        description: description.into(),
        target_path: PathBuf::from(uri),
        working_dir: PathBuf::new(),
        version: Some("Built-in".into()),
        aliases: aliases.iter().map(|s| (*s).into()).collect(),
        category: Some("系统命令".into()),
        tags: vec!["command".into(), "system".into()],
        icon_key: None,
        score: None,
        usb_relative: false,
        resolved_target: None,
        distinct_instance: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculator_provider_returns_inline_result() {
        let calc = CalculatorProvider;
        let hits = calc.query("256 * 4");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].copy_text.as_deref(), Some("1024"));
        assert!(calc.query("hello").is_empty());
    }

    #[test]
    fn system_command_provider_matches_english_chinese_and_pinyin() {
        let sys = SystemCommandProvider;
        assert!(sys.query("suoping").iter().any(|r| r.id == CMD_LOCK_ID));
        assert!(
            sys.query("回收站")
                .iter()
                .any(|r| r.id == CMD_EMPTY_RECYCLE_ID)
        );
        assert!(
            sys.query("settings")
                .iter()
                .any(|r| r.id == CMD_SETTINGS_ID)
        );
    }
}

use gpui_kit::assets::IconName;
use sling_core::SourceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Portable,
    Installed,
    Scoop,
}

impl FilterTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Portable, Self::Installed, Self::Scoop];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Portable => "便携包",
            Self::Installed => "已安装",
            Self::Scoop => "Scoop / 命令",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Portable,
            Self::Portable => Self::Installed,
            Self::Installed => Self::Scoop,
            Self::Scoop => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Scoop,
            Self::Portable => Self::All,
            Self::Installed => Self::Portable,
            Self::Scoop => Self::Installed,
        }
    }

    pub fn matches(self, kind: SourceKind) -> bool {
        match self {
            Self::All => true,
            Self::Portable => kind == SourceKind::Portable,
            Self::Installed => matches!(kind, SourceKind::Installed | SourceKind::Uwp),
            Self::Scoop => matches!(kind, SourceKind::Scoop | SourceKind::Command),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DemoAppItem {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub description: &'static str,
    pub source: SourceKind,
    pub executable: &'static str,
    pub working_dir: &'static str,
    pub version: &'static str,
    pub pinyin: &'static str,
    pub tags: &'static [&'static str],
    pub icon: IconName,
    pub gradient: (u32, u32),
    pub pinned: bool,
    pub launches: u32,
    pub last_used: &'static str,
    pub usb_relative: bool,
    pub pe_verified: bool,
    pub hidden: bool,
}

impl DemoAppItem {
    /// Lightweight fuzzy + pinyin scorer used until Milestone 1/2 wires live `IndexSnapshot`.
    pub fn match_score(&self, query: &str) -> Option<i32> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            let pin_bonus = if self.pinned { 500 } else { 0 };
            return Some(pin_bonus + self.launches as i32);
        }

        let name_l = self.name.to_lowercase();
        let py_l = self.pinyin.to_lowercase();
        let sub_l = self.subtitle.to_lowercase();
        let exe_l = self.executable.to_lowercase();

        let best = if name_l == q {
            Some(1000)
        } else if name_l.starts_with(&q) {
            Some(860 - (name_l.len() as i32 - q.len() as i32).min(80))
        } else if py_l
            .split([',', ' '])
            .any(|token| !token.is_empty() && token.starts_with(&q))
        {
            Some(820)
        } else if let Some(pos) = name_l.find(&q) {
            Some(740 - (pos as i32 * 4).min(120))
        } else if exe_l.contains(&q) {
            Some(660)
        } else if py_l.contains(&q) {
            Some(640)
        } else if self.tags.iter().any(|t| t.to_lowercase().contains(&q)) {
            Some(600)
        } else if sub_l.contains(&q) || self.description.to_lowercase().contains(&q) {
            Some(520)
        } else if is_subsequence(&q, &name_l) {
            Some(460)
        } else if is_subsequence(&q, &py_l) {
            Some(430)
        } else {
            None
        };

        best.map(|s| s + (self.launches as i32).min(120) + if self.pinned { 40 } else { 0 })
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut h_chars = haystack.chars();
    for nc in needle.chars() {
        if !h_chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppActionKind {
    Open,
    RunAsAdmin,
    OpenFolder,
    CopyPath,
    TogglePin,
    HideFromIndex,
}

#[derive(Clone, Debug)]
pub struct ActionEntry {
    pub kind: AppActionKind,
    pub label: String,
    pub shortcut: &'static str,
    pub icon: IconName,
    pub destructive: bool,
}

pub fn actions_for(item: &DemoAppItem) -> Vec<ActionEntry> {
    let is_cmd = item.source == SourceKind::Command;
    let mut actions = vec![ActionEntry {
        kind: AppActionKind::Open,
        label: if is_cmd {
            "执行命令".to_string()
        } else {
            "启动程序".to_string()
        },
        shortcut: "Enter",
        icon: IconName::Play,
        destructive: false,
    }];

    if !is_cmd {
        actions.push(ActionEntry {
            kind: AppActionKind::RunAsAdmin,
            label: "以管理员身份运行".to_string(),
            shortcut: "Ctrl+Shift+↵",
            icon: IconName::Shield,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::OpenFolder,
            label: "打开所在目录".to_string(),
            shortcut: "Ctrl+O",
            icon: IconName::FolderOpen,
            destructive: false,
        });
        actions.push(ActionEntry {
            kind: AppActionKind::CopyPath,
            label: "复制程序路径".to_string(),
            shortcut: "Ctrl+Shift+C",
            icon: IconName::Copy,
            destructive: false,
        });
    }

    actions.push(ActionEntry {
        kind: AppActionKind::TogglePin,
        label: if item.pinned {
            "取消置顶".to_string()
        } else {
            "置顶到常用".to_string()
        },
        shortcut: "Ctrl+P",
        icon: IconName::Pin,
        destructive: false,
    });

    if item.source == SourceKind::Portable {
        actions.push(ActionEntry {
            kind: AppActionKind::HideFromIndex,
            label: "从便携索引中隐藏".to_string(),
            shortcut: "Ctrl+H",
            icon: IconName::EyeOff,
            destructive: true,
        });
    }

    actions
}

pub fn sample_items() -> Vec<DemoAppItem> {
    vec![
        DemoAppItem {
            id: "everything-portable",
            name: "Everything Portable",
            subtitle: r"D:\Portable\Everything\Everything64.exe",
            description: "NTFS 毫秒级本地文件检索工具，已通过 PE GUI 主程序启发式自动识别并过滤辅助进程。",
            source: SourceKind::Portable,
            executable: "Everything64.exe",
            working_dir: r"D:\Portable\Everything",
            version: "1.5.0.1383a",
            pinyin: "ev, everything, ss, sousuo, 搜索, 文件搜索",
            tags: &["search", "ntfs", "portable", "绿色"],
            icon: IconName::Search,
            gradient: (0xF97316FF, 0xEA580CFF),
            pinned: true,
            launches: 184,
            last_used: "2 分钟前",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "potplayer-portable",
            name: "PotPlayer Portable",
            subtitle: r"D:\Portable\PotPlayer\PotPlayerMini64.exe",
            description: "高性能本地视频播放器，启动时自动绑定同级目录 CWD 以加载内置 LAV 解码器与 .ini 配置。",
            source: SourceKind::Portable,
            executable: "PotPlayerMini64.exe",
            working_dir: r"D:\Portable\PotPlayer",
            version: "24.12.16",
            pinyin: "pot, potplayer, bfq, bofangqi, 播放器, 视频",
            tags: &["video", "media", "portable", "绿色"],
            icon: IconName::Video,
            gradient: (0xF59E0BFF, 0xD97706FF),
            pinned: true,
            launches: 129,
            last_used: "18 分钟前",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "vscode",
            name: "Visual Studio Code",
            subtitle: r"Start Menu · Microsoft Corporation",
            description: "现代轻量代码编辑器，通过系统开始菜单 .lnk 自动解析目标路径与工作参数。",
            source: SourceKind::Installed,
            executable: "Code.exe",
            working_dir: r"C:\Users\Naza\AppData\Local\Programs\Microsoft VS Code",
            version: "1.99.2",
            pinyin: "vsc, vscode, code, bjq, bianjiqi, 代码",
            tags: &["ide", "editor", "dev", "开发"],
            icon: IconName::CodeXml,
            gradient: (0x3B82F6FF, 0x1D4ED8FF),
            pinned: true,
            launches: 246,
            last_used: "刚刚",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "windows-terminal",
            name: "Windows Terminal",
            subtitle: r"shell:AppsFolder · Microsoft.WindowsTerminal",
            description: "支持多标签、GPU 加速与 PowerShell / WSL 集成的现代终端（UWP / MSIX 应用）。",
            source: SourceKind::Uwp,
            executable: "wt.exe",
            working_dir: r"C:\Users\Naza",
            version: "1.22.3232",
            pinyin: "wt, terminal, zd, zhongduan, 终端, pwsh",
            tags: &["shell", "cli", "uwp", "终端"],
            icon: IconName::Terminal,
            gradient: (0x475569FF, 0x1E293BFF),
            pinned: true,
            launches: 210,
            last_used: "5 分钟前",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "snipaste-portable",
            name: "Snipaste",
            subtitle: r"D:\Portable\Snipaste-2.10\Snipaste.exe",
            description: "极速截图与贴图工具，支持相对路径重定位，拷贝到 U 盘或换盘符后仍可直接启动。",
            source: SourceKind::Portable,
            executable: "Snipaste.exe",
            working_dir: r"D:\Portable\Snipaste-2.10",
            version: "2.10.6",
            pinyin: "snip, snipaste, jt, jietu, 截图, 贴图",
            tags: &["screenshot", "tool", "portable"],
            icon: IconName::Image,
            gradient: (0x06B6D4FF, 0x0284C7FF),
            pinned: false,
            launches: 96,
            last_used: "1 小时前",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "7zip-portable",
            name: "7-Zip File Manager",
            subtitle: r"D:\Portable\7-Zip\7zFM.exe",
            description: "开源高压缩率归档工具，智能过滤了同目录下的 7zG.exe 与 uninstall.exe。",
            source: SourceKind::Portable,
            executable: "7zFM.exe",
            working_dir: r"D:\Portable\7-Zip",
            version: "24.09",
            pinyin: "7z, 7zip, ys, yasuo, 解压, 压缩",
            tags: &["archive", "zip", "portable"],
            icon: IconName::Archive,
            gradient: (0x10B981FF, 0x047857FF),
            pinned: false,
            launches: 74,
            last_used: "昨天",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "hwinfo-portable",
            name: "HWiNFO64 Portable",
            subtitle: r"E:\USB-Tools\HWiNFO\HWiNFO64.exe",
            description: "硬件传感器与系统诊断工具，自动检测移动介质卷标并支持一键提权运行。",
            source: SourceKind::Portable,
            executable: "HWiNFO64.exe",
            working_dir: r"E:\USB-Tools\HWiNFO",
            version: "8.20",
            pinyin: "hw, hwinfo, yj, yingjian, 硬件检测, 温度",
            tags: &["hardware", "usb", "portable", "admin"],
            icon: IconName::Cpu,
            gradient: (0x14B8A6FF, 0x0F766EFF),
            pinned: false,
            launches: 41,
            last_used: "3 天前",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "keepassxc-portable",
            name: "KeePassXC Portable",
            subtitle: r"D:\Portable\KeePassXC\KeePassXC.exe",
            description: "本地离线开源密码管理器，PortableApps 规范 `appinfo.ini` 自动识别元数据。",
            source: SourceKind::Portable,
            executable: "KeePassXC.exe",
            working_dir: r"D:\Portable\KeePassXC",
            version: "2.7.9",
            pinyin: "kp, keepass, mm, mima, 密码",
            tags: &["security", "password", "portable"],
            icon: IconName::KeyRound,
            gradient: (0x22C55EFF, 0x15803DFF),
            pinned: false,
            launches: 63,
            last_used: "今天",
            usb_relative: true,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "obsidian",
            name: "Obsidian",
            subtitle: r"Start Menu · Dynalist Inc.",
            description: "基于本地 Markdown 知识库的双链笔记软件，支持全拼与拼音首字母秒搜。",
            source: SourceKind::Installed,
            executable: "Obsidian.exe",
            working_dir: r"C:\Users\Naza\AppData\Local\Programs\Obsidian",
            version: "1.8.4",
            pinyin: "ob, obsidian, bj, biji, 笔记, markdown",
            tags: &["notes", "markdown", "knowledge"],
            icon: IconName::Sparkles,
            gradient: (0x8B5CF6FF, 0x6D28D9FF),
            pinned: false,
            launches: 112,
            last_used: "40 分钟前",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "cloudmusic",
            name: "网易云音乐",
            subtitle: r"Registry AppPaths · NetEase",
            description: "示例中文拼音检索：输入 `wyy`、`wangyi` 或 `yy` 即可直接置顶命中。",
            source: SourceKind::Installed,
            executable: "cloudmusic.exe",
            working_dir: r"C:\Program Files (x86)\NetEase\CloudMusic",
            version: "3.1.2",
            pinyin: "wyy, wyyyy, wangyiyun, yy, yinyue, 音乐",
            tags: &["music", "audio", "音乐"],
            icon: IconName::Music,
            gradient: (0xEF4444FF, 0xB91C1CFF),
            pinned: false,
            launches: 88,
            last_used: "3 小时前",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "chrome",
            name: "Google Chrome",
            subtitle: r"Start Menu · Google LLC",
            description: "现代网页浏览器，已索引自系统公共开始菜单与注册表 App Paths。",
            source: SourceKind::Installed,
            executable: "chrome.exe",
            working_dir: r"C:\Program Files\Google\Chrome\Application",
            version: "134.0",
            pinyin: "ch, chrome, llq, liulanqi, 浏览器",
            tags: &["browser", "web"],
            icon: IconName::Globe,
            gradient: (0x6366F1FF, 0x4338CAFF),
            pinned: false,
            launches: 158,
            last_used: "12 分钟前",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "scoop-neovim",
            name: "Neovim (Scoop)",
            subtitle: r"~\scoop\apps\neovim\current\bin\nvim.exe",
            description: "通过 Scoop `manifest.json` 与 `shims` 目录自动发现的终端编辑器。",
            source: SourceKind::Scoop,
            executable: "nvim.exe",
            working_dir: r"C:\Users\Naza\scoop\apps\neovim\current\bin",
            version: "0.11.0",
            pinyin: "nvim, neovim, vim, scoop, 编辑器",
            tags: &["scoop", "cli", "editor"],
            icon: IconName::FileCode,
            gradient: (0x84CC16FF, 0x4D7C0FFF),
            pinned: false,
            launches: 52,
            last_used: "2 天前",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "scoop-lazygit",
            name: "Lazygit (Scoop)",
            subtitle: r"~\scoop\shims\lazygit.exe",
            description: "终端 Git TUI 工具，自动从 Scoop shims 列表提取入口并支持在当前工作目录启动。",
            source: SourceKind::Scoop,
            executable: "lazygit.exe",
            working_dir: r"C:\Users\Naza\scoop\apps\lazygit\current",
            version: "0.45.2",
            pinyin: "lg, lazygit, git, scoop",
            tags: &["scoop", "git", "tui"],
            icon: IconName::GitBranch,
            gradient: (0xEAB308FF, 0xCA8A04FF),
            pinned: false,
            launches: 67,
            last_used: "昨天",
            usb_relative: false,
            pe_verified: true,
            hidden: false,
        },
        DemoAppItem {
            id: "cmd-rescan",
            name: "Rescan Portable Directories",
            subtitle: r"Sling Command · 增量刷新 3 个便携根目录",
            description: "立即触发 PE 头启发式扫描器重新遍历已配置的便携目录并刷新图标缓存。",
            source: SourceKind::Command,
            executable: "sling://rescan-portable",
            working_dir: r"D:\Portable",
            version: "Built-in",
            pinyin: "rescan, scan, sx, shuaxin, 扫描, 刷新便携目录",
            tags: &["command", "index", "portable"],
            icon: IconName::Zap,
            gradient: (0xA855F7FF, 0x7E22CEFF),
            pinned: false,
            launches: 19,
            last_used: "今天",
            usb_relative: false,
            pe_verified: false,
            hidden: false,
        },
    ]
}

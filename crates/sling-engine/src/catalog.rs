/// Offline built-in curated catalog entry for zero-network auto-classification,
/// concise Chinese summaries, and functional search keywords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub patterns: &'static [&'static str],
    pub category: &'static str,
    pub summary: &'static str,
    pub keywords: &'static [&'static str],
}

/// Curated offline dictionary of popular Windows & portable apps (~90 high-frequency tools).
/// Runs completely locally with zero network requests during index refresh.
const CATALOG: &[CatalogEntry] = &[
    // --- 文件检索与磁盘分析 ---
    CatalogEntry {
        patterns: &["everything"],
        category: "文件工具",
        summary: "基于 NTFS 索引的毫秒级本地文件名极速搜索工具",
        keywords: &["搜文件", "全盘搜索", "找文件", "文件名搜索", "ntfs search"],
    },
    CatalogEntry {
        patterns: &["wiztree"],
        category: "磁盘清理",
        summary: "极速扫描 NTFS 硬盘空间占用并可视化定位大文件",
        keywords: &["查大文件", "磁盘分析", "清理空间", "硬盘占用", "disk space"],
    },
    CatalogEntry {
        patterns: &["spacesniffer", "windirstat", "treesize"],
        category: "磁盘清理",
        summary: "图形化扫描磁盘目录体积占用并快速定位大文件",
        keywords: &[
            "查大文件",
            "磁盘分析",
            "清理空间",
            "目录大小",
            "disk analyzer",
        ],
    },
    CatalogEntry {
        patterns: &["listary"],
        category: "文件工具",
        summary: "Windows 快速文件检索与文件对话框跳转增强工具",
        keywords: &["搜文件", "快速跳转", "文件检索", "launcher"],
    },
    CatalogEntry {
        patterns: &[
            "totalcmd",
            "total commander",
            "doublecmd",
            "directory opus",
            "dopus",
            "files",
        ],
        category: "文件工具",
        summary: "双栏高效文件管理器，支持批量重命名与快速对比",
        keywords: &["文件管理", "双栏资源管理器", "批量重命名", "file manager"],
    },
    CatalogEntry {
        patterns: &["freefilesync", "syncthing", "goodsync"],
        category: "文件工具",
        summary: "跨目录与多设备文件夹增量同步与备份工具",
        keywords: &["文件同步", "备份", "目录对比", "folder sync"],
    },
    CatalogEntry {
        patterns: &["localsend"],
        category: "网络传输",
        summary: "局域网免流量跨平台文件与剪贴板互传工具",
        keywords: &["传文件", "局域网传输", "隔空投送", "airdrop", "lan share"],
    },
    // --- 压缩归档 ---
    CatalogEntry {
        patterns: &[
            "7zfm", "7-zip", "7zip", "bandizip", "winrar", "nanazip", "peazip",
        ],
        category: "压缩归档",
        summary: "高压缩率多格式压缩与解压工具，支持 ZIP/7Z/RAR",
        keywords: &["解压", "压缩包", "打包", "archive", "unzip", "rar"],
    },
    // --- 影音播放与录屏编辑 ---
    CatalogEntry {
        patterns: &["potplayer", "potplayermini"],
        category: "影音媒体",
        summary: "支持硬件解码与字幕增强的高性能全格式视频播放器",
        keywords: &["看视频", "播放器", "字幕", "硬解", "video player"],
    },
    CatalogEntry {
        patterns: &["vlc", "mpv", "mpc-hc", "mpc-be", "iina", "kodi"],
        category: "影音媒体",
        summary: "开源跨格式本地与流媒体音视频播放器",
        keywords: &["看视频", "播放器", "流媒体", "media player"],
    },
    CatalogEntry {
        patterns: &[
            "foobar2000",
            "musicbee",
            "aimp",
            "cloudmusic",
            "网易云音乐",
            "qqmusic",
            "spotify",
        ],
        category: "影音媒体",
        summary: "本地无损音乐或在线流媒体音频播放管理工具",
        keywords: &["听歌", "音乐播放", "无损音频", "music player"],
    },
    CatalogEntry {
        patterns: &["obs64", "obs32", "obs studio"],
        category: "录屏影音",
        summary: "专业开源屏幕录制与实时推流直播工具",
        keywords: &["录屏", "直播", "推流", "屏幕录制", "screen recorder"],
    },
    CatalogEntry {
        patterns: &["handbrake", "shanaencoder", "formatfactory", "ffmpeg"],
        category: "影音媒体",
        summary: "多格式视频转码、压制与音视频流处理工具",
        keywords: &["视频转码", "压缩视频", "格式转换", "剪辑", "transcode"],
    },
    CatalogEntry {
        patterns: &["audacity"],
        category: "影音媒体",
        summary: "免费开源多轨音频录制、降噪与剪辑编辑器",
        keywords: &["剪音频", "录音", "降噪", "音频编辑", "audio editor"],
    },
    // --- 截图、图像与设计 ---
    CatalogEntry {
        patterns: &["snipaste"],
        category: "截图设计",
        summary: "轻量级截图标注、取色与桌面置顶贴图工具",
        keywords: &["截图", "贴图", "取色", "标注", "screenshot", "pin"],
    },
    CatalogEntry {
        patterns: &[
            "sharex",
            "pixpin",
            "flameshot",
            "fscapture",
            "faststone capture",
        ],
        category: "截图设计",
        summary: "全能截图标注、长截图、OCR 文字识别与 GIF 录屏工具",
        keywords: &["截图", "长截图", "ocr", "录gif", "取色", "screenshot"],
    },
    CatalogEntry {
        patterns: &["screentogif"],
        category: "截图设计",
        summary: "轻量屏幕录制并逐帧编辑导出 GIF 动图工具",
        keywords: &["录gif", "动图制作", "录屏", "gif recorder"],
    },
    CatalogEntry {
        patterns: &[
            "fsviewer",
            "faststone image viewer",
            "honeyview",
            "bandiview",
            "imageglass",
            "irfanview",
            "xnview",
            "nomacs",
            "jpegview",
        ],
        category: "图像查看",
        summary: "极速轻量多格式看图与压缩包内图片预览工具",
        keywords: &["看图", "图片浏览器", "漫读", "image viewer"],
    },
    CatalogEntry {
        patterns: &[
            "gimp",
            "photoshop",
            "affinity",
            "krita",
            "paintdotnet",
            "paint.net",
        ],
        category: "截图设计",
        summary: "图层级位图图像编辑、修图与数字绘画工具",
        keywords: &["修图", "P图", "图片编辑", "绘画", "image editor"],
    },
    CatalogEntry {
        patterns: &["inkscape", "figma", "blender"],
        category: "截图设计",
        summary: "矢量图形设计、界面原型或三维建模渲染工具",
        keywords: &["矢量图", "建模", "设计", "svg", "3d"],
    },
    // --- 装机、U盘启动与系统诊断 ---
    CatalogEntry {
        patterns: &["rufus", "ventoy", "balenaetcher"],
        category: "系统工具",
        summary: "制作 Windows/Linux 可引导 U 盘启动盘与镜像写入工具",
        keywords: &[
            "写U盘",
            "启动盘",
            "装系统",
            "镜像写入",
            "bootable usb",
            "iso",
        ],
    },
    CatalogEntry {
        patterns: &["dism++", "dismplusplus"],
        category: "系统工具",
        summary: "Windows 系统深度清理、更新管理、驱动与映像维护工具",
        keywords: &[
            "系统清理",
            "垃圾清理",
            "驱动备份",
            "系统优化",
            "windows cleanup",
        ],
    },
    CatalogEntry {
        patterns: &["geek", "hibit", "bcuninstaller", "revo"],
        category: "系统工具",
        summary: "强力卸载软件并深度扫描清理残留注册表与文件",
        keywords: &["卸载软件", "清理残留", "强力卸载", "uninstaller"],
    },
    CatalogEntry {
        patterns: &[
            "cpuz", "cpu-z", "gpuz", "gpu-z", "hwinfo", "aida64", "speccy",
        ],
        category: "硬件检测",
        summary: "实时检测 CPU/显卡/主板硬件参数与温度功耗传感器",
        keywords: &["看配置", "硬件检测", "测温度", "显卡信息", "hardware info"],
    },
    CatalogEntry {
        patterns: &[
            "diskinfo",
            "crystaldiskinfo",
            "diskmark",
            "crystaldiskmark",
            "hd sentinel",
        ],
        category: "硬件检测",
        summary: "检测固态/机械硬盘 SMART 健康度与顺序/随机读写测速",
        keywords: &["测硬盘", "硬盘健康", "固态寿命", "测速", "ssd smart"],
    },
    CatalogEntry {
        patterns: &[
            "procexp",
            "process explorer",
            "processhacker",
            "systeminformer",
        ],
        category: "系统工具",
        summary: "增强版进程管理器，可查看进程句柄、DLL 与文件占用",
        keywords: &["看进程", "查文件占用", "任务管理器", "句柄", "process"],
    },
    CatalogEntry {
        patterns: &["procmon", "process monitor"],
        category: "系统工具",
        summary: "实时监控 Windows 文件系统、注册表与进程活动日志",
        keywords: &["监控进程", "注册表监控", "排查故障", "trace"],
    },
    CatalogEntry {
        patterns: &["autoruns"],
        category: "系统工具",
        summary: "全面查看并管理 Windows 开机启动项、计划任务与服务",
        keywords: &["开机启动项", "禁用自启", "启动管理", "startup"],
    },
    CatalogEntry {
        patterns: &["powertoys"],
        category: "效率工具",
        summary: "微软官方效率工具集，含窗口分屏、取色、批量改名与 OCR",
        keywords: &["窗口分屏", "效率工具", "批量重命名", "取色", "置顶窗口"],
    },
    // --- 网络、抓包、代理与下载 ---
    CatalogEntry {
        patterns: &["wireshark", "fiddler", "charles", "reqable", "mitmproxy"],
        category: "网络开发",
        summary: "网络数据包抓取与 HTTP/HTTPS 接口流量调试分析工具",
        keywords: &[
            "抓包",
            "网络分析",
            "接口调试",
            "packet capture",
            "http debug",
        ],
    },
    CatalogEntry {
        patterns: &[
            "clash", "v2rayn", "sing-box", "nekoray", "flclash", "mihomo",
        ],
        category: "网络工具",
        summary: "规则分流网络代理客户端，支持多协议节点管理",
        keywords: &["代理", "梯子", "规则分流", "科学上网", "proxy"],
    },
    CatalogEntry {
        patterns: &[
            "qbittorrent",
            "aria2",
            "motrix",
            "idm",
            "idman",
            "fdm",
            "ndm",
            "neatdm",
        ],
        category: "下载工具",
        summary: "多线程高速文件下载器或 BT/磁力链接下载工具",
        keywords: &[
            "下载",
            "磁力",
            "bt下载",
            "多线程下载",
            "torrent",
            "downloader",
        ],
    },
    CatalogEntry {
        patterns: &[
            "winscp",
            "filezilla",
            "mobaxterm",
            "xshell",
            "finalshell",
            "windterm",
            "putty",
            "tabby",
        ],
        category: "网络开发",
        summary: "SSH 远程终端登录与 SFTP/FTP 服务器文件传输工具",
        keywords: &["连服务器", "ssh终端", "ftp传输", "远程连接", "sftp"],
    },
    CatalogEntry {
        patterns: &[
            "rustdesk",
            "anydesk",
            "teamviewer",
            "sunlogin",
            "todesk",
            "parsec",
            "moonlight",
        ],
        category: "远程控制",
        summary: "低延迟远程桌面控制与跨设备屏幕串流工具",
        keywords: &["远程桌面", "远控", "串流", "remote desktop"],
    },
    // --- 开发、终端与编辑器 ---
    CatalogEntry {
        patterns: &[
            "code",
            "vscode",
            "visual studio code",
            "cursor",
            "windsurf",
            "zed",
        ],
        category: "开发编程",
        summary: "现代化可扩展代码编辑器，支持多语言调试与 AI 编程",
        keywords: &["写代码", "编程", "代码编辑器", "ide", "developer"],
    },
    CatalogEntry {
        patterns: &[
            "idea",
            "pycharm",
            "clion",
            "rustrover",
            "goland",
            "webstorm",
            "datagrip",
            "rider",
        ],
        category: "开发编程",
        summary: "JetBrains 专业集成开发环境，提供智能重构与深度调试",
        keywords: &["写代码", "编程", "ide", "重构", "调试"],
    },
    CatalogEntry {
        patterns: &[
            "windowsterminal",
            "wt",
            "wezterm",
            "alacritty",
            "hyper",
            "cmder",
            "conemu",
        ],
        category: "开发编程",
        summary: "支持多标签与 GPU 加速的现代命令行终端模拟器",
        keywords: &["命令行", "终端", "shell", "powershell", "terminal"],
    },
    CatalogEntry {
        patterns: &[
            "notepad++",
            "notepad3",
            "notepad2",
            "sublime_text",
            "sublime",
            "emeditor",
        ],
        category: "文本编辑",
        summary: "秒开轻量级代码与大文本编辑器，支持正则查找替换",
        keywords: &["文本编辑", "记事本", "看大日志", "正则替换", "text editor"],
    },
    CatalogEntry {
        patterns: &[
            "git",
            "git-bash",
            "sourcetree",
            "fork",
            "gitkraken",
            "tortoisegit",
            "lazygit",
        ],
        category: "开发编程",
        summary: "Git 代码版本控制与可视化分支提交历史管理工具",
        keywords: &["版本控制", "代码提交", "git管理", "分支对比"],
    },
    CatalogEntry {
        patterns: &[
            "dbeaver",
            "navicat",
            "heidisql",
            "tableplus",
            "sqlitebrowser",
            "db browser",
        ],
        category: "开发编程",
        summary: "多引擎数据库可视化查询、表结构设计与 SQL 调试工具",
        keywords: &["查数据库", "sql查询", "数据库管理", "sqlite", "mysql"],
    },
    CatalogEntry {
        patterns: &["postman", "insomnia", "apifox", "bruno", "hoppscotch"],
        category: "开发编程",
        summary: "REST/GraphQL API 接口测试、调试与文档协作工具",
        keywords: &["测接口", "发请求", "api调试", "http测试"],
    },
    CatalogEntry {
        patterns: &["docker", "podman", "orbstack"],
        category: "开发编程",
        summary: "容器化镜像构建与本地微服务运行环境管理工具",
        keywords: &["容器", "镜像", "微服务", "container"],
    },
    // --- 文档、笔记、PDF 与密码 ---
    CatalogEntry {
        patterns: &[
            "obsidian", "typora", "logseq", "notion", "joplin", "siyuan", "marktext",
        ],
        category: "笔记文档",
        summary: "Markdown 知识库笔记与双链文档写作管理工具",
        keywords: &["记笔记", "写文档", "markdown", "知识库", "notes"],
    },
    CatalogEntry {
        patterns: &["sumatrapdf", "foxit", "acrobat", "pdfgear", "calibre"],
        category: "办公阅读",
        summary: "极速轻量 PDF / EPUB / 电子书阅读与批注工具",
        keywords: &["看pdf", "电子书", "阅读器", "pdf reader", "ebook"],
    },
    CatalogEntry {
        patterns: &[
            "wps",
            "winword",
            "excel",
            "powerpnt",
            "soffice",
            "libreoffice",
            "onlyoffice",
        ],
        category: "办公阅读",
        summary: "文字文档、电子表格与演示文稿办公套件",
        keywords: &["办公", "文档", "表格", "ppt", "office"],
    },
    CatalogEntry {
        patterns: &["keepassxc", "keepass", "bitwarden", "1password", "enpass"],
        category: "安全密码",
        summary: "本地加密或跨设备同步的开源密码与密钥保险库",
        keywords: &["管密码", "密码本", "二步验证", "password manager", "vault"],
    },
    // --- 浏览器与通讯 ---
    CatalogEntry {
        patterns: &[
            "chrome",
            "msedge",
            "firefox",
            "brave",
            "vivaldi",
            "arc",
            "zen",
            "floorp",
            "centbrowser",
        ],
        category: "网页浏览",
        summary: "现代多标签网页浏览器，支持扩展插件与开发者工具",
        keywords: &["上网", "浏览器", "网页", "browser"],
    },
    CatalogEntry {
        patterns: &[
            "wechat", "weixin", "微信", "qq", "tim", "telegram", "discord", "slack", "feishu",
            "lark", "dingtalk",
        ],
        category: "即时通讯",
        summary: "即时聊天、语音视频通话与团队协作沟通软件",
        keywords: &["聊天", "通讯", "消息", "开会", "chat", "messenger"],
    },
    CatalogEntry {
        patterns: &["steam", "epicgameslauncher", "playnite", "retroarch"],
        category: "游戏娱乐",
        summary: "PC 游戏库聚合启动器与跨平台模拟器前端",
        keywords: &["玩游戏", "游戏库", "模拟器", "games"],
    },
];

/// High-ambiguity common English words that must match ONLY the executable stem or an exact
/// display name (never as substrings inside unrelated titles like "QR Code Generator" or "My Files").
fn is_stem_only_pattern(pat: &str) -> bool {
    matches!(
        pat,
        "code" | "files" | "fork" | "arc" | "zen" | "idea" | "geek" | "git"
    )
}

fn strip_catalog_arch_suffix(stem: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        "_aarch64", "-aarch64", "aarch64", "_arm64", "-arm64", "arm64", "_amd64", "-amd64",
        "amd64", "_x86_64", "-x86_64", "x86_64", "_win64", "-win64", "win64", "_win32", "-win32",
        "win32", "_x64", "-x64", "x64", "_x86", "-x86", "x86", "portable", "_64a", "-64a", "64a",
        "_64", "-64", "64", "_32", "-32", "32",
    ];
    let mut cur = stem;
    for _ in 0..2 {
        let mut changed = false;
        for &suf in SUFFIXES {
            if let Some(stripped) = cur.strip_suffix(suf) {
                let trimmed = stripped.trim_end_matches(['_', '-', ' ', '.']);
                if trimmed.len() >= 2 {
                    cur = trimmed;
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    cur
}

/// Matches an app name and executable stem against the zero-network offline catalog.
/// Uses exact or token-boundary matching so unrelated utilities never get misclassified.
pub fn lookup_offline_catalog(app_name: &str, exe_stem: &str) -> Option<&'static CatalogEntry> {
    let name_norm = app_name.trim().to_lowercase();
    let stem_norm = exe_stem.trim().to_lowercase();
    let stem_stripped = strip_catalog_arch_suffix(&stem_norm);

    for entry in CATALOG {
        for &pat in entry.patterns {
            if matches_pattern(&stem_norm, pat) || matches_pattern(stem_stripped, pat) {
                return Some(entry);
            }
            if is_stem_only_pattern(pat) {
                if name_norm == pat {
                    return Some(entry);
                }
            } else if matches_pattern(&name_norm, pat) {
                return Some(entry);
            }
        }
    }
    None
}

fn matches_pattern(candidate: &str, pat: &str) -> bool {
    if candidate.is_empty() || pat.is_empty() {
        return false;
    }
    if candidate == pat {
        return true;
    }
    // Short patterns (<= 3 ASCII chars like "wt", "qq", "git", "idm") require exact match
    // or clean word-boundary match to avoid false positives like "newt" or "digital".
    if pat.len() <= 3 && pat.is_ascii() {
        return candidate
            .split(|c: char| !c.is_alphanumeric())
            .any(|tok| tok == pat);
    }
    for (pos, _) in candidate.match_indices(pat) {
        let before_ok = pos == 0
            || !candidate[..pos]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let end = pos + pat.len();
        let after_ok = end == candidate.len()
            || !candidate[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
            || candidate[end..].starts_with("64")
            || candidate[end..].starts_with("32")
            || candidate[end..].starts_with("mini")
            || candidate[end..].starts_with("portable");
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_popular_portable_and_installed_apps() {
        let wiz = lookup_offline_catalog("WizTree", "WizTree_x64").unwrap();
        assert_eq!(wiz.category, "磁盘清理");
        assert!(wiz.keywords.contains(&"查大文件"));

        let pot = lookup_offline_catalog("PotPlayer Portable", "PotPlayerMini64").unwrap();
        assert_eq!(pot.category, "影音媒体");

        let snip = lookup_offline_catalog("Snipaste", "Snipaste").unwrap();
        assert_eq!(snip.category, "截图设计");

        let rufus = lookup_offline_catalog("Rufus 4.5", "rufus-4.5p").unwrap();
        assert_eq!(rufus.category, "系统工具");

        let vsc = lookup_offline_catalog("Visual Studio Code", "Code").unwrap();
        assert_eq!(vsc.category, "开发编程");

        let fs_viewer = lookup_offline_catalog("FastStone Image Viewer", "FSViewer").unwrap();
        assert_eq!(fs_viewer.category, "图像查看");
        let fs_cap = lookup_offline_catalog("FastStone Capture", "FSCapture").unwrap();
        assert_eq!(fs_cap.category, "截图设计");
    }

    #[test]
    fn ambiguous_and_short_patterns_do_not_false_positive() {
        assert!(lookup_offline_catalog("DigitalClock", "digitalclock").is_none());
        assert!(lookup_offline_catalog("NewTask", "newtask").is_none());
        assert!(lookup_offline_catalog("QR Code Generator", "qrcodegen").is_none());
        assert!(lookup_offline_catalog("My Files Backup", "myfilesbackup").is_none());
        assert!(lookup_offline_catalog("Windows Terminal", "wt").is_some());
    }
}

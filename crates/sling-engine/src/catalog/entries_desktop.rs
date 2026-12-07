use super::CatalogEntry;

/// Curated offline catalog: file/disk tools, archives, media, screenshot/design, and system utilities.
pub(super) const DESKTOP_ENTRIES: &[CatalogEntry] = &[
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
            "faststonecapture",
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
            "faststoneviewer",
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
];

use super::CategoryDef;

/// Default 12 orthogonal primary categories seeded for new and upgraded configs.
/// Users can freely add, rename, delete, or reset these categories in Settings.
pub fn default_categories() -> Vec<CategoryDef> {
    const SPECS: &[(&str, &str, &str, &str)] = &[
        (
            "dev",
            "开发编程",
            "Development",
            "IDE, terminal, Git, compilers, SDK, Python/Conda, database, API debugging",
        ),
        (
            "system",
            "系统工具",
            "System",
            "disk analyzer/cleaner, hardware monitor, uninstaller, drivers, registry, locale",
        ),
        (
            "files",
            "文件压缩",
            "Files & Archive",
            "file manager, file search, zip/archive, sync/backup, LAN file transfer",
        ),
        (
            "network",
            "网络代理",
            "Network",
            "web browser, proxy/VPN/router, SSH/FTP, remote desktop, packet capture",
        ),
        (
            "download",
            "下载传输",
            "Downloads",
            "download manager, torrent/magnet client, cloud storage sync",
        ),
        (
            "media",
            "影音媒体",
            "Media",
            "video/audio player, music, screen recorder, media editing and conversion",
        ),
        (
            "image",
            "图像截图",
            "Graphics",
            "screenshot, image viewer, photo editor, design, OCR, color picker",
        ),
        (
            "office",
            "办公阅读",
            "Office & Docs",
            "office suite, PDF reader, notes, markdown, text editor, translation",
        ),
        (
            "comm",
            "社交通讯",
            "Communication",
            "instant messaging, chat, email, voice/video conferencing",
        ),
        (
            "security",
            "安全密码",
            "Security",
            "password manager, encryption, 2FA, antivirus, firewall",
        ),
        (
            "productivity",
            "效率实用",
            "Utilities",
            "clipboard, window manager, automation, finance/stock tools, vertical utilities",
        ),
        (
            "games",
            "游戏娱乐",
            "Games",
            "game store, game launcher, emulator, gaming utilities",
        ),
    ];
    SPECS
        .iter()
        .map(|&(id, zh, en, hint)| CategoryDef::builtin(id, zh, en, hint))
        .collect()
}

pub(super) const LEGACY_SYNONYMS: &[(&str, &[&str])] = &[
    (
        "dev",
        &[
            "开发编程",
            "网络开发",
            "编程开发",
            "代码工具",
            "development",
            "developer",
            "programming",
            "coding",
        ],
    ),
    (
        "system",
        &[
            "系统工具",
            "磁盘清理",
            "磁盘分析",
            "硬件检测",
            "硬件管理",
            "卸载工具",
            "系统维护",
            "system",
            "system tools",
            "disk",
            "hardware",
        ],
    ),
    (
        "files",
        &[
            "文件工具",
            "文件压缩",
            "压缩归档",
            "文件传输",
            "文件管理",
            "files",
            "file",
            "archive",
            "files & archive",
        ],
    ),
    (
        "network",
        &[
            "网络工具",
            "网络代理",
            "网络传输",
            "网页浏览",
            "远程控制",
            "浏览器",
            "network",
            "browser",
            "proxy",
            "remote",
        ],
    ),
    (
        "download",
        &[
            "下载工具",
            "下载传输",
            "网盘下载",
            "download",
            "downloads",
            "downloader",
        ],
    ),
    (
        "media",
        &[
            "影音媒体",
            "录屏影音",
            "影音播放",
            "视频播放",
            "音频工具",
            "media",
            "audio",
            "video",
            "music",
        ],
    ),
    (
        "image",
        &[
            "图像截图",
            "截图设计",
            "截图工具",
            "图像查看",
            "图像处理",
            "设计工具",
            "image",
            "graphics",
            "screenshot",
            "design",
        ],
    ),
    (
        "office",
        &[
            "办公阅读",
            "笔记文档",
            "文本编辑",
            "办公文档",
            "文档阅读",
            "office",
            "office & docs",
            "docs",
            "notes",
            "editor",
        ],
    ),
    (
        "comm",
        &[
            "社交通讯",
            "即时通讯",
            "聊天通讯",
            "comm",
            "communication",
            "chat",
            "social",
        ],
    ),
    (
        "security",
        &[
            "安全密码",
            "安全工具",
            "密码管理",
            "security",
            "password",
            "privacy",
        ],
    ),
    (
        "productivity",
        &[
            "效率实用",
            "效率工具",
            "实用工具",
            "股票分析",
            "金融工具",
            "productivity",
            "utilities",
            "utility",
            "tools",
        ],
    ),
    (
        "games",
        &["游戏娱乐", "游戏工具", "games", "gaming", "entertainment"],
    ),
];

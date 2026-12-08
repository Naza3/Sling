/// Strict 1-app-per-row synonym table bridging cross-language / cross-source naming
/// (e.g. Start Menu `"微信"` <-> Portable `"WeChat"`, UWP `"终端"` <-> Scoop `"wt"`).
/// Every pattern matches ONLY by exact equality against a normalized stem or display name.
pub(super) const CANONICAL_APP_SYNONYMS: &[(&str, &[&str])] = &[
    ("wechat", &["wechat", "weixin", "微信"]),
    ("qq", &["qq", "tencent qq", "qqnt", "腾讯qq"]),
    ("tim", &["tim", "tencent tim"]),
    (
        "cloudmusic",
        &["cloudmusic", "网易云音乐", "netease cloud music"],
    ),
    ("qqmusic", &["qqmusic", "qq音乐"]),
    ("dingtalk", &["dingtalk", "dingtalklauncher", "钉钉"]),
    ("feishu", &["feishu", "lark", "飞书"]),
    (
        "vscode",
        &["code", "vscode", "vs code", "visual studio code"],
    ),
    ("7zip", &["7zfm", "7 zip", "7zip", "7 zip file manager"]),
    ("winrar", &["winrar", "winrar archiver"]),
    (
        "potplayer",
        &["potplayer", "potplayermini", "potplayer mini"],
    ),
    ("everything", &["everything"]),
    ("chrome", &["chrome", "google chrome"]),
    ("msedge", &["msedge", "microsoft edge", "edge"]),
    ("firefox", &["firefox", "mozilla firefox"]),
    (
        "windowsterminal",
        &["wt", "windowsterminal", "windows terminal", "终端"],
    ),
    ("wps", &["wps", "ksolaunch", "wps office"]),
    ("notepad++", &["notepad++", "notepadplusplus"]),
    ("obs", &["obs", "obs64", "obs32", "obs studio"]),
    ("snipaste", &["snipaste"]),
    ("pixpin", &["pixpin"]),
    ("steam", &["steam", "steam client"]),
    ("telegram", &["telegram", "telegram desktop"]),
    ("discord", &["discord"]),
    ("slack", &["slack"]),
    (
        "fsviewer",
        &["fsviewer", "faststone image viewer", "faststoneviewer"],
    ),
    (
        "fscapture",
        &["fscapture", "faststone capture", "faststonecapture"],
    ),
    ("totalcmd", &["totalcmd", "total commander"]),
    ("dopus", &["dopus", "directory opus"]),
    ("sumatrapdf", &["sumatrapdf", "sumatra pdf"]),
    ("sublimetext", &["sublime text", "sublime_text"]),
    ("sublimemerge", &["sublime merge", "sublime_merge"]),
    ("procexp", &["procexp", "process explorer"]),
    ("procmon", &["procmon", "process monitor"]),
    ("crystaldiskinfo", &["diskinfo", "crystaldiskinfo"]),
    ("crystaldiskmark", &["diskmark", "crystaldiskmark"]),
    ("cpuz", &["cpuz", "cpu z"]),
    ("gpuz", &["gpuz", "gpu z"]),
    ("idm", &["idman", "internet download manager", "idm"]),
    ("baidu-netdisk", &["baidunetdisk", "百度网盘"]),
    ("aliyun-drive", &["adrive", "alidrive", "阿里云盘"]),
    ("quark", &["quarkclouddrive", "夸克网盘"]),
    ("bilibili", &["bilibili", "哔哩哔哩"]),
    ("douyin", &["douyin", "抖音"]),
    ("kugou", &["kugou", "酷狗音乐"]),
    ("thunder", &["thunder", "迅雷"]),
    ("youdao", &["youdaodict", "网易有道词典", "有道词典"]),
    ("clash-verge", &["clash verge", "clash verge rev"]),
    ("v2rayn", &["v2rayn"]),
    ("flclash", &["flclash"]),
    ("keepassxc", &["keepassxc"]),
    ("obsidian", &["obsidian"]),
    ("typora", &["typora"]),
    ("notion", &["notion"]),
    ("calculator", &["calc", "calculator", "计算器"]),
    ("mspaint", &["mspaint", "paint", "画图"]),
    ("notepad", &["notepad", "记事本"]),
];

pub(super) const GENERIC_STEMS: &[&str] = &[
    "app", "main", "client", "launcher", "start", "run", "gui", "cli", "tool", "tools", "helper",
    "update", "updater", "setup", "install", "player", "editor", "viewer", "browser", "studio",
    "portable", "server", "service", "daemon", "bin", "exec", "core", "host", "agent", "loader",
    "wrapper", "proxy", "runner", "desktop", "window", "manager", "index",
];

pub(super) const GENERIC_NAMES: &[&str] = &[
    "app",
    "application",
    "launcher",
    "player",
    "editor",
    "viewer",
    "browser",
    "settings",
    "tools",
    "client",
    "studio",
    "portable",
    "server",
    "manager",
    "desktop",
    "应用",
    "工具",
    "播放器",
    "编辑器",
    "浏览器",
    "设置",
];

pub(super) fn canonical_synonym_id(
    exe_stem: Option<&str>,
    norm_name: Option<&str>,
) -> Option<&'static str> {
    let spaced_stem = exe_stem.map(normalize_sep_spaces);
    for &(id, aliases) in CANONICAL_APP_SYNONYMS {
        if exe_stem.is_some_and(|st| aliases.contains(&st))
            || spaced_stem
                .as_deref()
                .is_some_and(|st| aliases.contains(&st))
            || norm_name.is_some_and(|nm| aliases.contains(&nm))
        {
            return Some(id);
        }
    }
    None
}

fn normalize_sep_spaces(input: &str) -> String {
    input
        .chars()
        .map(|c| if matches!(c, '_' | '-') { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

use std::path::{Path, PathBuf};

const NOISE_KEYWORDS: &[&str] = &[
    "uninstall",
    "卸载",
    "readme",
    "help",
    "帮助",
    "manual",
    "documentation",
    "website",
    "release notes",
    "changelog",
    "license",
];

pub(crate) fn is_noise_shortcut(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    NOISE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// Identifies parameterized shortcuts that represent standalone apps/profiles/scripts (e.g.
/// Chrome/Edge PWAs `--app-id=...`, Firefox Taskbar Tabs `"-taskbar-tab"` / `"-profile"`,
/// browser URL shortcuts, custom profiles, `cmd /c`, `javaw -jar`) and must never be merged
/// into their host executable.
pub(crate) fn is_distinct_shortcut(target: &Path, args: &str) -> bool {
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        stem.as_str(),
        "chrome_proxy" | "msedge_proxy" | "brave_proxy"
    ) {
        return true;
    }
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return false;
    }
    if matches!(
        stem.as_str(),
        "cmd"
            | "powershell"
            | "pwsh"
            | "wscript"
            | "cscript"
            | "python"
            | "pythonw"
            | "java"
            | "javaw"
            | "node"
            | "wt"
            | "mshta"
            | "rundll32"
            | "mmc"
            | "control"
            | "explorer"
    ) {
        return true;
    }
    let is_browser = matches!(
        stem.as_str(),
        "firefox"
            | "chrome"
            | "msedge"
            | "brave"
            | "vivaldi"
            | "opera"
            | "zen"
            | "floorp"
            | "waterfox"
            | "librewolf"
            | "chromium"
            | "arc"
            | "thorium"
            | "cent"
    );
    tokenize_shortcut_args(trimmed).into_iter().any(|tok| {
        let low = tok.to_ascii_lowercase();
        let flag = low.split_once('=').map_or(low.as_str(), |(k, _)| k);
        matches!(
            flag,
            "--app-id"
                | "--app"
                | "--profile-directory"
                | "--user-data-dir"
                | "--profile"
                | "-profile"
                | "-taskbar-tab"
                | "--taskbar-tab"
                | "-ssb"
                | "--ssb"
        ) || (is_browser
            && (matches!(
                flag,
                "-p" | "-private-window" | "--private-window" | "--incognito" | "--inprivate"
            ) || low.starts_with("http://")
                || low.starts_with("https://")))
    })
}

fn tokenize_shortcut_args(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    let mut chars = args.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                // Follow Windows `CommandLineToArgvW` backslash-before-quote rules:
                // 2n backslashes before `"` -> n backslashes + toggle `in_quotes`;
                // 2n+1 backslashes before `"` -> n backslashes + literal `"`.
                let mut slashes = 1usize;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    slashes += 1;
                }
                if chars.peek() == Some(&'"') {
                    for _ in 0..(slashes / 2) {
                        cur.push('\\');
                    }
                    if slashes % 2 == 1 {
                        chars.next();
                        cur.push('"');
                    }
                } else {
                    for _ in 0..slashes {
                        cur.push('\\');
                    }
                }
                has_token = true;
            }
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    out.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        out.push(cur);
    }
    out
}

/// Extracts the true application executable from Squirrel/Electron `Update.exe --processStart
/// <App.exe>` shortcuts, resolving an existing `app-*` sibling when present on disk.
pub(crate) fn extract_squirrel_target(target: &Path, args: &str) -> Option<PathBuf> {
    let stem = target.file_stem().and_then(|s| s.to_str())?;
    if !stem.eq_ignore_ascii_case("update") {
        return None;
    }
    let mut rest = find_flag_value(args, "--processstart")?;
    if let Some(after_eq) = rest.strip_prefix('=') {
        rest = after_eq.trim_start();
    }
    let exe_token = if let Some(quoted) = rest.strip_prefix('"') {
        quoted.split('"').next().unwrap_or("").trim()
    } else {
        rest.split_whitespace().next().unwrap_or("").trim()
    };
    if exe_token.is_empty()
        || exe_token.contains('\\')
        || exe_token.contains('/')
        || exe_token.contains("..")
    {
        return None;
    }
    let exe_name = if exe_token.to_ascii_lowercase().ends_with(".exe") {
        exe_token.to_string()
    } else {
        format!("{exe_token}.exe")
    };
    let parent = target.parent()?;
    // Prefer the highest semantic `app-*` directory containing `<exe_name>` when Squirrel installed locally.
    if let Ok(read_dir) = std::fs::read_dir(parent) {
        let mut best: Option<(Vec<u64>, String, PathBuf)> = None;
        for dir in read_dir.flatten() {
            let dir_name = dir.file_name().to_string_lossy().into_owned();
            if dir_name.to_ascii_lowercase().starts_with("app-") && dir.path().is_dir() {
                let candidate = dir.path().join(&exe_name);
                if candidate.is_file() {
                    let ver = parse_squirrel_version(&dir_name);
                    let is_newer = best.as_ref().is_none_or(|(prev_ver, prev_name, _)| {
                        (&ver, dir_name.as_str()) > (prev_ver, prev_name.as_str())
                    });
                    if is_newer {
                        best = Some((ver, dir_name, candidate));
                    }
                }
            }
        }
        if let Some((_, _, found)) = best {
            return Some(found);
        }
    }
    Some(parent.join(exe_name))
}

fn find_flag_value<'a>(args: &'a str, flag_lower: &str) -> Option<&'a str> {
    let lower = args.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for (idx, _) in lower.match_indices(flag_lower) {
        let before_ok = idx == 0 || bytes[idx - 1].is_ascii_whitespace();
        let after_idx = idx + flag_lower.len();
        let after_ok = match bytes.get(after_idx) {
            None => true,
            Some(&b) => b.is_ascii_whitespace() || b == b'=',
        };
        if before_ok && after_ok {
            return Some(args[after_idx..].trim_start());
        }
    }
    None
}

fn parse_squirrel_version(dir_name: &str) -> Vec<u64> {
    dir_name
        .get(4..)
        .unwrap_or("")
        .split('.')
        .map(|seg| seg.parse::<u64>().unwrap_or(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_uninstall_and_help_shortcuts() {
        assert!(is_noise_shortcut("Uninstall MyApp"));
        assert!(is_noise_shortcut("卸载软件"));
        assert!(is_noise_shortcut("App Documentation"));
        assert!(!is_noise_shortcut("Visual Studio Code"));
    }

    #[test]
    fn detects_distinct_pwas_profiles_and_script_wrappers() {
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe"),
            ""
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            r#"--profile-directory="Profile 2" --app-id=abc123"#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Windows\System32\cmd.exe"),
            "/k call vcvars64.bat"
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Java\bin\javaw.exe"),
            "-jar app.jar"
        ));
        // Firefox Taskbar Tabs / Web Apps quote their flags (`"-taskbar-tab"`, `"-profile"`) and URL.
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#""-taskbar-tab" "9c99a021-152d-4329-bcfb-5ed10bee16c7" "-new-window" "https://www.bilibili.com" "-profile" "C:\Users\me\AppData\Roaming\Mozilla\Firefox\Profiles\default" "-container" "0""#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#"-P "Work""#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#""https://example.com""#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            "-private-window"
        ));
        // Escaped trailing backslashes (`\\"`) inside quoted paths must close quotes cleanly per
        // Windows `CommandLineToArgvW` rules instead of swallowing subsequent flags.
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#"--dir "C:\My Dir\\" "-taskbar-tab" "9c99a021""#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            r#"--dir="C:\My Dir\\" --app-id=abc123"#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#"--cwd "C:\Dir\\" "https://www.bilibili.com""#
        ));
        // Odd backslashes before quotes (`\"`) escape the quote inside a single token rather than
        // terminating it, whereas the closing unescaped quote allows subsequent flags to parse.
        assert!(!is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#"--title "Hello \"-taskbar-tab\" World""#
        ));
        assert!(is_distinct_shortcut(
            Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            r#"--title "a\"b" "-taskbar-tab""#
        ));
        // Plain browser or benign app flags are NOT distinct standalone instances.
        assert!(!is_distinct_shortcut(
            Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            ""
        ));
        assert!(!is_distinct_shortcut(
            Path::new(r"C:\Program Files\Microsoft VS Code\Code.exe"),
            "--disable-gpu"
        ));
        assert!(!is_distinct_shortcut(
            Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            "--new-window"
        ));
        // Non-browser `-p` flags (e.g. a benign custom parameter) do not falsely force distinctness.
        assert!(!is_distinct_shortcut(
            Path::new(r"C:\Program Files\Demo\demo.exe"),
            "-p 8080"
        ));
    }

    #[test]
    fn extracts_squirrel_target_preferring_highest_semver_app_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let update_exe = tmp.path().join("Update.exe");
        std::fs::write(&update_exe, b"").unwrap();
        let old_dir = tmp.path().join("app-1.0.9");
        let new_dir = tmp.path().join("app-1.0.10");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();
        std::fs::write(old_dir.join("Discord.exe"), b"").unwrap();
        let expected = new_dir.join("Discord.exe");
        std::fs::write(&expected, b"").unwrap();

        let extracted =
            extract_squirrel_target(&update_exe, r#"--processStart "Discord.exe""#).unwrap();
        assert_eq!(extracted, expected);
        let with_args = extract_squirrel_target(
            &update_exe,
            r#"--processStartArgs "--minimized" --processStart=Discord.exe"#,
        )
        .unwrap();
        assert_eq!(with_args, expected);
        assert!(extract_squirrel_target(&update_exe, r#"--processStartArgs "--foo""#).is_none());
        assert!(extract_squirrel_target(&update_exe, r#"--processStart ..\..\evil.exe"#).is_none());
        assert!(extract_squirrel_target(Path::new(r"C:\Apps\Code.exe"), "--foo").is_none());
    }
}

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Configurable prefix-triggered web search shortcut (e.g. `g rust`, `gh sling`, `bd rust`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebShortcut {
    pub keyword: String,
    pub name: String,
    pub url_template: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Typed validation error for user-entered web shortcuts so UI renders fully localized messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebShortcutError {
    InvalidKeyword,
    InvalidUrlTemplate,
}

/// Built-in high-frequency bilingual web search shortcuts (user-editable in Settings / config.toml).
pub fn default_web_shortcuts() -> Vec<WebShortcut> {
    vec![
        WebShortcut {
            keyword: "g".into(),
            name: "Google".into(),
            url_template: "https://www.google.com/search?q={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "bd".into(),
            name: "百度".into(),
            url_template: "https://www.baidu.com/s?wd={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "bi".into(),
            name: "Bing".into(),
            url_template: "https://www.bing.com/search?q={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "gh".into(),
            name: "GitHub".into(),
            url_template: "https://github.com/search?q={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "b".into(),
            name: "Bilibili".into(),
            url_template: "https://search.bilibili.com/all?keyword={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "zh".into(),
            name: "知乎".into(),
            url_template: "https://www.zhihu.com/search?type=content&q={query}".into(),
            enabled: true,
        },
        WebShortcut {
            keyword: "cr".into(),
            name: "crates.io".into(),
            url_template: "https://crates.io/search?q={query}".into(),
            enabled: true,
        },
    ]
}

/// Configuration for optional zero-DLL Everything IPC file search integration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EverythingConfig {
    pub enabled: bool,
    pub prefix: String,
    pub max_results: usize,
}

impl Default for EverythingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            prefix: "f".into(),
            max_results: 12,
        }
    }
}

impl EverythingConfig {
    pub const MIN_RESULTS: usize = 1;
    pub const MAX_RESULTS: usize = 30;

    pub fn effective_max_results(&self) -> usize {
        self.max_results.clamp(Self::MIN_RESULTS, Self::MAX_RESULTS)
    }
}

/// Resolved web search or direct URL candidate ready for safe browser launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedWebQuery {
    pub keyword: String,
    pub name: String,
    pub term: String,
    pub url: String,
    pub is_direct_url: bool,
}

/// Validates that a URL strictly uses `http://` or `https://`, contains NO whitespace/control/shell
/// delimiter characters (including leading/trailing whitespace), and has a concrete non-empty host.
pub fn is_safe_web_url(raw: &str) -> bool {
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\\'))
    {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return false;
        };
        if ipv6.is_empty() || !ipv6.chars().all(|c| c.is_ascii_hexdigit() || c == ':') {
            return false;
        }
        return tail.is_empty()
            || tail
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    {
        return false;
    }
    match port {
        Some(p) => p.parse::<u16>().is_ok_and(|n| n > 0),
        None => true,
    }
}

/// Verifies a filesystem path returned by Everything IPC or a custom `OpenPath` provider is an
/// absolute path and cannot smuggle `sling://` or `shell:` pseudo-URIs into `ShellExecuteExW`.
pub fn is_safe_local_file_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let raw = path.to_string_lossy();
    let lower = raw.to_ascii_lowercase();
    !raw.is_empty()
        && !raw.chars().any(|c| c.is_control())
        && !lower.starts_with("sling://")
        && !lower.starts_with("shell:")
}

/// Validates and normalizes user input before saving a custom [`WebShortcut`].
pub fn validate_web_shortcut(
    keyword: &str,
    name: &str,
    url_template: &str,
) -> Result<WebShortcut, WebShortcutError> {
    let kw = keyword.trim().to_ascii_lowercase();
    if kw.is_empty() || kw.len() > 16 || !kw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(WebShortcutError::InvalidKeyword);
    }
    let tmpl = url_template.trim();
    // Ensure the template itself declares a concrete authority host (rejects `https://` or `https://{query}`).
    let lower = tmpl.to_ascii_lowercase();
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or(WebShortcutError::InvalidUrlTemplate)?;
    let raw_authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if raw_authority.is_empty() || raw_authority.contains("{query}") {
        return Err(WebShortcutError::InvalidUrlTemplate);
    }
    let probe = if tmpl.contains("{query}") {
        tmpl.replace("{query}", "sling")
    } else {
        format!("{tmpl}sling")
    };
    if !is_safe_web_url(&probe) {
        return Err(WebShortcutError::InvalidUrlTemplate);
    }
    let final_name = if name.trim().is_empty() {
        kw.to_ascii_uppercase()
    } else {
        name.trim().to_string()
    };
    Ok(WebShortcut {
        keyword: kw,
        name: final_name,
        url_template: tmpl.to_string(),
        enabled: true,
    })
}

/// RFC 3986 percent-encoding for URL query components (UTF-8 safe).
pub fn percent_encode_query(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 8);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Resolves either a direct `http(s)://...` URL or a `<keyword> <query>` web search shortcut.
pub fn match_web_query(input: &str, shortcuts: &[WebShortcut]) -> Option<ResolvedWebQuery> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Direct validated HTTP/HTTPS URL (e.g. `https://github.com/Naza3/Sling`).
    if is_safe_web_url(trimmed) {
        let host = trimmed
            .split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(trimmed))
            .unwrap_or(trimmed);
        return Some(ResolvedWebQuery {
            keyword: "url".into(),
            name: host.to_string(),
            term: trimmed.to_string(),
            url: trimmed.to_string(),
            is_direct_url: true,
        });
    }

    // 2. Prefix-triggered web shortcut (`<keyword><space><term>`).
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let prefix = parts.next()?.trim();
    let term = parts.next()?.trim();
    if prefix.is_empty() || term.is_empty() {
        return None;
    }

    let shortcut = shortcuts
        .iter()
        .find(|s| s.enabled && s.keyword.eq_ignore_ascii_case(prefix))?;
    let encoded = percent_encode_query(term);
    let url = if shortcut.url_template.contains("{query}") {
        shortcut.url_template.replace("{query}", &encoded)
    } else {
        format!("{}{encoded}", shortcut.url_template)
    };
    if !is_safe_web_url(&url) {
        return None;
    }

    Some(ResolvedWebQuery {
        keyword: shortcut.keyword.clone(),
        name: shortcut.name.clone(),
        term: term.to_string(),
        url,
        is_direct_url: false,
    })
}

/// Checks whether `input` activates Everything file search (`<prefix> <term>`).
///
/// Requires trailing whitespace right after the configured prefix (so typing `"f"` for Firefox
/// stays in normal app search, while `"f "` or `"f report.pdf"` enters Everything file search).
pub fn match_everything_query<'a>(input: &'a str, cfg: &EverythingConfig) -> Option<&'a str> {
    if !cfg.enabled {
        return None;
    }
    let prefix = cfg.prefix.trim();
    if prefix.is_empty() {
        return None;
    }
    let trimmed_start = input.trim_start();
    if trimmed_start.len() <= prefix.len() {
        return None;
    }
    let (head, tail) = trimmed_start.split_at_checked(prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let first_after = tail.chars().next()?;
    if !first_after.is_whitespace() {
        return None;
    }
    Some(tail.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_unicode_spaces_and_reserved_chars() {
        assert_eq!(
            percent_encode_query("rust gpui 中文 & C++"),
            "rust%20gpui%20%E4%B8%AD%E6%96%87%20%26%20C%2B%2B"
        );
    }

    #[test]
    fn matches_web_shortcuts_and_direct_urls_while_blocking_disallowed_schemes() {
        let shortcuts = default_web_shortcuts();

        let gh = match_web_query("gh sling launcher", &shortcuts).expect("gh shortcut");
        assert_eq!(gh.name, "GitHub");
        assert_eq!(gh.url, "https://github.com/search?q=sling%20launcher");
        assert!(!gh.is_direct_url);

        let bd = match_web_query("BD 便携软件", &shortcuts).expect("case-insensitive bd");
        assert_eq!(
            bd.url,
            "https://www.baidu.com/s?wd=%E4%BE%BF%E6%90%BA%E8%BD%AF%E4%BB%B6"
        );

        let direct = match_web_query("https://rust-lang.org/tools/install", &shortcuts)
            .expect("direct https url");
        assert!(direct.is_direct_url);
        assert_eq!(direct.name, "rust-lang.org");

        // Partial prefix without search term must NOT hijack app search.
        assert!(match_web_query("g", &shortcuts).is_none());
        assert!(match_web_query("g   ", &shortcuts).is_none());

        // Disallowed schemes, untrimmed whitespace, and malformed hosts must be rejected.
        assert!(!is_safe_web_url("javascript:alert(1)"));
        assert!(!is_safe_web_url("file:///C:/Windows/cmd.exe"));
        assert!(!is_safe_web_url("ms-msdt:/id"));
        assert!(!is_safe_web_url("https://evil.com/a b"));
        assert!(!is_safe_web_url("https://user@evil.com/phish"));
        assert!(!is_safe_web_url("\r\nhttps://example.com\n"));
        assert!(!is_safe_web_url("https://:80"));
        assert!(!is_safe_web_url("https://[]/"));
        assert!(is_safe_web_url("http://[::1]:8080/health"));
        assert!(match_web_query("javascript:alert(1)", &shortcuts).is_none());
    }

    #[test]
    fn validates_custom_web_shortcuts_local_paths_and_everything_prefix() {
        assert!(
            validate_web_shortcut(
                "mdn",
                "MDN",
                "https://developer.mozilla.org/search?q={query}"
            )
            .is_ok()
        );
        assert_eq!(
            validate_web_shortcut("bad kw", "X", "https://example.com/?q={query}"),
            Err(WebShortcutError::InvalidKeyword)
        );
        assert_eq!(
            validate_web_shortcut("x", "X", "file:///C:/{query}"),
            Err(WebShortcutError::InvalidUrlTemplate)
        );
        assert_eq!(
            validate_web_shortcut("x", "X", "https://"),
            Err(WebShortcutError::InvalidUrlTemplate)
        );
        assert_eq!(
            validate_web_shortcut("x", "X", "https://{query}"),
            Err(WebShortcutError::InvalidUrlTemplate)
        );

        assert!(is_safe_local_file_path(Path::new(r"C:\Docs\a.pdf")));
        assert!(!is_safe_local_file_path(Path::new("relative/file.txt")));
        assert!(!is_safe_local_file_path(Path::new("sling://cmd/lock")));
        assert!(!is_safe_local_file_path(Path::new("shell:AppsFolder\\Foo")));

        let ev = EverythingConfig::default();
        assert_eq!(match_everything_query("f", &ev), None);
        assert_eq!(match_everything_query("firefox", &ev), None);
        assert_eq!(match_everything_query("f ", &ev), Some(""));
        assert_eq!(
            match_everything_query("F report.pdf", &ev),
            Some("report.pdf")
        );

        let disabled = EverythingConfig {
            enabled: false,
            ..ev
        };
        assert_eq!(match_everything_query("f report.pdf", &disabled), None);
    }
}

use serde::Deserialize;
use sling_core::{AiWebLookupMode, JsonHttpClient, percent_encode_query};

const LOOKUP_TIMEOUT_MS: u32 = 8_000;
const MAX_HINT_CHARS: usize = 200;
const MAX_RSS_ITEMS_SCAN: usize = 20;

/// Fetches a concise public software description for an unknown/low-confidence app according to
/// the user-selected [`AiWebLookupMode`] (GitHub REST API and/or Bing RSS XML).
///
/// Strictly transmits ONLY the sanitized application name (or public GitHub `owner/repo`) —
/// never local paths, usernames, or private config.
pub fn lookup_web_hint(
    name: &str,
    exe: &str,
    homepage: &str,
    mode: AiWebLookupMode,
    http: &dyn JsonHttpClient,
) -> Option<String> {
    match mode {
        AiWebLookupMode::Off => None,
        AiWebLookupMode::GitHubOnly => lookup_github(name, exe, homepage, http),
        AiWebLookupMode::BingOnly => lookup_bing(name, http),
        AiWebLookupMode::GitHubThenBing => {
            lookup_github(name, exe, homepage, http).or_else(|| lookup_bing(name, http))
        }
        AiWebLookupMode::BingThenGitHub => {
            lookup_bing(name, http).or_else(|| lookup_github(name, exe, homepage, http))
        }
    }
}

#[derive(Debug, Deserialize)]
struct GitHubSearchResp {
    #[serde(default)]
    items: Vec<GitHubRepo>,
}

#[derive(Debug, Deserialize)]
struct GitHubRepo {
    #[serde(default)]
    full_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
}

fn lookup_github(
    name: &str,
    exe: &str,
    homepage: &str,
    http: &dyn JsonHttpClient,
) -> Option<String> {
    // 1. Direct repository lookup if local metadata already disclosed a validated `github.com/owner/repo`.
    if let Some(slug) = homepage.strip_prefix("github.com/") {
        let mut parts = slug.split('/');
        if let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next())
            && is_safe_github_owner(owner)
            && is_safe_slug(repo)
        {
            let url = format!("https://api.github.com/repos/{owner}/{repo}");
            if let Ok(raw) = http.get_json(&url, LOOKUP_TIMEOUT_MS)
                && let Ok(r) = serde_json::from_str::<GitHubRepo>(&raw)
                && let Some(hint) = format_github_repo(&r)
            {
                return Some(hint);
            }
        }
    }

    // 2. Repository search using sanitized app name (check Unicode char count, not UTF-8 byte len).
    let clean_name = name.trim();
    if clean_name.chars().count() < 2 {
        return None;
    }
    let q = percent_encode_query(&format!("{clean_name} windows"));
    let url = format!("https://api.github.com/search/repositories?q={q}&per_page=3&sort=stars");
    let raw = http.get_json(&url, LOOKUP_TIMEOUT_MS).ok()?;
    parse_github_search_hint(&raw, clean_name, exe)
}

pub(crate) fn parse_github_search_hint(raw: &str, app_name: &str, exe: &str) -> Option<String> {
    let resp: GitHubSearchResp = serde_json::from_str(raw).ok()?;
    let name_tokens = meaningful_tokens(app_name);
    let exe_stem = exe
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    if name_tokens.is_empty() && exe_stem.chars().count() < 3 {
        return None;
    }

    for repo in resp.items {
        let repo_lower = repo.name.to_ascii_lowercase();
        let full_lower = repo.full_name.to_ascii_lowercase();
        let matches_name = name_tokens
            .iter()
            .any(|tok| repo_lower.contains(tok) || full_lower.contains(tok))
            || (exe_stem.chars().count() >= 3 && repo_lower.contains(&exe_stem));
        if !matches_name {
            continue;
        }
        if let Some(hint) = format_github_repo(&repo) {
            return Some(hint);
        }
    }
    None
}

fn format_github_repo(repo: &GitHubRepo) -> Option<String> {
    let desc = repo.description.as_deref().map(str::trim).unwrap_or("");
    if desc.is_empty() && repo.topics.is_empty() {
        return None;
    }
    let topics = if repo.topics.is_empty() {
        String::new()
    } else {
        let joined = repo
            .topics
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        format!(" [{joined}]")
    };
    let text = format!("GitHub {}: {desc}{topics}", repo.full_name);
    Some(text.chars().take(MAX_HINT_CHARS).collect())
}

fn lookup_bing(name: &str, http: &dyn JsonHttpClient) -> Option<String> {
    let clean_name = name.trim();
    if clean_name.chars().count() < 2 {
        return None;
    }
    let query = format!("\"{clean_name}\" windows software OR 软件");
    let encoded = percent_encode_query(&query);
    let url = format!("https://www.bing.com/search?format=rss&q={encoded}");
    let xml = http.get_json(&url, LOOKUP_TIMEOUT_MS).ok()?;
    parse_bing_rss_hint(&xml, clean_name)
}

/// Pure-Rust parser extracting top relevant `<item><title> + <description>` snippets from Bing RSS.
pub(crate) fn parse_bing_rss_hint(xml: &str, app_name: &str) -> Option<String> {
    let tokens = meaningful_tokens(app_name);
    if tokens.is_empty() {
        return None;
    }
    let mut snippets = Vec::new();
    let mut rest = xml;
    for _ in 0..MAX_RSS_ITEMS_SCAN {
        let Some(start) = rest.find("<item>") else {
            break;
        };
        rest = &rest[start + 6..];
        let Some(end) = rest.find("</item>") else {
            break;
        };
        let item_xml = &rest[..end];
        rest = &rest[end + 7..];

        let title = extract_xml_tag(item_xml, "title").unwrap_or_default();
        let desc = extract_xml_tag(item_xml, "description").unwrap_or_default();
        let combined_lower = format!("{title} {desc}").to_ascii_lowercase();
        let matches = if tokens.len() <= 2 {
            tokens.iter().all(|tok| combined_lower.contains(tok))
        } else {
            tokens
                .iter()
                .filter(|tok| combined_lower.contains(*tok))
                .count()
                >= 2
        };
        if !matches {
            continue;
        }
        let line = if desc.is_empty() {
            title
        } else {
            format!("{title}: {desc}")
        };
        if !line.trim().is_empty() {
            snippets.push(line);
            if snippets.len() >= 2 {
                break;
            }
        }
    }
    if snippets.is_empty() {
        return None;
    }
    let joined = format!("Bing: {}", snippets.join(" | "));
    Some(joined.chars().take(MAX_HINT_CHARS).collect())
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    let raw = xml[s..e]
        .trim()
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
        .unwrap_or(&xml[s..e]);
    Some(strip_html_and_unescape(raw))
}

/// Unescapes standard XML entities and removes only genuine HTML/XML tags (`<tag>` / `</tag>`),
/// preserving literal mathematical `<` characters such as `"Lightweight < 2MB"`.
fn strip_html_and_unescape(raw: &str) -> String {
    let unescaped = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    let mut out = String::with_capacity(unescaped.len());
    let mut rest = unescaped.as_str();
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after_lt = &rest[lt + 1..];
        let looks_like_tag = after_lt
            .as_bytes()
            .first()
            .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'/' || b == b'!');
        if looks_like_tag && let Some(gt) = after_lt.find('>') {
            rest = &after_lt[gt + 1..];
        } else {
            out.push('<');
            rest = after_lt;
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Validates a GitHub owner/org login (alphanumeric + internal single hyphens, never dots).
pub(crate) fn is_safe_github_owner(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Validates a GitHub repository name (rejects `.`, `..`, leading/trailing `.`, and `..` traversal).
pub(crate) fn is_safe_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s != "."
        && s != ".."
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn meaningful_tokens(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| t.chars().count() >= 2)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_dot_dot_github_slugs_and_accepts_valid_ones() {
        assert!(!is_safe_github_owner(".."));
        assert!(!is_safe_github_owner("a.b"));
        assert!(!is_safe_github_owner("-bad"));
        assert!(is_safe_github_owner("mg-chao"));

        assert!(!is_safe_slug("."));
        assert!(!is_safe_slug(".."));
        assert!(!is_safe_slug("a..b"));
        assert!(!is_safe_slug(".hidden"));
        assert!(is_safe_slug("snow-shot.rs"));
    }

    #[test]
    fn parses_github_search_and_rejects_unrelated_repos() {
        let json = r#"{
            "items": [
                {"full_name": "someone/unrelated", "name": "unrelated", "description": "noise", "topics": []},
                {"full_name": "mg-chao/snow-shot", "name": "snow-shot", "description": "Fast cross-platform screenshot tool", "topics": ["screenshot", "ocr"]}
            ]
        }"#;
        let hint = parse_github_search_hint(json, "Snow Shot", "snow-shot.exe").unwrap();
        assert!(hint.contains("mg-chao/snow-shot"));
        assert!(hint.contains("screenshot"));
    }

    #[test]
    fn parses_bing_rss_xml_preserves_math_lt_and_rejects_single_char_cjk() {
        let xml = r#"<?xml version="1.0"?><rss><channel>
            <item><title>Snow - Wikipedia</title><description>Precipitation info</description></item>
            <item><title>Snow Shot &amp; OCR Tool</title><description>&lt;b&gt;Fast&lt;/b&gt; Windows screenshot app (&lt; 2MB)</description></item>
        </channel></rss>"#;
        let hint = parse_bing_rss_hint(xml, "Snow Shot").unwrap();
        assert!(hint.contains("Snow Shot & OCR Tool"));
        assert!(hint.contains("Fast Windows screenshot app (< 2MB)"));
        assert!(!hint.contains("<b>"));

        // Single-char CJK name yields empty meaningful_tokens -> must return None (never accept noise).
        assert!(parse_bing_rss_hint(xml, "微").is_none());
        assert!(parse_bing_rss_hint(xml, "A B").is_none());
    }
}

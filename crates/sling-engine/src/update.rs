use serde::Deserialize;
use sling_core::{
    GITHUB_RELEASES_LATEST_API, JsonHttpClient, ReleaseInfo, SemVer, SlingError, UpdateCheckError,
    UpdateCheckOutcome, extract_iso_date_prefix, sanitize_release_url,
};

const UPDATE_HTTP_TIMEOUT_MS: u32 = 8_000;

#[derive(Debug, Deserialize)]
struct GitHubReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Checks GitHub Releases (`GET /repos/Naza3/Sling/releases/latest`) against `current_version`.
/// Runs synchronously on a background thread; never called on the UI thread.
pub fn check_github_latest_release(
    http: &dyn JsonHttpClient,
    current_version: &str,
) -> Result<UpdateCheckOutcome, UpdateCheckError> {
    check_github_latest_release_from(http, GITHUB_RELEASES_LATEST_API, current_version)
}

/// Testable entry point allowing an explicit GitHub Releases API URL.
pub fn check_github_latest_release_from(
    http: &dyn JsonHttpClient,
    api_url: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, UpdateCheckError> {
    let raw = match http.get_json(api_url, UPDATE_HTTP_TIMEOUT_MS) {
        Ok(body) => body,
        Err(err) => {
            let platform_msg = match &err {
                SlingError::Platform(inner) => inner.as_str(),
                _ => "",
            };
            return match parse_leading_http_status(platform_msg) {
                Some(404) => Ok(UpdateCheckOutcome::NoReleasePublished),
                Some(403 | 429) => Err(UpdateCheckError::RateLimited),
                _ => Err(UpdateCheckError::Network(err.to_string())),
            };
        }
    };
    parse_github_release_json(&raw, current_version)
}

/// Extracts a leading HTTP status code formatted by `WinHttpClient` (`"HTTP <code>..."`)
/// without matching status text inside a 5xx response body.
fn parse_leading_http_status(err_msg: &str) -> Option<u16> {
    let after_http = err_msg.trim_start().strip_prefix("HTTP ")?;
    let digits_end = after_http.bytes().take_while(u8::is_ascii_digit).count();
    if digits_end != 3 {
        return None;
    }
    let tail = &after_http[digits_end..];
    if !tail.is_empty() && !tail.starts_with(':') && !tail.starts_with(' ') {
        return None;
    }
    after_http[..digits_end].parse::<u16>().ok()
}

/// Parses a GitHub Releases JSON payload, enforces SemVer comparison, filters draft/prerelease
/// builds, and sanitizes `html_url` to Sling's canonical repository Releases prefix.
pub fn parse_github_release_json(
    body: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, UpdateCheckError> {
    let current = SemVer::parse(current_version).ok_or_else(|| {
        UpdateCheckError::InvalidResponse(format!("invalid local version: {current_version}"))
    })?;
    let payload: GitHubReleasePayload = serde_json::from_str(body)
        .map_err(|err| UpdateCheckError::InvalidResponse(err.to_string()))?;

    if payload.draft || payload.prerelease {
        return Ok(UpdateCheckOutcome::NoReleasePublished);
    }

    let latest = SemVer::parse(&payload.tag_name).ok_or_else(|| {
        UpdateCheckError::InvalidResponse(format!("invalid release tag: {}", payload.tag_name))
    })?;
    if latest.is_prerelease() {
        return Ok(UpdateCheckOutcome::NoReleasePublished);
    }

    if latest > current {
        let release_url = sanitize_release_url(payload.html_url.as_deref(), &latest);
        let published_date = payload
            .published_at
            .as_deref()
            .and_then(extract_iso_date_prefix);
        Ok(UpdateCheckOutcome::UpdateAvailable(ReleaseInfo {
            version: latest.to_string(),
            release_url,
            published_date,
        }))
    } else {
        Ok(UpdateCheckOutcome::UpToDate {
            latest_version: latest.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use sling_core::{SlingError, SlingResult};

    use super::*;

    struct MockGetClient {
        response: Result<String, String>,
    }

    impl JsonHttpClient for MockGetClient {
        fn post_json(&self, _: &str, _: Option<&str>, _: &str, _: u32) -> SlingResult<String> {
            unreachable!("update check must use GET")
        }

        fn get_json(&self, _url: &str, _timeout_ms: u32) -> SlingResult<String> {
            self.response.clone().map_err(SlingError::Platform)
        }
    }

    #[test]
    fn parses_newer_release_prerelease_upgrade_and_sanitizes_untrusted_url() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/Naza3/Sling/releases/%2e%2e/evil/repo",
            "published_at": "2026-12-08T12:34:56Z",
            "draft": false,
            "prerelease": false
        }"#;
        let outcome = parse_github_release_json(json, "0.1.0").unwrap();
        assert_eq!(
            outcome,
            UpdateCheckOutcome::UpdateAvailable(ReleaseInfo {
                version: "0.2.0".into(),
                release_url: "https://github.com/Naza3/Sling/releases/tag/v0.2.0".into(),
                published_date: Some("2026-12-08".into()),
            })
        );

        // Pre-release running build upgrades to matching stable release.
        assert!(matches!(
            parse_github_release_json(json, "0.2.0-rc.1").unwrap(),
            UpdateCheckOutcome::UpdateAvailable(info) if info.version == "0.2.0"
        ));
    }

    #[test]
    fn reports_up_to_date_filters_drafts_and_rejects_malformed_payloads() {
        let same = r#"{"tag_name":"v0.1.0","html_url":"https://github.com/Naza3/Sling/releases/tag/v0.1.0"}"#;
        assert_eq!(
            parse_github_release_json(same, "0.1.0").unwrap(),
            UpdateCheckOutcome::UpToDate {
                latest_version: "0.1.0".into()
            }
        );

        let pre = r#"{"tag_name":"v0.2.0-rc.1","prerelease":false}"#;
        assert_eq!(
            parse_github_release_json(pre, "0.1.0").unwrap(),
            UpdateCheckOutcome::NoReleasePublished
        );

        let draft = r#"{"tag_name":"v0.3.0","draft":true}"#;
        assert_eq!(
            parse_github_release_json(draft, "0.1.0").unwrap(),
            UpdateCheckOutcome::NoReleasePublished
        );

        assert!(matches!(
            parse_github_release_json("<html>502 Bad Gateway</html>", "0.1.0"),
            Err(UpdateCheckError::InvalidResponse(_))
        ));
        assert!(matches!(
            parse_github_release_json("{}", "0.1.0"),
            Err(UpdateCheckError::InvalidResponse(_))
        ));
    }

    #[test]
    fn classifies_leading_http_status_without_body_spoofing() {
        let not_found = MockGetClient {
            response: Err("HTTP 404: Not Found".into()),
        };
        assert_eq!(
            check_github_latest_release(&not_found, "0.1.0").unwrap(),
            UpdateCheckOutcome::NoReleasePublished
        );

        for limited_msg in [
            "HTTP 403: API rate limit exceeded",
            "HTTP 429: Too Many Requests",
        ] {
            let limited = MockGetClient {
                response: Err(limited_msg.into()),
            };
            assert_eq!(
                check_github_latest_release(&limited, "0.1.0").unwrap_err(),
                UpdateCheckError::RateLimited
            );
        }

        // 5xx proxy errors mentioning "HTTP 404" or "HTTP 403" inside body must stay Network errors.
        for spoofed in [
            "HTTP 502: upstream returned HTTP 404",
            "HTTP 500: backend error HTTP 403",
            "failed to connect to remote host",
        ] {
            let client = MockGetClient {
                response: Err(spoofed.into()),
            };
            assert!(
                matches!(
                    check_github_latest_release(&client, "0.1.0"),
                    Err(UpdateCheckError::Network(_))
                ),
                "must classify as Network error: {spoofed}"
            );
        }
    }
}

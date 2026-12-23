use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{UpdateTransferError, is_safe_web_url};

/// Canonical GitHub repository slug (`owner/repo`) for Sling releases.
pub const GITHUB_REPO_SLUG: &str = "Naza3/Sling";

/// GitHub REST API endpoint returning the latest stable (non-draft, non-prerelease) release.
pub const GITHUB_RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/Naza3/Sling/releases/latest";

/// Human-facing GitHub Releases page URL.
pub const GITHUB_RELEASES_PAGE_URL: &str = "https://github.com/Naza3/Sling/releases";

/// Trusted HTTPS URL prefix for all clickable release download / tag pages.
const TRUSTED_RELEASES_URL_PREFIX: &str = "https://github.com/Naza3/Sling/releases";

/// Low-frequency passive update check cadence (7 days in seconds).
pub const UPDATE_CHECK_INTERVAL_SECS: i64 = 7 * 24 * 60 * 60;

/// Tolerance for minor forward clock skew before treating a future `last_checked_epoch_secs`
/// as stale (prevents forward BIOS/NTP jumps from permanently wedging auto-checks).
const FORWARD_CLOCK_SKEW_TOLERANCE_SECS: i64 = 3_600;

/// User preferences & lightweight local cache for non-intrusive GitHub Releases update checks.
/// Never drives a resident background updater service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// Allow at most one quiet update check every 7 days when opening Settings / About.
    pub auto_check_enabled: bool,
    /// Unix epoch timestamp (seconds) of the last successful update check.
    pub last_checked_epoch_secs: i64,
    /// Normalized latest version string observed on the last successful check (e.g. `"0.2.0"`).
    pub last_seen_version: Option<String>,
    /// Validated GitHub Releases URL for `last_seen_version`.
    pub last_seen_release_url: Option<String>,
    /// Release date (`YYYY-MM-DD`) cached alongside `last_seen_version`.
    pub last_seen_published_date: Option<String>,
    /// Optional normalized version explicitly dismissed by the user ("Skip this version").
    pub skipped_version: Option<String>,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            auto_check_enabled: true,
            last_checked_epoch_secs: 0,
            last_seen_version: None,
            last_seen_release_url: None,
            last_seen_published_date: None,
            skipped_version: None,
        }
    }
}

/// Strict pure-Rust SemVer 2.0.0 version representation (zero external crate dependencies).
/// Rejects leading zeros on numeric segments and validates `+build` metadata so derived `Eq`
/// is 100% consistent with `Ord`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl SemVer {
    /// Parses a SemVer 2.0.0 string with optional leading `v`/`V`, pre-release (`-...`),
    /// and validated (but precedence-ignored) `+build` metadata.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let without_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);

        let without_build = match without_v.split_once('+') {
            Some((before, build)) => {
                if !is_valid_build_metadata(build) {
                    return None;
                }
                before
            }
            None => without_v,
        };

        let (core, pre_raw) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };

        let mut core_parts = core.split('.');
        let major = parse_strict_u64(core_parts.next()?)?;
        let minor = parse_strict_u64(core_parts.next()?)?;
        let patch = parse_strict_u64(core_parts.next()?)?;
        if core_parts.next().is_some() {
            return None;
        }

        let mut pre = Vec::new();
        if let Some(p) = pre_raw {
            if p.is_empty() {
                return None;
            }
            for ident in p.split('.') {
                if !is_valid_semver_ident(ident) {
                    return None;
                }
                if is_all_ascii_digits(ident) && ident.len() > 1 && ident.starts_with('0') {
                    return None;
                }
                pre.push(ident.to_string());
            }
        }

        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_prerelease(&self.pre, &other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn is_all_ascii_digits(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_semver_ident(ident: &str) -> bool {
    !ident.is_empty()
        && ident
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_valid_build_metadata(build: &str) -> bool {
    !build.is_empty() && build.split('.').all(is_valid_semver_ident)
}

fn parse_strict_u64(part: &str) -> Option<u64> {
    if !is_all_ascii_digits(part) || (part.len() > 1 && part.starts_with('0')) {
        return None;
    }
    part.parse::<u64>().ok()
}

fn compare_prerelease(a: &[String], b: &[String]) -> Ordering {
    for (left, right) in a.iter().zip(b.iter()) {
        // Leading zeros on numeric pre-release identifiers are rejected at parse time, so comparing
        // `(len, bytes)` is exact for arbitrarily large integers without `u64` overflow.
        let ord = match (is_all_ascii_digits(left), is_all_ascii_digits(right)) {
            (true, true) => (left.len(), left.as_str()).cmp(&(right.len(), right.as_str())),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => left.cmp(right),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

/// Metadata describing an available GitHub Release update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Normalized SemVer string without leading `v` (e.g. `"0.2.0"`).
    pub version: String,
    /// Validated HTTPS URL strictly allowlisted under `https://github.com/Naza3/Sling/releases`.
    pub release_url: String,
    /// Optional validated `YYYY-MM-DD` publication date.
    pub published_date: Option<String>,
}

/// Structured outcome of a single GitHub Releases check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    /// A newer stable release is available compared to the running build.
    UpdateAvailable(ReleaseInfo),
    /// Running version is equal to or newer than the latest published release.
    UpToDate { latest_version: String },
    /// Repository returned HTTP 404 (no published stable release exists yet).
    NoReleasePublished,
}

/// Typed update-check error so the UI can display clear, localized guidance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckError {
    /// GitHub unauthenticated API rate limit reached (HTTP 403 / 429).
    RateLimited,
    /// Legacy/generic transport failure string.
    Network(String),
    /// Typed transport / proxy / timeout / DNS / TLS error with active route context.
    Transfer(UpdateTransferError),
    /// Remote payload was not valid GitHub Release JSON or lacked a valid SemVer `tag_name`.
    InvalidResponse(String),
}

impl UpdateCheckError {
    pub fn can_retry_direct(&self) -> bool {
        matches!(self, Self::Transfer(err) if err.can_retry_direct())
    }
}

/// Extracts a validated `YYYY-MM-DD` date prefix from an ISO-8601 timestamp or plain date string.
pub fn extract_iso_date_prefix(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    let is_valid = bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    is_valid.then(|| trimmed[..10].to_string())
}

/// Strictly allowlists clickable release pages under Sling's canonical GitHub Releases path:
/// - `https://github.com/Naza3/Sling/releases`
/// - `https://github.com/Naza3/Sling/releases/latest`
/// - `https://github.com/Naza3/Sling/releases/tag/<safe-tag>`
///
/// Rejects percent-encoding (`%2e%2e`), traversal (`..`), query/fragment smuggling (`?`/`#`),
/// backslashes, direct `/download/` triggers, non-HTTPS schemes, and any other host or repo.
pub fn is_trusted_release_url(raw: &str) -> bool {
    if !is_safe_web_url(raw) || raw.contains('%') || raw.contains('\\') {
        return false;
    }
    let Some(rest) = raw
        .get(..TRUSTED_RELEASES_URL_PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(TRUSTED_RELEASES_URL_PREFIX))
        .map(|_| &raw[TRUSTED_RELEASES_URL_PREFIX.len()..])
    else {
        return false;
    };
    if rest.is_empty() || rest == "/latest" {
        return true;
    }
    let Some(tag) = rest.strip_prefix("/tag/") else {
        return false;
    };
    !tag.is_empty()
        && tag != "."
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// Returns a guaranteed-trusted GitHub Releases URL for `version` (preferring `candidate` only if trusted).
pub fn sanitize_release_url(candidate: Option<&str>, version: &SemVer) -> String {
    if let Some(url) = candidate.map(str::trim)
        && is_trusted_release_url(url)
    {
        return url.to_string();
    }
    format!("{GITHUB_RELEASES_PAGE_URL}/tag/v{version}")
}

/// Returns `true` when low-frequency auto-checking is enabled and at least 7 days have elapsed
/// since `last_checked_epoch_secs` (or the stored timestamp is unset / skewed >1h into the future).
pub fn is_update_check_due(now_epoch_secs: i64, cfg: &UpdateConfig) -> bool {
    if !cfg.auto_check_enabled {
        return false;
    }
    if cfg.last_checked_epoch_secs <= 0 {
        return true;
    }
    if cfg.last_checked_epoch_secs
        > now_epoch_secs.saturating_add(FORWARD_CLOCK_SKEW_TOLERANCE_SECS)
    {
        return true;
    }
    now_epoch_secs.saturating_sub(cfg.last_checked_epoch_secs) >= UPDATE_CHECK_INTERVAL_SECS
}

/// Resolves a cached available update from `UpdateConfig` if it is strictly newer than
/// `current_version` and has not been dismissed via `skipped_version`.
pub fn effective_cached_update(current_version: &str, cfg: &UpdateConfig) -> Option<ReleaseInfo> {
    let current = SemVer::parse(current_version)?;
    let seen_raw = cfg.last_seen_version.as_deref()?;
    let seen = SemVer::parse(seen_raw)?;
    if seen <= current {
        return None;
    }
    if let Some(skipped) = cfg.skipped_version.as_deref().and_then(SemVer::parse)
        && skipped == seen
    {
        return None;
    }
    Some(ReleaseInfo {
        version: seen.to_string(),
        release_url: sanitize_release_url(cfg.last_seen_release_url.as_deref(), &seen),
        published_date: cfg
            .last_seen_published_date
            .as_deref()
            .and_then(extract_iso_date_prefix),
    })
}

/// Returns the current Unix epoch timestamp in seconds (monotonic-safe `>= 0`).
pub fn current_unix_epoch_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parses_and_orders_stable_prerelease_and_huge_numeric_ids() {
        let v010 = SemVer::parse("v0.1.0").unwrap();
        let v020_alpha = SemVer::parse("0.2.0-alpha.2").unwrap();
        let v020_alpha10 = SemVer::parse("0.2.0-alpha.10").unwrap();
        let v020_rc1 = SemVer::parse("V0.2.0-rc.1+build.99").unwrap();
        let v020 = SemVer::parse("0.2.0").unwrap();
        let v0100 = SemVer::parse("0.10.0").unwrap();

        assert_eq!(v010.to_string(), "0.1.0");
        assert_eq!(v020_rc1.to_string(), "0.2.0-rc.1");
        assert!(v010 < v020_alpha);
        assert!(v020_alpha < v020_alpha10);
        assert!(v020_alpha10 < v020_rc1);
        assert!(v020_rc1 < v020);
        assert!(v020 < v0100);
        assert!(v020_rc1.is_prerelease());
        assert!(!v020.is_prerelease());

        // Huge numeric pre-release (> u64::MAX) orders numerically and stays < alpha per SemVer §11.4.3.
        let huge_a = SemVer::parse("0.2.0-99999999999999999999").unwrap();
        let huge_b = SemVer::parse("0.2.0-100000000000000000000").unwrap();
        let alpha = SemVer::parse("0.2.0-alpha").unwrap();
        assert!(huge_a < huge_b);
        assert!(huge_b < alpha);

        // Leading zeros and invalid build metadata are rejected (preserves Ord/Eq consistency).
        for invalid in [
            "",
            "0.2",
            "0.2.0.1",
            "01.0.0",
            "0.02.0",
            "0.2.0-01",
            "0.2.0-",
            "0.2.0-rc..1",
            "0.2.0+",
            "0.2.0+a..b",
            "0.2.0+bad space",
            "-1.0.0",
        ] {
            assert!(
                SemVer::parse(invalid).is_none(),
                "expected invalid semver to fail: {invalid}"
            );
        }
    }

    #[test]
    fn trusted_release_url_allowlist_blocks_percent_traversal_and_smuggling() {
        assert!(is_trusted_release_url(
            "https://github.com/Naza3/Sling/releases"
        ));
        assert!(is_trusted_release_url(
            "https://github.com/Naza3/Sling/releases/latest"
        ));
        assert!(is_trusted_release_url(
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0"
        ));
        assert!(is_trusted_release_url(
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0-rc.1"
        ));

        for rejected in [
            "http://github.com/Naza3/Sling/releases/tag/v0.2.0",
            "https://github.com/Naza3/Sling/releases-evil/tag/v0.2.0",
            "https://github.com/evil/Sling/releases/tag/v0.2.0",
            "https://evil.example/Naza3/Sling/releases/tag/v0.2.0",
            "https://sub.github.com/Naza3/Sling/releases/tag/v0.2.0",
            "https://user@github.com/Naza3/Sling/releases/tag/v0.2.0",
            "https://github.com/Naza3/Sling/releases/../other",
            "https://github.com/Naza3/Sling/releases/%2e%2e/%2e%2e/%2e%2e/attacker/evil",
            "https://github.com/Naza3/Sling/releases/.%2e/evil",
            "https://github.com/Naza3/Sling/releases/%2E%2E/evil",
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0%2f..%2f..%2fevil",
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0%5cevil",
            "https://github.com/Naza3/Sling/releases/download/v0.2.0/sling.zip",
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0?redirect=evil",
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0#frag",
            "https://github.com/Naza3/Sling/releases/tag/..",
            "https://github.com/Naza3/Sling/releases/tag/.",
            " https://github.com/Naza3/Sling/releases ",
            "https://github.com/Naza3/Sling/release中",
        ] {
            assert!(
                !is_trusted_release_url(rejected),
                "disallowed URL must be rejected: {rejected}"
            );
        }

        let v = SemVer::parse("0.2.0").unwrap();
        assert_eq!(
            sanitize_release_url(
                Some("https://github.com/Naza3/Sling/releases/%2e%2e/attacker/evil"),
                &v
            ),
            "https://github.com/Naza3/Sling/releases/tag/v0.2.0"
        );
    }

    #[test]
    fn update_cadence_clock_skew_and_cached_skip_rules_behave_deterministically() {
        let mut cfg = UpdateConfig::default();
        assert!(is_update_check_due(1_700_000_000, &cfg));

        // Negative timestamp treated as never checked.
        cfg.last_checked_epoch_secs = -100;
        assert!(is_update_check_due(1_700_000_000, &cfg));

        // Recent check throttled; 7 days later due.
        cfg.last_checked_epoch_secs = 1_700_000_000;
        assert!(!is_update_check_due(1_700_000_000 + 3_600, &cfg));
        assert!(is_update_check_due(
            1_700_000_000 + UPDATE_CHECK_INTERVAL_SECS,
            &cfg
        ));

        // Forward clock skew (> 1h in the future) unwedges automatically.
        cfg.last_checked_epoch_secs = 1_700_000_000 + 7_200;
        assert!(is_update_check_due(1_700_000_000, &cfg));

        cfg.auto_check_enabled = false;
        assert!(!is_update_check_due(
            1_700_000_000 + UPDATE_CHECK_INTERVAL_SECS * 10,
            &cfg
        ));

        cfg.last_seen_version = Some("0.2.0".into());
        cfg.last_seen_release_url =
            Some("https://github.com/Naza3/Sling/releases/tag/v0.2.0".into());
        cfg.last_seen_published_date = Some("not-a-valid-date-string".into());

        let pending = effective_cached_update("0.1.0", &cfg).expect("newer cached release");
        assert_eq!(pending.version, "0.2.0");
        assert!(pending.published_date.is_none());
        assert!(effective_cached_update("0.2.0", &cfg).is_none());
        assert!(effective_cached_update("0.3.0", &cfg).is_none());

        // `skipped_version` matches even with leading `v` prefix.
        cfg.skipped_version = Some("v0.2.0".into());
        assert!(effective_cached_update("0.1.0", &cfg).is_none());

        cfg.last_seen_version = Some("0.3.0".into());
        let newer = effective_cached_update("0.1.0", &cfg).expect("newer than skipped");
        assert_eq!(newer.version, "0.3.0");
    }
}

use std::ffi::c_void;
use std::ptr;

use sling_core::{
    NetworkRouteInfo, ProxyRouteKind, SlingError, SlingResult, UpdateProxyMode, UpdateTransferError,
};
use windows::Win32::Foundation::GetLastError;

use super::url::parse_http_url;
use super::{
    HInternetGuard, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WinHttpOpen, to_wide,
};

const MAX_WIDE_PROXY_UNITS: usize = 4_096;

// WinHTTP error codes (winhttp.h).
pub(super) const ERROR_WINHTTP_TIMEOUT: u32 = 12_002;
const ERROR_WINHTTP_NAME_NOT_RESOLVED: u32 = 12_007;
const ERROR_WINHTTP_LOGIN_FAILURE: u32 = 12_015;
const ERROR_WINHTTP_CANNOT_CONNECT: u32 = 12_029;
const ERROR_WINHTTP_CONNECTION_ERROR: u32 = 12_030;
const ERROR_WINHTTP_SECURE_CERT_DATE_INVALID: u32 = 12_037;
const ERROR_WINHTTP_SECURE_CERT_CN_INVALID: u32 = 12_038;
const ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED: u32 = 12_044;
const ERROR_WINHTTP_SECURE_INVALID_CA: u32 = 12_045;
const ERROR_WINHTTP_SECURE_CERT_REV_FAILED: u32 = 12_057;
const ERROR_WINHTTP_INVALID_SERVER_RESPONSE: u32 = 12_152;
const ERROR_WINHTTP_SECURE_CHANNEL_ERROR: u32 = 12_157;
const ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT: u32 = 12_166;
const ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT: u32 = 12_167;
const ERROR_WINHTTP_SECURE_INVALID_CERT: u32 = 12_169;
const ERROR_WINHTTP_SECURE_CERT_REVOKED: u32 = 12_170;
const ERROR_WINHTTP_SECURE_FAILURE: u32 = 12_175;
const ERROR_WINHTTP_UNHANDLED_SCRIPT_TYPE: u32 = 12_176;
const ERROR_WINHTTP_SCRIPT_EXECUTION_ERROR: u32 = 12_177;
const ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR: u32 = 12_178;
const ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE: u32 = 12_179;
const ERROR_WINHTTP_AUTODETECTION_FAILED: u32 = 12_180;

#[repr(C)]
struct WinHttpCurrentUserIeProxyConfig {
    f_auto_detect: i32,
    lpsz_auto_config_url: *mut u16,
    lpsz_proxy: *mut u16,
    lpsz_proxy_bypass: *mut u16,
}

impl Default for WinHttpCurrentUserIeProxyConfig {
    fn default() -> Self {
        Self {
            f_auto_detect: 0,
            lpsz_auto_config_url: ptr::null_mut(),
            lpsz_proxy: ptr::null_mut(),
            lpsz_proxy_bypass: ptr::null_mut(),
        }
    }
}

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpGetIEProxyConfigForCurrentUser(
        p_proxy_config: *mut WinHttpCurrentUserIeProxyConfig,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
}

struct IeProxyConfigGuard(WinHttpCurrentUserIeProxyConfig);

impl Drop for IeProxyConfigGuard {
    fn drop(&mut self) {
        for field in [
            &mut self.0.lpsz_auto_config_url,
            &mut self.0.lpsz_proxy,
            &mut self.0.lpsz_proxy_bypass,
        ] {
            if !field.is_null() {
                // SAFETY: Non-null `LPWSTR` fields populated by `WinHttpGetIEProxyConfigForCurrentUser`
                // are owned by the caller and must be freed via `GlobalFree`.
                unsafe {
                    GlobalFree((*field).cast());
                }
                *field = ptr::null_mut();
            }
        }
    }
}

/// Captures `GetLastError()` immediately after a failed WinHTTP FFI call.
pub(super) fn last_win32_error() -> u32 {
    // SAFETY: `GetLastError` reads thread-local Win32 error state with no pointer dereference.
    unsafe { GetLastError().0 }
}

/// Inspects the active Windows system proxy configuration for diagnostic display without performing
/// any network I/O.
pub fn inspect_windows_proxy_route(https: bool, proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
    if proxy_mode == UpdateProxyMode::Direct {
        return NetworkRouteInfo::direct();
    }
    let mut cfg = IeProxyConfigGuard(WinHttpCurrentUserIeProxyConfig::default());
    // SAFETY: `cfg.0` is a zero-initialized `WINHTTP_CURRENT_USER_IE_PROXY_CONFIG`; any strings
    // allocated by WinHTTP are freed by `IeProxyConfigGuard::drop`.
    let ok = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut cfg.0) };
    if ok == 0 {
        return NetworkRouteInfo::direct();
    }

    if let Some(raw_proxy) = read_bounded_wide(cfg.0.lpsz_proxy) {
        let trimmed = raw_proxy.trim();
        if !trimmed.is_empty()
            && let Some(endpoint) = extract_ie_proxy_endpoint(trimmed, https)
        {
            return NetworkRouteInfo {
                kind: ProxyRouteKind::SystemProxy,
                endpoint: Some(endpoint),
                active_host: None,
            };
        }
    }
    if let Some(pac) = read_bounded_wide(cfg.0.lpsz_auto_config_url)
        && !pac.trim().is_empty()
    {
        return NetworkRouteInfo {
            kind: ProxyRouteKind::AutoConfigPac,
            endpoint: None,
            active_host: None,
        };
    }
    if cfg.0.f_auto_detect != 0 {
        return NetworkRouteInfo {
            kind: ProxyRouteKind::AutoDetectWpad,
            endpoint: None,
            active_host: None,
        };
    }
    NetworkRouteInfo::direct()
}

fn read_bounded_wide(ptr_w: *const u16) -> Option<String> {
    if ptr_w.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < MAX_WIDE_PROXY_UNITS {
        // SAFETY: `ptr_w` is a valid NUL-terminated UTF-16 buffer owned by `IeProxyConfigGuard`
        // for the duration of this read, bounded by `MAX_WIDE_PROXY_UNITS`.
        let unit = unsafe { *ptr_w.add(len) };
        if unit == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: `ptr_w` has `len` initialized `u16` code units prior to the terminating NUL.
    let slice = unsafe { std::slice::from_raw_parts(ptr_w, len) };
    Some(String::from_utf16_lossy(slice))
}

/// Extracts a sanitized `host:port` endpoint from a Windows `lpszProxy` string
/// (handling both single `127.0.0.1:7897` and per-scheme `http=...;https=...` lists).
pub(super) fn extract_ie_proxy_endpoint(raw: &str, https: bool) -> Option<String> {
    let mut https_match: Option<String> = None;
    let mut http_match: Option<String> = None;
    let mut bare_match: Option<String> = None;

    for token in raw.split([';', ' ', '\t']).map(str::trim) {
        if token.is_empty() {
            continue;
        }
        if let Some((scheme, val)) = token.split_once('=') {
            let Some(clean) = normalize_winhttp_proxy_spec(val) else {
                continue;
            };
            if scheme.eq_ignore_ascii_case("https") {
                https_match = Some(clean);
            } else if scheme.eq_ignore_ascii_case("http") {
                http_match = Some(clean);
            }
        } else if bare_match.is_none()
            && let Some(clean) = normalize_winhttp_proxy_spec(token)
        {
            bare_match = Some(clean);
        }
    }

    if https {
        // WinHTTP does not route HTTPS requests through an `http=`-only per-scheme IE proxy.
        https_match.or(bare_match)
    } else {
        http_match.or(bare_match)
    }
}

/// Resolves an explicit HTTP proxy (`host:port`) from standard proxy environment variables as a
/// fallback when Windows system proxy (`AUTOMATIC_PROXY`) is unset and direct connection fails.
pub(super) fn resolve_env_proxy(https: bool) -> Option<String> {
    let vars: &[&str] = if https {
        &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    } else {
        &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    };
    for var in vars {
        let Ok(raw) = std::env::var(var) else {
            continue;
        };
        if let Some(clean) = normalize_winhttp_proxy_spec(&raw) {
            return Some(clean);
        }
    }
    None
}

pub(super) fn normalize_winhttp_proxy_spec(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b < 0x20 || b == 0x7F || b.is_ascii_whitespace() || matches!(b, b';' | b'='))
    {
        return None;
    }
    // Strip optional `http://` or `https://` scheme; reject non-HTTP schemes like `socks5://`.
    let (scheme, rest) = if let Some(after) = trimmed
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("http://"))
        .map(|_| &trimmed[7..])
    {
        ("http", after)
    } else if let Some(after) = trimmed
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &trimmed[8..])
    {
        ("https", after)
    } else if trimmed.contains("://") {
        return None;
    } else {
        ("http", trimmed)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let parsed = parse_http_url(&format!("{scheme}://{authority}")).ok()?;
    if parsed.host.contains(':') {
        Some(format!("[{}]:{}", parsed.host, parsed.port))
    } else {
        Some(format!("{}:{}", parsed.host, parsed.port))
    }
}

pub(super) fn open_winhttp_session(
    loopback: bool,
    proxy_mode: UpdateProxyMode,
    explicit_proxy: Option<&str>,
) -> SlingResult<HInternetGuard> {
    let agent = to_wide(concat!("Sling/", env!("CARGO_PKG_VERSION"), " (Windows)"));

    if !loopback
        && proxy_mode == UpdateProxyMode::Auto
        && let Some(proxy) = explicit_proxy
    {
        let proxy_w = to_wide(proxy);
        let bypass_w = to_wide("<local>");
        // SAFETY: `agent`, `proxy_w`, and `bypass_w` are valid NUL-terminated UTF-16 strings;
        // returned handle is owned by `HInternetGuard`.
        let h_session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                proxy_w.as_ptr(),
                bypass_w.as_ptr(),
                0,
            )
        };
        if h_session.is_null() {
            return Err(SlingError::Platform(
                "WinHttpOpen with explicit proxy failed".into(),
            ));
        }
        return Ok(HInternetGuard(h_session));
    }

    let primary_access = if loopback || proxy_mode == UpdateProxyMode::Direct {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };

    // SAFETY: `agent` is a NUL-terminated UTF-16 string; returned handle is owned by `HInternetGuard`.
    let mut h_session =
        unsafe { WinHttpOpen(agent.as_ptr(), primary_access, ptr::null(), ptr::null(), 0) };
    if h_session.is_null() && primary_access != WINHTTP_ACCESS_TYPE_NO_PROXY {
        // SAFETY: fallback to default proxy access type with valid NUL-terminated `agent`.
        h_session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
    }
    if h_session.is_null() {
        return Err(SlingError::Platform("WinHttpOpen failed".into()));
    }
    Ok(HInternetGuard(h_session))
}

/// Resolves the diagnostic route metadata for an active hop.
pub(super) fn resolve_hop_route(
    https: bool,
    host: &str,
    loopback: bool,
    proxy_mode: UpdateProxyMode,
    explicit_proxy: Option<&str>,
) -> NetworkRouteInfo {
    let base = if loopback || proxy_mode == UpdateProxyMode::Direct {
        NetworkRouteInfo::direct()
    } else if let Some(ep) = explicit_proxy {
        NetworkRouteInfo::env_proxy(ep)
    } else {
        inspect_windows_proxy_route(https, UpdateProxyMode::Auto)
    };
    base.with_active_host(host)
}

/// Maps a Win32 / WinHTTP error code captured via `GetLastError()` into a typed
/// [`UpdateTransferError`] with route context.
pub(super) fn classify_winhttp_error(
    win_err: u32,
    detail: String,
    route: NetworkRouteInfo,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    waited_secs: u64,
) -> UpdateTransferError {
    match win_err {
        ERROR_WINHTTP_TIMEOUT => {
            if downloaded_bytes > 0 {
                UpdateTransferError::Stalled {
                    waited_secs: waited_secs.max(1),
                    downloaded_bytes,
                    total_bytes,
                    route,
                }
            } else {
                UpdateTransferError::Timeout { route }
            }
        }
        ERROR_WINHTTP_NAME_NOT_RESOLVED => UpdateTransferError::DnsFailed { route },
        ERROR_WINHTTP_LOGIN_FAILURE if route.uses_proxy() => {
            UpdateTransferError::ProxyAuthRequired { route }
        }
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CHANNEL_ERROR
        | ERROR_WINHTTP_SECURE_INVALID_CERT
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE => UpdateTransferError::TlsFailed { route },
        ERROR_WINHTTP_CONNECTION_ERROR | ERROR_WINHTTP_INVALID_SERVER_RESPONSE => {
            UpdateTransferError::ConnectionReset { route }
        }
        ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT
        | ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT
        | ERROR_WINHTTP_UNHANDLED_SCRIPT_TYPE
        | ERROR_WINHTTP_SCRIPT_EXECUTION_ERROR
        | ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR
        | ERROR_WINHTTP_AUTODETECTION_FAILED => UpdateTransferError::ProxyUnreachable { route },
        ERROR_WINHTTP_CANNOT_CONNECT => {
            // Only blame proxy software when an explicit proxy or PAC is configured; default
            // Windows `AutoDetectWpad` (`fAutoDetect=1`) often hits direct TCP failures on home LANs.
            if route.is_explicit_proxy() {
                UpdateTransferError::ProxyUnreachable { route }
            } else {
                UpdateTransferError::Other {
                    detail: format!("{detail} (winhttp={win_err})"),
                    route,
                }
            }
        }
        _ => UpdateTransferError::Other {
            detail: if win_err > 0 {
                format!("{detail} (winhttp={win_err})")
            } else {
                detail
            },
            route,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ie_proxy_endpoints_across_single_and_per_scheme_formats() {
        assert_eq!(
            extract_ie_proxy_endpoint("127.0.0.1:7897", true).as_deref(),
            Some("127.0.0.1:7897")
        );
        assert_eq!(
            extract_ie_proxy_endpoint("http=127.0.0.1:7890;https=127.0.0.1:7891", true).as_deref(),
            Some("127.0.0.1:7891")
        );
        // WinHTTP ignores `http=`-only or `socks=`-only entries for HTTPS requests.
        assert_eq!(
            extract_ie_proxy_endpoint("http=127.0.0.1:7890;ftp=127.0.0.1:2121", true),
            None
        );
        assert_eq!(
            extract_ie_proxy_endpoint("http=127.0.0.1:7890;ftp=127.0.0.1:2121", false).as_deref(),
            Some("127.0.0.1:7890")
        );
        assert_eq!(
            extract_ie_proxy_endpoint("socks=127.0.0.1:1080", true),
            None
        );
        assert_eq!(
            normalize_winhttp_proxy_spec("https://proxy.example.com").as_deref(),
            Some("proxy.example.com:443")
        );
        assert_eq!(
            extract_ie_proxy_endpoint("https=http://user:pass@127.0.0.1:7890", true),
            None
        );
    }

    #[test]
    fn classifies_winhttp_error_codes_into_typed_transfer_errors() {
        let proxy_route =
            NetworkRouteInfo::system_proxy("127.0.0.1:7897").with_active_host("github.com");
        let wpad_route = NetworkRouteInfo {
            kind: ProxyRouteKind::AutoDetectWpad,
            endpoint: None,
            active_host: Some("github.com".into()),
        };
        let direct_route = NetworkRouteInfo::direct().with_active_host("github.com");

        assert_eq!(
            classify_winhttp_error(
                ERROR_WINHTTP_TIMEOUT,
                "timeout".into(),
                proxy_route.clone(),
                0,
                None,
                0
            ),
            UpdateTransferError::Timeout {
                route: proxy_route.clone()
            }
        );
        assert_eq!(
            classify_winhttp_error(
                ERROR_WINHTTP_TIMEOUT,
                "timeout".into(),
                proxy_route.clone(),
                1024,
                Some(4096),
                20
            ),
            UpdateTransferError::Stalled {
                waited_secs: 20,
                downloaded_bytes: 1024,
                total_bytes: Some(4096),
                route: proxy_route.clone()
            }
        );
        assert_eq!(
            classify_winhttp_error(
                ERROR_WINHTTP_CANNOT_CONNECT,
                "connect".into(),
                proxy_route.clone(),
                0,
                None,
                0
            ),
            UpdateTransferError::ProxyUnreachable {
                route: proxy_route.clone()
            }
        );
        // Default Windows AutoDetectWpad must NOT blame missing proxy software on 12029,
        // while still remaining eligible for one-click Direct Retry.
        let wpad_err = classify_winhttp_error(
            ERROR_WINHTTP_CANNOT_CONNECT,
            "connect".into(),
            wpad_route,
            0,
            None,
            0,
        );
        assert!(matches!(wpad_err, UpdateTransferError::Other { .. }));
        assert!(wpad_err.can_retry_direct());

        assert!(matches!(
            classify_winhttp_error(
                ERROR_WINHTTP_CANNOT_CONNECT,
                "connect".into(),
                direct_route,
                0,
                None,
                0
            ),
            UpdateTransferError::Other { .. }
        ));
        assert_eq!(
            classify_winhttp_error(
                ERROR_WINHTTP_NAME_NOT_RESOLVED,
                "dns".into(),
                proxy_route.clone(),
                0,
                None,
                0
            ),
            UpdateTransferError::DnsFailed {
                route: proxy_route.clone()
            }
        );
        assert_eq!(
            classify_winhttp_error(
                ERROR_WINHTTP_SECURE_FAILURE,
                "tls".into(),
                proxy_route.clone(),
                0,
                None,
                0
            ),
            UpdateTransferError::TlsFailed { route: proxy_route }
        );
    }
}

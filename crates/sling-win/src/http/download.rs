use std::ptr;

use sling_core::{SlingError, SlingResult};

use super::url::{is_loopback_host, parse_http_url};
use super::{
    HInternetGuard, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, to_wide,
};

const WINHTTP_QUERY_LOCATION: u32 = 33;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_DISABLE_COOKIES: u32 = 0x0000_0001;
const WINHTTP_DISABLE_AUTHENTICATION: u32 = 0x0000_0002;
const MAX_REDIRECT_HOPS: usize = 3;
const MAX_LOCATION_HEADER_BYTES: u32 = 8_192;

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

fn normalize_winhttp_proxy_spec(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b < 0x20 || b == 0x7F || b.is_ascii_whitespace() || matches!(b, b';' | b'='))
    {
        return None;
    }
    // Strip optional `http://` or `https://` scheme; reject non-HTTP schemes like `socks5://`.
    let rest = if let Some(after) = trimmed
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("http://"))
        .map(|_| &trimmed[7..])
    {
        after
    } else if let Some(after) = trimmed
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &trimmed[8..])
    {
        after
    } else if trimmed.contains("://") {
        return None;
    } else {
        trimmed
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    // Validate strict host/IPv6/port structure via `parse_http_url` so no WinHTTP syntax leaks.
    let parsed = parse_http_url(&format!("http://{authority}")).ok()?;
    if parsed.host.contains(':') {
        Some(format!("[{}]:{}", parsed.host, parsed.port))
    } else {
        Some(format!("{}:{}", parsed.host, parsed.port))
    }
}

pub(super) fn open_winhttp_session(
    loopback: bool,
    explicit_proxy: Option<&str>,
) -> SlingResult<HInternetGuard> {
    let agent = to_wide(concat!("Sling/", env!("CARGO_PKG_VERSION"), " (Windows)"));

    if let Some(proxy) = explicit_proxy.filter(|_| !loopback) {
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

    let primary_access = if loopback {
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

/// Downloads raw bytes via WinHTTP `GET`, following at most 3 redirects ONLY when every redirect
/// destination passes `is_allowed_redirect`. Never sends cookies/credentials and enforces `max_bytes`.
pub fn download_bytes_with_redirect_allowlist<F>(
    initial_url: &str,
    max_bytes: usize,
    timeout_ms: u32,
    mut is_allowed_redirect: F,
) -> SlingResult<Vec<u8>>
where
    F: FnMut(&str) -> bool,
{
    let mut current_url = initial_url.to_string();
    let mut active_env_proxy: Option<String> = None;

    for hop in 0..=MAX_REDIRECT_HOPS {
        let outcome = match download_single_hop(
            &current_url,
            max_bytes,
            timeout_ms,
            active_env_proxy.as_deref(),
        ) {
            Ok(ok) => ok,
            Err(HopError::Fatal(err)) => return Err(err),
            Err(HopError::Transport(primary_err)) => {
                if active_env_proxy.is_some() {
                    return Err(primary_err);
                }
                let parsed = parse_http_url(&current_url)?;
                let Some(env_proxy) = (!is_loopback_host(&parsed.host))
                    .then(|| resolve_env_proxy(parsed.https))
                    .flatten()
                else {
                    return Err(primary_err);
                };
                match download_single_hop(&current_url, max_bytes, timeout_ms, Some(&env_proxy)) {
                    Ok(ok) => {
                        active_env_proxy = Some(env_proxy);
                        ok
                    }
                    Err(HopError::Transport(e) | HopError::Fatal(e)) => return Err(e),
                }
            }
        };

        match outcome {
            HopOutcome::Body(bytes) => return Ok(bytes),
            HopOutcome::Redirect(location) => {
                if hop == MAX_REDIRECT_HOPS {
                    return Err(SlingError::Platform(
                        "download exceeded maximum redirect hops".into(),
                    ));
                }
                if !is_allowed_redirect(&location) {
                    return Err(SlingError::Platform(
                        "download redirect target rejected by allowlist".into(),
                    ));
                }
                current_url = location;
            }
        }
    }

    Err(SlingError::Platform(
        "download exceeded maximum redirect hops".into(),
    ))
}

enum HopOutcome {
    Body(Vec<u8>),
    Redirect(String),
}

enum HopError {
    Transport(SlingError),
    Fatal(SlingError),
}

fn download_single_hop(
    url: &str,
    max_bytes: usize,
    timeout_ms: u32,
    explicit_proxy: Option<&str>,
) -> Result<HopOutcome, HopError> {
    let parsed = parse_http_url(url).map_err(HopError::Fatal)?;
    let session = open_winhttp_session(is_loopback_host(&parsed.host), explicit_proxy)
        .map_err(HopError::Fatal)?;

    let timeout_i32 = timeout_ms.clamp(1_000, 180_000) as i32;
    // SAFETY: `session.0` is a valid open WinHTTP session handle.
    unsafe {
        WinHttpSetTimeouts(
            session.0,
            timeout_i32.min(5_000),
            timeout_i32.min(10_000),
            timeout_i32,
            timeout_i32,
        );
    }

    let host_w = to_wide(&parsed.host);
    // SAFETY: `session.0` is valid and `host_w` is NUL-terminated UTF-16.
    let h_connect = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
    if h_connect.is_null() {
        return Err(HopError::Transport(SlingError::Platform(format!(
            "WinHttpConnect failed for {}:{}",
            parsed.host, parsed.port
        ))));
    }
    let connect = HInternetGuard(h_connect);

    let verb_w = to_wide("GET");
    let path_w = to_wide(&parsed.path);
    let req_flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
    // SAFETY: `connect.0` is valid and verb/path are NUL-terminated UTF-16.
    let h_req = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            req_flags,
        )
    };
    if h_req.is_null() {
        return Err(HopError::Fatal(SlingError::Platform(
            "WinHttpOpenRequest failed".into(),
        )));
    }
    let request = HInternetGuard(h_req);

    // Disable automatic redirects, cookies, and implicit Windows authentication (defense-in-depth).
    let no_redirect: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    let disable_features: u32 = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
    // SAFETY: `request.0` is valid and both `u32` option buffers match their sizes.
    let (policy_ok, feat_ok) = unsafe {
        (
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&no_redirect as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            ),
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disable_features as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            ),
        )
    };
    if policy_ok == 0 || feat_ok == 0 {
        return Err(HopError::Fatal(SlingError::Platform(
            "WinHttpSetOption security policy failed".into(),
        )));
    }

    let headers_w: Vec<u16> = "Accept: application/octet-stream, text/plain, */*"
        .encode_utf16()
        .collect();
    // SAFETY: `request.0` is valid and `headers_w` lives through the synchronous request.
    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            headers_w.as_ptr(),
            headers_w.len() as u32,
            ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err(HopError::Transport(SlingError::Platform(format!(
            "failed to connect to remote host ({}:{})",
            parsed.host, parsed.port
        ))));
    }

    // SAFETY: `request.0` is valid after a successful `WinHttpSendRequest`.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        return Err(HopError::Transport(SlingError::Platform(
            "remote host did not respond or reset connection".into(),
        )));
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status_code` is a writable `u32` matching `WINHTTP_QUERY_FLAG_NUMBER`.
    let got_status = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if got_status == 0 {
        return Err(HopError::Fatal(SlingError::Platform(
            "WinHttpQueryHeaders status query failed".into(),
        )));
    }

    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let loc = query_location_header(request.0).map_err(HopError::Fatal)?;
        return Ok(HopOutcome::Redirect(loc));
    }
    if status_code != 200 {
        return Err(HopError::Fatal(SlingError::Platform(format!(
            "HTTP {status_code}"
        ))));
    }

    let mut out = Vec::new();
    loop {
        let mut avail: u32 = 0;
        // SAFETY: `request.0` is valid and `avail` is a writable `u32`.
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            return Err(HopError::Transport(SlingError::Platform(
                "WinHttpQueryDataAvailable failed".into(),
            )));
        }
        if avail == 0 {
            break;
        }
        let chunk = (avail as usize).min(65_536);
        if out.len().saturating_add(chunk) > max_bytes {
            return Err(HopError::Fatal(SlingError::Platform(format!(
                "downloaded payload exceeded {max_bytes} byte limit"
            ))));
        }
        let old_len = out.len();
        out.resize(old_len + chunk, 0);
        let mut read_count: u32 = 0;
        // SAFETY: `out[old_len..]` has `chunk` writable bytes for `WinHttpReadData`.
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                out[old_len..].as_mut_ptr().cast(),
                chunk as u32,
                &mut read_count,
            )
        };
        if ok == 0 {
            return Err(HopError::Transport(SlingError::Platform(
                "WinHttpReadData failed".into(),
            )));
        }
        out.truncate(old_len + read_count as usize);
        if read_count == 0 {
            break;
        }
    }

    Ok(HopOutcome::Body(out))
}

fn query_location_header(request: super::HInternet) -> SlingResult<String> {
    let mut byte_len: u32 = 0;
    // SAFETY: probing header size with null buffer is documented WinHTTP usage.
    let _ = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            ptr::null(),
            ptr::null_mut(),
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    if byte_len == 0 || byte_len > MAX_LOCATION_HEADER_BYTES {
        return Err(SlingError::Platform(
            "redirect missing or oversized Location header".into(),
        ));
    }
    let mut wide = vec![0u16; (byte_len as usize).div_ceil(2) + 1];
    let mut buf_bytes = (wide.len() * 2) as u32;
    // SAFETY: `wide` is writable for `buf_bytes` bytes.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            ptr::null(),
            wide.as_mut_ptr().cast(),
            &mut buf_bytes,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(SlingError::Platform(
            "WinHttpQueryHeaders Location query failed".into(),
        ));
    }
    let units = (buf_bytes as usize) / 2;
    let slice = &wide[..units.min(wide.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16(&slice[..end])
        .map(|s| s.trim().to_string())
        .map_err(|_| SlingError::Platform("invalid UTF-16 Location header".into()))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn normalizes_http_env_proxy_specs_and_rejects_injection_or_bad_ports() {
        assert_eq!(
            normalize_winhttp_proxy_spec("http://127.0.0.1:7890/").as_deref(),
            Some("127.0.0.1:7890")
        );
        assert_eq!(
            normalize_winhttp_proxy_spec("127.0.0.1:7890").as_deref(),
            Some("127.0.0.1:7890")
        );
        assert_eq!(
            normalize_winhttp_proxy_spec("http://[::1]:7890").as_deref(),
            Some("[::1]:7890")
        );
        for bad in [
            "socks5://127.0.0.1:7890",
            "http://user:pass@127.0.0.1:7890",
            "127.0.0.1:7890\r\nBad",
            "http=127.0.0.1:7890;https=evil:443",
            "127.0.0.1:99999",
            "127.0.0.1:0",
        ] {
            assert!(
                normalize_winhttp_proxy_spec(bad).is_none(),
                "bad proxy spec must be rejected: {bad}"
            );
        }
    }

    #[test]
    fn download_enforces_redirect_allowlist_hop_limit_max_bytes_and_http_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let target_url = format!("http://127.0.0.1:{port}/asset.bin");
        let loop_url = format!("http://127.0.0.1:{port}/loop");
        let target_c = target_url.clone();
        let loop_c = loop_url.clone();

        let server = std::thread::spawn(move || {
            let responses: Vec<String> = vec![
                // 1. Allowed 302 -> 200 OK
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {target_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\nSLING-BINARY-PAYLOAD"
                    .into(),
                // 2. Disallowed external 302
                "HTTP/1.1 302 Found\r\nLocation: https://evil.example/dropper.zip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .into(),
                // 3. Relative Location redirect (rejected by allowlist)
                "HTTP/1.1 302 Found\r\nLocation: /relative\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .into(),
                // 4. 4 consecutive redirects (> MAX_REDIRECT_HOPS = 3)
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {loop_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {loop_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {loop_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {loop_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                // 5. Payload exceeding max_bytes (16 bytes > 8)
                "HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n0123456789ABCDEF"
                    .into(),
                // 6. HTTP 404 fatal error
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            ];
            for resp in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let start_url = format!("http://127.0.0.1:{port}/download");
        let allow = |loc: &str| loc == target_url || loc == loop_url;

        assert_eq!(
            download_bytes_with_redirect_allowlist(&start_url, 1024, 5_000, allow).unwrap(),
            b"SLING-BINARY-PAYLOAD"
        );
        assert!(
            download_bytes_with_redirect_allowlist(&start_url, 1024, 5_000, allow)
                .unwrap_err()
                .to_string()
                .contains("allowlist")
        );
        assert!(
            download_bytes_with_redirect_allowlist(&start_url, 1024, 5_000, allow)
                .unwrap_err()
                .to_string()
                .contains("allowlist")
        );
        assert!(
            download_bytes_with_redirect_allowlist(&start_url, 1024, 5_000, allow)
                .unwrap_err()
                .to_string()
                .contains("maximum redirect hops")
        );
        assert!(
            download_bytes_with_redirect_allowlist(&start_url, 8, 5_000, allow)
                .unwrap_err()
                .to_string()
                .contains("byte limit")
        );
        assert!(
            download_bytes_with_redirect_allowlist(&start_url, 1024, 5_000, allow)
                .unwrap_err()
                .to_string()
                .contains("HTTP 404")
        );

        let _ = server.join();
    }
}

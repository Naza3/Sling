mod download;
mod download_io;
mod proxy;
mod typed_get;
mod url;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::AtomicBool;

use sling_core::{
    JsonHttpClient, NetworkRouteInfo, SlingError, SlingResult, UpdateProxyMode, UpdateTransferError,
};

pub use self::download::{
    DownloadTimeouts, StreamDownloadOptions, download_bytes_streaming,
    download_bytes_streaming_with_cache, download_bytes_with_redirect_allowlist,
};
pub use self::proxy::inspect_windows_proxy_route;
use self::proxy::{open_winhttp_session, resolve_env_proxy};
use self::typed_get::get_json_typed;
use self::url::{is_loopback_host, parse_http_url, validate_bearer_token};

pub(super) const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
pub(super) const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
pub(super) const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;
pub(super) const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
pub(super) const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
pub(super) const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
pub(super) const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
pub(super) const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
pub(super) const WINHTTP_DISABLE_COOKIES: u32 = 0x0000_0001;
pub(super) const WINHTTP_DISABLE_AUTHENTICATION: u32 = 0x0000_0002;
pub(super) const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
pub(super) const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
pub(super) const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ERROR_RESPONSE_BYTES: usize = 4_096;

pub(super) type HInternet = *mut c_void;

#[link(name = "winhttp")]
unsafe extern "system" {
    pub(super) fn WinHttpOpen(
        psz_agent_w: *const u16,
        dw_access_type: u32,
        psz_proxy_w: *const u16,
        psz_proxy_bypass_w: *const u16,
        dw_flags: u32,
    ) -> HInternet;

    pub(super) fn WinHttpSetTimeouts(
        h_internet: HInternet,
        n_resolve_timeout: i32,
        n_connect_timeout: i32,
        n_send_timeout: i32,
        n_receive_timeout: i32,
    ) -> i32;

    pub(super) fn WinHttpSetOption(
        h_internet: HInternet,
        dw_option: u32,
        lp_buffer: *const c_void,
        dw_buffer_length: u32,
    ) -> i32;

    pub(super) fn WinHttpConnect(
        h_session: HInternet,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> HInternet;

    pub(super) fn WinHttpOpenRequest(
        h_connect: HInternet,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> HInternet;

    pub(super) fn WinHttpSendRequest(
        h_request: HInternet,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *const c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;

    pub(super) fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;

    pub(super) fn WinHttpQueryHeaders(
        h_request: HInternet,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;

    pub(super) fn WinHttpQueryDataAvailable(
        h_request: HInternet,
        lpdw_number_of_bytes_available: *mut u32,
    ) -> i32;

    pub(super) fn WinHttpReadData(
        h_request: HInternet,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;

    fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
}

pub(super) struct HInternetGuard(pub(super) HInternet);

impl Drop for HInternetGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned non-null `HINTERNET` returned by WinHTTP.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

pub(super) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Zero-dependency Windows native HTTP/HTTPS JSON client using `winhttp.dll`
/// (direct loopback bypass, no redirect following, native TLS 1.3 & system proxy).
#[derive(Clone, Debug, Default)]
pub struct WinHttpClient;

impl WinHttpClient {
    pub fn new() -> Self {
        Self
    }

    fn send_request(
        &self,
        verb: &str,
        url: &str,
        bearer_token: Option<&str>,
        body_json: Option<&str>,
        timeout_ms: u32,
    ) -> SlingResult<String> {
        let parsed = parse_http_url(url)?;
        let token = validate_bearer_token(bearer_token)?;
        let loopback = is_loopback_host(&parsed.host);
        match self.send_request_once(verb, &parsed, token, body_json, timeout_ms, None) {
            Ok(body) => Ok(body),
            Err(primary_err) if !loopback => {
                // Only retry via explicit `HTTPS_PROXY`/`HTTP_PROXY` env var on transport failure
                // (never retry non-2xx HTTP responses).
                let is_http_status =
                    matches!(&primary_err, SlingError::Platform(m) if m.starts_with("HTTP "));
                if is_http_status {
                    return Err(primary_err);
                }
                let Some(env_proxy) = resolve_env_proxy(parsed.https) else {
                    return Err(primary_err);
                };
                self.send_request_once(
                    verb,
                    &parsed,
                    token,
                    body_json,
                    timeout_ms,
                    Some(&env_proxy),
                )
            }
            Err(err) => Err(err),
        }
    }

    fn send_request_once(
        &self,
        verb: &str,
        parsed: &url::ParsedUrl,
        token: Option<&str>,
        body_json: Option<&str>,
        timeout_ms: u32,
        explicit_proxy: Option<&str>,
    ) -> SlingResult<String> {
        let session = open_winhttp_session(
            is_loopback_host(&parsed.host),
            UpdateProxyMode::Auto,
            explicit_proxy,
        )?;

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
            return Err(SlingError::Platform(format!(
                "WinHttpConnect failed for {}:{}",
                parsed.host, parsed.port
            )));
        }
        let connect = HInternetGuard(h_connect);

        let verb_w = to_wide(verb);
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
            return Err(SlingError::Platform("WinHttpOpenRequest failed".into()));
        }
        let request = HInternetGuard(h_req);

        // Disable automatic redirects, cookies, and implicit Windows auth (defense-in-depth).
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
            return Err(SlingError::Platform(
                "WinHttpSetOption security policy failed".into(),
            ));
        }

        let mut headers = if body_json.is_some() {
            String::from("Content-Type: application/json\r\nAccept: application/json")
        } else {
            String::from(
                "Accept: application/vnd.github+json, application/json, application/rss+xml, application/xml, */*;q=0.8",
            )
        };
        if let Some(tok) = token {
            headers.push_str("\r\nAuthorization: Bearer ");
            headers.push_str(tok);
        }
        let headers_w: Vec<u16> = headers.encode_utf16().collect();
        let (opt_ptr, body_len) = match body_json {
            Some(body) => {
                let bytes = body.as_bytes();
                let len = u32::try_from(bytes.len())
                    .map_err(|_| SlingError::Platform("HTTP request body too large".into()))?;
                (bytes.as_ptr().cast(), len)
            }
            None => (ptr::null(), 0),
        };

        // SAFETY: `request.0` is valid; `headers_w` and optional `body_json` bytes stay valid throughout the call.
        let sent = unsafe {
            WinHttpSendRequest(
                request.0,
                headers_w.as_ptr(),
                headers_w.len() as u32,
                opt_ptr,
                body_len,
                body_len,
                0,
            )
        };
        if sent == 0 {
            return Err(SlingError::Platform(format!(
                "failed to connect to remote host ({}:{})",
                parsed.host, parsed.port
            )));
        }

        // SAFETY: `request.0` is valid after a successful `WinHttpSendRequest`.
        if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return Err(SlingError::Platform(
                "remote host did not respond or reset connection".into(),
            ));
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
            return Err(SlingError::Platform(
                "WinHttpQueryHeaders status query failed".into(),
            ));
        }

        let is_success = (200..300).contains(&status_code);
        let mut response_bytes = Vec::new();
        loop {
            if !is_success && response_bytes.len() >= MAX_ERROR_RESPONSE_BYTES {
                break;
            }
            let mut avail: u32 = 0;
            // SAFETY: `request.0` is valid and `avail` is a writable `u32`.
            if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
                return Err(SlingError::Platform(
                    "WinHttpQueryDataAvailable failed".into(),
                ));
            }
            if avail == 0 {
                break;
            }
            let to_read = if is_success {
                let chunk = (avail as usize).min(65_536);
                if response_bytes.len().saturating_add(chunk) > MAX_RESPONSE_BYTES {
                    return Err(SlingError::Platform(
                        "HTTP response body exceeded 2 MiB limit".into(),
                    ));
                }
                chunk
            } else {
                (avail as usize).min(MAX_ERROR_RESPONSE_BYTES - response_bytes.len())
            };
            let old_len = response_bytes.len();
            response_bytes.resize(old_len + to_read, 0);
            let mut read_count: u32 = 0;
            // SAFETY: `response_bytes[old_len..]` has `to_read` writable bytes for `WinHttpReadData`.
            let ok = unsafe {
                WinHttpReadData(
                    request.0,
                    response_bytes[old_len..].as_mut_ptr().cast(),
                    to_read as u32,
                    &mut read_count,
                )
            };
            if ok == 0 {
                return Err(SlingError::Platform("WinHttpReadData failed".into()));
            }
            response_bytes.truncate(old_len + read_count as usize);
            if read_count == 0 {
                break;
            }
        }

        let body_text = String::from_utf8_lossy(&response_bytes).into_owned();
        if !is_success {
            let snippet: String = body_text.chars().take(200).collect();
            return Err(SlingError::Platform(format!(
                "HTTP {status_code}: {snippet}"
            )));
        }
        Ok(body_text)
    }
}

impl JsonHttpClient for WinHttpClient {
    fn post_json(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        body_json: &str,
        timeout_ms: u32,
    ) -> SlingResult<String> {
        self.send_request("POST", url, bearer_token, Some(body_json), timeout_ms)
    }

    fn get_json(&self, url: &str, timeout_ms: u32) -> SlingResult<String> {
        self.send_request("GET", url, None, None, timeout_ms)
    }

    fn get_json_with_auth(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        timeout_ms: u32,
    ) -> SlingResult<String> {
        self.send_request("GET", url, bearer_token, None, timeout_ms)
    }

    fn inspect_proxy_route(&self, https: bool, proxy_mode: UpdateProxyMode) -> NetworkRouteInfo {
        inspect_windows_proxy_route(https, proxy_mode)
    }

    fn get_json_with_options(
        &self,
        url: &str,
        timeout_ms: u32,
        proxy_mode: UpdateProxyMode,
        cancel: Option<&AtomicBool>,
    ) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
        get_json_typed(url, timeout_ms, proxy_mode, cancel)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn parses_http_https_and_ipv6_urls_and_rejects_malformed_authority() {
        let a = parse_http_url("HTTP://127.0.0.1:11434/v1/chat/completions").unwrap();
        assert!(!a.https);
        assert_eq!(a.host, "127.0.0.1");
        assert_eq!(a.port, 11434);
        assert_eq!(a.path, "/v1/chat/completions");

        let b = parse_http_url("HTTPS://api.openai.com/v1/chat/completions").unwrap();
        assert!(b.https);
        assert_eq!(b.port, 443);

        let c = parse_http_url("http://[::1]:8080?x=1#frag").unwrap();
        assert_eq!(c.host, "::1");
        assert_eq!(c.port, 8080);
        assert_eq!(c.path, "/?x=1");

        assert!(parse_http_url("http://user:pass@127.0.0.1:11434/v1").is_err());
        assert!(parse_http_url("http://127.0.0.1:0/v1").is_err());
        assert!(parse_http_url("http://[::1]evil.com/v1").is_err());
        assert!(parse_http_url("http://127.0.0.1\r\nX-Inject: 1/v1").is_err());
        assert!(parse_http_url("你好世界测试链接").is_err());
    }

    #[test]
    fn rejects_crlf_injection_in_bearer_token() {
        let client = WinHttpClient::new();
        let err = client
            .post_json(
                "http://127.0.0.1:11434/v1/chat/completions",
                Some("tok-ok\r\nX-Evil: 1"),
                "{}",
                2_000,
            )
            .expect_err("CRLF in bearer token must be rejected");
        assert!(err.to_string().contains("invalid newline or control"));
    }

    #[test]
    fn winhttp_client_posts_json_and_reads_loopback_response() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut req_bytes = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
                let so_far = String::from_utf8_lossy(&req_bytes);
                if let Some(hdr_end) = so_far.find("\r\n\r\n") {
                    let body_len = so_far[..hdr_end]
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if req_bytes.len() >= hdr_end + 4 + body_len {
                        break;
                    }
                }
            }
            let req = String::from_utf8_lossy(&req_bytes).into_owned();
            let resp_body = r#"{"ok":true,"echo":"hello"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
            req
        });

        let client = WinHttpClient::new();
        let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
        let body = client
            .post_json(&url, Some("tok-123"), r#"{"model":"qwen"}"#, 5_000)
            .expect("winhttp POST succeeds");
        assert_eq!(body, r#"{"ok":true,"echo":"hello"}"#);

        let captured = server.join().unwrap();
        assert!(captured.contains("POST /v1/chat/completions"));
        assert!(captured.contains("Authorization: Bearer tok-123"));
        assert!(captured.contains(r#"{"model":"qwen"}"#));
    }

    #[test]
    fn winhttp_client_refuses_to_follow_http_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/leak\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let client = WinHttpClient::new();
        let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
        let err_post = client
            .post_json(&url, Some("secret-tok"), "{}", 3_000)
            .expect_err("POST 302 redirect must not be followed");
        assert!(err_post.to_string().contains("HTTP 302"));

        let err_get = client
            .get_json(&url, 3_000)
            .expect_err("GET 302 redirect must not be followed");
        assert!(err_get.to_string().contains("HTTP 302"));
        let _ = server.join();
    }

    #[test]
    fn winhttp_client_gets_json_and_sends_user_agent() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut req_bytes = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&req_bytes).contains("\r\n\r\n") {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&req_bytes).into_owned();
            let resp_body = r#"{"tag_name":"v0.2.0"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
            req
        });

        let client = WinHttpClient::new();
        let url = format!("http://127.0.0.1:{port}/repos/Naza3/Sling/releases/latest");
        let body = client.get_json(&url, 5_000).expect("winhttp GET succeeds");
        assert_eq!(body, r#"{"tag_name":"v0.2.0"}"#);

        let captured = server.join().unwrap();
        assert!(captured.starts_with("GET /repos/Naza3/Sling/releases/latest "));
        assert!(captured.contains("User-Agent: Sling/"));
        assert!(captured.contains("Accept: application/vnd.github+json"));
    }

    #[test]
    fn winhttp_client_caps_large_error_body_and_rejects_oversized_2xx_response() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // 1. Oversized 404 HTML page (> 2 MiB) must still report HTTP 404 cleanly.
            {
                let (mut stream, _) = listener.accept().expect("accept 404");
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let total = MAX_RESPONSE_BYTES + 8_192;
                let hdr = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(hdr.as_bytes());
                let chunk = vec![b'X'; 65_536];
                let mut sent = 0;
                while sent < total {
                    let n = (total - sent).min(chunk.len());
                    if stream.write_all(&chunk[..n]).is_err() {
                        break;
                    }
                    sent += n;
                }
            }
            // 2. Oversized 200 OK body (> 2 MiB) must trigger the 2 MiB safety cap.
            {
                let (mut stream, _) = listener.accept().expect("accept 200");
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let total = MAX_RESPONSE_BYTES + 16_384;
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(hdr.as_bytes());
                let chunk = vec![b'A'; 65_536];
                let mut sent = 0;
                while sent < total {
                    let n = (total - sent).min(chunk.len());
                    if stream.write_all(&chunk[..n]).is_err() {
                        break;
                    }
                    sent += n;
                }
            }
        });

        let client = WinHttpClient::new();
        let url = format!("http://127.0.0.1:{port}/repos/Naza3/Sling/releases/latest");
        let err_404 = client
            .get_json(&url, 5_000)
            .expect_err("404 must surface exact status even on oversized error page");
        assert!(err_404.to_string().contains("HTTP 404"));

        let err_big = client
            .get_json(&url, 5_000)
            .expect_err("oversized 200 OK response must be rejected");
        assert!(err_big.to_string().contains("2 MiB"));
        let _ = server.join();
    }

    #[test]
    fn winhttp_client_get_json_with_auth_sends_bearer_rejects_crlf_and_blocks_redirects() {
        let client = WinHttpClient::new();
        let crlf_err = client
            .get_json_with_auth(
                "http://127.0.0.1:3425/v1/models",
                Some("good-key\r\nX-Inject: 1"),
                2_000,
            )
            .expect_err("CRLF in bearer token must be rejected");
        assert!(crlf_err.to_string().contains("invalid newline or control"));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // 1. Authenticated GET /v1/models returning JSON.
            let (mut s1, _) = listener.accept().expect("accept auth GET");
            let mut req_bytes = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = s1.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&req_bytes).contains("\r\n\r\n") {
                    break;
                }
            }
            let captured = String::from_utf8_lossy(&req_bytes).into_owned();
            let body = r#"{"data":[{"id":"deepseek-v4.1-flash"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s1.write_all(resp.as_bytes());

            // 2. 302 redirect on authenticated GET must NOT be followed.
            let (mut s2, _) = listener.accept().expect("accept 302 GET");
            let _ = s2.read(&mut buf);
            let redir = "HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/steal-key\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = s2.write_all(redir.as_bytes());
            captured
        });

        let url = format!("http://127.0.0.1:{port}/v1/models");
        let ok_body = client
            .get_json_with_auth(&url, Some("magpie-secret-key"), 5_000)
            .expect("authenticated GET must succeed");
        assert!(ok_body.contains("deepseek-v4.1-flash"));

        let redir_err = client
            .get_json_with_auth(&url, Some("magpie-secret-key"), 5_000)
            .expect_err("GET with auth must never follow 302 redirect");
        assert!(redir_err.to_string().contains("HTTP 302"));

        let captured = server.join().unwrap();
        assert!(captured.starts_with("GET /v1/models "));
        assert!(captured.contains("Authorization: Bearer magpie-secret-key"));
    }
}

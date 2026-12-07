use std::ffi::c_void;
use std::ptr;

use sling_core::{JsonHttpClient, SlingError, SlingResult};

const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

type HInternet = *mut c_void;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        psz_agent_w: *const u16,
        dw_access_type: u32,
        psz_proxy_w: *const u16,
        psz_proxy_bypass_w: *const u16,
        dw_flags: u32,
    ) -> HInternet;

    fn WinHttpSetTimeouts(
        h_internet: HInternet,
        n_resolve_timeout: i32,
        n_connect_timeout: i32,
        n_send_timeout: i32,
        n_receive_timeout: i32,
    ) -> i32;

    fn WinHttpSetOption(
        h_internet: HInternet,
        dw_option: u32,
        lp_buffer: *const c_void,
        dw_buffer_length: u32,
    ) -> i32;

    fn WinHttpConnect(
        h_session: HInternet,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> HInternet;

    fn WinHttpOpenRequest(
        h_connect: HInternet,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> HInternet;

    fn WinHttpSendRequest(
        h_request: HInternet,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *const c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;

    fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;

    fn WinHttpQueryHeaders(
        h_request: HInternet,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;

    fn WinHttpQueryDataAvailable(
        h_request: HInternet,
        lpdw_number_of_bytes_available: *mut u32,
    ) -> i32;

    fn WinHttpReadData(
        h_request: HInternet,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;

    fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
}

struct HInternetGuard(HInternet);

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn is_loopback_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    matches!(lower.as_str(), "localhost" | "127.0.0.1" | "::1")
}

fn parse_http_url(url: &str) -> SlingResult<ParsedUrl> {
    let trimmed = url.trim();
    if trimmed
        .bytes()
        .any(|b| b < 0x20 || b == 0x7F || b.is_ascii_whitespace())
    {
        return Err(SlingError::Platform(
            "URL contains invalid whitespace or control characters".into(),
        ));
    }

    let (https, rest) = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        (true, &trimmed[8..])
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        (false, &trimmed[7..])
    } else {
        return Err(SlingError::Platform(format!(
            "unsupported URL scheme (expected http:// or https://): {trimmed}"
        )));
    };

    // Strip any `#fragment` before splitting authority vs path/query.
    let before_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path) = match before_frag.find(['/', '?']) {
        Some(idx) => {
            let suffix = &before_frag[idx..];
            let normalized_path = if suffix.starts_with('?') {
                format!("/{suffix}")
            } else {
                suffix.to_string()
            };
            (&before_frag[..idx], normalized_path)
        }
        None => (before_frag, "/".to_string()),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(SlingError::Platform(
            "URL authority is empty or contains disallowed userinfo".into(),
        ));
    }

    let default_port = if https { 443 } else { 80 };
    let (host, port) = if let Some(bracket_rest) = authority.strip_prefix('[') {
        let Some(end) = bracket_rest.find(']') else {
            return Err(SlingError::Platform("unclosed IPv6 host bracket".into()));
        };
        let host = bracket_rest[..end].to_string();
        let tail = &bracket_rest[end + 1..];
        let port = if let Some(port_str) = tail.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| SlingError::Platform(format!("invalid port: {port_str}")))?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err(SlingError::Platform(format!(
                "invalid authority suffix: {tail}"
            )));
        };
        (host, port)
    } else if let Some((h, port_str)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return Err(SlingError::Platform(
                "unbracketed IPv6 literal or duplicate port separator".into(),
            ));
        }
        let port = port_str
            .parse::<u16>()
            .map_err(|_| SlingError::Platform(format!("invalid port: {port_str}")))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() || port == 0 {
        return Err(SlingError::Platform("URL host or port is invalid".into()));
    }

    Ok(ParsedUrl {
        https,
        host,
        port,
        path,
    })
}

fn validate_bearer_token(raw: Option<&str>) -> SlingResult<Option<&str>> {
    let Some(token) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if token.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(SlingError::Platform(
            "API Key 包含非法换行或控制字符，已拒绝发送".into(),
        ));
    }
    Ok(Some(token))
}

fn to_wide(s: &str) -> Vec<u16> {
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
}

impl JsonHttpClient for WinHttpClient {
    fn post_json(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        body_json: &str,
        timeout_ms: u32,
    ) -> SlingResult<String> {
        let parsed = parse_http_url(url)?;
        let token = validate_bearer_token(bearer_token)?;
        let agent = to_wide("Sling/2.0 (Windows)");

        // Never route loopback requests (`127.0.0.1` / `localhost` / `::1`) through system proxies
        // (avoids Clash/v2ray/PAC hijacking and WPAD auto-discovery stalls for local Ollama/LM Studio).
        let primary_access = if is_loopback_host(&parsed.host) {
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
        let session = HInternetGuard(h_session);

        let timeout_i32 = timeout_ms.clamp(1_000, 120_000) as i32;
        // SAFETY: `session.0` is a valid open WinHTTP session handle.
        unsafe {
            WinHttpSetTimeouts(session.0, 5_000, 10_000, timeout_i32, timeout_i32);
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

        let verb_w = to_wide("POST");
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

        // Disable automatic HTTP redirect following so a local endpoint can never redirect
        // requests or Authorization headers to an external host (preserves `local_only` lock).
        let no_redirect: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        // SAFETY: `request.0` is valid and `no_redirect` is a valid `u32` option buffer.
        unsafe {
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&no_redirect as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }

        let mut headers =
            String::from("Content-Type: application/json\r\nAccept: application/json");
        if let Some(tok) = token {
            headers.push_str("\r\nAuthorization: Bearer ");
            headers.push_str(tok);
        }
        let headers_w: Vec<u16> = headers.encode_utf16().collect();
        let body_bytes = body_json.as_bytes();
        let body_len = u32::try_from(body_bytes.len())
            .map_err(|_| SlingError::Platform("HTTP request body too large".into()))?;

        // SAFETY: `request.0` is valid; `headers_w` and `body_bytes` stay valid throughout the call.
        let sent = unsafe {
            WinHttpSendRequest(
                request.0,
                headers_w.as_ptr(),
                headers_w.len() as u32,
                body_bytes.as_ptr().cast(),
                body_len,
                body_len,
                0,
            )
        };
        if sent == 0 {
            return Err(SlingError::Platform(format!(
                "无法连接到 AI 服务 ({}:{})",
                parsed.host, parsed.port
            )));
        }

        // SAFETY: `request.0` is valid after a successful `WinHttpSendRequest`.
        if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return Err(SlingError::Platform("AI 服务无响应或连接被重置".into()));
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

        let mut response_bytes = Vec::new();
        loop {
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
            let to_read = (avail as usize).min(65_536);
            if response_bytes.len().saturating_add(to_read) > MAX_RESPONSE_BYTES {
                return Err(SlingError::Platform("AI 响应体超过 2MB 安全上限".into()));
            }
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
        if got_status != 0 && !(200..300).contains(&status_code) {
            let snippet: String = body_text.chars().take(200).collect();
            return Err(SlingError::Platform(format!(
                "AI 服务返回 HTTP {status_code}: {snippet}"
            )));
        }
        Ok(body_text)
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
        assert!(err.to_string().contains("非法"));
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
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let resp = "HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/leak\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
        });

        let client = WinHttpClient::new();
        let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
        let err = client
            .post_json(&url, Some("secret-tok"), "{}", 3_000)
            .expect_err("302 redirect must not be followed and must surface HTTP 302 error");
        assert!(err.to_string().contains("302"));
        let _ = server.join();
    }
}

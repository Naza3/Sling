use std::ptr;

use sling_core::{
    SlingError, SlingResult, TransferProgressTracker, UpdateProxyMode, UpdateTransferError,
    UpdateTransferStage,
};

use super::download_io::{query_content_length, query_location_header, read_response_body};
use super::proxy::{
    classify_winhttp_error, last_win32_error, open_winhttp_session, resolve_env_proxy,
    resolve_hop_route,
};
use super::url::{is_loopback_host, parse_http_url};
use super::{
    HInternetGuard, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpConnect, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, to_wide,
};

const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_DISABLE_COOKIES: u32 = 0x0000_0001;
const WINHTTP_DISABLE_AUTHENTICATION: u32 = 0x0000_0002;
const MAX_REDIRECT_HOPS: usize = 3;

/// Layered WinHTTP per-phase timeouts (keeps dead proxies bounded without aborting slow healthy links).
#[derive(Clone, Copy, Debug)]
pub struct DownloadTimeouts {
    pub resolve_ms: i32,
    pub connect_ms: i32,
    pub send_ms: i32,
    pub receive_ms: i32,
}

impl DownloadTimeouts {
    pub fn from_budget_ms(timeout_ms: u32) -> Self {
        let clamped = timeout_ms.clamp(1_000, 180_000) as i32;
        Self {
            resolve_ms: clamped.min(5_000),
            connect_ms: clamped.min(10_000),
            send_ms: clamped.min(15_000),
            receive_ms: clamped,
        }
    }
}

/// Configuration for a streaming redirect-allowlisted WinHTTP download.
pub struct StreamDownloadOptions<'a> {
    pub max_bytes: usize,
    pub timeouts: DownloadTimeouts,
    pub proxy_mode: UpdateProxyMode,
    pub tracker: Option<&'a TransferProgressTracker>,
    pub track_payload_progress: bool,
}

/// Downloads raw bytes via WinHTTP `GET`, following at most 3 redirects ONLY when every redirect
/// destination passes `is_allowed_redirect`. Never sends cookies/credentials and enforces `max_bytes`.
pub fn download_bytes_with_redirect_allowlist<F>(
    initial_url: &str,
    max_bytes: usize,
    timeout_ms: u32,
    is_allowed_redirect: F,
) -> SlingResult<Vec<u8>>
where
    F: FnMut(&str) -> bool,
{
    let opts = StreamDownloadOptions {
        max_bytes,
        timeouts: DownloadTimeouts::from_budget_ms(timeout_ms),
        proxy_mode: UpdateProxyMode::Auto,
        tracker: None,
        track_payload_progress: false,
    };
    download_bytes_streaming(initial_url, &opts, is_allowed_redirect)
        .map_err(|err| SlingError::Platform(format!("{err:?}")))
}

/// Streaming, cancellable, route-aware WinHTTP downloader with strict redirect allowlisting,
/// `Content-Length` pre-check, layered timeouts, and typed [`UpdateTransferError`] diagnostics.
pub fn download_bytes_streaming<F>(
    initial_url: &str,
    opts: &StreamDownloadOptions<'_>,
    is_allowed_redirect: F,
) -> Result<Vec<u8>, UpdateTransferError>
where
    F: FnMut(&str) -> bool,
{
    let mut cached_env_proxy = None;
    download_bytes_streaming_with_cache(
        initial_url,
        opts,
        &mut cached_env_proxy,
        is_allowed_redirect,
    )
}

/// Like [`download_bytes_streaming`], reusing any working `HTTPS_PROXY`/`HTTP_PROXY` fallback
/// discovered during an earlier request (e.g. `SHA256SUMS.txt` -> release ZIP) so the second
/// download avoids paying the primary timeout twice.
pub fn download_bytes_streaming_with_cache<F>(
    initial_url: &str,
    opts: &StreamDownloadOptions<'_>,
    active_env_proxy: &mut Option<String>,
    mut is_allowed_redirect: F,
) -> Result<Vec<u8>, UpdateTransferError>
where
    F: FnMut(&str) -> bool,
{
    let mut current_url = initial_url.to_string();

    for hop in 0..=MAX_REDIRECT_HOPS {
        if opts
            .tracker
            .is_some_and(TransferProgressTracker::is_cancelled)
        {
            return Err(UpdateTransferError::Cancelled);
        }

        let outcome = match download_single_hop(&current_url, opts, active_env_proxy.as_deref()) {
            Ok(ok) => ok,
            Err(HopError::Fatal(err)) => return Err(err),
            Err(HopError::Transport(primary_err)) => {
                if opts.proxy_mode == UpdateProxyMode::Direct
                    || active_env_proxy.is_some()
                    || opts
                        .tracker
                        .is_some_and(TransferProgressTracker::is_cancelled)
                {
                    return Err(primary_err);
                }
                let parsed = parse_http_url(&current_url)
                    .map_err(|e| UpdateTransferError::InvalidPayload(e.to_string()))?;
                let Some(env_proxy) = (!is_loopback_host(&parsed.host))
                    .then(|| resolve_env_proxy(parsed.https))
                    .flatten()
                else {
                    return Err(primary_err);
                };
                // Avoid retrying an env proxy identical to the system proxy that just failed.
                if primary_err
                    .route()
                    .and_then(|r| r.endpoint.as_deref())
                    .is_some_and(|ep| ep.eq_ignore_ascii_case(&env_proxy))
                {
                    return Err(primary_err);
                }
                if opts.track_payload_progress
                    && let Some(tracker) = opts.tracker
                {
                    tracker.set_stage(UpdateTransferStage::Connecting);
                }
                match download_single_hop(&current_url, opts, Some(&env_proxy)) {
                    Ok(ok) => {
                        *active_env_proxy = Some(env_proxy);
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
                    return Err(UpdateTransferError::InvalidPayload(
                        "download exceeded maximum redirect hops".into(),
                    ));
                }
                if !is_allowed_redirect(&location) {
                    return Err(UpdateTransferError::InvalidPayload(
                        "download redirect target rejected by allowlist".into(),
                    ));
                }
                current_url = location;
            }
        }
    }

    Err(UpdateTransferError::InvalidPayload(
        "download exceeded maximum redirect hops".into(),
    ))
}

enum HopOutcome {
    Body(Vec<u8>),
    Redirect(String),
}

pub(super) enum HopError {
    Transport(UpdateTransferError),
    Fatal(UpdateTransferError),
}

fn download_single_hop(
    url: &str,
    opts: &StreamDownloadOptions<'_>,
    explicit_proxy: Option<&str>,
) -> Result<HopOutcome, HopError> {
    if opts
        .tracker
        .is_some_and(TransferProgressTracker::is_cancelled)
    {
        return Err(HopError::Fatal(UpdateTransferError::Cancelled));
    }

    let parsed = parse_http_url(url)
        .map_err(|e| HopError::Fatal(UpdateTransferError::InvalidPayload(e.to_string())))?;
    let loopback = is_loopback_host(&parsed.host);
    let route = resolve_hop_route(
        parsed.https,
        &parsed.host,
        loopback,
        opts.proxy_mode,
        explicit_proxy,
    );
    if let Some(tracker) = opts.tracker {
        tracker.set_route(route.clone());
    }

    let session = open_winhttp_session(loopback, opts.proxy_mode, explicit_proxy).map_err(|e| {
        HopError::Fatal(UpdateTransferError::Other {
            detail: e.to_string(),
            route: route.clone(),
        })
    })?;

    // SAFETY: `session.0` is a valid open WinHTTP session handle.
    unsafe {
        WinHttpSetTimeouts(
            session.0,
            opts.timeouts.resolve_ms,
            opts.timeouts.connect_ms,
            opts.timeouts.send_ms,
            opts.timeouts.receive_ms,
        );
    }

    let host_w = to_wide(&parsed.host);
    // SAFETY: `session.0` is valid and `host_w` is NUL-terminated UTF-16.
    let h_connect = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
    if h_connect.is_null() {
        let code = last_win32_error();
        return Err(HopError::Transport(classify_winhttp_error(
            code,
            format!("WinHttpConnect failed for {}:{}", parsed.host, parsed.port),
            route,
            0,
            None,
            0,
        )));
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
        return Err(HopError::Fatal(UpdateTransferError::Other {
            detail: "WinHttpOpenRequest failed".into(),
            route,
        }));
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
        return Err(HopError::Fatal(UpdateTransferError::Other {
            detail: "WinHttpSetOption security policy failed".into(),
            route,
        }));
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
        let code = last_win32_error();
        if opts
            .tracker
            .is_some_and(TransferProgressTracker::is_cancelled)
        {
            return Err(HopError::Fatal(UpdateTransferError::Cancelled));
        }
        return Err(HopError::Transport(classify_winhttp_error(
            code,
            format!("failed to connect to {}:{}", parsed.host, parsed.port),
            route,
            0,
            None,
            0,
        )));
    }

    if opts
        .tracker
        .is_some_and(TransferProgressTracker::is_cancelled)
    {
        return Err(HopError::Fatal(UpdateTransferError::Cancelled));
    }

    // SAFETY: `request.0` is valid after a successful `WinHttpSendRequest`.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        let code = last_win32_error();
        if opts
            .tracker
            .is_some_and(TransferProgressTracker::is_cancelled)
        {
            return Err(HopError::Fatal(UpdateTransferError::Cancelled));
        }
        return Err(HopError::Transport(classify_winhttp_error(
            code,
            "remote host did not respond or reset connection".into(),
            route,
            0,
            None,
            0,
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
        return Err(HopError::Fatal(UpdateTransferError::Other {
            detail: "WinHttpQueryHeaders status query failed".into(),
            route,
        }));
    }

    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let loc = query_location_header(request.0)
            .map_err(|e| HopError::Fatal(UpdateTransferError::InvalidPayload(e.to_string())))?;
        return Ok(HopOutcome::Redirect(loc));
    }
    if status_code == 407 {
        return Err(HopError::Fatal(UpdateTransferError::ProxyAuthRequired {
            route,
        }));
    }
    if status_code != 200 {
        return Err(HopError::Fatal(UpdateTransferError::HttpStatus {
            code: status_code as u16,
            route,
        }));
    }

    let content_length = query_content_length(request.0);
    if let Some(declared) = content_length
        && declared > opts.max_bytes as u64
    {
        return Err(HopError::Fatal(UpdateTransferError::InvalidPayload(
            format!(
                "declared Content-Length exceeded {} byte limit",
                opts.max_bytes
            ),
        )));
    }
    if opts.track_payload_progress
        && let Some(tracker) = opts.tracker
    {
        tracker.begin_downloading(content_length);
    }

    read_response_body(request.0, opts, content_length, route).map(HopOutcome::Body)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::time::Duration;

    use sling_core::NetworkRouteInfo;

    use super::super::proxy::normalize_winhttp_proxy_spec;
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
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {target_c}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\nSLING-BINARY-PAYLOAD"
                    .into(),
                "HTTP/1.1 302 Found\r\nLocation: https://evil.example/dropper.zip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .into(),
                "HTTP/1.1 302 Found\r\nLocation: /relative\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .into(),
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
                "HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n0123456789ABCDEF"
                    .into(),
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
                .contains("404")
        );

        let _ = server.join();
    }

    #[test]
    fn streaming_download_tracks_content_length_handles_stall_timeout_and_cancellation() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let tracker = Arc::new(TransferProgressTracker::new(Some(
            NetworkRouteInfo::direct(),
        )));
        let cancel_tracker = Arc::clone(&tracker);
        let (stop_stall_tx, stop_stall_rx) = std::sync::mpsc::channel::<()>();

        let server = std::thread::spawn(move || {
            // 1. Healthy streamed payload with Content-Length.
            {
                let (mut s, _) = listener.accept().expect("accept healthy");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789",
                );
            }
            // 2. Stalled mid-body transfer (socket stays open past receive_ms -> Stalled).
            {
                let (mut s, _) = listener.accept().expect("accept stalled");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nABCD",
                );
                let _ = s.flush();
                let _ = stop_stall_rx.recv_timeout(Duration::from_secs(5));
            }
            // 3. Premature EOF mid-body -> ConnectionReset (never silently returns truncated bytes).
            {
                let (mut s, _) = listener.accept().expect("accept truncated");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nABCD",
                );
            }
            // 4. Cancellation triggered mid-download.
            {
                let (mut s, _) = listener.accept().expect("accept cancel");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\nConnection: close\r\n\r\nHELLO",
                );
                let _ = s.flush();
                cancel_tracker.cancel();
                std::thread::sleep(Duration::from_millis(200));
                let _ = s.write_all(b"WORLD");
            }
        });

        let url = format!("http://127.0.0.1:{port}/file.zip");

        // 1. Healthy streaming populates total_bytes & downloaded_bytes.
        let ok_tracker = TransferProgressTracker::new(Some(NetworkRouteInfo::direct()));
        let ok_opts = StreamDownloadOptions {
            max_bytes: 1024,
            timeouts: DownloadTimeouts::from_budget_ms(5_000),
            proxy_mode: UpdateProxyMode::Direct,
            tracker: Some(&ok_tracker),
            track_payload_progress: true,
        };
        let bytes = download_bytes_streaming(&url, &ok_opts, |_| false).unwrap();
        assert_eq!(bytes, b"0123456789");
        let snap = ok_tracker.snapshot();
        assert_eq!(snap.stage, UpdateTransferStage::Downloading);
        assert_eq!(snap.total_bytes, Some(10));
        assert_eq!(snap.downloaded_bytes, 10);

        // 2. Mid-body stall returns `UpdateTransferError::Stalled`.
        let stall_opts = StreamDownloadOptions {
            max_bytes: 1024,
            timeouts: DownloadTimeouts {
                resolve_ms: 1_000,
                connect_ms: 1_000,
                send_ms: 1_000,
                receive_ms: 1_000,
            },
            proxy_mode: UpdateProxyMode::Direct,
            tracker: None,
            track_payload_progress: false,
        };
        let stall_err = download_bytes_streaming(&url, &stall_opts, |_| false).unwrap_err();
        let _ = stop_stall_tx.send(());
        assert!(
            matches!(
                stall_err,
                UpdateTransferError::Stalled {
                    downloaded_bytes: 4,
                    total_bytes: Some(100),
                    ..
                }
            ),
            "expected Stalled with partial bytes, got {stall_err:?}"
        );

        // 3. Premature EOF mid-body returns `UpdateTransferError::ConnectionReset`.
        let trunc_err = download_bytes_streaming(&url, &stall_opts, |_| false).unwrap_err();
        assert!(
            matches!(trunc_err, UpdateTransferError::ConnectionReset { .. }),
            "expected ConnectionReset on truncated body, got {trunc_err:?}"
        );

        // 4. Cancellation returns `UpdateTransferError::Cancelled`.
        let cancel_opts = StreamDownloadOptions {
            max_bytes: 1024,
            timeouts: DownloadTimeouts {
                resolve_ms: 1_000,
                connect_ms: 1_000,
                send_ms: 1_000,
                receive_ms: 2_000,
            },
            proxy_mode: UpdateProxyMode::Direct,
            tracker: Some(&tracker),
            track_payload_progress: true,
        };
        let cancel_err = download_bytes_streaming(&url, &cancel_opts, |_| false).unwrap_err();
        assert_eq!(cancel_err, UpdateTransferError::Cancelled);

        let _ = server.join();
    }
}

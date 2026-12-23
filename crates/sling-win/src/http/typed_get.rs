use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use sling_core::{NetworkRouteInfo, UpdateProxyMode, UpdateTransferError};

use super::proxy::{
    classify_winhttp_error, last_win32_error, open_winhttp_session, resolve_env_proxy,
    resolve_hop_route,
};
use super::url::{ParsedUrl, is_loopback_host, parse_http_url};
use super::{
    HInternetGuard, MAX_RESPONSE_BYTES, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpConnect, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, to_wide,
};

/// Executes a typed, cancellable, route-aware WinHTTP `GET` (no redirects, no cookies/auth)
/// returning the response body and active [`NetworkRouteInfo`].
pub(super) fn get_json_typed(
    url: &str,
    timeout_ms: u32,
    proxy_mode: UpdateProxyMode,
    cancel: Option<&AtomicBool>,
) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(UpdateTransferError::Cancelled);
    }
    let parsed =
        parse_http_url(url).map_err(|e| UpdateTransferError::InvalidPayload(e.to_string()))?;
    let loopback = is_loopback_host(&parsed.host);
    match send_get_once(&parsed, timeout_ms, proxy_mode, None, cancel) {
        Ok(ok) => Ok(ok),
        Err(primary_err) if !loopback && proxy_mode == UpdateProxyMode::Auto => {
            if matches!(
                primary_err,
                UpdateTransferError::Cancelled
                    | UpdateTransferError::HttpStatus { .. }
                    | UpdateTransferError::ProxyAuthRequired { .. }
                    | UpdateTransferError::InvalidPayload(_)
            ) || cancel.is_some_and(|c| c.load(Ordering::Acquire))
            {
                return Err(primary_err);
            }
            let Some(env_proxy) = resolve_env_proxy(parsed.https) else {
                return Err(primary_err);
            };
            if primary_err
                .route()
                .and_then(|r| r.endpoint.as_deref())
                .is_some_and(|ep| ep.eq_ignore_ascii_case(&env_proxy))
            {
                return Err(primary_err);
            }
            send_get_once(&parsed, timeout_ms, proxy_mode, Some(&env_proxy), cancel)
        }
        Err(err) => Err(err),
    }
}

fn send_get_once(
    parsed: &ParsedUrl,
    timeout_ms: u32,
    proxy_mode: UpdateProxyMode,
    explicit_proxy: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<(String, NetworkRouteInfo), UpdateTransferError> {
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(UpdateTransferError::Cancelled);
    }
    let loopback = is_loopback_host(&parsed.host);
    let route = resolve_hop_route(
        parsed.https,
        &parsed.host,
        loopback,
        proxy_mode,
        explicit_proxy,
    );
    let session = open_winhttp_session(loopback, proxy_mode, explicit_proxy).map_err(|e| {
        UpdateTransferError::Other {
            detail: e.to_string(),
            route: route.clone(),
        }
    })?;

    let timeout_i32 = timeout_ms.clamp(1_000, 180_000) as i32;
    // SAFETY: `session.0` is a valid open WinHTTP session handle.
    unsafe {
        WinHttpSetTimeouts(
            session.0,
            timeout_i32.min(5_000),
            timeout_i32.min(8_000),
            timeout_i32,
            timeout_i32,
        );
    }

    let host_w = to_wide(&parsed.host);
    // SAFETY: `session.0` is valid and `host_w` is NUL-terminated UTF-16.
    let h_connect = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
    if h_connect.is_null() {
        let code = last_win32_error();
        return Err(classify_winhttp_error(
            code,
            format!("WinHttpConnect failed for {}:{}", parsed.host, parsed.port),
            route,
            0,
            None,
            0,
        ));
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
        return Err(UpdateTransferError::Other {
            detail: "WinHttpOpenRequest failed".into(),
            route,
        });
    }
    let request = HInternetGuard(h_req);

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
        return Err(UpdateTransferError::Other {
            detail: "WinHttpSetOption security policy failed".into(),
            route,
        });
    }

    let headers_w: Vec<u16> = "Accept: application/vnd.github+json, application/json, */*;q=0.8"
        .encode_utf16()
        .collect();
    // SAFETY: `request.0` is valid and `headers_w` stays valid through the synchronous call.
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
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(UpdateTransferError::Cancelled);
        }
        return Err(classify_winhttp_error(
            code,
            format!("failed to connect to {}:{}", parsed.host, parsed.port),
            route,
            0,
            None,
            0,
        ));
    }

    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(UpdateTransferError::Cancelled);
    }

    // SAFETY: `request.0` is valid after a successful `WinHttpSendRequest`.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        let code = last_win32_error();
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(UpdateTransferError::Cancelled);
        }
        return Err(classify_winhttp_error(
            code,
            "remote host did not respond or reset connection".into(),
            route,
            0,
            None,
            0,
        ));
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status_code` is a writable `u32` matching `WINHTTP_QUERY_FLAG_NUMBER`.
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(UpdateTransferError::Other {
            detail: "WinHttpQueryHeaders status query failed".into(),
            route,
        });
    }
    if status_code == 407 {
        return Err(UpdateTransferError::ProxyAuthRequired { route });
    }
    if !(200..300).contains(&status_code) {
        return Err(UpdateTransferError::HttpStatus {
            code: status_code as u16,
            route,
        });
    }

    let mut response_bytes = Vec::new();
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(UpdateTransferError::Cancelled);
        }
        let mut avail: u32 = 0;
        // SAFETY: `request.0` is valid and `avail` is a writable `u32`.
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            let code = last_win32_error();
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                return Err(UpdateTransferError::Cancelled);
            }
            return Err(classify_winhttp_error(
                code,
                "WinHttpQueryDataAvailable failed".into(),
                route,
                0,
                None,
                0,
            ));
        }
        if avail == 0 {
            break;
        }
        let chunk = (avail as usize).min(65_536);
        if response_bytes.len().saturating_add(chunk) > MAX_RESPONSE_BYTES {
            return Err(UpdateTransferError::InvalidPayload(
                "HTTP response body exceeded 2 MiB limit".into(),
            ));
        }
        let old_len = response_bytes.len();
        response_bytes.resize(old_len + chunk, 0);
        let mut read_count: u32 = 0;
        // SAFETY: `response_bytes[old_len..]` has `chunk` writable bytes for `WinHttpReadData`.
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                response_bytes[old_len..].as_mut_ptr().cast(),
                chunk as u32,
                &mut read_count,
            )
        };
        if ok == 0 {
            let code = last_win32_error();
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                return Err(UpdateTransferError::Cancelled);
            }
            return Err(classify_winhttp_error(
                code,
                "WinHttpReadData failed".into(),
                route,
                0,
                None,
                0,
            ));
        }
        response_bytes.truncate(old_len + read_count as usize);
        if read_count == 0 {
            break;
        }
    }

    Ok((String::from_utf8_lossy(&response_bytes).into_owned(), route))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;

    use super::*;

    #[test]
    fn typed_get_handles_407_proxy_auth_404_cancellation_and_200() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for resp in [
                "HTTP/1.1 200 OK\r\nContent-Length: 21\r\nConnection: close\r\n\r\n{\"tag_name\":\"v0.4.0\"}",
                "HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ] {
                let (mut s, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let url = format!("http://127.0.0.1:{port}/releases/latest");
        let cancelled = AtomicBool::new(true);
        assert_eq!(
            get_json_typed(&url, 3_000, UpdateProxyMode::Direct, Some(&cancelled)).unwrap_err(),
            UpdateTransferError::Cancelled
        );

        let (body, route) = get_json_typed(&url, 3_000, UpdateProxyMode::Direct, None).unwrap();
        assert_eq!(body, r#"{"tag_name":"v0.4.0"}"#);
        assert_eq!(route.active_host.as_deref(), Some("127.0.0.1"));

        let err_407 = get_json_typed(&url, 3_000, UpdateProxyMode::Direct, None).unwrap_err();
        assert!(matches!(
            err_407,
            UpdateTransferError::ProxyAuthRequired { .. }
        ));

        let err_404 = get_json_typed(&url, 3_000, UpdateProxyMode::Direct, None).unwrap_err();
        assert!(matches!(
            err_404,
            UpdateTransferError::HttpStatus { code: 404, .. }
        ));

        let _ = server.join();
    }
}

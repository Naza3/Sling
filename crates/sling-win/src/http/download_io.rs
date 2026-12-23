use std::ptr;
use std::time::Instant;

use sling_core::{
    NetworkRouteInfo, SlingError, SlingResult, TransferProgressTracker, UpdateTransferError,
};

use super::download::{HopError, StreamDownloadOptions};
use super::proxy::{classify_winhttp_error, last_win32_error};
use super::{WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData};

const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
const WINHTTP_QUERY_LOCATION: u32 = 33;
const MAX_LOCATION_HEADER_BYTES: u32 = 8_192;
const MAX_CONTENT_LENGTH_HEADER_BYTES: u32 = 128;

pub(super) fn read_response_body(
    request: super::HInternet,
    opts: &StreamDownloadOptions<'_>,
    content_length: Option<u64>,
    route: NetworkRouteInfo,
) -> Result<Vec<u8>, HopError> {
    let initial_cap = content_length
        .and_then(|n| usize::try_from(n).ok())
        .map_or(0, |n| n.min(opts.max_bytes).min(4 * 1024 * 1024));
    let mut out = Vec::with_capacity(initial_cap);
    let mut last_chunk_at = Instant::now();

    loop {
        if opts
            .tracker
            .is_some_and(TransferProgressTracker::is_cancelled)
        {
            return Err(HopError::Fatal(UpdateTransferError::Cancelled));
        }
        let mut avail: u32 = 0;
        // SAFETY: `request` is valid and `avail` is a writable `u32`.
        if unsafe { WinHttpQueryDataAvailable(request, &mut avail) } == 0 {
            let code = last_win32_error();
            if opts
                .tracker
                .is_some_and(TransferProgressTracker::is_cancelled)
            {
                return Err(HopError::Fatal(UpdateTransferError::Cancelled));
            }
            return Err(HopError::Transport(classify_winhttp_error(
                code,
                "WinHttpQueryDataAvailable failed".into(),
                route,
                out.len() as u64,
                content_length,
                last_chunk_at.elapsed().as_secs(),
            )));
        }
        if avail == 0 {
            break;
        }
        let chunk = (avail as usize).min(65_536);
        if out.len().saturating_add(chunk) > opts.max_bytes {
            return Err(HopError::Fatal(UpdateTransferError::InvalidPayload(
                format!("downloaded payload exceeded {} byte limit", opts.max_bytes),
            )));
        }
        let old_len = out.len();
        out.resize(old_len + chunk, 0);
        let mut read_count: u32 = 0;
        // SAFETY: `out[old_len..]` has `chunk` writable bytes for `WinHttpReadData`.
        let ok = unsafe {
            WinHttpReadData(
                request,
                out[old_len..].as_mut_ptr().cast(),
                chunk as u32,
                &mut read_count,
            )
        };
        if ok == 0 {
            let code = last_win32_error();
            if opts
                .tracker
                .is_some_and(TransferProgressTracker::is_cancelled)
            {
                return Err(HopError::Fatal(UpdateTransferError::Cancelled));
            }
            return Err(HopError::Transport(classify_winhttp_error(
                code,
                "WinHttpReadData failed".into(),
                route,
                old_len as u64,
                content_length,
                last_chunk_at.elapsed().as_secs(),
            )));
        }
        out.truncate(old_len + read_count as usize);
        if read_count == 0 {
            break;
        }
        last_chunk_at = Instant::now();
        if opts.track_payload_progress
            && let Some(tracker) = opts.tracker
        {
            tracker.record_chunk(u64::from(read_count));
        }
    }

    if let Some(expected) = content_length
        && (out.len() as u64) < expected
    {
        return Err(HopError::Transport(UpdateTransferError::ConnectionReset {
            route,
        }));
    }

    Ok(out)
}

pub(super) fn query_content_length(request: super::HInternet) -> Option<u64> {
    let mut byte_len: u32 = 0;
    // SAFETY: probing header size with null buffer is documented WinHTTP usage.
    let _ = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH,
            ptr::null(),
            ptr::null_mut(),
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    if byte_len == 0 || byte_len > MAX_CONTENT_LENGTH_HEADER_BYTES {
        return None;
    }
    let mut wide = vec![0u16; (byte_len as usize).div_ceil(2) + 1];
    let mut buf_bytes = (wide.len() * 2) as u32;
    // SAFETY: `wide` is writable for `buf_bytes` bytes.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH,
            ptr::null(),
            wide.as_mut_ptr().cast(),
            &mut buf_bytes,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    let units = (buf_bytes as usize) / 2;
    let slice = &wide[..units.min(wide.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16(&slice[..end])
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
}

pub(super) fn query_location_header(request: super::HInternet) -> SlingResult<String> {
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

use sling_core::{SlingError, SlingResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    matches!(lower.as_str(), "localhost" | "127.0.0.1" | "::1")
}

pub(super) fn parse_http_url(url: &str) -> SlingResult<ParsedUrl> {
    let trimmed = url.trim();
    if trimmed
        .bytes()
        .any(|b| b < 0x20 || b == 0x7F || b.is_ascii_whitespace())
    {
        return Err(SlingError::Platform(
            "URL contains invalid whitespace or control characters".into(),
        ));
    }

    let (https, rest) = if trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        (true, &trimmed[8..])
    } else if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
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

pub(super) fn validate_bearer_token(raw: Option<&str>) -> SlingResult<Option<&str>> {
    let Some(token) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if token.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(SlingError::Platform(
            "Bearer token contains invalid newline or control characters".into(),
        ));
    }
    Ok(Some(token))
}

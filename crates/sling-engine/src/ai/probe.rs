use std::time::Instant;

use serde::Deserialize;
use sling_core::{JsonHttpClient, SlingError, SlingResult};

const PROBE_TIMEOUT_MS: u32 = 8_000;

/// Metadata for a model discovered via an OpenAI-compatible `GET /models` probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub id: String,
    pub display_name: Option<String>,
    pub supports_reasoning: bool,
    pub reasoning_levels: Vec<String>,
}

impl DiscoveredModel {
    pub fn preferred_fast_effort(&self) -> Option<&'static str> {
        if !self.supports_reasoning {
            return None;
        }
        if self
            .reasoning_levels
            .iter()
            .any(|l| l.eq_ignore_ascii_case("none"))
        {
            return Some("none");
        }
        if self
            .reasoning_levels
            .iter()
            .any(|l| l.eq_ignore_ascii_case("low"))
        {
            return Some("low");
        }
        None
    }
}

/// Result of probing an AI gateway URL (`GET {base_url}/models`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiProbeResult {
    pub endpoint: String,
    pub latency_ms: u64,
    pub models: Vec<DiscoveredModel>,
}

/// Strictly validates that `url` points exclusively to a local loopback host
/// (`localhost`, `127.0.0.1`, `[::1]`) with a valid optional port and zero userinfo/control chars.
pub fn is_loopback_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed
        .bytes()
        .any(|b| b < 0x20 || b == 0x7F || b.is_ascii_whitespace())
    {
        return false;
    }
    let rest = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        &trimmed[8..]
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        &trimmed[7..]
    } else {
        return false;
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }

    if let Some(bracket_rest) = authority.strip_prefix('[') {
        let Some((host, tail)) = bracket_rest.split_once(']') else {
            return false;
        };
        if !host.eq_ignore_ascii_case("::1") {
            return false;
        }
        return valid_optional_port(tail);
    }

    let (host, tail) = match authority.split_once(':') {
        Some((h, port_rest)) => (h, Some(port_rest)),
        None => (authority, None),
    };
    let lower = host.to_ascii_lowercase();
    if !matches!(lower.as_str(), "localhost" | "127.0.0.1") {
        return false;
    }
    match tail {
        None => true,
        Some(port_str) => port_str.parse::<u16>().is_ok_and(|p| p > 0),
    }
}

fn valid_optional_port(tail: &str) -> bool {
    if tail.is_empty() {
        return true;
    }
    tail.strip_prefix(':')
        .and_then(|p| p.parse::<u16>().ok())
        .is_some_and(|p| p > 0)
}

/// Normalizes a user-provided OpenAI-compatible Base URL to its `/models` probe endpoint.
pub fn build_models_endpoint(base_url: &str) -> SlingResult<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(SlingError::Platform("AI Base URL is empty".into()));
    }
    if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        return Ok(format!("{prefix}/models"));
    }
    if trimmed.ends_with("/models") {
        return Ok(trimmed.to_string());
    }
    Ok(format!("{trimmed}/models"))
}

/// Probes an OpenAI-compatible AI endpoint via `GET {base_url}/models`, honoring `local_only`.
pub fn probe_endpoint(
    base_url: &str,
    local_only: bool,
    api_key: Option<&str>,
    http: &dyn JsonHttpClient,
) -> SlingResult<AiProbeResult> {
    probe_endpoint_with_timeout(base_url, local_only, api_key, http, PROBE_TIMEOUT_MS)
}

pub(crate) fn probe_endpoint_with_timeout(
    base_url: &str,
    local_only: bool,
    api_key: Option<&str>,
    http: &dyn JsonHttpClient,
    timeout_ms: u32,
) -> SlingResult<AiProbeResult> {
    let endpoint = build_models_endpoint(base_url)?;
    if local_only && !is_loopback_url(&endpoint) {
        return Err(SlingError::Platform(
            "Local-only LLM lock blocked non-loopback endpoint".into(),
        ));
    }

    let started = Instant::now();
    let raw = http.get_json_with_auth(&endpoint, api_key, timeout_ms)?;
    let latency_ms = started.elapsed().as_millis() as u64;
    let models = parse_models_json(&raw)?;
    Ok(AiProbeResult {
        endpoint,
        latency_ms,
        models,
    })
}

#[derive(Debug, Deserialize)]
struct ModelsEnvelope {
    #[serde(default)]
    data: Vec<RawModelEntry>,
    #[serde(default)]
    models: Vec<RawModelEntry>,
}

#[derive(Debug, Deserialize)]
struct RawModelEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    reasoning: Option<bool>,
    #[serde(default)]
    reasoning_levels: Vec<String>,
    #[serde(default)]
    supported_parameters: Vec<String>,
}

pub fn parse_models_json(raw: &str) -> SlingResult<Vec<DiscoveredModel>> {
    let entries = if let Ok(env) = serde_json::from_str::<ModelsEnvelope>(raw) {
        if !env.data.is_empty() {
            env.data
        } else {
            env.models
        }
    } else if let Ok(list) = serde_json::from_str::<Vec<RawModelEntry>>(raw) {
        list
    } else {
        return Err(SlingError::Platform(
            "Endpoint responded, but /models JSON format was unrecognized".into(),
        ));
    };

    let mut out = Vec::new();
    for entry in entries {
        let id = if !entry.id.trim().is_empty() {
            entry.id.trim().to_string()
        } else if !entry.name.trim().is_empty() {
            entry.name.trim().to_string()
        } else {
            continue;
        };
        if out
            .iter()
            .any(|m: &DiscoveredModel| m.id.eq_ignore_ascii_case(&id))
        {
            continue;
        }
        let supports_reasoning = entry.reasoning.unwrap_or(false)
            || !entry.reasoning_levels.is_empty()
            || entry
                .supported_parameters
                .iter()
                .any(|p| p.eq_ignore_ascii_case("reasoning"));
        let display_name = entry
            .display_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != &id);
        out.push(DiscoveredModel {
            id,
            display_name,
            supports_reasoning,
            reasoning_levels: entry.reasoning_levels,
        });
    }
    out.sort_by_key(|a| a.id.to_ascii_lowercase());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_guard_allows_only_local_hosts() {
        assert!(is_loopback_url("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_url("http://127.0.0.1:3425/v1"));
        assert!(is_loopback_url("HTTP://127.0.0.1:11434/v1"));
        assert!(is_loopback_url("http://localhost:1234/v1"));
        assert!(is_loopback_url("http://[::1]:11434/v1"));
        assert!(is_loopback_url("https://localhost/v1"));
        assert!(is_loopback_url("http://127.0.0.1?q=1"));

        assert!(!is_loopback_url("https://api.openai.com/v1"));
        assert!(!is_loopback_url("http://localhost.evil.com/v1"));
        assert!(!is_loopback_url("http://127.0.0.1.evil.com/v1"));
        assert!(!is_loopback_url("http://127.0.0.1@evil.com/v1"));
        assert!(!is_loopback_url("http://[::1]evil.com/v1"));
        assert!(!is_loopback_url("http://[::1"));
        assert!(!is_loopback_url("http://[::1]:badport/v1"));
        assert!(!is_loopback_url("http://localhost:0/v1"));
        assert!(!is_loopback_url("http://localhost:bad/v1"));
        assert!(!is_loopback_url("ftp://127.0.0.1/v1"));
    }

    #[test]
    fn parses_magpie_openai_models_and_reasoning_capabilities() {
        let raw = r#"{
            "object": "list",
            "data": [{
                "id": "workbuddy/deepseek-v4.1-flash",
                "display_name": "DeepSeek V4.1 Flash",
                "reasoning": true,
                "reasoning_levels": ["none", "low", "high", "max"],
                "supported_parameters": ["tools", "reasoning"]
            }]
        }"#;
        let models = parse_models_json(raw).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "workbuddy/deepseek-v4.1-flash");
        assert_eq!(
            models[0].display_name.as_deref(),
            Some("DeepSeek V4.1 Flash")
        );
        assert!(models[0].supports_reasoning);
        assert_eq!(models[0].preferred_fast_effort(), Some("none"));
    }
}

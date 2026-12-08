use serde::{Deserialize, Serialize};
use sling_core::{AiConfig, AppId, JsonHttpClient, SlingError, SlingResult, SourceKind};

use crate::store::{AiEnrichmentRecord, IndexedApp};

const AI_BATCH_SIZE: usize = 15;
const AI_MAX_PER_RUN: usize = 120;
const AI_TIMEOUT_MS: u32 = 30_000;

/// Privacy-safe outbound metadata item: strictly stripped of local paths, usernames,
/// usage history, aliases, and internal IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SanitizedCandidate {
    pub idx: usize,
    pub name: String,
    pub exe: String,
    pub pe_desc: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiEnrichReport {
    pub enriched_count: usize,
    pub skipped_count: usize,
    pub model_used: String,
    pub partial_error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AiOutputEnvelope {
    items: Vec<AiItemPayload>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AiItemPayload {
    pub idx: usize,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub keywords: Vec<String>,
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

fn is_path_under_root(target_norm: &str, root_norm: &str) -> bool {
    target_norm == root_norm
        || target_norm
            .strip_prefix(root_norm)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Builds a strictly redacted list of `(AppId, SanitizedCandidate)` pairs ready for AI
/// classification while honoring hidden status, excluded roots, and excluded app IDs.
pub fn build_sanitized_candidates(
    apps: &[IndexedApp],
    cfg: &AiConfig,
) -> Vec<(AppId, SanitizedCandidate)> {
    let excluded_roots: Vec<String> = cfg
        .excluded_roots
        .iter()
        .map(|r| normalize_path_prefix(r))
        .filter(|r| !r.is_empty())
        .collect();

    let mut out = Vec::new();
    for app in apps {
        if app.hidden || app.entry.source == SourceKind::Command {
            continue;
        }
        // Skip entries already enriched (either offline catalog or previous AI run).
        if app.ai_summary.as_deref().is_some_and(|s| !s.is_empty()) {
            continue;
        }
        if cfg
            .excluded_app_ids
            .iter()
            .any(|id| id == app.entry.id.as_str())
        {
            continue;
        }
        let target_norm = normalize_path_prefix(&app.entry.target_path.to_string_lossy());
        if excluded_roots
            .iter()
            .any(|root| is_path_under_root(&target_norm, root))
        {
            continue;
        }

        let exe = app
            .entry
            .target_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let pe_desc = sanitize_pe_description(&app.entry.description);
        let idx = out.len();
        out.push((
            app.entry.id.clone(),
            SanitizedCandidate {
                idx,
                name: app.entry.name.chars().take(60).collect(),
                exe: exe.chars().take(60).collect(),
                pe_desc,
            },
        ));
        if out.len() >= AI_MAX_PER_RUN {
            break;
        }
    }
    out
}

/// Calls an OpenAI-compatible `/chat/completions` endpoint in privacy-sanitized batches,
/// invoking `on_batch` after each successful batch so partial progress is durably persisted
/// even if a later batch hits a network timeout or rate limit.
pub fn enrich_apps_via_http_batched(
    apps: &[IndexedApp],
    cfg: &AiConfig,
    http: &dyn JsonHttpClient,
    api_key: Option<&str>,
    on_batch: &mut dyn FnMut(&[AiEnrichmentRecord]) -> SlingResult<()>,
) -> SlingResult<AiEnrichReport> {
    if !cfg.enabled {
        return Err(SlingError::Platform(
            "AI 智能分类尚未开启，请先在设置中启用 AI 补全".into(),
        ));
    }
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(SlingError::Platform("请先填写 AI 接口 Base URL".into()));
    }
    if cfg.local_only && !is_loopback_url(base) {
        return Err(SlingError::Platform(
            "隐私锁已开启（仅本机模式）：已拦截非 127.0.0.1 / localhost 外部请求".into(),
        ));
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err(SlingError::Platform(
            "请先填写模型名称（例如 qwen2.5:3b）".into(),
        ));
    }

    let candidates = build_sanitized_candidates(apps, cfg);
    if candidates.is_empty() {
        return Ok(AiEnrichReport {
            enriched_count: 0,
            skipped_count: apps.len(),
            model_used: model.to_string(),
            partial_error: None,
        });
    }

    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };

    let mut total_enriched = 0usize;
    let mut partial_error = None;

    for chunk in candidates.chunks(AI_BATCH_SIZE) {
        let local_items: Vec<SanitizedCandidate> = chunk
            .iter()
            .enumerate()
            .map(|(local_idx, (_, c))| SanitizedCandidate {
                idx: local_idx,
                name: c.name.clone(),
                exe: c.exe.clone(),
                pe_desc: c.pe_desc.clone(),
            })
            .collect();

        let body = build_chat_request_json(model, &local_items)?;
        let parsed_items = match http
            .post_json(&endpoint, api_key, &body, AI_TIMEOUT_MS)
            .and_then(|raw_resp| parse_ai_response_json(&raw_resp))
        {
            Ok(items) => items,
            Err(err) => {
                if total_enriched > 0 {
                    partial_error = Some(err.to_string());
                    break;
                }
                return Err(err);
            }
        };

        let mut batch_records = Vec::new();
        for item in parsed_items {
            let Some((app_id, _)) = chunk.get(item.idx) else {
                continue;
            };
            let summary = item.summary.trim().chars().take(80).collect::<String>();
            if summary.is_empty() {
                continue;
            }
            let category = {
                let c = item.category.trim();
                (!c.is_empty()).then(|| c.chars().take(16).collect())
            };
            let keywords: Vec<String> = item
                .keywords
                .into_iter()
                .map(|k| k.trim().chars().take(24).collect::<String>())
                .filter(|k| !k.is_empty())
                .take(8)
                .collect();

            batch_records.push(AiEnrichmentRecord {
                app_id: app_id.clone(),
                category,
                summary,
                keywords,
                source_model: model.to_string(),
            });
        }

        if !batch_records.is_empty() {
            on_batch(&batch_records)?;
            total_enriched += batch_records.len();
        }
    }

    Ok(AiEnrichReport {
        enriched_count: total_enriched,
        skipped_count: apps.len().saturating_sub(total_enriched),
        model_used: model.to_string(),
        partial_error,
    })
}

/// Convenience batch helper collecting all enriched records in memory (for callers & tests).
#[cfg(test)]
pub fn enrich_apps_via_http(
    apps: &[IndexedApp],
    cfg: &AiConfig,
    http: &dyn JsonHttpClient,
    api_key: Option<&str>,
) -> SlingResult<(Vec<AiEnrichmentRecord>, AiEnrichReport)> {
    let mut records = Vec::new();
    let report = enrich_apps_via_http_batched(apps, cfg, http, api_key, &mut |batch| {
        records.extend_from_slice(batch);
        Ok(())
    })?;
    Ok((records, report))
}

fn build_chat_request_json(model: &str, items: &[SanitizedCandidate]) -> SlingResult<String> {
    let items_json =
        serde_json::to_string(items).map_err(|e| SlingError::Platform(e.to_string()))?;
    let system_prompt = "你是 Windows 软件分类与功能简介助手。根据给定的软件名称、主程序名和描述，\
为每个条目生成：1) 简短中文分类(category，2-4字，如 磁盘清理/影音媒体/截图设计/系统工具/开发编程/网络工具/文件工具/办公阅读/安全密码)；\
2) 一句话中文功能简介(summary，15-36字，说明核心用途)；\
3) 4-6个用户按功能搜索时会输入的中英文高频词(keywords，例如 [\"查大文件\",\"磁盘分析\",\"disk space\"])。\
严格只返回 JSON 对象 {\"items\":[{\"idx\":0,\"category\":\"...\",\"summary\":\"...\",\"keywords\":[...]}]}，不要输出任何额外解释。";

    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": items_json }
        ]
    });
    serde_json::to_string(&payload).map_err(|e| SlingError::Platform(e.to_string()))
}

/// Parses an OpenAI-compatible chat completion JSON response into structured `AiItemPayload`s.
pub fn parse_ai_response_json(raw_response: &str) -> SlingResult<Vec<AiItemPayload>> {
    let envelope: ChatCompletionResponse = serde_json::from_str(raw_response)
        .map_err(|e| SlingError::Platform(format!("无法解析 AI 响应外层 JSON: {e}")))?;
    let content = envelope
        .choices
        .into_iter()
        .find_map(|c| c.message.content)
        .unwrap_or_default();
    let cleaned = strip_markdown_fences(&content);

    if let Ok(parsed) = serde_json::from_str::<AiOutputEnvelope>(cleaned) {
        return Ok(parsed.items);
    }
    if let Ok(list) = serde_json::from_str::<Vec<AiItemPayload>>(cleaned) {
        return Ok(list);
    }
    // Fallback: locate the first JSON object or array span inside conversational wrapper text.
    if let Some((start, end)) = find_json_span(cleaned) {
        let slice = &cleaned[start..=end];
        if let Ok(parsed) = serde_json::from_str::<AiOutputEnvelope>(slice) {
            return Ok(parsed.items);
        }
        if let Ok(list) = serde_json::from_str::<Vec<AiItemPayload>>(slice) {
            return Ok(list);
        }
    }
    Err(SlingError::Platform(
        "AI 未返回合法的 JSON 分类结果，请检查模型是否支持 JSON 输出".into(),
    ))
}

fn strip_markdown_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map_or(rest, |newline| &rest[newline + 1..]);
        after_lang.trim_end_matches("```").trim()
    } else {
        trimmed
    }
}

fn find_json_span(text: &str) -> Option<(usize, usize)> {
    let obj = text.find('{').zip(text.rfind('}'));
    let arr = text.find('[').zip(text.rfind(']'));
    match (obj, arr) {
        (Some((os, oe)), Some((as_, ae))) if os < oe && as_ < ae => {
            if os < as_ {
                Some((os, oe))
            } else {
                Some((as_, ae))
            }
        }
        (Some((os, oe)), _) if os < oe => Some((os, oe)),
        (_, Some((as_, ae))) if as_ < ae => Some((as_, ae)),
        _ => None,
    }
}

fn normalize_path_prefix(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Strips filesystem paths (e.g. `C:\Users\Alice\...`) from PE description strings before AI egress.
fn sanitize_pe_description(desc: &str) -> String {
    let trimmed = desc.trim();
    if trimmed.is_empty() || trimmed.contains(":\\") || trimmed.starts_with("\\\\") {
        return String::new();
    }
    trimmed.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use sling_core::AppEntry;

    use super::*;

    fn sample_indexed(id: &str, name: &str, path: &str, desc: &str) -> IndexedApp {
        IndexedApp {
            entry: AppEntry {
                id: AppId::new(id),
                source: SourceKind::Portable,
                name: name.into(),
                subtitle: path.into(),
                description: desc.into(),
                target_path: PathBuf::from(path),
                working_dir: PathBuf::from(r"D:\Private\SecretUser\Tool"),
                version: None,
                aliases: vec!["secret-alias".into()],
                category: None,
                tags: vec![],
                icon_key: None,
                score: None,
                usb_relative: true,
                resolved_target: None,
                distinct_instance: false,
            },
            custom_name: None,
            custom_aliases: vec!["private-personal-alias".into()],
            custom_category: None,
            custom_cwd: None,
            ai_category: None,
            ai_summary: None,
            ai_keywords: vec![],
            ai_source_model: None,
            pinned: false,
            hidden: false,
            launch_count: 42,
            last_launched_at: Some(1_700_000_000),
            frecency_score: 420.0,
        }
    }

    #[test]
    fn loopback_guard_allows_only_local_hosts() {
        assert!(is_loopback_url("http://127.0.0.1:11434/v1"));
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
    fn sanitized_payload_strips_paths_aliases_and_honors_exclusions() {
        let mut hidden_app = sample_indexed(
            "hidden-1",
            "SecretTool",
            r"D:\Tools\SecretTool.exe",
            "Hidden app",
        );
        hidden_app.hidden = true;

        let excluded_dir_app = sample_indexed(
            "corp-1",
            "CorpVPN",
            r"D:\CompanySecret\VPN\corpvpn.exe",
            "Internal VPN",
        );
        // Sibling folder sharing prefix `D:\CompanySecret` must NOT be excluded!
        let sibling_dir_app = sample_indexed(
            "sib-1",
            "PublicViewer",
            r"D:\CompanySecretTools\Viewer\viewer64.exe",
            "Public viewer",
        );
        let normal_app = sample_indexed(
            "ok-1",
            "SpaceMapper",
            r"C:\Users\Alice\Portable\SpaceMapper\SpaceMapper64.exe",
            r"C:\Users\Alice\Portable\SpaceMapper",
        );

        let cfg = AiConfig {
            enabled: true,
            local_only: true,
            excluded_roots: vec![r"D:\CompanySecret".into()],
            ..AiConfig::default()
        };

        let batch = build_sanitized_candidates(
            &[hidden_app, excluded_dir_app, sibling_dir_app, normal_app],
            &cfg,
        );
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].0.as_str(), "sib-1");
        assert_eq!(batch[1].0.as_str(), "ok-1");
        let serialized = serde_json::to_string(&batch[1].1).unwrap();
        assert!(!serialized.contains("Alice"), "must redact username/path");
        assert!(
            !serialized.contains("private-personal-alias"),
            "must never leak personal aliases"
        );
        assert!(serialized.contains("SpaceMapper64.exe"));
    }

    struct MockHttp {
        captured_body: Mutex<String>,
        response: String,
    }

    impl JsonHttpClient for MockHttp {
        fn post_json(
            &self,
            _url: &str,
            _bearer_token: Option<&str>,
            body_json: &str,
            _timeout_ms: u32,
        ) -> SlingResult<String> {
            *self.captured_body.lock().unwrap() = body_json.to_string();
            Ok(self.response.clone())
        }
    }

    #[test]
    fn enrich_blocks_cloud_when_local_only_and_parses_fenced_json() {
        let app = sample_indexed(
            "app-1",
            "CustomHex",
            r"D:\Tools\CustomHex\hexedit64.exe",
            "Binary file inspector",
        );

        let cloud_blocked_cfg = AiConfig {
            enabled: true,
            local_only: true,
            base_url: "https://api.openai.com/v1".into(),
            ..AiConfig::default()
        };
        let mock = MockHttp {
            captured_body: Mutex::new(String::new()),
            response: String::new(),
        };
        assert!(
            enrich_apps_via_http(std::slice::from_ref(&app), &cloud_blocked_cfg, &mock, None)
                .is_err(),
            "local_only=true must reject external cloud base_url"
        );

        let local_cfg = AiConfig {
            enabled: true,
            local_only: true,
            base_url: "http://127.0.0.1:11434/v1".into(),
            model: "qwen2.5:3b".into(),
            ..AiConfig::default()
        };
        let mock_ok = MockHttp {
            captured_body: Mutex::new(String::new()),
            response: serde_json::json!({
                "choices": [{
                    "message": {
                        "content": "```json\n{\"items\":[{\"idx\":0,\"category\":\"开发编程\",\"summary\":\"十六进制二进制文件查看与编辑工具\",\"keywords\":[\"十六进制\",\"二进制\",\"hex editor\"]}]}\n```"
                    }
                }]
            })
            .to_string(),
        };

        let (records, report) = enrich_apps_via_http(&[app], &local_cfg, &mock_ok, None).unwrap();
        assert_eq!(report.enriched_count, 1);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].category.as_deref(), Some("开发编程"));
        assert!(records[0].keywords.contains(&"十六进制".to_string()));
        assert!(!mock_ok.captured_body.lock().unwrap().contains("D:\\Tools"));
    }
}

mod local_cues;
mod lookup;
mod parse;
mod probe;
mod signals;

use sling_core::{
    AiConfidence, AiConfig, AiReasoningEffort, CategoryDef, JsonHttpClient, SlingError,
    SlingResult, normalize_category_id,
};

pub use self::parse::{AiItemPayload, parse_ai_response_json};
pub use self::probe::{AiProbeResult, DiscoveredModel, is_loopback_url, probe_endpoint};
pub use self::signals::{AiEnrichScope, SanitizedCandidate, build_sanitized_candidates};
use crate::store::AiEnrichmentRecord;

const AI_BATCH_SIZE: usize = 15;
const MAX_WEB_LOOKUPS_PER_RUN: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiEnrichReport {
    pub enriched_count: usize,
    pub skipped_count: usize,
    pub low_confidence_count: usize,
    pub web_lookup_hits: usize,
    pub model_used: String,
    pub partial_error: Option<String>,
}

/// Calls an OpenAI-compatible `/chat/completions` endpoint in privacy-sanitized batches for
/// pre-built `candidates`, strictly classifying apps into `categories` (user's active category
/// groups), applying reasoning-effort controls (with HTTP 400/422 fallback), and optionally
/// running L3 web lookup (GitHub / Bing) ONLY on `low`-confidence entries.
#[allow(clippy::too_many_arguments)]
pub fn enrich_candidates_via_http_batched(
    total_apps: usize,
    candidates: Vec<(sling_core::AppId, SanitizedCandidate)>,
    cfg: &AiConfig,
    categories: &[CategoryDef],
    http: &dyn JsonHttpClient,
    api_key: Option<&str>,
    on_batch: &mut dyn FnMut(&[AiEnrichmentRecord]) -> SlingResult<()>,
) -> SlingResult<AiEnrichReport> {
    if !cfg.enabled {
        return Err(SlingError::Platform(
            "AI enrichment is disabled in settings".into(),
        ));
    }
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(SlingError::Platform("AI Base URL is empty".into()));
    }
    if cfg.local_only && !is_loopback_url(base) {
        return Err(SlingError::Platform(
            "Local-only LLM lock blocked non-loopback endpoint".into(),
        ));
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err(SlingError::Platform("AI model name is empty".into()));
    }

    if candidates.is_empty() {
        return Ok(AiEnrichReport {
            enriched_count: 0,
            skipped_count: total_apps,
            low_confidence_count: 0,
            web_lookup_hits: 0,
            model_used: model.to_string(),
            partial_error: None,
        });
    }

    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let timeout_ms = cfg.effective_timeout_ms();

    // Resolve effective reasoning effort: in `Auto` mode, opportunistically probe `/models`
    // (3s cap) to pick the fastest reasoning level (`none`/`low`) when the gateway advertises it.
    let mut effective_effort: Option<&'static str> = match cfg.reasoning_effort {
        AiReasoningEffort::Auto => {
            probe::probe_endpoint_with_timeout(base, cfg.local_only, api_key, http, 3_000)
                .ok()
                .and_then(|res| {
                    res.models
                        .into_iter()
                        .find(|m| m.id.eq_ignore_ascii_case(model))
                        .and_then(|m| m.preferred_fast_effort())
                })
        }
        explicit => explicit.as_api_str(),
    };

    let mut total_enriched = 0usize;
    let mut low_confidence_count = 0usize;
    let mut partial_error = None;
    let mut low_conf_candidates: Vec<(sling_core::AppId, SanitizedCandidate)> = Vec::new();

    for chunk in candidates.chunks(AI_BATCH_SIZE) {
        let local_items: Vec<SanitizedCandidate> = chunk
            .iter()
            .enumerate()
            .map(|(local_idx, (_, c))| {
                let mut item = c.clone();
                item.idx = local_idx;
                item
            })
            .collect();

        let parsed_items = match call_batch_with_effort_fallback(
            &endpoint,
            model,
            &local_items,
            categories,
            &mut effective_effort,
            timeout_ms,
            http,
            api_key,
        ) {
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
        let mut seen_idx = std::collections::HashSet::new();
        for item in parsed_items {
            if !seen_idx.insert(item.idx) {
                continue;
            }
            let Some((app_id, orig_candidate)) = chunk.get(item.idx) else {
                continue;
            };
            let Some(record) = payload_to_record(app_id, item, model, categories) else {
                continue;
            };
            if record.confidence == AiConfidence::Low
                && low_conf_candidates.len() < MAX_WEB_LOOKUPS_PER_RUN
            {
                low_conf_candidates.push((app_id.clone(), orig_candidate.clone()));
            }
            if record.confidence == AiConfidence::Low {
                low_confidence_count += 1;
            }
            batch_records.push(record);
        }

        if !batch_records.is_empty() {
            on_batch(&batch_records)?;
            total_enriched += batch_records.len();
        }
    }

    // Optional L3 web lookup pass (ONLY on low-confidence items when explicitly enabled by user).
    let mut web_lookup_hits = 0usize;
    if partial_error.is_none() && cfg.web_lookup.uses_network() && !low_conf_candidates.is_empty() {
        let mut refined_candidates = Vec::new();
        for (app_id, mut cand) in low_conf_candidates {
            if let Some(hint) =
                lookup::lookup_web_hint(&cand.name, &cand.exe, &cand.homepage, cfg.web_lookup, http)
            {
                cand.web_hint = hint;
                refined_candidates.push((app_id, cand));
            }
        }
        if !refined_candidates.is_empty() {
            let local_items: Vec<SanitizedCandidate> = refined_candidates
                .iter()
                .enumerate()
                .map(|(i, (_, c))| {
                    let mut item = c.clone();
                    item.idx = i;
                    item
                })
                .collect();
            match call_batch_with_effort_fallback(
                &endpoint,
                model,
                &local_items,
                categories,
                &mut effective_effort,
                timeout_ms,
                http,
                api_key,
            ) {
                Ok(parsed) => {
                    let mut refined_records = Vec::new();
                    let mut seen_refined = std::collections::HashSet::new();
                    for item in parsed {
                        if !seen_refined.insert(item.idx) {
                            continue;
                        }
                        let Some((app_id, _)) = refined_candidates.get(item.idx) else {
                            continue;
                        };
                        if let Some(rec) = payload_to_record(app_id, item, model, categories) {
                            refined_records.push(rec);
                        }
                    }
                    if !refined_records.is_empty() {
                        on_batch(&refined_records)?;
                        web_lookup_hits = refined_records.len();
                        for rec in &refined_records {
                            if rec.confidence != AiConfidence::Low {
                                low_confidence_count = low_confidence_count.saturating_sub(1);
                            }
                        }
                    }
                }
                Err(err) => {
                    partial_error = Some(err.to_string());
                }
            }
        }
    }

    Ok(AiEnrichReport {
        enriched_count: total_enriched,
        skipped_count: total_apps.saturating_sub(total_enriched),
        low_confidence_count,
        web_lookup_hits,
        model_used: model.to_string(),
        partial_error,
    })
}

#[allow(clippy::too_many_arguments)]
fn call_batch_with_effort_fallback(
    endpoint: &str,
    model: &str,
    items: &[SanitizedCandidate],
    categories: &[CategoryDef],
    effort: &mut Option<&'static str>,
    timeout_ms: u32,
    http: &dyn JsonHttpClient,
    api_key: Option<&str>,
) -> SlingResult<Vec<AiItemPayload>> {
    let body = build_chat_request_json(model, items, categories, *effort)?;
    match http.post_json(endpoint, api_key, &body, timeout_ms) {
        Ok(raw) => parse_ai_response_json(&raw),
        Err(err)
            if effort.is_some()
                && matches!(
                    &err,
                    SlingError::Platform(msg)
                        if msg.starts_with("HTTP 400") || msg.starts_with("HTTP 422")
                ) =>
        {
            // Gateway rejected `reasoning_effort` (400/422); disable it and retry once cleanly.
            *effort = None;
            let retry_body = build_chat_request_json(model, items, categories, None)?;
            let raw = http.post_json(endpoint, api_key, &retry_body, timeout_ms)?;
            parse_ai_response_json(&raw)
        }
        Err(err) => Err(err),
    }
}

fn payload_to_record(
    app_id: &sling_core::AppId,
    item: AiItemPayload,
    model: &str,
    categories: &[CategoryDef],
) -> Option<AiEnrichmentRecord> {
    let summary = item.summary.trim().chars().take(80).collect::<String>();
    if summary.is_empty() {
        return None;
    }
    let confidence = AiConfidence::parse_str(&item.confidence);
    let category = normalize_category_id(&item.category, categories);
    let keywords: Vec<String> = item
        .keywords
        .into_iter()
        .map(|k| k.trim().chars().take(24).collect::<String>())
        .filter(|k| !k.is_empty())
        .take(8)
        .collect();

    Some(AiEnrichmentRecord {
        app_id: app_id.clone(),
        category,
        summary,
        keywords,
        source_model: model.to_string(),
        confidence,
    })
}

fn build_chat_request_json(
    model: &str,
    items: &[SanitizedCandidate],
    categories: &[CategoryDef],
    reasoning_effort: Option<&str>,
) -> SlingResult<String> {
    let items_json =
        serde_json::to_string(items).map_err(|e| SlingError::Platform(e.to_string()))?;

    let mut cat_lines = String::new();
    for cat in categories {
        cat_lines.push_str("- ");
        cat_lines.push_str(&cat.id);
        cat_lines.push_str(" (");
        cat_lines.push_str(&cat.name_zh);
        if !cat.name_en.is_empty() && cat.name_en != cat.name_zh {
            cat_lines.push('/');
            cat_lines.push_str(&cat.name_en);
        }
        cat_lines.push(')');
        if !cat.hint.trim().is_empty() {
            cat_lines.push_str(": ");
            cat_lines.push_str(cat.hint.trim());
        }
        cat_lines.push('\n');
    }
    cat_lines.push_str("- uncategorized (未分类): 仅当线索不足无法确定软件用途时使用\n");

    let system_prompt = format!(
        "你是 Windows 软件分类与功能检索助手。请根据给定的脱敏软件元数据（name/exe/folder/product/publisher/desc/homepage/readme/web_hint）为每个条目输出：\n\
1) category：必须严格从下方可用分类 id 列表中选且仅选 1 个（禁止自造新分类名）：\n\
{cat_lines}\
2) summary：一句话精准中文核心用途（14-34字，不写“这是一款Windows软件”等套话）；\n\
3) keywords：4-6 个用户忘记软件名时按功能搜索的中英文高频词（如 [\"查大文件\",\"局域网互传\",\"录屏\"]，禁止填“开始菜单”“便携软件”等泛词）；\n\
4) confidence：\"high\" | \"medium\" | \"low\"。若缺乏可靠信息无法确定具体功能，必须设 confidence=\"low\" 且 category=\"uncategorized\"，严禁编造。\n\
严格只返回 JSON 对象 {{\"items\":[{{\"idx\":0,\"category\":\"dev\",\"summary\":\"...\",\"keywords\":[...],\"confidence\":\"high\"}}]}}，不要输出任何额外解释。"
    );

    let mut payload = serde_json::json!({
        "model": model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": items_json }
        ]
    });
    if let Some(effort) = reasoning_effort
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("reasoning_effort".into(), serde_json::json!(effort));
    }
    serde_json::to_string(&payload).map_err(|e| SlingError::Platform(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use sling_core::{AiWebLookupMode, AppEntry, AppId, SourceKind, default_categories};

    use super::*;
    use crate::store::IndexedApp;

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
            ai_confidence: None,
            pinned: false,
            hidden: false,
            launch_count: 42,
            last_launched_at: Some(1_700_000_000),
            frecency_score: 420.0,
        }
    }

    #[test]
    fn sanitized_payload_strips_usernames_paths_resolved_exclusions_and_symlinks() {
        let mut hidden_app = sample_indexed(
            "hidden-1",
            "SecretTool",
            r"D:\Tools\SecretTool.exe",
            "Hidden app",
        );
        hidden_app.hidden = true;

        // Start Menu `.lnk` whose `resolved_target` lives inside `excluded_roots` MUST be excluded!
        let mut lnk_excluded = sample_indexed(
            "lnk-corp",
            "CorpVPN",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\CorpVPN.lnk",
            "Internal VPN",
        );
        lnk_excluded.entry.resolved_target =
            Some(PathBuf::from(r"D:\CompanySecret\VPN\corpvpn.exe"));

        // Direct binary under `C:\Users\Alice\Portable\tool.exe` MUST NEVER leak "Alice"!
        let direct_under_user = sample_indexed(
            "user-dir-1",
            "MyTool",
            r"C:\Users\Alice\Portable\tool.exe",
            "C:/Users/Alice/Desktop/secret note",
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
        let cats = default_categories();

        let batch = build_sanitized_candidates(
            &[hidden_app, lnk_excluded, direct_under_user, normal_app],
            &cfg,
            &cats,
            &[],
            AiEnrichScope::UnenrichedOnly,
            None,
        );
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].0.as_str(), "user-dir-1");
        assert!(
            batch[0].1.folder.is_empty(),
            "must NOT ascend through Portable into C:\\Users\\Alice"
        );
        assert!(
            batch[0].1.desc.is_empty(),
            "forward-slash Windows path C:/Users/Alice/... must be redacted"
        );
        let serialized = serde_json::to_string(&batch).unwrap();
        assert!(!serialized.contains("Alice"), "must never leak username");
        assert!(
            !serialized.contains("CorpVPN"),
            "must honor resolved_target excluded_roots"
        );
        assert!(
            !serialized.contains("private-personal-alias"),
            "must never leak personal aliases"
        );
        assert_eq!(batch[1].1.folder, "SpaceMapper");
    }

    #[test]
    fn enrich_enforces_closed_taxonomy_http422_fallback_think_strip_and_github_refinement() {
        struct MockHttp {
            captured_bodies: Mutex<Vec<String>>,
            reject_effort_once: Mutex<bool>,
            github_response: Option<String>,
            chat_responses: Mutex<Vec<String>>,
        }
        impl JsonHttpClient for MockHttp {
            fn post_json(
                &self,
                _url: &str,
                _bearer_token: Option<&str>,
                body_json: &str,
                _timeout_ms: u32,
            ) -> SlingResult<String> {
                self.captured_bodies
                    .lock()
                    .unwrap()
                    .push(body_json.to_string());
                let mut reject = self.reject_effort_once.lock().unwrap();
                if *reject && body_json.contains("reasoning_effort") {
                    *reject = false;
                    return Err(SlingError::Platform(
                        "HTTP 422: unprocessable field reasoning_effort".into(),
                    ));
                }
                let mut queue = self.chat_responses.lock().unwrap();
                if queue.len() > 1 {
                    Ok(queue.remove(0))
                } else {
                    Ok(queue.first().cloned().unwrap_or_default())
                }
            }
            fn get_json(&self, url: &str, _timeout_ms: u32) -> SlingResult<String> {
                if url.contains("api.github.com") {
                    return self
                        .github_response
                        .clone()
                        .ok_or_else(|| SlingError::Platform("no mock github".into()));
                }
                Err(SlingError::Platform("no mock".into()))
            }
        }

        let app = sample_indexed(
            "app-1",
            "Snow Shot",
            r"D:\Tools\SnowShot\snow-shot.exe",
            "Start Menu application",
        );
        let cats = default_categories();
        let cfg = AiConfig {
            enabled: true,
            local_only: true,
            base_url: "http://127.0.0.1:3425/v1".into(),
            model: "workbuddy/deepseek-v4.1-flash".into(),
            reasoning_effort: AiReasoningEffort::Low,
            web_lookup: AiWebLookupMode::GitHubOnly,
            ..AiConfig::default()
        };

        let mock = MockHttp {
            captured_bodies: Mutex::new(Vec::new()),
            reject_effort_once: Mutex::new(true),
            github_response: Some(
                r#"{"items":[{"full_name":"mg-chao/snow-shot","name":"snow-shot","description":"Screenshot and OCR app","topics":["screenshot"]}]}"#
                    .into(),
            ),
            chat_responses: Mutex::new(vec![
                serde_json::json!({
                    "choices": [{"message": {"content": "<think>Considering {\"draft\":true}</think>{\"items\":[{\"idx\":0,\"category\":\"uncategorized\",\"summary\":\"待确认工具\",\"keywords\":[\"工具\"],\"confidence\":\"low\"}]}"}}]
                })
                .to_string(),
                serde_json::json!({
                    "choices": [{"message": {"content": "```json\n{\"items\":[{\"idx\":0,\"category\":\"image\",\"summary\":\"跨平台截图与文字识别工具\",\"keywords\":[\"截图\",\"OCR\"],\"confidence\":\"high\"}]}\n```"}}]
                })
                .to_string(),
            ]),
        };

        let cands = build_sanitized_candidates(
            std::slice::from_ref(&app),
            &cfg,
            &cats,
            &[],
            AiEnrichScope::UnenrichedOnly,
            None,
        );
        let mut records = Vec::new();
        let report =
            enrich_candidates_via_http_batched(1, cands, &cfg, &cats, &mock, None, &mut |batch| {
                records.extend_from_slice(batch);
                Ok(())
            })
            .unwrap();

        assert_eq!(report.enriched_count, 1);
        assert_eq!(report.web_lookup_hits, 1);
        assert_eq!(report.low_confidence_count, 0);
        let last = records.last().unwrap();
        assert_eq!(last.category.as_deref(), Some("image"));
        assert_eq!(last.confidence, AiConfidence::High);
        let bodies = mock.captured_bodies.lock().unwrap();
        assert_eq!(
            bodies.len(),
            3,
            "1 HTTP 422 w/ effort + 1 retry + 1 L3 refine"
        );
        assert!(bodies[0].contains("\"reasoning_effort\":\"low\""));
        assert!(!bodies[1].contains("reasoning_effort"));
        assert!(bodies[2].contains("mg-chao/snow-shot"));
    }

    #[test]
    fn needs_review_scope_includes_legacy_or_deleted_categories() {
        let mut app = sample_indexed("a1", "LegacyTool", r"D:\Tools\Legacy\tool.exe", "desc");
        app.ai_summary = Some("旧简介".into());
        app.ai_category = Some("其他工具".into());
        app.ai_confidence = Some(AiConfidence::High);

        let cats = default_categories();
        let cfg = AiConfig {
            enabled: true,
            ..AiConfig::default()
        };
        let batch = build_sanitized_candidates(
            &[app],
            &cfg,
            &cats,
            &[],
            AiEnrichScope::IncludeLowConfidence,
            None,
        );
        assert_eq!(
            batch.len(),
            1,
            "legacy/unmapped ai_category must remain eligible for IncludeLowConfidence"
        );
    }
}

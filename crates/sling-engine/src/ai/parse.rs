use serde::Deserialize;
use sling_core::{SlingError, SlingResult};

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
    #[serde(default)]
    pub confidence: String,
}

/// Parses an OpenAI-compatible chat completion JSON response into structured `AiItemPayload`s,
/// stripping inline `<think>...</think>` blocks and markdown code fences first.
pub fn parse_ai_response_json(raw_response: &str) -> SlingResult<Vec<AiItemPayload>> {
    let envelope: ChatCompletionResponse = serde_json::from_str(raw_response)
        .map_err(|e| SlingError::Platform(format!("Invalid AI response envelope JSON: {e}")))?;
    let content = envelope
        .choices
        .into_iter()
        .find_map(|c| c.message.content)
        .unwrap_or_default();
    let without_think = strip_think_blocks(&content);
    let cleaned = strip_markdown_fences(&without_think);

    if let Ok(parsed) = serde_json::from_str::<AiOutputEnvelope>(cleaned) {
        return Ok(parsed.items);
    }
    if let Ok(list) = serde_json::from_str::<Vec<AiItemPayload>>(cleaned) {
        return Ok(list);
    }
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
        "AI did not return valid JSON classification items".into(),
    ))
}

fn strip_think_blocks(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find("<think>") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 7..];
        if let Some(close) = after_open.find("</think>") {
            rest = &after_open[close + 8..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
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

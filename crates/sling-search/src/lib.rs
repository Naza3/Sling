//! Pure Rust in-memory fuzzy, Pinyin, and Frecency search engine for Sling.

use sling_core::{AppEntry, SearchHit};

/// In-memory search engine over immutable `AppEntry` slices.
/// Upgraded with `nucleo-matcher`, Pinyin tables, and Frecency in Milestone 2.
#[derive(Clone, Debug, Default)]
pub struct SearchEngine;

impl SearchEngine {
    pub fn new() -> Self {
        Self
    }

    pub fn search(&self, entries: &[AppEntry], query: &str) -> Vec<SearchHit> {
        let q = query.trim().to_ascii_lowercase();
        let mut hits: Vec<SearchHit> = entries
            .iter()
            .filter_map(|entry| {
                let score = score_entry(entry, &q)?;
                Some(SearchHit {
                    app_id: entry.id.clone(),
                    score,
                    matched_indices: Vec::new(),
                })
            })
            .collect();
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.app_id.cmp(&b.app_id)));
        hits
    }
}

fn score_entry(entry: &AppEntry, query_lower: &str) -> Option<i32> {
    if query_lower.is_empty() {
        return Some(entry.score.as_ref().map_or(0, |s| s.total()));
    }
    let name_l = entry.name.to_ascii_lowercase();
    if name_l == query_lower {
        return Some(1000);
    }
    if name_l.starts_with(query_lower) {
        return Some(850);
    }
    if entry
        .aliases
        .iter()
        .any(|a| a.to_ascii_lowercase().starts_with(query_lower))
    {
        return Some(800);
    }
    if name_l.contains(query_lower) {
        return Some(700);
    }
    if entry
        .tags
        .iter()
        .any(|t| t.to_ascii_lowercase().contains(query_lower))
    {
        return Some(600);
    }
    if is_subsequence(query_lower, &name_l) {
        return Some(450);
    }
    None
}

pub fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    for nc in needle.chars() {
        if !chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

/// Evaluates simple arithmetic expressions (`128 * 4`, `1920 / 16`) for instant inline answers.
pub fn eval_quick_calc(input: &str) -> Option<String> {
    let s = input.trim();
    if s.len() < 3 {
        return None;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '*' | '/' | '.' | ' '))
    {
        return None;
    }

    for (op_ch, op_fn) in [
        ('+', (|a: f64, b: f64| a + b) as fn(f64, f64) -> f64),
        ('-', |a, b| a - b),
        ('*', |a, b| a * b),
        ('/', |a, b| {
            if b.abs() < f64::EPSILON {
                f64::NAN
            } else {
                a / b
            }
        }),
    ] {
        if let Some(pos) = s.rfind(op_ch) {
            if pos == 0 || pos + 1 >= s.len() {
                continue;
            }
            let lhs = s[..pos].trim().parse::<f64>().ok()?;
            let rhs = s[pos + 1..].trim().parse::<f64>().ok()?;
            let res = op_fn(lhs, rhs);
            if !res.is_finite() {
                return None;
            }
            return if res.fract().abs() < 1e-9 {
                Some(format!("{}", res.round() as i64))
            } else {
                Some(
                    format!("{res:.4}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string(),
                )
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use sling_core::{AppId, SourceKind};

    fn dummy_entry(id: &str, name: &str, aliases: &[&str]) -> AppEntry {
        AppEntry {
            id: AppId::new(id),
            source: SourceKind::Portable,
            name: name.into(),
            subtitle: String::new(),
            description: String::new(),
            target_path: PathBuf::from("app.exe"),
            working_dir: PathBuf::from("."),
            version: None,
            aliases: aliases.iter().map(|s| (*s).into()).collect(),
            category: None,
            tags: vec![],
            icon_key: None,
            score: None,
            usb_relative: true,
        }
    }

    #[test]
    fn search_ranks_prefix_and_alias_hits() {
        let engine = SearchEngine::new();
        let entries = vec![
            dummy_entry("1", "PotPlayer Portable", &["bfq", "pot"]),
            dummy_entry("2", "Visual Studio Code", &["vsc"]),
        ];

        let hits = engine.search(&entries, "bfq");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].app_id.as_str(), "1");
    }

    #[test]
    fn quick_calc_handles_integer_and_decimal_results() {
        assert_eq!(eval_quick_calc("128 * 4").as_deref(), Some("512"));
        assert_eq!(eval_quick_calc("1920 / 16").as_deref(), Some("120"));
        assert_eq!(eval_quick_calc("5 / 2").as_deref(), Some("2.5"));
        assert_eq!(eval_quick_calc("10 / 0"), None);
        assert_eq!(eval_quick_calc("potplayer"), None);
    }
}

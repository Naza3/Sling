//! Pure Rust in-memory fuzzy (`nucleo-matcher`), Chinese Pinyin, Frecency, and query-memory search engine.

pub mod calc;
pub mod frecency;
pub mod pinyin;

pub use calc::eval_quick_calc;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use sling_core::{AppEntry, AppId, SearchHit};

use crate::frecency::{frecency_boost, query_memory_boost};
use crate::pinyin::{PinyinForms, compute_pinyin};

/// Pre-indexed searchable document built once per `IndexSnapshot` refresh so every
/// keystroke runs purely in memory with zero Pinyin recomputation or allocations.
#[derive(Clone, Debug)]
pub struct SearchDocument {
    pub app_id: AppId,
    pub display_name: String,
    pub executable: String,
    pub subtitle: String,
    pub aliases: Vec<String>,
    pub alias_pinyin: Vec<PinyinForms>,
    pub tags: Vec<String>,
    pub pinyin: PinyinForms,
    pub functional_summary: String,
    pub functional_keywords: Vec<String>,
    pub functional_pinyin: Vec<PinyinForms>,
    pub pinned: bool,
    pub launch_count: u32,
    pub last_launched_at: Option<i64>,
    pub pe_score: i32,
}

impl SearchDocument {
    pub fn from_entry(
        entry: &AppEntry,
        display_name: String,
        extra_aliases: &[String],
        pinned: bool,
        launch_count: u32,
        last_launched_at: Option<i64>,
    ) -> Self {
        let executable = entry
            .target_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();

        let mut aliases = entry.aliases.clone();
        for a in extra_aliases {
            if !aliases.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                aliases.push(a.clone());
            }
        }

        let pinyin = compute_pinyin(&display_name);
        let mut alias_pinyin: Vec<PinyinForms> = aliases
            .iter()
            .filter_map(|a| {
                let form = compute_pinyin(a);
                form.has_hanzi.then_some(form)
            })
            .collect();
        let mut tags = entry.tags.clone();
        aliases.shrink_to_fit();
        alias_pinyin.shrink_to_fit();
        tags.shrink_to_fit();
        Self {
            app_id: entry.id.clone(),
            display_name,
            executable,
            subtitle: entry.subtitle.clone(),
            aliases,
            alias_pinyin,
            tags,
            pinyin,
            functional_summary: String::new(),
            functional_keywords: Vec::new(),
            functional_pinyin: Vec::new(),
            pinned,
            launch_count,
            last_launched_at,
            pe_score: entry.score.as_ref().map_or(0, |s| s.total()),
        }
    }

    /// Attaches AI / built-in catalog functional summary & keywords and precomputes
    /// Chinese Pinyin forms for concise keywords only (avoiding noisy subsequence matches
    /// across long prose summaries while keeping keystroke search < 2ms).
    pub fn with_functional_meta(mut self, summary: Option<&str>, keywords: &[String]) -> Self {
        let mut py = Vec::new();
        if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty()) {
            self.functional_summary = s.to_string();
        }
        for kw in keywords {
            let trimmed = kw.trim();
            if trimmed.is_empty() {
                continue;
            }
            self.functional_keywords.push(trimmed.to_string());
            let form = compute_pinyin(trimmed);
            if form.has_hanzi {
                py.push(form);
            }
        }
        self.functional_keywords.shrink_to_fit();
        py.shrink_to_fit();
        self.functional_pinyin = py;
        self
    }
}

/// Map of `normalized_query -> (app_id -> selection_count)`.
pub type QueryMemoryMap = HashMap<String, HashMap<AppId, u32>>;

/// Thread-safe (`Send + Sync`) search engine combining `nucleo-matcher`, Pinyin,
/// Frecency decay, and `(query -> app_id)` exact memory.
#[derive(Clone, Debug, Default)]
pub struct SearchEngine;

impl SearchEngine {
    pub fn new() -> Self {
        Self
    }

    /// Convenience search directly over `AppEntry` slices (for simple callers & tests).
    pub fn search(&self, entries: &[AppEntry], query: &str) -> Vec<SearchHit> {
        let docs: Vec<SearchDocument> = entries
            .iter()
            .map(|e| SearchDocument::from_entry(e, e.name.clone(), &[], false, 0, None))
            .collect();
        self.search_docs(&docs, query, None)
    }

    /// High-performance search over pre-indexed `SearchDocument`s with Frecency & query memory.
    pub fn search_docs(
        &self,
        docs: &[SearchDocument],
        query: &str,
        query_memory: Option<&QueryMemoryMap>,
    ) -> Vec<SearchHit> {
        let now = unix_now();
        self.search_docs_at(docs, query, query_memory, now)
    }

    pub fn search_docs_at(
        &self,
        docs: &[SearchDocument],
        query: &str,
        query_memory: Option<&QueryMemoryMap>,
        now_unix: i64,
    ) -> Vec<SearchHit> {
        let trimmed = query.trim();
        let q_lower = trimmed.to_lowercase();

        if trimmed.is_empty() {
            let mut ranked: Vec<(i32, i64, SearchHit)> = docs
                .iter()
                .map(|doc| {
                    let pin_bonus = if doc.pinned { 100_000 } else { 0 };
                    let has_usage = doc.launch_count > 0 || doc.last_launched_at.is_some();
                    let recent_tier = if has_usage { 10_000 } else { 0 };
                    let freq = frecency_boost(doc.launch_count, doc.last_launched_at, now_unix);
                    let score = pin_bonus + recent_tier + freq * 10 + doc.pe_score.min(120);
                    let ts = doc.last_launched_at.unwrap_or(0);
                    (
                        score,
                        ts,
                        SearchHit {
                            app_id: doc.app_id.clone(),
                            score,
                            matched_indices: Vec::new(),
                        },
                    )
                })
                .collect();
            ranked.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.app_id.cmp(&b.2.app_id))
            });
            return ranked.into_iter().map(|(_, _, hit)| hit).collect();
        }

        let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut utf32_buf = Vec::with_capacity(128);
        let mut idx_buf: Vec<u32> = Vec::with_capacity(32);

        let remembered = query_memory.and_then(|m| m.get(&q_lower));
        let mut hits = Vec::new();

        for doc in docs {
            let mut best_match_score: Option<i32> = None;
            let mut name_indices: Vec<usize> = Vec::new();

            // 1. Primary display name (collects exact character indices for UI highlighting)
            idx_buf.clear();
            let name_haystack = Utf32Str::new(&doc.display_name, &mut utf32_buf);
            if let Some(raw) = pattern.indices(name_haystack, &mut matcher, &mut idx_buf) {
                idx_buf.sort_unstable();
                idx_buf.dedup();
                name_indices = idx_buf.iter().map(|&i| i as usize).collect();

                let mut score = (raw as i32) + 320;
                let lower_name = doc.display_name.to_lowercase();
                if lower_name == q_lower {
                    score += 500;
                } else if lower_name.starts_with(&q_lower) {
                    score += 220;
                }
                best_match_score = Some(score);
            }

            // 2. Chinese Pinyin initials & full pinyin with polyphones (e.g. `wyy` / `wyyyy` -> 网易云音乐)
            if doc.pinyin.has_hanzi {
                for initials in &doc.pinyin.initial_variants {
                    let init_hay = Utf32Str::new(initials, &mut utf32_buf);
                    if let Some(raw) = pattern.score(init_hay, &mut matcher) {
                        let mut s = (raw as i32) + 280;
                        if initials.starts_with(&q_lower) {
                            s += 240;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }

                for full in &doc.pinyin.full_variants {
                    let full_hay = Utf32Str::new(full, &mut utf32_buf);
                    if let Some(raw) = pattern.score(full_hay, &mut matcher) {
                        let mut s = (raw as i32) + 250;
                        if full.starts_with(&q_lower) {
                            s += 200;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }
            }

            // 3. Aliases (user-defined, discovered, or fused from deduplicated sources) + Hanzi Pinyin
            for alias in &doc.aliases {
                let hay = Utf32Str::new(alias, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    let mut s = (raw as i32) + 270;
                    if alias.to_lowercase().starts_with(&q_lower) {
                        s += 210;
                    }
                    best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                }
            }
            for py in &doc.alias_pinyin {
                for initials in &py.initial_variants {
                    let hay = Utf32Str::new(initials, &mut utf32_buf);
                    if let Some(raw) = pattern.score(hay, &mut matcher) {
                        let mut s = (raw as i32) + 255;
                        if initials.starts_with(&q_lower) {
                            s += 200;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }
                for full in &py.full_variants {
                    let hay = Utf32Str::new(full, &mut utf32_buf);
                    if let Some(raw) = pattern.score(hay, &mut matcher) {
                        let mut s = (raw as i32) + 235;
                        if full.starts_with(&q_lower) {
                            s += 170;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }
            }

            // 4. Executable filename
            if !doc.executable.is_empty() {
                let hay = Utf32Str::new(&doc.executable, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    let s = (raw as i32) + 180;
                    best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                }
            }

            // 5. Functional keywords & summary (offline catalog / AI enrichment + Chinese Pinyin)
            for kw in &doc.functional_keywords {
                let hay = Utf32Str::new(kw, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    let mut s = (raw as i32) + 210;
                    if kw.to_lowercase().starts_with(&q_lower) {
                        s += 120;
                    }
                    best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                }
            }
            if !doc.functional_summary.is_empty() {
                let hay = Utf32Str::new(&doc.functional_summary, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    let s = (raw as i32) + 150;
                    best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                }
            }
            for py in &doc.functional_pinyin {
                for initials in &py.initial_variants {
                    let hay = Utf32Str::new(initials, &mut utf32_buf);
                    if let Some(raw) = pattern.score(hay, &mut matcher) {
                        let mut s = (raw as i32) + 185;
                        if initials.starts_with(&q_lower) {
                            s += 100;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }
                for full in &py.full_variants {
                    let hay = Utf32Str::new(full, &mut utf32_buf);
                    if let Some(raw) = pattern.score(hay, &mut matcher) {
                        let mut s = (raw as i32) + 165;
                        if full.starts_with(&q_lower) {
                            s += 80;
                        }
                        best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                    }
                }
            }

            // 6. Tags & Subtitle (lower weight fallback)
            for tag in &doc.tags {
                let hay = Utf32Str::new(tag, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    let s = (raw as i32) + 120;
                    best_match_score = Some(best_match_score.map_or(s, |cur| cur.max(s)));
                }
            }
            if best_match_score.is_none() && !doc.subtitle.is_empty() {
                let hay = Utf32Str::new(&doc.subtitle, &mut utf32_buf);
                if let Some(raw) = pattern.score(hay, &mut matcher) {
                    best_match_score = Some((raw as i32) + 40);
                }
            }

            if let Some(base) = best_match_score {
                let pin_bonus = if doc.pinned { 80 } else { 0 };
                let freq = frecency_boost(doc.launch_count, doc.last_launched_at, now_unix);
                let mem = remembered
                    .and_then(|map| map.get(&doc.app_id))
                    .copied()
                    .map_or(0, query_memory_boost);

                hits.push(SearchHit {
                    app_id: doc.app_id.clone(),
                    score: base + pin_bonus + freq + mem,
                    matched_indices: name_indices,
                });
            }
        }

        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.app_id.cmp(&b.app_id)));
        hits
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use sling_core::SourceKind;

    fn doc(
        id: &str,
        name: &str,
        aliases: &[&str],
        launches: u32,
        last: Option<i64>,
    ) -> SearchDocument {
        let entry = AppEntry {
            id: AppId::new(id),
            source: SourceKind::Portable,
            name: name.into(),
            subtitle: String::new(),
            description: String::new(),
            target_path: PathBuf::from(format!("{id}.exe")),
            working_dir: PathBuf::from("."),
            version: None,
            aliases: aliases.iter().map(|s| (*s).into()).collect(),
            category: None,
            tags: vec![],
            icon_key: None,
            score: None,
            usb_relative: true,
            resolved_target: None,
            distinct_instance: false,
        };
        SearchDocument::from_entry(&entry, name.into(), &[], false, launches, last)
    }

    #[test]
    fn matches_chinese_pinyin_initials_and_full_pinyin() {
        let engine = SearchEngine::new();
        let docs = vec![
            doc("wyy", "网易云音乐", &[], 0, None),
            doc("vsc", "Visual Studio Code", &[], 0, None),
        ];

        let hits = engine.search_docs(&docs, "wyy", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].app_id.as_str(), "wyy");

        // Hanzi aliases (e.g. absorbed from a deduplicated Chinese Start Menu entry) also match Pinyin.
        let alias_docs = vec![doc("wechat", "WeChat", &["微信"], 0, None)];
        assert_eq!(
            engine.search_docs(&alias_docs, "wx", None)[0]
                .app_id
                .as_str(),
            "wechat"
        );
        assert_eq!(
            engine.search_docs(&alias_docs, "weixin", None)[0]
                .app_id
                .as_str(),
            "wechat"
        );

        let hits_full = engine.search_docs(&docs, "wangyiyun", None);
        assert_eq!(hits_full.len(), 1);
        assert_eq!(hits_full[0].app_id.as_str(), "wyy");
    }

    #[test]
    fn fuzzy_match_returns_highlight_indices() {
        let engine = SearchEngine::new();
        let docs = vec![doc("vsc", "Visual Studio Code", &[], 0, None)];

        let hits = engine.search_docs(&docs, "vsc", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].matched_indices, vec![0, 7, 14]);
    }

    #[test]
    fn query_memory_pins_preferred_item_to_top() {
        let engine = SearchEngine::new();
        let now = 1_700_000_000;
        let docs = vec![
            doc("ps", "PowerShell", &[], 5, Some(now - 60)),
            doc("pot", "PotPlayer Portable", &[], 1, Some(now - 60)),
        ];
        let mut memory: QueryMemoryMap = HashMap::new();
        memory
            .entry("p".into())
            .or_default()
            .insert(AppId::new("pot"), 4);

        let hits = engine.search_docs_at(&docs, "p", Some(&memory), now);
        assert_eq!(hits[0].app_id.as_str(), "pot");
    }

    #[test]
    fn quick_calc_handles_integer_and_decimal_results() {
        assert_eq!(eval_quick_calc("128 * 4").as_deref(), Some("512"));
        assert_eq!(eval_quick_calc("1920 / 16").as_deref(), Some("120"));
        assert_eq!(eval_quick_calc("5 / 2").as_deref(), Some("2.5"));
        assert_eq!(eval_quick_calc("10 / 0"), None);
        assert_eq!(eval_quick_calc("potplayer"), None);
    }

    #[test]
    fn searches_two_thousand_documents_quickly() {
        let engine = SearchEngine::new();
        let mut docs = Vec::with_capacity(2000);
        for i in 0..1999 {
            docs.push(doc(
                &format!("app-{i}"),
                &format!("Utility Tool Number {i}"),
                &["util"],
                (i % 10) as u32,
                None,
            ));
        }
        docs.push(doc(
            "target",
            "PotPlayer Portable",
            &["bfq"],
            40,
            Some(1_700_000_000),
        ));

        let started = std::time::Instant::now();
        let hits = engine.search_docs(&docs, "pot", None);
        let elapsed_ms = started.elapsed().as_millis();
        assert_eq!(hits[0].app_id.as_str(), "target");
        // Guardrail: well under budget even in unoptimized debug builds (< 50ms debug, < 2ms release).
        assert!(elapsed_ms < 50, "2000-item search took {elapsed_ms}ms");
    }

    #[test]
    fn matches_functional_summary_and_chinese_pinyin_keywords() {
        let engine = SearchEngine::new();
        let wiz = doc("wiztree", "WizTree", &[], 0, None).with_functional_meta(
            Some("极速扫描 NTFS 硬盘空间占用并可视化定位大文件"),
            &[
                "查大文件".into(),
                "磁盘分析".into(),
                "清理空间".into(),
                "disk space".into(),
            ],
        );
        let snip = doc("snipaste", "Snipaste", &[], 0, None).with_functional_meta(
            Some("轻量级截图标注与桌面置顶贴图工具"),
            &["截图".into(), "贴图".into(), "screenshot".into()],
        );
        let docs = vec![wiz, snip];

        // Direct Chinese functional query
        let hits_zh = engine.search_docs(&docs, "查大文件", None);
        assert_eq!(hits_zh.len(), 1);
        assert_eq!(hits_zh[0].app_id.as_str(), "wiztree");

        // Chinese Pinyin initials for functional keyword ("cpfx" -> 磁盘分析)
        let hits_py = engine.search_docs(&docs, "cpfx", None);
        assert_eq!(hits_py.len(), 1);
        assert_eq!(hits_py[0].app_id.as_str(), "wiztree");

        // Screenshot query ("jt" -> 截图)
        let hits_jt = engine.search_docs(&docs, "jt", None);
        assert_eq!(hits_jt[0].app_id.as_str(), "snipaste");

        // Long prose summary must NOT cause noisy 2-letter Pinyin initials false hits ("wk" -> 无关)
        let noisy = engine.search_docs(&docs, "yk", None);
        assert!(
            noisy.is_empty(),
            "long summary initials must not produce false subsequence hits: {noisy:?}"
        );
    }

    #[test]
    fn empty_query_ranks_pinned_then_recent_frequent_above_unlaunched_portable_apps() {
        let engine = SearchEngine::new();
        let now = 1_700_000_000;
        let mut unlaunched_high_pe = doc("portable_unused", "Unused Portable", &[], 0, None);
        unlaunched_high_pe.pe_score = 115;
        let recent_once = doc("chrome", "Google Chrome", &[], 1, Some(now - 60));
        let newer_once = doc("vscode", "VS Code", &[], 1, Some(now - 5));
        let frequent = doc("pot", "PotPlayer", &[], 12, Some(now - 600));
        let mut pinned = doc("everything", "Everything", &[], 0, None);
        pinned.pinned = true;

        let hits = engine.search_docs_at(
            &[
                unlaunched_high_pe,
                recent_once,
                newer_once,
                frequent,
                pinned,
            ],
            "",
            None,
            now,
        );
        let order: Vec<&str> = hits.iter().map(|h| h.app_id.as_str()).collect();
        assert_eq!(
            order,
            vec!["everything", "pot", "vscode", "chrome", "portable_unused"]
        );
    }
}

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use sling_core::{AppId, SlingResult};
use sling_search::QueryMemoryMap;

use super::{Store, db_err, unix_now};

impl Store {
    pub fn toggle_pin(&self, app_id: &AppId) -> SlingResult<bool> {
        let current: Option<i64> = self
            .conn
            .query_row(
                "SELECT pinned FROM user_overrides WHERE app_id = ?1",
                params![app_id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let next = current.unwrap_or(0) == 0;
        self.conn
            .execute(
                "INSERT INTO user_overrides (app_id, pinned) VALUES (?1, ?2)
                 ON CONFLICT(app_id) DO UPDATE SET pinned = excluded.pinned",
                params![app_id.as_str(), i64::from(next)],
            )
            .map_err(db_err)?;
        Ok(next)
    }

    pub fn set_hidden(&self, app_id: &AppId, hidden: bool) -> SlingResult<()> {
        self.conn
            .execute(
                "INSERT INTO user_overrides (app_id, hidden) VALUES (?1, ?2)
                 ON CONFLICT(app_id) DO UPDATE SET hidden = excluded.hidden",
                params![app_id.as_str(), i64::from(hidden)],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn update_alias_and_category(
        &self,
        app_id: &AppId,
        aliases: &[String],
        category: Option<&str>,
    ) -> SlingResult<()> {
        let aliases_json = serde_json::to_string(aliases).unwrap_or_else(|_| "[]".into());
        let cat = category.map(str::trim).filter(|c| !c.is_empty());
        self.conn
            .execute(
                "INSERT INTO user_overrides (app_id, aliases_json, category)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(app_id) DO UPDATE SET
                    aliases_json = excluded.aliases_json,
                    category = excluded.category",
                params![app_id.as_str(), aliases_json, cat],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Updates ONLY `user_overrides.category` without touching custom aliases, pin, or hidden flags.
    /// Passing `None` clears the manual override so the app falls back to AI/catalog category.
    pub fn set_app_category(&self, app_id: &AppId, category: Option<&str>) -> SlingResult<()> {
        let cat = category.map(str::trim).filter(|c| !c.is_empty());
        self.conn
            .execute(
                "INSERT INTO user_overrides (app_id, category)
                 VALUES (?1, ?2)
                 ON CONFLICT(app_id) DO UPDATE SET
                    category = excluded.category",
                params![app_id.as_str(), cat],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Clears references to a deleted category ID/names from `user_overrides` and `ai_enrichment`
    /// inside a single transaction so removed groups disappear cleanly.
    pub fn clear_category_references(&mut self, aliases_to_clear: &[&str]) -> SlingResult<()> {
        if aliases_to_clear.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        for raw in aliases_to_clear {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            tx.execute(
                "UPDATE user_overrides SET category = NULL WHERE lower(category) = lower(?1)",
                params![trimmed],
            )
            .map_err(db_err)?;
            tx.execute(
                "UPDATE ai_enrichment SET category = NULL WHERE lower(category) = lower(?1)",
                params![trimmed],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn load_query_memory(&self) -> SlingResult<QueryMemoryMap> {
        let mut stmt = self
            .conn
            .prepare("SELECT normalized_query, app_id, hit_count FROM query_memory")
            .map_err(db_err)?;

        let rows = stmt
            .query_map([], |row| {
                let query: String = row.get(0)?;
                let app_id: String = row.get(1)?;
                let hit_count: i64 = row.get(2)?;
                Ok((query, AppId::new(app_id), hit_count.max(0) as u32))
            })
            .map_err(db_err)?;

        let mut map: QueryMemoryMap = HashMap::new();
        for item in rows {
            let (query, app_id, count) = item.map_err(db_err)?;
            map.entry(query).or_default().insert(app_id, count);
        }
        Ok(map)
    }

    pub fn record_launch(&self, app_id: &AppId, query: Option<&str>) -> SlingResult<()> {
        let now = unix_now();
        self.conn
            .execute(
                "INSERT INTO usage_stats (app_id, launch_count, last_launched_at, frecency_score)
                 VALUES (?1, 1, ?2, 10.0)
                 ON CONFLICT(app_id) DO UPDATE SET
                    launch_count = usage_stats.launch_count + 1,
                    last_launched_at = excluded.last_launched_at,
                    frecency_score = usage_stats.frecency_score + 10.0",
                params![app_id.as_str(), now],
            )
            .map_err(db_err)?;

        if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
            let norm = q.to_lowercase();
            self.conn
                .execute(
                    "INSERT INTO query_memory (normalized_query, app_id, hit_count, last_used_at)
                     VALUES (?1, ?2, 1, ?3)
                     ON CONFLICT(normalized_query, app_id) DO UPDATE SET
                        hit_count = query_memory.hit_count + 1,
                        last_used_at = excluded.last_used_at",
                    params![norm, app_id.as_str(), now],
                )
                .map_err(db_err)?;
            let _ = self.conn.execute(
                "DELETE FROM query_memory
                 WHERE rowid NOT IN (
                     SELECT rowid FROM query_memory ORDER BY last_used_at DESC LIMIT 2000
                 )",
                [],
            );
        }
        Ok(())
    }

    /// Losslessly migrates user equity (`usage_stats`, `query_memory`, `user_overrides` except
    /// `hidden`, and LLM `ai_enrichment`) from deduplicated loser `AppId`s onto their winning
    /// canonical `AppId` inside one atomic transaction.
    ///
    /// Strictly idempotent: migrated rows/fields are cleared on the loser so repeated rescans
    /// never double-count launches or hits, while `hidden` on a loser is deliberately NOT
    /// propagated so hiding a duplicate never hides the winning entry.
    pub fn migrate_merged_user_data(&mut self, merges: &[(AppId, AppId)]) -> SlingResult<()> {
        if merges.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        for (loser, winner) in merges {
            if loser == winner {
                continue;
            }
            let l_id = loser.as_str();
            let w_id = winner.as_str();

            // 1) Usage stats: sum launch_count & frecency_score, keep latest timestamp, delete loser row.
            let loser_usage: Option<(i64, Option<i64>, f64)> = tx
                .query_row(
                    "SELECT launch_count, last_launched_at, frecency_score FROM usage_stats WHERE app_id = ?1",
                    params![l_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(db_err)?;
            if let Some((lc, last_at, frec)) = loser_usage {
                tx.execute(
                    "INSERT INTO usage_stats (app_id, launch_count, last_launched_at, frecency_score)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(app_id) DO UPDATE SET
                        launch_count = usage_stats.launch_count + excluded.launch_count,
                        last_launched_at = CASE
                            WHEN usage_stats.last_launched_at IS NULL THEN excluded.last_launched_at
                            WHEN excluded.last_launched_at IS NULL THEN usage_stats.last_launched_at
                            ELSE MAX(usage_stats.last_launched_at, excluded.last_launched_at)
                        END,
                        frecency_score = usage_stats.frecency_score + excluded.frecency_score",
                    params![w_id, lc, last_at, frec],
                )
                .map_err(db_err)?;
                tx.execute("DELETE FROM usage_stats WHERE app_id = ?1", params![l_id])
                    .map_err(db_err)?;
            }

            // 2) Query memory: sum hit_count & keep latest timestamp per query, then delete loser rows.
            let qm_rows: Vec<(String, i64, i64)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT normalized_query, hit_count, last_used_at FROM query_memory WHERE app_id = ?1",
                    )
                    .map_err(db_err)?;
                let mapped = stmt
                    .query_map(params![l_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(db_err)?;
                let mut out = Vec::new();
                for row in mapped {
                    out.push(row.map_err(db_err)?);
                }
                out
            };
            if !qm_rows.is_empty() {
                for (q, hits, last_used) in qm_rows {
                    tx.execute(
                        "INSERT INTO query_memory (normalized_query, app_id, hit_count, last_used_at)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(normalized_query, app_id) DO UPDATE SET
                            hit_count = query_memory.hit_count + excluded.hit_count,
                            last_used_at = MAX(query_memory.last_used_at, excluded.last_used_at)",
                        params![q, w_id, hits, last_used],
                    )
                    .map_err(db_err)?;
                }
                tx.execute("DELETE FROM query_memory WHERE app_id = ?1", params![l_id])
                    .map_err(db_err)?;
            }

            // 3) User overrides: carry over pin, custom name/aliases/category/tags/cwd (NEVER hidden).
            type OverrideRow = (
                Option<String>,
                String,
                Option<String>,
                String,
                Option<String>,
                i64,
                i64,
            );
            let loser_ov: Option<OverrideRow> = tx
                .query_row(
                    "SELECT custom_name, aliases_json, category, tags_json, custom_cwd, pinned, hidden
                     FROM user_overrides WHERE app_id = ?1",
                    params![l_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                        ))
                    },
                )
                .optional()
                .map_err(db_err)?;

            if let Some((l_name, l_aliases_raw, l_cat, l_tags_raw, l_cwd, l_pinned, l_hidden)) =
                loser_ov
            {
                let l_aliases: Vec<String> =
                    serde_json::from_str(&l_aliases_raw).unwrap_or_default();
                let l_tags: Vec<String> = serde_json::from_str(&l_tags_raw).unwrap_or_default();
                let has_transferable = l_pinned != 0
                    || l_name.as_deref().is_some_and(|s| !s.is_empty())
                    || l_cat.as_deref().is_some_and(|s| !s.is_empty())
                    || l_cwd.as_deref().is_some_and(|s| !s.is_empty())
                    || !l_aliases.is_empty()
                    || !l_tags.is_empty();

                if has_transferable {
                    let winner_ov: Option<OverrideRow> = tx
                        .query_row(
                            "SELECT custom_name, aliases_json, category, tags_json, custom_cwd, pinned, hidden
                             FROM user_overrides WHERE app_id = ?1",
                            params![w_id],
                            |r| {
                                Ok((
                                    r.get(0)?,
                                    r.get(1)?,
                                    r.get(2)?,
                                    r.get(3)?,
                                    r.get(4)?,
                                    r.get(5)?,
                                    r.get(6)?,
                                ))
                            },
                        )
                        .optional()
                        .map_err(db_err)?;

                    let (w_name, w_aliases_raw, w_cat, w_tags_raw, w_cwd, w_pinned, w_hidden) =
                        winner_ov.unwrap_or((None, "[]".into(), None, "[]".into(), None, 0, 0));
                    let mut merged_aliases: Vec<String> =
                        serde_json::from_str(&w_aliases_raw).unwrap_or_default();
                    for a in l_aliases {
                        if !merged_aliases.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                            merged_aliases.push(a);
                        }
                    }
                    let mut merged_tags: Vec<String> =
                        serde_json::from_str(&w_tags_raw).unwrap_or_default();
                    for t in l_tags {
                        if !merged_tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                            merged_tags.push(t);
                        }
                    }
                    let merged_name = w_name.filter(|s| !s.is_empty()).or(l_name);
                    let merged_cat = w_cat.filter(|s| !s.is_empty()).or(l_cat);
                    let merged_cwd = w_cwd.filter(|s| !s.is_empty()).or(l_cwd);
                    let merged_pinned = i64::from(w_pinned != 0 || l_pinned != 0);
                    let merged_aliases_json =
                        serde_json::to_string(&merged_aliases).unwrap_or_else(|_| "[]".into());
                    let merged_tags_json =
                        serde_json::to_string(&merged_tags).unwrap_or_else(|_| "[]".into());

                    tx.execute(
                        "INSERT INTO user_overrides (
                            app_id, custom_name, aliases_json, category, tags_json, custom_cwd, pinned, hidden
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(app_id) DO UPDATE SET
                            custom_name = excluded.custom_name,
                            aliases_json = excluded.aliases_json,
                            category = excluded.category,
                            tags_json = excluded.tags_json,
                            custom_cwd = excluded.custom_cwd,
                            pinned = excluded.pinned",
                        params![
                            w_id,
                            merged_name,
                            merged_aliases_json,
                            merged_cat,
                            merged_tags_json,
                            merged_cwd,
                            merged_pinned,
                            w_hidden,
                        ],
                    )
                    .map_err(db_err)?;

                    if l_hidden == 0 {
                        tx.execute(
                            "DELETE FROM user_overrides WHERE app_id = ?1",
                            params![l_id],
                        )
                        .map_err(db_err)?;
                    } else {
                        tx.execute(
                            "UPDATE user_overrides
                             SET custom_name = NULL, aliases_json = '[]', category = NULL,
                                 tags_json = '[]', custom_cwd = NULL, pinned = 0
                             WHERE app_id = ?1",
                            params![l_id],
                        )
                        .map_err(db_err)?;
                    }
                }
            }

            // 4) Carry over LLM-generated AI enrichment if winner has none or only `offline-catalog`,
            //    and remove the migrated loser LLM row so repeated rescans remain strictly idempotent.
            let loser_ai: Option<(Option<String>, String, String, String, String, i64)> = tx
                .query_row(
                    "SELECT category, summary, keywords_json, source_model, confidence, updated_at
                     FROM ai_enrichment
                     WHERE app_id = ?1 AND source_model != 'offline-catalog'",
                    params![l_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()
                .map_err(db_err)?;
            if let Some((ai_cat, ai_sum, ai_kw, ai_model, ai_conf, ai_ts)) = loser_ai {
                let changed = tx
                    .execute(
                        "INSERT INTO ai_enrichment (
                            app_id, category, summary, keywords_json, source_model, confidence, updated_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(app_id) DO UPDATE SET
                            category = excluded.category,
                            summary = excluded.summary,
                            keywords_json = excluded.keywords_json,
                            source_model = excluded.source_model,
                            confidence = excluded.confidence,
                            updated_at = excluded.updated_at
                         WHERE ai_enrichment.source_model = 'offline-catalog'",
                        params![w_id, ai_cat, ai_sum, ai_kw, ai_model, ai_conf, ai_ts],
                    )
                    .map_err(db_err)?;
                if changed > 0 {
                    tx.execute(
                        "DELETE FROM ai_enrichment WHERE app_id = ?1 AND source_model != 'offline-catalog'",
                        params![l_id],
                    )
                    .map_err(db_err)?;
                }
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_merged_user_data_is_lossless_idempotent_and_never_propagates_hidden() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(&tmp.path().join("sling.db")).unwrap();

        let loser = AppId::new("lnk::wechat");
        let winner = AppId::new("portable::r1::wechat/wechat.exe");

        // User previously pinned, aliased, categorized, launched, AND hid the duplicate Start Menu entry.
        store.toggle_pin(&loser).unwrap();
        store
            .update_alias_and_category(&loser, &["chat".into()], Some("社交"))
            .unwrap();
        store.set_hidden(&loser, true).unwrap();
        store.record_launch(&loser, Some("wx")).unwrap();
        store.record_launch(&loser, Some("wx")).unwrap();

        // Winner also has 1 prior launch and an alias.
        store
            .update_alias_and_category(&winner, &["w".into()], None)
            .unwrap();
        store.record_launch(&winner, Some("wx")).unwrap();

        let merges = vec![(loser.clone(), winner.clone())];
        store.migrate_merged_user_data(&merges).unwrap();
        // Run a second time to verify strict idempotency (zero double-counting).
        store.migrate_merged_user_data(&merges).unwrap();

        let qm = store.load_query_memory().unwrap();
        assert_eq!(qm.get("wx").and_then(|m| m.get(&winner)), Some(&3));
        assert_eq!(qm.get("wx").and_then(|m| m.get(&loser)), None);

        let (lc, pinned, hidden, cat, aliases_raw): (i64, i64, i64, Option<String>, String) = store
            .conn
            .query_row(
                "SELECT u.launch_count, o.pinned, o.hidden, o.category, o.aliases_json
                 FROM user_overrides o
                 JOIN usage_stats u ON o.app_id = u.app_id
                 WHERE o.app_id = ?1",
                params![winner.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(lc, 3);
        assert_eq!(pinned, 1);
        assert_eq!(hidden, 0, "loser hidden flag must NEVER hide winner");
        assert_eq!(cat.as_deref(), Some("社交"));
        let aliases: Vec<String> = serde_json::from_str(&aliases_raw).unwrap();
        assert!(aliases.contains(&"w".to_string()));
        assert!(aliases.contains(&"chat".to_string()));

        // Loser's hidden flag remains preserved if the user ever switches to ExactPathOnly.
        let (l_pinned, l_hidden): (i64, i64) = store
            .conn
            .query_row(
                "SELECT pinned, hidden FROM user_overrides WHERE app_id = ?1",
                params![loser.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(l_pinned, 0);
        assert_eq!(l_hidden, 1);

        // LLM enrichment on loser must upgrade an `offline-catalog` row on winner.
        store
            .upsert_ai_enrichments(&[
                crate::AiEnrichmentRecord {
                    app_id: winner.clone(),
                    category: Some("即时通讯".into()),
                    summary: "offline catalog summary".into(),
                    keywords: vec!["chat".into()],
                    source_model: "offline-catalog".into(),
                    confidence: sling_core::AiConfidence::High,
                },
                crate::AiEnrichmentRecord {
                    app_id: loser.clone(),
                    category: Some("社交沟通".into()),
                    summary: "custom LLM summary".into(),
                    keywords: vec!["wechat".into()],
                    source_model: "qwen2.5:3b".into(),
                    confidence: sling_core::AiConfidence::High,
                },
            ])
            .unwrap();
        store.migrate_merged_user_data(&merges).unwrap();
        let (w_model, w_summary): (String, String) = store
            .conn
            .query_row(
                "SELECT source_model, summary FROM ai_enrichment WHERE app_id = ?1",
                params![winner.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(w_model, "qwen2.5:3b");
        assert_eq!(w_summary, "custom LLM summary");
    }
}

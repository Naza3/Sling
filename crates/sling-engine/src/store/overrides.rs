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
}

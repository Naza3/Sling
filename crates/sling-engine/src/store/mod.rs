mod overrides;
mod pe_cache;
mod schema;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use sling_core::{
    AiConfidence, AppEntry, AppId, IconKey, ScoreBreakdown, SlingError, SlingResult, SourceKind,
};

/// Structured offline-catalog or AI enrichment persisted separately from `user_overrides`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiEnrichmentRecord {
    pub app_id: AppId,
    pub category: Option<String>,
    pub summary: String,
    pub keywords: Vec<String>,
    pub source_model: String,
    pub confidence: AiConfidence,
}

/// Merged view of an indexed application combining discovered metadata,
/// AI/offline enrichment, persistent user overrides, and Frecency usage statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedApp {
    pub entry: AppEntry,
    pub custom_name: Option<String>,
    pub custom_aliases: Vec<String>,
    pub custom_category: Option<String>,
    pub custom_cwd: Option<PathBuf>,
    pub ai_category: Option<String>,
    pub ai_summary: Option<String>,
    pub ai_keywords: Vec<String>,
    pub ai_source_model: Option<String>,
    pub ai_confidence: Option<AiConfidence>,
    pub pinned: bool,
    pub hidden: bool,
    pub launch_count: u32,
    pub last_launched_at: Option<i64>,
    pub frecency_score: f64,
}

impl IndexedApp {
    pub fn display_name(&self) -> &str {
        self.custom_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.entry.name)
    }

    pub fn effective_working_dir(&self) -> &Path {
        self.custom_cwd
            .as_deref()
            .unwrap_or(&self.entry.working_dir)
    }

    /// Strict precedence: `user_overrides > ai_enrichment > discovered_apps`.
    pub fn effective_category(&self) -> Option<&str> {
        self.custom_category
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.ai_category.as_deref().filter(|s| !s.is_empty()))
            .or(self.entry.category.as_deref())
    }

    /// Returns the concise AI/offline functional summary when available, else PE/discovered description.
    pub fn effective_summary(&self) -> &str {
        self.ai_summary
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.entry.description)
    }
}

pub struct Store {
    pub(super) conn: Connection,
}

impl Store {
    pub fn open(db_path: &Path) -> SlingResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| SlingError::IoPath {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(db_path).map_err(db_err)?;
        schema::configure_and_ensure_schema(&conn)?;
        Ok(Self { conn })
    }

    /// Asks SQLite to release as much cached page memory as possible back to the allocator.
    pub fn shrink_memory(&self) {
        let _ = self.conn.execute_batch("PRAGMA shrink_memory;");
    }

    /// Performs a best-effort WAL checkpoint and truncates the `-wal` file back to zero bytes so
    /// cold startups on HDD/SSD never replay multi-megabyte stale WAL frames. Temporarily lowers
    /// `busy_timeout` to 100 ms so an external reader never stalls Sling for 5 seconds.
    pub fn checkpoint_truncate(&self) {
        let _ = self.conn.execute_batch("PRAGMA busy_timeout = 100;");
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let _ = self.conn.execute_batch("PRAGMA busy_timeout = 5000;");
    }

    /// Atomically replaces discovered app metadata while leaving `user_overrides`,
    /// `usage_stats`, and `query_memory` completely untouched.
    pub fn replace_discovered(&mut self, entries: &[AppEntry]) -> SlingResult<()> {
        let now = unix_now();
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM discovered_apps", [])
            .map_err(db_err)?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO discovered_apps (
                        app_id, source_kind, name, subtitle, description,
                        target_path, working_dir, version, aliases_json,
                        category, tags_json, icon_key, pe_score_json,
                        usb_relative, resolved_target, distinct_instance, last_seen_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                )
                .map_err(db_err)?;

            for e in entries {
                let aliases_json =
                    serde_json::to_string(&e.aliases).unwrap_or_else(|_| "[]".into());
                let tags_json = serde_json::to_string(&e.tags).unwrap_or_else(|_| "[]".into());
                let pe_score_json = e.score.as_ref().and_then(|s| serde_json::to_string(s).ok());
                let resolved_target = e
                    .resolved_target
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned());
                stmt.execute(params![
                    e.id.as_str(),
                    source_to_str(e.source),
                    &e.name,
                    &e.subtitle,
                    &e.description,
                    e.target_path.to_string_lossy().as_ref(),
                    e.working_dir.to_string_lossy().as_ref(),
                    e.version.as_deref(),
                    aliases_json,
                    e.category.as_deref(),
                    tags_json,
                    e.icon_key.as_ref().map(|k| k.0.as_str()),
                    pe_score_json.as_deref(),
                    i64::from(e.usb_relative),
                    resolved_target.as_deref(),
                    i64::from(e.distinct_instance),
                    now,
                ])
                .map_err(db_err)?;
            }
        }

        tx.commit().map_err(db_err)?;
        Ok(())
    }

    /// Upserts AI enrichment rows while leaving `user_overrides` completely untouched.
    pub fn upsert_ai_enrichments(&mut self, rows: &[AiEnrichmentRecord]) -> SlingResult<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO ai_enrichment (
                        app_id, category, summary, keywords_json, source_model, confidence, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(db_err)?;
            for row in rows {
                let keywords_json =
                    serde_json::to_string(&row.keywords).unwrap_or_else(|_| "[]".into());
                stmt.execute(params![
                    row.app_id.as_str(),
                    row.category.as_deref(),
                    &row.summary,
                    keywords_json,
                    &row.source_model,
                    row.confidence.as_str(),
                    now,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    /// Replaces stale `offline-catalog` enrichments in a single transaction so updated catalog
    /// classifications propagate to existing SQLite databases while preserving LLM enrichments
    /// (`source_model != 'offline-catalog'`) and `user_overrides`.
    pub fn sync_offline_catalog_enrichments(
        &mut self,
        rows: &[AiEnrichmentRecord],
    ) -> SlingResult<()> {
        let now = unix_now();
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "DELETE FROM ai_enrichment WHERE source_model = 'offline-catalog'",
            [],
        )
        .map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO ai_enrichment (
                        app_id, category, summary, keywords_json, source_model, confidence, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(db_err)?;
            for row in rows {
                let keywords_json =
                    serde_json::to_string(&row.keywords).unwrap_or_else(|_| "[]".into());
                stmt.execute(params![
                    row.app_id.as_str(),
                    row.category.as_deref(),
                    &row.summary,
                    keywords_json,
                    &row.source_model,
                    row.confidence.as_str(),
                    now,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    /// Loads merged discovered apps + AI enrichment + persistent user overrides + usage stats.
    pub fn load_indexed_apps(&self) -> SlingResult<Vec<IndexedApp>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT
                    d.app_id, d.source_kind, d.name, d.subtitle, d.description,
                    d.target_path, d.working_dir, d.version, d.aliases_json,
                    d.category, d.tags_json, d.icon_key, d.pe_score_json, d.usb_relative,
                    o.custom_name, o.aliases_json, o.category, o.custom_cwd,
                    COALESCE(o.pinned, 0), COALESCE(o.hidden, 0),
                    COALESCE(u.launch_count, 0), u.last_launched_at, COALESCE(u.frecency_score, 0.0),
                    a.category, a.summary, a.keywords_json, a.source_model, a.confidence,
                    d.resolved_target, d.distinct_instance
                FROM discovered_apps d
                LEFT JOIN user_overrides o ON d.app_id = o.app_id
                LEFT JOIN usage_stats u ON d.app_id = u.app_id
                LEFT JOIN ai_enrichment a ON d.app_id = a.app_id
                ORDER BY COALESCE(o.pinned, 0) DESC, COALESCE(u.launch_count, 0) DESC, d.name ASC",
            )
            .map_err(db_err)?;

        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let source_str: String = row.get(1)?;
                let aliases_raw: String = row.get(8)?;
                let tags_raw: String = row.get(10)?;
                let icon_key_raw: Option<String> = row.get(11)?;
                let score_raw: Option<String> = row.get(12)?;
                let usb_rel: i64 = row.get(13)?;

                let custom_aliases_raw: Option<String> = row.get(15)?;
                let custom_cwd_raw: Option<String> = row.get(17)?;
                let pinned: i64 = row.get(18)?;
                let hidden: i64 = row.get(19)?;
                let launch_count: i64 = row.get(20)?;
                let last_launched_at: Option<i64> = row.get(21)?;
                let frecency_score: f64 = row.get(22)?;
                let ai_category: Option<String> = row.get(23)?;
                let ai_summary: Option<String> = row.get(24)?;
                let ai_keywords_raw: Option<String> = row.get(25)?;
                let ai_source_model: Option<String> = row.get(26)?;
                let ai_confidence_raw: Option<String> = row.get(27)?;
                let resolved_target_raw: Option<String> = row.get(28)?;
                let distinct_instance: i64 = row.get(29)?;

                let entry = AppEntry {
                    id: AppId::new(id),
                    source: str_to_source(&source_str),
                    name: row.get(2)?,
                    subtitle: row.get(3)?,
                    description: row.get(4)?,
                    target_path: PathBuf::from(row.get::<_, String>(5)?),
                    working_dir: PathBuf::from(row.get::<_, String>(6)?),
                    version: row.get(7)?,
                    aliases: serde_json::from_str(&aliases_raw).unwrap_or_default(),
                    category: row.get(9)?,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    icon_key: icon_key_raw.map(IconKey),
                    score: score_raw
                        .as_deref()
                        .and_then(|raw| serde_json::from_str::<ScoreBreakdown>(raw).ok()),
                    usb_relative: usb_rel != 0,
                    resolved_target: resolved_target_raw
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from),
                    distinct_instance: distinct_instance != 0,
                };

                Ok(IndexedApp {
                    entry,
                    custom_name: row.get(14)?,
                    custom_aliases: custom_aliases_raw
                        .as_deref()
                        .and_then(|raw| serde_json::from_str(raw).ok())
                        .unwrap_or_default(),
                    custom_category: row.get(16)?,
                    custom_cwd: custom_cwd_raw.filter(|s| !s.is_empty()).map(PathBuf::from),
                    ai_category,
                    ai_summary,
                    ai_keywords: ai_keywords_raw
                        .as_deref()
                        .and_then(|raw| serde_json::from_str(raw).ok())
                        .unwrap_or_default(),
                    ai_source_model,
                    ai_confidence: ai_confidence_raw.as_deref().map(AiConfidence::parse_str),
                    pinned: pinned != 0,
                    hidden: hidden != 0,
                    launch_count: launch_count.max(0) as u32,
                    last_launched_at,
                    frecency_score,
                })
            })
            .map_err(db_err)?;

        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(db_err)?);
        }
        Ok(out)
    }
}

pub(super) fn db_err(e: rusqlite::Error) -> SlingError {
    SlingError::Storage(e.to_string())
}

pub(super) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn source_to_str(s: SourceKind) -> &'static str {
    match s {
        SourceKind::Portable => "portable",
        SourceKind::Installed => "installed",
        SourceKind::Scoop => "scoop",
        SourceKind::Uwp => "uwp",
        SourceKind::Command => "command",
    }
}

fn str_to_source(s: &str) -> SourceKind {
    match s {
        "portable" => SourceKind::Portable,
        "installed" => SourceKind::Installed,
        "scoop" => SourceKind::Scoop,
        "uwp" => SourceKind::Uwp,
        "command" => SourceKind::Command,
        _ => SourceKind::Installed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: &str, name: &str) -> AppEntry {
        AppEntry {
            id: AppId::new(id),
            source: SourceKind::Portable,
            name: name.into(),
            subtitle: r"D:\Portable\App\app.exe".into(),
            description: "Sample".into(),
            target_path: PathBuf::from(r"D:\Portable\App\app.exe"),
            working_dir: PathBuf::from(r"D:\Portable\App"),
            version: Some("1.0".into()),
            aliases: vec!["app".into()],
            category: Some("Portable".into()),
            tags: vec!["portable".into()],
            icon_key: None,
            score: Some(ScoreBreakdown {
                pe_gui_points: 40,
                icon_points: 25,
                ..Default::default()
            }),
            usb_relative: true,
            resolved_target: None,
            distinct_instance: false,
        }
    }

    #[test]
    fn rescan_preserves_user_pins_hides_and_usage_stats() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sling.db");
        let mut store = Store::open(&db).unwrap();

        let e1 = sample_entry("portable::r1::pot/pot.exe", "PotPlayer");
        let e2 = sample_entry("portable::r1::aux/aux.exe", "AuxHelper");
        store.replace_discovered(&[e1.clone(), e2.clone()]).unwrap();

        assert!(store.toggle_pin(&e1.id).unwrap());
        store.set_hidden(&e2.id, true).unwrap();
        store.record_launch(&e1.id, Some("pot")).unwrap();

        // Simulate a full rescan overwriting discovered_apps with updated name
        let mut e1_updated = e1.clone();
        e1_updated.name = "PotPlayer 64-bit".into();
        store.replace_discovered(&[e1_updated, e2.clone()]).unwrap();

        let merged = store.load_indexed_apps().unwrap();
        assert_eq!(merged.len(), 2);

        let pot = merged.iter().find(|a| a.entry.id == e1.id).unwrap();
        assert_eq!(pot.display_name(), "PotPlayer 64-bit");
        assert!(pot.pinned, "pin must survive discovery rescan");
        assert_eq!(pot.launch_count, 1, "launch count must survive rescan");

        let aux = merged.iter().find(|a| a.entry.id == e2.id).unwrap();
        assert!(aux.hidden, "blacklist hide must survive discovery rescan");
    }

    #[test]
    fn sync_offline_catalog_refreshes_stale_rows_and_preserves_llm_enrichments() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sling.db");
        let mut store = Store::open(&db).unwrap();

        let fs_viewer = sample_entry("portable::r1::fs/fsviewer.exe", "FastStone Image Viewer");
        let llm_app = sample_entry("portable::r1::custom/tool.exe", "CustomTool");
        let removed_match = sample_entry("portable::r1::fs/resizer.exe", "FastStone Photo Resizer");
        store
            .replace_discovered(&[fs_viewer.clone(), llm_app.clone(), removed_match.clone()])
            .unwrap();

        store
            .upsert_ai_enrichments(&[
                AiEnrichmentRecord {
                    app_id: fs_viewer.id.clone(),
                    category: Some("截图设计".into()),
                    summary: "旧错误分类".into(),
                    keywords: vec!["截图".into()],
                    source_model: "offline-catalog".into(),
                    confidence: AiConfidence::High,
                },
                AiEnrichmentRecord {
                    app_id: removed_match.id.clone(),
                    category: Some("截图设计".into()),
                    summary: "已移除词条".into(),
                    keywords: vec!["截图".into()],
                    source_model: "offline-catalog".into(),
                    confidence: AiConfidence::High,
                },
                AiEnrichmentRecord {
                    app_id: llm_app.id.clone(),
                    category: Some("专业效率".into()),
                    summary: "LLM 生成简介".into(),
                    keywords: vec!["定制".into()],
                    source_model: "gpt-4o-mini".into(),
                    confidence: AiConfidence::Medium,
                },
            ])
            .unwrap();

        store
            .sync_offline_catalog_enrichments(&[
                AiEnrichmentRecord {
                    app_id: fs_viewer.id.clone(),
                    category: Some("图像查看".into()),
                    summary: "极速轻量看图工具".into(),
                    keywords: vec!["看图".into()],
                    source_model: "offline-catalog".into(),
                    confidence: AiConfidence::High,
                },
                AiEnrichmentRecord {
                    app_id: llm_app.id.clone(),
                    category: Some("离线覆盖尝试".into()),
                    summary: "不应覆盖 LLM".into(),
                    keywords: vec![],
                    source_model: "offline-catalog".into(),
                    confidence: AiConfidence::High,
                },
            ])
            .unwrap();

        let apps = store.load_indexed_apps().unwrap();
        let fv = apps.iter().find(|a| a.entry.id == fs_viewer.id).unwrap();
        assert_eq!(fv.effective_category(), Some("图像查看"));
        assert_eq!(fv.ai_summary.as_deref(), Some("极速轻量看图工具"));

        let llm = apps.iter().find(|a| a.entry.id == llm_app.id).unwrap();
        assert_eq!(llm.effective_category(), Some("专业效率"));
        assert_eq!(llm.ai_source_model.as_deref(), Some("gpt-4o-mini"));

        let rem = apps
            .iter()
            .find(|a| a.entry.id == removed_match.id)
            .unwrap();
        assert!(rem.ai_summary.is_none());
    }

    #[test]
    fn reopen_fast_path_heals_missing_table_preserves_future_version_and_shrinks() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sling.db");
        {
            let mut store = Store::open(&db).unwrap();
            let e1 = sample_entry("portable::r1::demo/demo.exe", "Demo");
            store.replace_discovered(&[e1]).unwrap();
            store.checkpoint_truncate();
            store.shrink_memory();
        }
        // WAL file must be truncated back to 0 bytes after checkpoint_truncate.
        let wal_path = db.with_file_name("sling.db-wal");
        if let Ok(meta) = std::fs::metadata(&wal_path) {
            assert_eq!(
                meta.len(),
                0,
                "WAL must truncate to 0 bytes after checkpoint"
            );
        }
        // Reopening existing DB hits fast path and retains data.
        {
            let store = Store::open(&db).unwrap();
            assert_eq!(store.load_indexed_apps().unwrap().len(), 1);
            // Simulate a corrupted legacy DB with user_version=9 and a missing table.
            store
                .conn
                .execute_batch("DROP TABLE ai_enrichment; PRAGMA user_version = 9;")
                .unwrap();
        }
        let healed = Store::open(&db).unwrap();
        assert_eq!(healed.load_indexed_apps().unwrap().len(), 1);
        let ver: i64 = healed
            .conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 9, "schema self-heal must not downgrade user_version");
    }

    #[test]
    fn pe_cache_round_trips_positive_and_negative_entries_across_reopen() {
        use sling_portable::{
            PeArch, PeCacheEntry, PeMetadata, PeScanCache, PeSubsystem, VersionStrings,
        };

        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sling.db");
        let mut store = Store::open(&db).unwrap();

        let cache = PeScanCache::from_records(vec![
            (
                r"d:\portable\app\app.exe".into(),
                PeCacheEntry {
                    file_size: 4096,
                    mtime_ms: 1_700_000_000_123,
                    metadata: Some(PeMetadata {
                        arch: PeArch::X64,
                        subsystem: PeSubsystem::WindowsGui,
                        has_icon_resource: true,
                        version: VersionStrings {
                            product_name: Some("Demo".into()),
                            file_description: Some("Demo Tool".into()),
                            file_version: Some("1.2.3".into()),
                            company_name: Some("Demo Corp".into()),
                        },
                    }),
                },
            ),
            (
                r"d:\portable\app\bad.exe".into(),
                PeCacheEntry {
                    file_size: 12,
                    mtime_ms: 1_700_000_000_456,
                    metadata: None,
                },
            ),
            (
                r"d:\removed\stale.exe".into(),
                PeCacheEntry {
                    file_size: 99,
                    mtime_ms: 1_700_000_000_789,
                    metadata: None,
                },
            ),
        ]);
        assert!(!cache.is_dirty());
        let mut dirty_cache = cache.clone();
        // Preserve `d:\portable` so both positive (`app.exe`) and negative (`bad.exe`) survive
        // while `d:\removed\stale.exe` prunes and flips `dirty = true`.
        dirty_cache.prune_orphaned(&[r"d:\portable".into()]);
        assert!(dirty_cache.is_dirty());
        store.save_pe_cache(&dirty_cache).unwrap();
        drop(store);

        let reopened = Store::open(&db).unwrap();
        let loaded = reopened.load_pe_cache().unwrap();
        assert_eq!(loaded.len(), 2);
        let map: std::collections::HashMap<&str, &PeCacheEntry> = loaded.iter().collect();

        let pos = map[r"d:\portable\app\app.exe"];
        assert_eq!(pos.file_size, 4096);
        assert_eq!(pos.mtime_ms, 1_700_000_000_123);
        let pe = pos.metadata.as_ref().unwrap();
        assert_eq!(pe.arch, PeArch::X64);
        assert_eq!(pe.subsystem, PeSubsystem::WindowsGui);
        assert!(pe.has_icon_resource);
        assert_eq!(pe.version.product_name.as_deref(), Some("Demo"));

        let neg = map[r"d:\portable\app\bad.exe"];
        assert_eq!(neg.file_size, 12);
        assert_eq!(neg.mtime_ms, 1_700_000_000_456);
        assert!(neg.metadata.is_none());
    }

    #[test]
    fn v3_database_upgrades_losslessly_to_latest_and_invalidates_stale_pe_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("legacy_v3.db");

        // Build an exact user_version = 3 database lacking `ai_enrichment.confidence` and `pe_cache.company_name`.
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE portable_roots (
                    root_id TEXT PRIMARY KEY,
                    label TEXT NOT NULL,
                    path TEXT NOT NULL,
                    volume_serial TEXT,
                    max_depth INTEGER NOT NULL DEFAULT 3,
                    enabled INTEGER NOT NULL DEFAULT 1
                );
                CREATE TABLE discovered_apps (
                    app_id TEXT PRIMARY KEY,
                    source_kind TEXT NOT NULL,
                    name TEXT NOT NULL,
                    subtitle TEXT NOT NULL,
                    description TEXT NOT NULL,
                    target_path TEXT NOT NULL,
                    working_dir TEXT NOT NULL,
                    version TEXT,
                    aliases_json TEXT NOT NULL,
                    category TEXT,
                    tags_json TEXT NOT NULL,
                    icon_key TEXT,
                    pe_score_json TEXT,
                    usb_relative INTEGER NOT NULL DEFAULT 0,
                    last_seen_at INTEGER NOT NULL
                );
                CREATE TABLE user_overrides (
                    app_id TEXT PRIMARY KEY,
                    custom_name TEXT,
                    aliases_json TEXT NOT NULL DEFAULT '[]',
                    category TEXT,
                    tags_json TEXT NOT NULL DEFAULT '[]',
                    custom_args_json TEXT,
                    custom_cwd TEXT,
                    pinned INTEGER NOT NULL DEFAULT 0,
                    hidden INTEGER NOT NULL DEFAULT 0,
                    sort_order INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE usage_stats (
                    app_id TEXT PRIMARY KEY,
                    launch_count INTEGER NOT NULL DEFAULT 0,
                    last_launched_at INTEGER,
                    frecency_score REAL NOT NULL DEFAULT 0.0
                );
                CREATE TABLE query_memory (
                    normalized_query TEXT NOT NULL,
                    app_id TEXT NOT NULL,
                    hit_count INTEGER NOT NULL DEFAULT 1,
                    last_used_at INTEGER NOT NULL,
                    PRIMARY KEY (normalized_query, app_id)
                );
                CREATE TABLE ai_enrichment (
                    app_id TEXT PRIMARY KEY,
                    category TEXT,
                    summary TEXT NOT NULL,
                    keywords_json TEXT NOT NULL DEFAULT '[]',
                    source_model TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE pe_cache (
                    path_key TEXT PRIMARY KEY,
                    file_size INTEGER NOT NULL,
                    mtime_ms INTEGER NOT NULL,
                    valid_pe INTEGER NOT NULL,
                    arch_u16 INTEGER NOT NULL,
                    subsystem_u16 INTEGER NOT NULL,
                    has_icon INTEGER NOT NULL,
                    product_name TEXT,
                    file_description TEXT,
                    file_version TEXT
                );
                INSERT INTO discovered_apps (app_id, source_kind, name, subtitle, description, target_path, working_dir, aliases_json, tags_json, last_seen_at)
                    VALUES ('portable::r1::pot/pot.exe', 'portable', 'PotPlayer', 'D:\\P\\pot.exe', 'Player', 'D:\\P\\pot.exe', 'D:\\P', '[]', '[]', 1700000000);
                INSERT INTO user_overrides (app_id, pinned, category, aliases_json)
                    VALUES ('portable::r1::pot/pot.exe', 1, 'media', '[\"pot\"]');
                INSERT INTO ai_enrichment (app_id, category, summary, keywords_json, source_model, updated_at)
                    VALUES ('portable::r1::pot/pot.exe', '影音媒体', '本地视频播放器', '[\"播放\"]', 'qwen', 1700000000);
                INSERT INTO pe_cache (path_key, file_size, mtime_ms, valid_pe, arch_u16, subsystem_u16, has_icon, product_name)
                    VALUES ('d:\\p\\pot.exe', 1024, 1700000000, 1, 34404, 2, 1, 'PotPlayer');
                PRAGMA user_version = 3;",
            )
            .unwrap();
        }

        let store = Store::open(&db).unwrap();
        let ver: i64 = store
            .conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 6, "v3 DB must upgrade cleanly to user_version = 6");

        let apps = store.load_indexed_apps().unwrap();
        assert_eq!(apps.len(), 1);
        let pot = &apps[0];
        assert!(pot.pinned, "user pin must survive v3->v6 upgrade");
        assert!(!pot.entry.distinct_instance);
        assert_eq!(pot.custom_category.as_deref(), Some("media"));
        assert_eq!(pot.ai_summary.as_deref(), Some("本地视频播放器"));
        assert_eq!(
            pot.ai_confidence,
            Some(AiConfidence::High),
            "legacy v3 ai_enrichment rows must default to High confidence"
        );
        assert_eq!(
            store.load_pe_cache().unwrap().len(),
            0,
            "stale v3 pe_cache rows lacking company_name must be invalidated on v4 migration"
        );
    }

    #[test]
    fn distinct_instance_round_trips_through_sqlite_across_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sling.db");
        let mut store = Store::open(&db).unwrap();

        let mut web_app = sample_entry("lnk::webapp", "Bilibili");
        web_app.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        ));
        web_app.distinct_instance = true;
        let regular = sample_entry("lnk::regular", "Firefox");

        store.replace_discovered(&[web_app, regular]).unwrap();
        drop(store);

        let reopened = Store::open(&db).unwrap();
        let loaded = reopened.load_indexed_apps().unwrap();
        let by_id = |id: &str| loaded.iter().find(|a| a.entry.id.as_str() == id).unwrap();
        assert!(
            by_id("lnk::webapp").entry.distinct_instance,
            "distinct_instance = true must persist across SQLite reopen"
        );
        assert!(
            !by_id("lnk::regular").entry.distinct_instance,
            "distinct_instance = false must persist across SQLite reopen"
        );
    }

    #[test]
    fn v5_database_upgrades_to_v6_preserving_pe_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("legacy_v5.db");
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE portable_roots (
                    root_id TEXT PRIMARY KEY,
                    label TEXT NOT NULL,
                    path TEXT NOT NULL,
                    volume_serial TEXT,
                    max_depth INTEGER NOT NULL DEFAULT 3,
                    enabled INTEGER NOT NULL DEFAULT 1
                );
                CREATE TABLE discovered_apps (
                    app_id TEXT PRIMARY KEY,
                    source_kind TEXT NOT NULL,
                    name TEXT NOT NULL,
                    subtitle TEXT NOT NULL,
                    description TEXT NOT NULL,
                    target_path TEXT NOT NULL,
                    working_dir TEXT NOT NULL,
                    version TEXT,
                    aliases_json TEXT NOT NULL,
                    category TEXT,
                    tags_json TEXT NOT NULL,
                    icon_key TEXT,
                    pe_score_json TEXT,
                    usb_relative INTEGER NOT NULL DEFAULT 0,
                    resolved_target TEXT,
                    last_seen_at INTEGER NOT NULL
                );
                CREATE TABLE user_overrides (
                    app_id TEXT PRIMARY KEY,
                    custom_name TEXT,
                    aliases_json TEXT NOT NULL DEFAULT '[]',
                    category TEXT,
                    tags_json TEXT NOT NULL DEFAULT '[]',
                    custom_args_json TEXT,
                    custom_cwd TEXT,
                    pinned INTEGER NOT NULL DEFAULT 0,
                    hidden INTEGER NOT NULL DEFAULT 0,
                    sort_order INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE usage_stats (
                    app_id TEXT PRIMARY KEY,
                    launch_count INTEGER NOT NULL DEFAULT 0,
                    last_launched_at INTEGER,
                    frecency_score REAL NOT NULL DEFAULT 0.0
                );
                CREATE TABLE query_memory (
                    normalized_query TEXT NOT NULL,
                    app_id TEXT NOT NULL,
                    hit_count INTEGER NOT NULL DEFAULT 1,
                    last_used_at INTEGER NOT NULL,
                    PRIMARY KEY (normalized_query, app_id)
                );
                CREATE TABLE ai_enrichment (
                    app_id TEXT PRIMARY KEY,
                    category TEXT,
                    summary TEXT NOT NULL,
                    keywords_json TEXT NOT NULL DEFAULT '[]',
                    source_model TEXT NOT NULL,
                    confidence TEXT NOT NULL DEFAULT 'high',
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE pe_cache (
                    path_key TEXT PRIMARY KEY,
                    file_size INTEGER NOT NULL,
                    mtime_ms INTEGER NOT NULL,
                    valid_pe INTEGER NOT NULL,
                    arch_u16 INTEGER NOT NULL,
                    subsystem_u16 INTEGER NOT NULL,
                    has_icon INTEGER NOT NULL,
                    product_name TEXT,
                    file_description TEXT,
                    file_version TEXT,
                    company_name TEXT
                );
                INSERT INTO discovered_apps (app_id, source_kind, name, subtitle, description, target_path, working_dir, aliases_json, tags_json, resolved_target, last_seen_at)
                    VALUES ('lnk::ff', 'installed', 'Firefox', 'Start Menu', 'Browser', 'C:\\StartMenu\\Firefox.lnk', 'C:\\Program Files\\Mozilla Firefox', '[]', '[]', 'C:\\Program Files\\Mozilla Firefox\\firefox.exe', 1700000000);
                INSERT INTO pe_cache (path_key, file_size, mtime_ms, valid_pe, arch_u16, subsystem_u16, has_icon, product_name, company_name)
                    VALUES ('c:\\program files\\mozilla firefox\\firefox.exe', 2048, 1700000000, 1, 34404, 2, 1, 'Firefox', 'Mozilla');
                PRAGMA user_version = 5;",
            )
            .unwrap();
        }

        let store = Store::open(&db).unwrap();
        let ver: i64 = store
            .conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 6, "v5 DB must upgrade cleanly to user_version = 6");
        let apps = store.load_indexed_apps().unwrap();
        assert_eq!(apps.len(), 1);
        assert!(!apps[0].entry.distinct_instance);
        assert_eq!(
            store.load_pe_cache().unwrap().len(),
            1,
            "v5->v6 migration must preserve existing pe_cache rows"
        );
    }
}

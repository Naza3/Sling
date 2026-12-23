use rusqlite::Connection;
use sling_core::SlingResult;

use super::db_err;

const SCHEMA_TABLES_DDL: &str = "
CREATE TABLE IF NOT EXISTS portable_roots (
    root_id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    path TEXT NOT NULL,
    volume_serial TEXT,
    max_depth INTEGER NOT NULL DEFAULT 3,
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS discovered_apps (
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
    distinct_instance INTEGER NOT NULL DEFAULT 0,
    last_seen_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS user_overrides (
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

CREATE TABLE IF NOT EXISTS usage_stats (
    app_id TEXT PRIMARY KEY,
    launch_count INTEGER NOT NULL DEFAULT 0,
    last_launched_at INTEGER,
    frecency_score REAL NOT NULL DEFAULT 0.0
);

CREATE TABLE IF NOT EXISTS query_memory (
    normalized_query TEXT NOT NULL,
    app_id TEXT NOT NULL,
    hit_count INTEGER NOT NULL DEFAULT 1,
    last_used_at INTEGER NOT NULL,
    PRIMARY KEY (normalized_query, app_id)
);

CREATE TABLE IF NOT EXISTS ai_enrichment (
    app_id TEXT PRIMARY KEY,
    category TEXT,
    summary TEXT NOT NULL,
    keywords_json TEXT NOT NULL DEFAULT '[]',
    source_model TEXT NOT NULL,
    confidence TEXT NOT NULL DEFAULT 'high',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pe_cache (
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
";

/// Configures connection-level PRAGMAs and skips DDL on daily cached startups once
/// `user_version >= 6` and all 7 core tables are verified present in `sqlite_master`.
pub(super) fn configure_and_ensure_schema(conn: &Connection) -> SlingResult<()> {
    conn.execute_batch(
        "
        PRAGMA busy_timeout = 5000;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;
        PRAGMA cache_size = -1000;
        PRAGMA temp_store = MEMORY;
        PRAGMA journal_size_limit = 524288;
        ",
    )
    .map_err(db_err)?;

    let user_version: i64 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(db_err)?;
    let table_count: i64 = if user_version >= 6 {
        conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN (
                'portable_roots', 'discovered_apps', 'user_overrides',
                'usage_stats', 'query_memory', 'ai_enrichment', 'pe_cache'
            );",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0)
    } else {
        0
    };

    if user_version < 6 || table_count != 7 {
        conn.execute_batch("PRAGMA journal_mode = WAL;")
            .map_err(db_err)?;
        conn.execute_batch("BEGIN IMMEDIATE;").map_err(db_err)?;
        let res = (|| -> SlingResult<()> {
            conn.execute_batch(SCHEMA_TABLES_DDL).map_err(db_err)?;
            ensure_column(conn, "discovered_apps", "resolved_target", "TEXT")?;
            ensure_column(
                conn,
                "discovered_apps",
                "distinct_instance",
                "INTEGER NOT NULL DEFAULT 0",
            )?;
            ensure_column(
                conn,
                "ai_enrichment",
                "confidence",
                "TEXT NOT NULL DEFAULT 'high'",
            )?;
            let added_company = ensure_column(conn, "pe_cache", "company_name", "TEXT")?;
            if user_version < 4 || added_company {
                // Invalidate legacy v3 PE cache rows so `company_name` backfills on next scan.
                conn.execute("DELETE FROM pe_cache;", []).map_err(db_err)?;
            }
            if user_version < 6 {
                conn.execute_batch("PRAGMA user_version = 6;")
                    .map_err(db_err)?;
            }
            Ok(())
        })();
        match res {
            Ok(()) => conn.execute_batch("COMMIT;").map_err(db_err)?,
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(err);
            }
        }
    }

    Ok(())
}

fn ensure_column(conn: &Connection, table: &str, col: &str, col_def: &str) -> SlingResult<bool> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table});"))
        .map_err(db_err)?;
    let exists = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err)?
        .filter_map(Result::ok)
        .any(|name| name.eq_ignore_ascii_case(col));
    drop(stmt);
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {col} {col_def};"),
            [],
        )
        .map_err(db_err)?;
        return Ok(true);
    }
    Ok(false)
}

use rusqlite::params;
use sling_core::SlingResult;
use sling_portable::{PeArch, PeCacheEntry, PeMetadata, PeScanCache, PeSubsystem, VersionStrings};

use super::{Store, db_err};

impl Store {
    /// Loads cached PE inspection metadata so unchanged portable binaries skip file opens
    /// and `.rsrc` reads on subsequent rescans.
    pub fn load_pe_cache(&self) -> SlingResult<PeScanCache> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT
                    path_key, file_size, mtime_ms, valid_pe,
                    arch_u16, subsystem_u16, has_icon,
                    product_name, file_description, file_version, company_name
                FROM pe_cache",
            )
            .map_err(db_err)?;

        let rows = stmt
            .query_map([], |row| {
                let path_key: String = row.get(0)?;
                let file_size: i64 = row.get(1)?;
                let mtime_ms: i64 = row.get(2)?;
                let valid_pe: i64 = row.get(3)?;
                let arch_u16: i64 = row.get(4)?;
                let subsystem_u16: i64 = row.get(5)?;
                let has_icon: i64 = row.get(6)?;
                let product_name: Option<String> = row.get(7)?;
                let file_description: Option<String> = row.get(8)?;
                let file_version: Option<String> = row.get(9)?;
                let company_name: Option<String> = row.get(10)?;

                let metadata = (valid_pe != 0).then(|| PeMetadata {
                    arch: PeArch::from_machine(arch_u16.clamp(0, i64::from(u16::MAX)) as u16),
                    subsystem: PeSubsystem::from_u16(
                        subsystem_u16.clamp(0, i64::from(u16::MAX)) as u16
                    ),
                    has_icon_resource: has_icon != 0,
                    version: VersionStrings {
                        product_name,
                        file_description,
                        file_version,
                        company_name,
                    },
                });
                Ok((
                    path_key,
                    PeCacheEntry {
                        file_size: file_size.max(0) as u64,
                        mtime_ms,
                        metadata,
                    },
                ))
            })
            .map_err(db_err)?;

        let mut records = Vec::new();
        for item in rows {
            records.push(item.map_err(db_err)?);
        }
        Ok(PeScanCache::from_records(records))
    }

    /// Atomically replaces persisted PE cache rows when the cache changed during a scan.
    pub fn save_pe_cache(&mut self, cache: &PeScanCache) -> SlingResult<()> {
        if !cache.is_dirty() {
            return Ok(());
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM pe_cache", []).map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO pe_cache (
                        path_key, file_size, mtime_ms, valid_pe,
                        arch_u16, subsystem_u16, has_icon,
                        product_name, file_description, file_version, company_name
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(db_err)?;

            for (path_key, entry) in cache.iter() {
                let file_size = i64::try_from(entry.file_size).unwrap_or(i64::MAX);
                let (valid_pe, arch_u16, subsystem_u16, has_icon, prod, desc, ver, company) =
                    match &entry.metadata {
                        Some(pe) => (
                            1i64,
                            i64::from(pe.arch.to_machine()),
                            i64::from(pe.subsystem.to_u16()),
                            i64::from(pe.has_icon_resource),
                            pe.version.product_name.as_deref(),
                            pe.version.file_description.as_deref(),
                            pe.version.file_version.as_deref(),
                            pe.version.company_name.as_deref(),
                        ),
                        None => (0i64, 0i64, 0i64, 0i64, None, None, None, None),
                    };
                stmt.execute(params![
                    path_key,
                    file_size,
                    entry.mtime_ms,
                    valid_pe,
                    arch_u16,
                    subsystem_u16,
                    has_icon,
                    prod,
                    desc,
                    ver,
                    company,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    /// Upserts cached PE entries without deleting unrelated rows (safe against concurrent rescans).
    pub fn upsert_pe_cache(&mut self, cache: &PeScanCache) -> SlingResult<()> {
        if !cache.is_dirty() {
            return Ok(());
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO pe_cache (
                        path_key, file_size, mtime_ms, valid_pe,
                        arch_u16, subsystem_u16, has_icon,
                        product_name, file_description, file_version, company_name
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(db_err)?;

            for (path_key, entry) in cache.iter() {
                let file_size = i64::try_from(entry.file_size).unwrap_or(i64::MAX);
                let (valid_pe, arch_u16, subsystem_u16, has_icon, prod, desc, ver, company) =
                    match &entry.metadata {
                        Some(pe) => (
                            1i64,
                            i64::from(pe.arch.to_machine()),
                            i64::from(pe.subsystem.to_u16()),
                            i64::from(pe.has_icon_resource),
                            pe.version.product_name.as_deref(),
                            pe.version.file_description.as_deref(),
                            pe.version.file_version.as_deref(),
                            pe.version.company_name.as_deref(),
                        ),
                        None => (0i64, 0i64, 0i64, 0i64, None, None, None, None),
                    };
                stmt.execute(params![
                    path_key,
                    file_size,
                    entry.mtime_ms,
                    valid_pe,
                    arch_u16,
                    subsystem_u16,
                    has_icon,
                    prod,
                    desc,
                    ver,
                    company,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }
}

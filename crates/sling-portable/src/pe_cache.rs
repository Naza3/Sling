use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::Path;
use std::time::UNIX_EPOCH;

use sling_core::{normalize_windows_path, path_has_prefix_normalized};

use crate::pe::{PeMetadata, inspect_pe_file, inspect_pe_file_io};

/// Maximum cached PE file entries persisted across rescans to bound SQLite & heap growth.
pub const MAX_PE_CACHE_ENTRIES: usize = 4_096;

/// Cached PE inspection outcome keyed by normalized path plus `(file_size, mtime_ms)`.
///
/// Storing `Option<PeMetadata>` also caches negative results (genuinely read non-PE / corrupt
/// `.exe` files) while never caching transient OS file-lock/I/O failures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeCacheEntry {
    pub file_size: u64,
    pub mtime_ms: i64,
    pub metadata: Option<PeMetadata>,
}

/// Pure-Rust incremental PE inspection cache backed by filesystem directory-entry metadata
/// (`file_size`, `mtime_ms`), skipping PE header / `.rsrc` file opens for unchanged binaries.
#[derive(Clone, Debug, Default)]
pub struct PeScanCache {
    entries: HashMap<String, PeCacheEntry>,
    seen: HashSet<String>,
    hits: usize,
    misses: usize,
    dirty: bool,
}

impl PeScanCache {
    pub fn from_records(records: Vec<(String, PeCacheEntry)>) -> Self {
        let mut entries = HashMap::with_capacity(records.len().min(MAX_PE_CACHE_ENTRIES));
        for (raw_key, entry) in records.into_iter().take(MAX_PE_CACHE_ENTRIES) {
            if !raw_key.is_empty() {
                entries.insert(raw_key, entry);
            }
        }
        Self {
            entries,
            seen: HashSet::new(),
            hits: 0,
            misses: 0,
            dirty: false,
        }
    }

    /// Resets per-scan tracking (`seen`, `hits`, `misses`) before a new discovery pass so
    /// reusing the same [`PeScanCache`] across multiple rescans prunes deleted binaries accurately.
    pub fn begin_scan(&mut self) {
        self.seen.clear();
        self.hits = 0;
        self.misses = 0;
    }

    /// Returns cached `PeMetadata` when `path`'s `(file_size, mtime_ms)` matches the cached
    /// entry; otherwise opens and parses the PE file once and records the refreshed entry.
    ///
    /// Transient I/O / sharing-violation errors return `None` without poisoning the cache.
    pub fn inspect_or_fetch(
        &mut self,
        path: &Path,
        known_meta: Option<&Metadata>,
    ) -> Option<PeMetadata> {
        let key = normalize_windows_path(path);
        let stamp = known_meta.and_then(file_stamp_from_meta).or_else(|| {
            fs::metadata(path)
                .ok()
                .as_ref()
                .and_then(file_stamp_from_meta)
        });

        let Some((file_size, mtime_ms)) = stamp else {
            return inspect_pe_file(path);
        };
        if key.is_empty() {
            return inspect_pe_file(path);
        }

        self.seen.insert(key.clone());
        if let Some(cached) = self.entries.get(&key)
            && cached.file_size == file_size
            && cached.mtime_ms == mtime_ms
        {
            self.hits += 1;
            return cached.metadata.clone();
        }

        self.misses += 1;
        let Ok(parsed) = inspect_pe_file_io(path) else {
            // Transient file-lock / sharing-violation / read failure: never poison negative cache.
            return None;
        };

        if !self.entries.contains_key(&key) && self.entries.len() >= MAX_PE_CACHE_ENTRIES {
            let evict_key = self
                .entries
                .keys()
                .find(|k| !self.seen.contains(*k))
                .cloned();
            if let Some(victim) = evict_key {
                self.entries.remove(&victim);
                self.dirty = true;
            } else {
                return parsed;
            }
        }

        self.entries.insert(
            key,
            PeCacheEntry {
                file_size,
                mtime_ms,
                metadata: parsed.clone(),
            },
        );
        self.dirty = true;
        parsed
    }

    /// Prunes every entry not seen during the current scan EXCEPT entries residing under
    /// currently configured offline/disabled root prefixes (so deleted apps, removed roots, and
    /// old drive letters of re-lettered USB roots prune automatically without losing cache for
    /// temporarily unplugged drives).
    pub fn prune_orphaned(&mut self, preserved_root_prefixes: &[String]) {
        let before = self.entries.len();
        let seen = &self.seen;
        self.entries.retain(|key, _| {
            if seen.contains(key) {
                return true;
            }
            preserved_root_prefixes
                .iter()
                .any(|root| !root.is_empty() && path_has_prefix_normalized(key, root))
        });
        if self.entries.len() != before {
            self.dirty = true;
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn stats(&self) -> (usize, usize) {
        (self.hits, self.misses)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &PeCacheEntry)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
}

fn file_stamp_from_meta(meta: &Metadata) -> Option<(u64, i64)> {
    let modified = meta.modified().ok()?;
    let mtime_ms = match modified.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).ok()?,
        Err(err) => -i64::try_from(err.duration().as_millis()).ok()?,
    };
    Some((meta.len(), mtime_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::test_util::build_synthetic_pe;

    #[test]
    fn caches_unchanged_pe_and_invalidates_on_size_change() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Demo.exe");
        fs::write(&exe, build_synthetic_pe(2, true, Some("Demo App"))).unwrap();

        let mut cache = PeScanCache::default();
        let first = cache.inspect_or_fetch(&exe, None).unwrap();
        assert_eq!(first.version.product_name.as_deref(), Some("Demo App"));
        assert_eq!(cache.stats(), (0, 1));
        assert!(cache.is_dirty());

        // Second lookup with same file stamp must be a pure cache hit.
        let persisted: Vec<_> = cache
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let mut reloaded = PeScanCache::from_records(persisted);
        let second = reloaded.inspect_or_fetch(&exe, None).unwrap();
        assert_eq!(second, first);
        assert_eq!(reloaded.stats(), (1, 0));
        assert!(!reloaded.is_dirty());

        // Mutating file size invalidates the cached entry immediately.
        let mut updated = build_synthetic_pe(2, true, Some("Demo App v2"));
        updated.extend_from_slice(&[0u8; 64]);
        fs::write(&exe, updated).unwrap();
        let third = reloaded.inspect_or_fetch(&exe, None).unwrap();
        assert_eq!(third.version.product_name.as_deref(), Some("Demo App v2"));
        assert_eq!(reloaded.stats(), (1, 1));
        assert!(reloaded.is_dirty());
    }

    #[test]
    fn caches_negative_non_pe_never_poisons_io_errors_and_prunes_orphaned_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let online_root = tmp.path().join("Online");
        let offline_root = tmp.path().join("OfflineUsb");
        let removed_root = tmp.path().join("RemovedRoot");
        fs::create_dir_all(&online_root).unwrap();

        let bad_exe = online_root.join("junk.exe");
        fs::write(&bad_exe, b"not a valid pe binary").unwrap();
        let locked_or_dir = online_root.join("unreadable.exe");
        fs::create_dir_all(&locked_or_dir).unwrap();
        let dir_meta = fs::metadata(&locked_or_dir).unwrap();

        let gone_key = normalize_windows_path(&online_root.join("deleted.exe"));
        let offline_key = normalize_windows_path(&offline_root.join("usb_app.exe"));
        let removed_key = normalize_windows_path(&removed_root.join("old_app.exe"));

        let mut cache = PeScanCache::from_records(vec![
            (
                gone_key.clone(),
                PeCacheEntry {
                    file_size: 123,
                    mtime_ms: 456,
                    metadata: None,
                },
            ),
            (
                offline_key.clone(),
                PeCacheEntry {
                    file_size: 999,
                    mtime_ms: 888,
                    metadata: None,
                },
            ),
            (
                removed_key.clone(),
                PeCacheEntry {
                    file_size: 777,
                    mtime_ms: 666,
                    metadata: None,
                },
            ),
        ]);

        // Unreadable file (`File::open` fails on directory with PermissionDenied/IsADirectory)
        // must NOT poison the cache.
        assert!(
            cache
                .inspect_or_fetch(&locked_or_dir, Some(&dir_meta))
                .is_none()
        );
        let unreadable_key = normalize_windows_path(&locked_or_dir);
        assert!(
            cache.iter().all(|(k, _)| k != unreadable_key),
            "transient I/O failure must never insert negative cache entry"
        );

        // Genuine non-PE file IS negatively cached.
        assert!(cache.inspect_or_fetch(&bad_exe, None).is_none());
        assert_eq!(cache.stats(), (0, 2));
        assert!(cache.inspect_or_fetch(&bad_exe, None).is_none());
        assert_eq!(cache.stats(), (1, 2));

        cache.prune_orphaned(&[normalize_windows_path(&offline_root)]);
        let keys: HashSet<String> = cache.iter().map(|(k, _)| k.to_string()).collect();
        assert!(keys.contains(&normalize_windows_path(&bad_exe)));
        assert!(!keys.contains(&gone_key), "deleted online entry must prune");
        assert!(
            !keys.contains(&removed_key),
            "removed root entry must prune so cache never leaks"
        );
        assert!(
            keys.contains(&offline_key),
            "unplugged USB root entry must be preserved"
        );
    }

    #[test]
    fn evicts_unseen_entry_when_cache_reaches_capacity() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Fresh.exe");
        fs::write(&exe, build_synthetic_pe(2, true, Some("Fresh"))).unwrap();

        let records: Vec<_> = (0..MAX_PE_CACHE_ENTRIES)
            .map(|i| {
                (
                    format!(r"z:\stale\app_{i}.exe"),
                    PeCacheEntry {
                        file_size: 10,
                        mtime_ms: 10,
                        metadata: None,
                    },
                )
            })
            .collect();
        let mut cache = PeScanCache::from_records(records);
        assert_eq!(cache.len(), MAX_PE_CACHE_ENTRIES);

        cache.begin_scan();
        let parsed = cache.inspect_or_fetch(&exe, None).unwrap();
        assert_eq!(parsed.version.product_name.as_deref(), Some("Fresh"));
        assert_eq!(cache.len(), MAX_PE_CACHE_ENTRIES);
        let fresh_key = normalize_windows_path(&exe);
        assert!(cache.iter().any(|(k, _)| k == fresh_key));
    }
}

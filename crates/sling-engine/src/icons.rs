use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use parking_lot::RwLock;
use sling_core::{IconExtractor, IconKey, SlingError, SlingResult};
use xxhash_rust::xxh3::xxh3_64;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Computes a content-addressed `IconKey` from normalized target path and file `mtime`.
pub fn compute_icon_key(target: &Path) -> IconKey {
    let norm = target.to_string_lossy().to_ascii_lowercase();
    let mtime_secs = fs::metadata(target)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0u64, |d| d.as_secs());

    let mut payload = Vec::with_capacity(norm.len() + 13);
    payload.extend_from_slice(b"v96|");
    payload.extend_from_slice(norm.as_bytes());
    payload.push(b'|');
    payload.extend_from_slice(&mtime_secs.to_le_bytes());
    let hash = xxh3_64(&payload);
    IconKey(format!("{hash:016x}"))
}

/// Thread-safe memory + disk PNG icon cache (`data/cache/icons/<key>.png`).
///
/// UI thread calls [`Self::cached_path`] (fast memory/stat lookup, never extracts),
/// while background workers call [`Self::ensure_cached`] via an [`IconExtractor`].
pub struct IconCache {
    cache_dir: PathBuf,
    mem: RwLock<HashMap<IconKey, PathBuf>>,
    missed: RwLock<HashSet<IconKey>>,
}

impl IconCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            mem: RwLock::new(HashMap::new()),
            missed: RwLock::new(HashSet::new()),
        }
    }

    /// Pure in-memory lookup for the UI thread (zero filesystem syscalls).
    pub fn memory_cached_path(&self, key: &IconKey) -> Option<PathBuf> {
        self.mem.read().get(key).cloned()
    }

    /// Returns `true` if extraction already yielded no icon for this `IconKey` in this session.
    pub fn is_known_missing(&self, key: &IconKey) -> bool {
        self.missed.read().contains(key)
    }

    /// Background helper that populates the in-memory index for icons already cached on disk.
    pub fn warm_from_disk(&self, keys: &[IconKey]) -> usize {
        let mut found = Vec::new();
        {
            let mem = self.mem.read();
            for key in keys {
                if !mem.contains_key(key) {
                    let disk_path = self.png_path(key);
                    if disk_path.is_file() {
                        found.push((key.clone(), disk_path));
                    }
                }
            }
        }
        let count = found.len();
        if count > 0 {
            let mut mem = self.mem.write();
            for (key, path) in found {
                mem.insert(key, path);
            }
        }
        count
    }

    /// Returns the cached PNG path if already present in memory or on disk (background use).
    pub fn cached_path(&self, key: &IconKey) -> Option<PathBuf> {
        if let Some(hit) = self.mem.read().get(key) {
            return Some(hit.clone());
        }
        let disk_path = self.png_path(key);
        if disk_path.is_file() {
            self.mem.write().insert(key.clone(), disk_path.clone());
            return Some(disk_path);
        }
        None
    }

    /// Ensures the icon exists in disk cache, extracting via `extractor` on cache miss.
    pub fn ensure_cached(
        &self,
        target: &Path,
        key: &IconKey,
        extractor: &dyn IconExtractor,
    ) -> SlingResult<Option<PathBuf>> {
        if let Some(existing) = self.cached_path(key) {
            return Ok(Some(existing));
        }
        if self.is_known_missing(key) {
            return Ok(None);
        }

        let Some(png_bytes) = extractor.extract_png(target, key)? else {
            self.missed.write().insert(key.clone());
            return Ok(None);
        };
        if png_bytes.is_empty() {
            self.missed.write().insert(key.clone());
            return Ok(None);
        }

        fs::create_dir_all(&self.cache_dir).map_err(|source| SlingError::IoPath {
            path: self.cache_dir.clone(),
            source,
        })?;

        let final_path = self.png_path(key);
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .cache_dir
            .join(format!("{}.{}.{}.tmp", key.0, std::process::id(), seq));
        fs::write(&tmp_path, &png_bytes).map_err(|source| SlingError::IoPath {
            path: tmp_path.clone(),
            source,
        })?;
        // Best-effort atomic replace (Windows rename fails if dest already appeared concurrently).
        if fs::rename(&tmp_path, &final_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }

        if final_path.is_file() {
            self.mem.write().insert(key.clone(), final_path.clone());
            Ok(Some(final_path))
        } else {
            Ok(None)
        }
    }

    fn png_path(&self, key: &IconKey) -> PathBuf {
        self.cache_dir.join(format!("{}.png", key.0))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingExtractor(AtomicUsize);
    impl IconExtractor for CountingExtractor {
        fn extract_png(&self, _target: &Path, _key: &IconKey) -> SlingResult<Option<Vec<u8>>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Some(b"\x89PNG\r\n\x1a\nMOCK".to_vec()))
        }
    }

    #[test]
    fn extracts_once_and_serves_subsequent_lookups_from_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = IconCache::new(tmp.path().join("icons"));
        let fake_exe = tmp.path().join("demo.exe");
        fs::write(&fake_exe, b"bin").unwrap();

        let key = compute_icon_key(&fake_exe);
        assert!(cache.cached_path(&key).is_none());

        let extractor = CountingExtractor(AtomicUsize::new(0));
        let p1 = cache
            .ensure_cached(&fake_exe, &key, &extractor)
            .unwrap()
            .unwrap();
        let p2 = cache
            .ensure_cached(&fake_exe, &key, &extractor)
            .unwrap()
            .unwrap();
        assert_eq!(p1, p2);
        assert_eq!(extractor.0.load(Ordering::SeqCst), 1);

        // Fresh cache instance reading same disk folder hits disk without re-extracting.
        let reloaded = IconCache::new(tmp.path().join("icons"));
        assert_eq!(reloaded.cached_path(&key), Some(p1));
    }

    struct MissingExtractor(AtomicUsize);
    impl IconExtractor for MissingExtractor {
        fn extract_png(&self, _target: &Path, _key: &IconKey) -> SlingResult<Option<Vec<u8>>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
    }

    #[test]
    fn negative_cache_avoids_retrying_missing_icons_within_session() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = IconCache::new(tmp.path().join("icons"));
        let key = IconKey("missing001".into());
        let extractor = MissingExtractor(AtomicUsize::new(0));

        assert!(!cache.is_known_missing(&key));
        assert!(
            cache
                .ensure_cached(Path::new("no_icon.exe"), &key, &extractor)
                .unwrap()
                .is_none()
        );
        assert!(cache.is_known_missing(&key));
        assert!(
            cache
                .ensure_cached(Path::new("no_icon.exe"), &key, &extractor)
                .unwrap()
                .is_none()
        );
        assert_eq!(extractor.0.load(Ordering::SeqCst), 1);
    }
}

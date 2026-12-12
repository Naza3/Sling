use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use parking_lot::{Mutex, RwLock};
use sling_core::{IconExtractor, IconKey, SlingError, SlingResult};
use xxhash_rust::xxh3::xxh3_64;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);
/// Maximum number of preloaded 64x64 PNG icons kept directly in RAM (~190 KiB typical, 4 MiB hard
/// cap) so first-time reveal & list expansion never stall waiting on a cold or spun-down HDD.
const MAX_IN_MEMORY_ICON_PNGS: usize = 64;
const MAX_SINGLE_ICON_PNG_BYTES: usize = 64 * 1024;

/// Computes a content-addressed `IconKey` from normalized target path and file `mtime`.
pub fn compute_icon_key(target: &Path) -> IconKey {
    let norm = target.to_string_lossy().to_ascii_lowercase();
    let mtime_secs = fs::metadata(target)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0u64, |d| d.as_secs());

    let mut payload = Vec::with_capacity(norm.len() + 13);
    payload.extend_from_slice(b"v64|");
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
    bytes_mem: RwLock<HashMap<IconKey, Arc<[u8]>>>,
    missed: RwLock<HashSet<IconKey>>,
    in_flight: Mutex<HashSet<IconKey>>,
}

struct InFlightGuard<'a> {
    set: &'a Mutex<HashSet<IconKey>>,
    key: IconKey,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.set.lock().remove(&self.key);
    }
}

impl IconCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            mem: RwLock::new(HashMap::new()),
            bytes_mem: RwLock::new(HashMap::new()),
            missed: RwLock::new(HashSet::new()),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    /// Pure in-memory lookup for the UI thread (zero filesystem syscalls).
    pub fn memory_cached_path(&self, key: &IconKey) -> Option<PathBuf> {
        self.mem.read().get(key).cloned()
    }

    /// Pure in-memory preloaded PNG bytes lookup for the UI thread (zero disk I/O).
    pub fn memory_cached_png(&self, key: &IconKey) -> Option<Arc<[u8]>> {
        self.bytes_mem.read().get(key).cloned()
    }

    /// Background helper that preloads up to `MAX_IN_MEMORY_ICON_PNGS` disk-cached PNG icons
    /// into RAM so first-time list expansion renders icons with zero disk seeks.
    pub fn preload_png_bytes(&self, keys: &[IconKey]) -> usize {
        if keys.is_empty() {
            return 0;
        }
        let existing_len = self.bytes_mem.read().len();
        if existing_len >= MAX_IN_MEMORY_ICON_PNGS {
            return 0;
        }
        let remaining = MAX_IN_MEMORY_ICON_PNGS - existing_len;
        let to_read: Vec<(IconKey, PathBuf)> = {
            let mem = self.mem.read();
            let bytes = self.bytes_mem.read();
            let mut batch = Vec::new();
            let mut seen = HashSet::new();
            for key in keys {
                if batch.len() >= remaining {
                    break;
                }
                if !seen.insert(key) || bytes.contains_key(key) {
                    continue;
                }
                if let Some(path) = mem.get(key) {
                    batch.push((key.clone(), path.clone()));
                }
            }
            batch
        };
        if to_read.is_empty() {
            return 0;
        }
        // Perform all file reads off lock so UI readers never block.
        let mut loaded = Vec::with_capacity(to_read.len());
        for (key, path) in to_read {
            if let Ok(raw) = fs::read(&path)
                && !raw.is_empty()
                && raw.len() <= MAX_SINGLE_ICON_PNG_BYTES
            {
                loaded.push((key, Arc::<[u8]>::from(raw)));
            }
        }
        if loaded.is_empty() {
            return 0;
        }
        let mut bytes = self.bytes_mem.write();
        let mut inserted = 0usize;
        for (key, png) in loaded {
            if bytes.len() >= MAX_IN_MEMORY_ICON_PNGS {
                break;
            }
            use std::collections::hash_map::Entry;
            if let Entry::Vacant(slot) = bytes.entry(key) {
                slot.insert(png);
                inserted += 1;
            }
        }
        inserted
    }

    /// Returns `true` if extraction already yielded no icon for this `IconKey` in this session.
    pub fn is_known_missing(&self, key: &IconKey) -> bool {
        self.missed.read().contains(key)
    }

    /// Background helper that populates the in-memory index for icons already cached on disk
    /// using a single lock-free `read_dir` pass instead of N per-file `stat` syscalls.
    pub fn warm_from_disk(&self, keys: &[IconKey]) -> usize {
        if keys.is_empty() {
            return 0;
        }
        let Ok(read_dir) = fs::read_dir(&self.cache_dir) else {
            return 0;
        };
        let wanted: HashSet<&str> = keys.iter().map(|k| k.0.as_str()).collect();
        let mut found = Vec::new();
        // Perform the entire directory walk without holding `self.mem` so UI readers never wait.
        for entry in read_dir.flatten() {
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && wanted.contains(stem)
            {
                found.push((IconKey(stem.to_string()), path));
            }
        }
        if found.is_empty() {
            return 0;
        }
        let mut mem = self.mem.write();
        let mut inserted = 0usize;
        for (key, path) in found {
            use std::collections::hash_map::Entry;
            if let Entry::Vacant(slot) = mem.entry(key) {
                slot.insert(path);
                inserted += 1;
            }
        }
        inserted
    }

    /// Removes orphaned `.png` icons (e.g. legacy `v96|` files after upgrading to `v64|`)
    /// and stray `.tmp` files outside the active live key set.
    pub fn prune_stale_files(&self, live_keys: &HashSet<&str>) -> usize {
        if live_keys.is_empty() {
            return 0;
        }
        let Ok(read_dir) = fs::read_dir(&self.cache_dir) else {
            return 0;
        };
        let pid_segment = format!(".{}.", std::process::id());
        let mut removed = 0usize;
        for entry in read_dir.flatten() {
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let should_remove = if ext.eq_ignore_ascii_case("png") {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|stem| !live_keys.contains(stem))
            } else if ext.eq_ignore_ascii_case("tmp") {
                // Skip active temp files created by this process's concurrent icon writers.
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| !name.contains(&pid_segment))
            } else {
                false
            };
            if should_remove && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        self.mem
            .write()
            .retain(|k, _| live_keys.contains(k.0.as_str()));
        self.bytes_mem
            .write()
            .retain(|k, _| live_keys.contains(k.0.as_str()));
        removed
    }

    /// Compacts internal hash tables after scan/warmup bursts while retaining preloaded top PNGs.
    pub fn shrink_to_fit(&self) {
        self.mem.write().shrink_to_fit();
        self.bytes_mem.write().shrink_to_fit();
        self.missed.write().shrink_to_fit();
        self.in_flight.lock().shrink_to_fit();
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
        // Deduplicate concurrent cold-boot warmup + lazy-viewport requests for the same icon.
        let _guard = {
            let mut inflight = self.in_flight.lock();
            if !inflight.insert(key.clone()) {
                return Ok(None);
            }
            InFlightGuard {
                set: &self.in_flight,
                key: key.clone(),
            }
        };
        // Re-check after acquiring in-flight ownership in case another worker just populated it.
        if let Some(existing) = self.cached_path(key) {
            return Ok(Some(existing));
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
            if png_bytes.len() <= MAX_SINGLE_ICON_PNG_BYTES {
                let mut bytes = self.bytes_mem.write();
                if bytes.len() < MAX_IN_MEMORY_ICON_PNGS && !bytes.contains_key(key) {
                    bytes.insert(key.clone(), Arc::<[u8]>::from(png_bytes));
                }
            }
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

        // Fresh cache instance reading same disk folder hits disk via single read_dir warm-up
        // and skips directories masquerading as `<hash>.png`.
        fs::create_dir_all(tmp.path().join("icons").join("fake_dir.png")).unwrap();
        let reloaded = IconCache::new(tmp.path().join("icons"));
        assert_eq!(
            reloaded.warm_from_disk(&[key.clone(), IconKey("fake_dir".into())]),
            1
        );
        assert_eq!(reloaded.memory_cached_path(&key), Some(p1.clone()));
        assert!(
            reloaded
                .memory_cached_path(&IconKey("fake_dir".into()))
                .is_none()
        );
        assert_eq!(reloaded.preload_png_bytes(std::slice::from_ref(&key)), 1);
        assert_eq!(
            reloaded.memory_cached_png(&key).as_deref(),
            Some(b"\x89PNG\r\n\x1a\nMOCK".as_slice())
        );
        // Orphaned legacy icons and stray .tmp files are pruned cleanly.
        let stale_png = tmp.path().join("icons").join("legacy_v96_dead.png");
        let stale_tmp = tmp.path().join("icons").join("partial.tmp");
        fs::write(&stale_png, b"old").unwrap();
        fs::write(&stale_tmp, b"tmp").unwrap();
        let live: HashSet<&str> = [key.0.as_str()].into_iter().collect();
        assert_eq!(reloaded.prune_stale_files(&live), 2);
        assert!(!stale_png.exists() && !stale_tmp.exists() && p1.exists());
        reloaded.shrink_to_fit();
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

use std::path::PathBuf;
use std::sync::Arc;

use sling_core::{
    AiConfidence, AppEntry, AppId, CategoryDef, PortableRoot, ProviderResult, ResultProvider,
    SlingConfig, SlingError, SlingResult, WebShortcut, default_categories, default_web_shortcuts,
    legacy_synonyms_for_slug, normalize_category_id,
};

use crate::{AiEnrichmentRecord, IndexSnapshot, SlingEngine, lookup_offline_catalog};

impl SlingEngine {
    /// Registers a pluggable [`ResultProvider`] extension (replacing any existing provider with
    /// the same [`ResultProvider::name`] so repeated registration stays idempotent).
    pub fn register_provider(&self, provider: Arc<dyn ResultProvider>) {
        let mut guard = self.providers.write();
        let mut next: Vec<Arc<dyn ResultProvider>> = guard.iter().cloned().collect();
        if let Some(existing) = next.iter_mut().find(|p| p.name() == provider.name()) {
            *existing = provider;
        } else {
            next.push(provider);
        }
        *guard = Arc::from(next);
    }

    /// Unregisters a previously registered [`ResultProvider`] by its [`ResultProvider::name`].
    pub fn unregister_provider(&self, name: &str) -> bool {
        let mut guard = self.providers.write();
        let prev_len = guard.len();
        let next: Vec<Arc<dyn ResultProvider>> =
            guard.iter().filter(|p| p.name() != name).cloned().collect();
        if next.len() == prev_len {
            return false;
        }
        *guard = Arc::from(next);
        true
    }

    /// Lists the names of all registered [`ResultProvider`] extensions in evaluation order.
    pub fn provider_names(&self) -> Vec<&'static str> {
        self.providers.read().iter().map(|p| p.name()).collect()
    }

    /// Queries all registered [`ResultProvider`] extensions via a zero-allocation `Arc` slice
    /// snapshot (built-in Calculator, System Commands, and custom registered providers).
    pub fn query_providers(&self, query: &str) -> Vec<ProviderResult> {
        let providers = Arc::clone(&self.providers.read());
        let mut out = Vec::new();
        for provider in providers.iter() {
            out.extend(provider.query(query));
        }
        out
    }

    /// Queries custom dynamic [`ResultProvider`] extensions (skipping built-in `"calculator"` and
    /// `"system-commands"`, which already have dedicated UI surfaces) for live UI card display.
    pub fn query_custom_providers(&self, query: &str) -> Vec<ProviderResult> {
        if query.trim().is_empty() {
            return Vec::new();
        }
        let providers = Arc::clone(&self.providers.read());
        let mut out = Vec::new();
        for provider in providers.iter() {
            if matches!(provider.name(), "calculator" | "system-commands") {
                continue;
            }
            out.extend(provider.query(query));
            if out.len() >= 6 {
                out.truncate(6);
                break;
            }
        }
        out
    }

    pub fn config(&self) -> SlingConfig {
        self.config.read().clone()
    }

    pub fn save_config(&self, config: SlingConfig) -> SlingResult<()> {
        let _io = self.config_io_lock.lock();
        config.save(&self.paths.config_file)?;
        *self.config.write() = config;
        Ok(())
    }

    /// Atomically mutates and persists `config.toml` under serialized I/O lock without ever
    /// holding `self.config.write()` across disk I/O (Guardrail #3: UI readers never block).
    pub fn update_config(&self, mutate: impl FnOnce(&mut SlingConfig)) -> SlingResult<SlingConfig> {
        let _io = self.config_io_lock.lock();
        let (prev, next) = {
            let mut guard = self.config.write();
            let prev = guard.clone();
            mutate(&mut guard);
            (prev, guard.clone())
        };
        if next == prev {
            return Ok(next);
        }
        if let Err(err) = next.save(&self.paths.config_file) {
            *self.config.write() = prev;
            return Err(err);
        }
        Ok(next)
    }

    /// Applies an ordered in-memory config mutation (zero disk I/O, UI-thread safe).
    /// Call `flush_config()` on a background thread afterward to persist the latest state.
    pub fn update_config_in_memory(&self, mutate: impl FnOnce(&mut SlingConfig)) -> SlingConfig {
        let mut guard = self.config.write();
        mutate(&mut guard);
        guard.clone()
    }

    /// Persists the latest in-memory `SlingConfig` snapshot to `config.toml` under a
    /// serialized I/O lock so concurrent background flushes never clobber newer updates
    /// or race on Windows atomic temp-file replacement.
    pub fn flush_config(&self) -> SlingResult<()> {
        let _io = self.config_io_lock.lock();
        let latest = self.config.read().clone();
        latest.save(&self.paths.config_file)
    }

    /// Registers a portable root directory (from Settings modal or Drag & Drop) and saves `config.toml`.
    pub fn add_portable_root(
        &self,
        label: String,
        path: PathBuf,
        volume_serial: Option<String>,
    ) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            let norm_new = path.to_string_lossy().to_ascii_lowercase();
            if let Some(existing) = cfg
                .portable_roots
                .iter_mut()
                .find(|r| r.path.to_string_lossy().to_ascii_lowercase() == norm_new)
            {
                existing.enabled = true;
                if !label.trim().is_empty() {
                    existing.label = label;
                }
                if volume_serial.is_some() {
                    existing.volume_serial = volume_serial;
                }
            } else {
                let root_id = format!(
                    "root-{:08x}",
                    xxhash_rust::xxh3::xxh3_64(norm_new.as_bytes()) as u32
                );
                let final_label = if label.trim().is_empty() {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Portable")
                        .to_string()
                } else {
                    label
                };
                let max_depth = cfg.max_scan_depth;
                cfg.portable_roots.push(PortableRoot {
                    root_id,
                    label: final_label,
                    path,
                    volume_serial,
                    max_depth,
                    enabled: true,
                });
            }
        })
    }

    pub fn remove_portable_root(&self, root_id: &str) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            cfg.portable_roots.retain(|r| r.root_id != root_id);
        })
    }

    pub fn toggle_portable_root(&self, root_id: &str) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            if let Some(root) = cfg.portable_roots.iter_mut().find(|r| r.root_id == root_id) {
                root.enabled = !root.enabled;
            }
        })
    }

    pub fn watched_portable_dirs(&self) -> Vec<PathBuf> {
        self.config
            .read()
            .portable_roots
            .iter()
            .filter(|r| r.enabled && r.path.is_dir())
            .map(|r| r.path.clone())
            .collect()
    }

    /// Adds or replaces a web search shortcut (matched case-insensitively by `keyword`) and persists.
    pub fn upsert_web_shortcut(&self, shortcut: WebShortcut) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            if let Some(existing) = cfg
                .web_shortcuts
                .iter_mut()
                .find(|s| s.keyword.eq_ignore_ascii_case(&shortcut.keyword))
            {
                *existing = shortcut;
            } else {
                cfg.web_shortcuts.push(shortcut);
            }
        })
    }

    pub fn remove_web_shortcut(&self, keyword: &str) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            cfg.web_shortcuts
                .retain(|s| !s.keyword.eq_ignore_ascii_case(keyword));
        })
    }

    pub fn toggle_web_shortcut(&self, keyword: &str) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            if let Some(s) = cfg
                .web_shortcuts
                .iter_mut()
                .find(|s| s.keyword.eq_ignore_ascii_case(keyword))
            {
                s.enabled = !s.enabled;
            }
        })
    }

    pub fn reset_web_shortcuts(&self) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            cfg.web_shortcuts = default_web_shortcuts();
        })
    }

    /// Adds a custom software category group to `config.toml` so both `Ctrl+G` and AI
    /// classification immediately recognize and organize apps into it.
    pub fn add_category(&self, name: &str, hint: &str) -> SlingResult<(CategoryDef, SlingConfig)> {
        let mut created: Option<CategoryDef> = None;
        let mut rejected = false;
        let cfg = self.update_config(|cfg| {
            if let Some(def) = CategoryDef::new_custom(name, hint, &cfg.categories) {
                created = Some(def.clone());
                cfg.categories.push(def);
            } else {
                rejected = true;
            }
        })?;
        if rejected {
            return Err(SlingError::Platform(
                "Invalid or duplicate category name".into(),
            ));
        }
        let def =
            created.ok_or_else(|| SlingError::Platform("Failed to create category".into()))?;
        Ok((def, cfg))
    }

    /// Reorders `config.categories` by moving the category at `from_idx` to `to_idx`, persisting
    /// atomically so `Ctrl+G`, Fullscreen Launchpad, right-click menus, and `Ctrl+E` update in sync.
    pub fn reorder_category(&self, from_idx: usize, to_idx: usize) -> SlingResult<SlingConfig> {
        self.update_config(|cfg| {
            let len = cfg.categories.len();
            if from_idx < len && to_idx < len && from_idx != to_idx {
                let item = cfg.categories.remove(from_idx);
                cfg.categories.insert(to_idx, item);
            }
        })
    }

    /// Renames a category and/or updates its AI scope hint in place while preserving its stable
    /// `id` so existing manual and AI-assigned apps remain mapped to this group.
    pub fn update_category(
        &self,
        category_id: &str,
        new_name: &str,
        new_hint: &str,
    ) -> SlingResult<(CategoryDef, SlingConfig)> {
        let mut updated: Option<CategoryDef> = None;
        let mut rejected = false;
        let cfg = self.update_config(|cfg| {
            let Some(pos) = cfg
                .categories
                .iter()
                .position(|c| c.id.eq_ignore_ascii_case(category_id))
            else {
                rejected = true;
                return;
            };
            let Some((name, hint)) = CategoryDef::validate_update(
                &cfg.categories[pos].id,
                new_name,
                new_hint,
                &cfg.categories,
            ) else {
                rejected = true;
                return;
            };
            let def = &mut cfg.categories[pos];
            // Preserve bilingual builtin labels if user only edited the AI scope hint,
            // while allowing explicit case-only renames (e.g. "ai tools" -> "AI Tools").
            if def.name_zh != name && def.name_en != name {
                def.name_zh = name.clone();
                def.name_en = name;
            }
            def.hint = hint;
            updated = Some(def.clone());
        })?;
        if rejected {
            return Err(SlingError::Platform(
                "Invalid, duplicate, or unknown category".into(),
            ));
        }
        let def =
            updated.ok_or_else(|| SlingError::Platform("Failed to update category".into()))?;
        Ok((def, cfg))
    }

    /// Removes a category group (built-in or custom) and clears DB references (including legacy
    /// catalog/AI synonyms) so affected apps cleanly fall back to Uncategorized.
    pub fn delete_category(
        &self,
        category_id: &str,
    ) -> SlingResult<(SlingConfig, Arc<IndexSnapshot>)> {
        let mut removed: Option<CategoryDef> = None;
        let cfg = self.update_config(|cfg| {
            if let Some(pos) = cfg
                .categories
                .iter()
                .position(|c| c.id.eq_ignore_ascii_case(category_id))
            {
                removed = Some(cfg.categories.remove(pos));
            }
        })?;
        let mut store = self.store.lock();
        if let Some(def) = removed {
            let mut aliases = vec![def.id.as_str(), def.name_zh.as_str(), def.name_en.as_str()];
            aliases.extend_from_slice(legacy_synonyms_for_slug(&def.id));
            store.clear_category_references(&aliases)?;
        }
        let snap = self.publish_locked(&store, 0)?;
        Ok((cfg, snap))
    }

    /// Restores the default 12 orthogonal category groups, clears references to dropped custom
    /// categories (preventing raw `custom-*` ghosts), and re-syncs offline catalog mappings.
    pub fn reset_default_categories(&self) -> SlingResult<(SlingConfig, Arc<IndexSnapshot>)> {
        let defaults = default_categories();
        let mut dropped: Vec<CategoryDef> = Vec::new();
        let cfg = self.update_config(|cfg| {
            for old in &cfg.categories {
                if !defaults.iter().any(|d| d.id.eq_ignore_ascii_case(&old.id)) {
                    dropped.push(old.clone());
                }
            }
            cfg.categories = defaults.clone();
        })?;
        let current = self.snapshot();
        let entries: Vec<AppEntry> = current.entries.iter().map(|a| a.entry.clone()).collect();
        let offline_rows = build_offline_catalog_records(&entries, &cfg.categories);
        let mut store = self.store.lock();
        if !dropped.is_empty() {
            let mut refs: Vec<&str> = Vec::new();
            for def in &dropped {
                refs.push(def.id.as_str());
                refs.push(def.name_zh.as_str());
                refs.push(def.name_en.as_str());
            }
            store.clear_category_references(&refs)?;
        }
        store.sync_offline_catalog_enrichments(&offline_rows)?;
        let snap = self.publish_locked(&store, 0)?;
        Ok((cfg, snap))
    }

    /// Updates ONLY the manual category override for `app_id` (leaving aliases untouched).
    /// Passing `None` resets to AI / offline-catalog classification.
    pub fn set_app_category(
        &self,
        app_id: &AppId,
        category: Option<&str>,
    ) -> SlingResult<Arc<IndexSnapshot>> {
        let store = self.store.lock();
        store.set_app_category(app_id, category)?;
        self.publish_locked(&store, 0)
    }
}

pub(crate) fn build_offline_catalog_records(
    entries: &[AppEntry],
    active_categories: &[CategoryDef],
) -> Vec<AiEnrichmentRecord> {
    let mut rows = Vec::new();
    for entry in entries {
        if entry.source == sling_core::SourceKind::Command {
            continue;
        }
        // Standalone browser Web Apps / scripts (`distinct_instance = true`) share a host binary
        // like `firefox.exe` or `cmd.exe` and must classify by their own display name instead of
        // inheriting their host browser's offline catalog category.
        let stem = if entry.distinct_instance {
            ""
        } else {
            entry
                .effective_target_path()
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
        };
        let hit = lookup_offline_catalog(&entry.name, stem).or_else(|| {
            // Start Menu `.lnk` shortcuts with arguments store the target `.exe` stem in `aliases`.
            entry
                .aliases
                .iter()
                .find_map(|alias| lookup_offline_catalog(&entry.name, alias))
        });
        if let Some(hit) = hit {
            let normalized_cat = normalize_category_id(hit.category, active_categories);
            rows.push(AiEnrichmentRecord {
                app_id: entry.id.clone(),
                category: normalized_cat,
                summary: hit.summary.to_string(),
                keywords: hit.keywords.iter().map(|&k| k.to_string()).collect(),
                source_model: "offline-catalog".to_string(),
                confidence: AiConfidence::High,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use sling_core::{AppId, SourceKind, default_categories};

    use super::*;

    #[test]
    fn offline_catalog_classifies_distinct_web_apps_by_name_not_host_browser() {
        let mut web_app = AppEntry {
            id: AppId::new("lnk::custom-web"),
            source: SourceKind::Installed,
            name: "Bilibili".into(),
            subtitle: r"Start Menu · C:\Program Files\Mozilla Firefox\firefox.exe".into(),
            description: "Bilibili Web App".into(),
            target_path: PathBuf::from(r"C:\StartMenu\Web Apps\Bilibili.lnk"),
            working_dir: PathBuf::from(r"C:\Program Files\Mozilla Firefox"),
            version: None,
            aliases: Vec::new(),
            category: Some("Installed".into()),
            tags: vec!["installed".into(), "start-menu".into()],
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: Some(PathBuf::from(
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
            )),
            distinct_instance: true,
        };
        let cats = default_categories();
        // Unknown Web App on a browser executable must NOT inherit the browser's offline category.
        assert!(
            build_offline_catalog_records(&[web_app.clone()], &cats).is_empty(),
            "unrecognized distinct Web App must not inherit host browser category"
        );

        // Catalog-known Web App on a browser executable classifies by its own name (`media`), not `network`.
        web_app.name = "Spotify".into();
        let rows = build_offline_catalog_records(&[web_app.clone()], &cats);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].category.as_deref(), Some("media"));

        // Regular browser entry (`distinct_instance = false`) still classifies as `network`.
        web_app.name = "Firefox".into();
        web_app.distinct_instance = false;
        let ff_rows = build_offline_catalog_records(&[web_app], &cats);
        assert_eq!(ff_rows.len(), 1);
        assert_eq!(ff_rows[0].category.as_deref(), Some("network"));
    }

    #[test]
    fn reset_default_categories_preserves_distinct_instance_from_sqlite() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = sling_core::StoragePaths::detect_for_dir(tmp.path()).unwrap();
        let engine = SlingEngine::bootstrap(paths).unwrap();

        let web_app = AppEntry {
            id: AppId::new("lnk::webapp-reset"),
            source: SourceKind::Installed,
            name: "Bilibili".into(),
            subtitle: r"Start Menu · C:\Program Files\Mozilla Firefox\firefox.exe".into(),
            description: "Bilibili Web App".into(),
            target_path: PathBuf::from(r"C:\StartMenu\Web Apps\Bilibili.lnk"),
            working_dir: PathBuf::from(r"C:\Program Files\Mozilla Firefox"),
            version: None,
            aliases: Vec::new(),
            category: Some("Installed".into()),
            tags: vec!["installed".into(), "start-menu".into()],
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: Some(PathBuf::from(
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
            )),
            distinct_instance: true,
        };
        let browser = AppEntry {
            id: AppId::new("lnk::browser-reset"),
            source: SourceKind::Installed,
            name: "Firefox".into(),
            subtitle: r"Start Menu · C:\Program Files\Mozilla Firefox\firefox.exe".into(),
            description: "Firefox".into(),
            target_path: PathBuf::from(r"C:\StartMenu\Firefox.lnk"),
            working_dir: PathBuf::from(r"C:\Program Files\Mozilla Firefox"),
            version: None,
            aliases: vec!["firefox".into()],
            category: Some("Installed".into()),
            tags: vec!["installed".into(), "start-menu".into()],
            icon_key: None,
            score: None,
            usb_relative: false,
            resolved_target: Some(PathBuf::from(
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
            )),
            distinct_instance: false,
        };

        {
            let mut store = engine.store.lock();
            store.replace_discovered(&[web_app, browser]).unwrap();
            engine.publish_locked(&store, 0).unwrap();
        }

        let (_, snap) = engine.reset_default_categories().unwrap();
        let web_loaded = snap
            .entries
            .iter()
            .find(|a| a.entry.id.as_str() == "lnk::webapp-reset")
            .unwrap();
        assert!(web_loaded.entry.distinct_instance);
        assert_eq!(
            web_loaded.ai_category, None,
            "persisted distinct Web App must not inherit host browser category after category reset"
        );
        let browser_loaded = snap
            .entries
            .iter()
            .find(|a| a.entry.id.as_str() == "lnk::browser-reset")
            .unwrap();
        assert_eq!(browser_loaded.ai_category.as_deref(), Some("network"));
    }
}

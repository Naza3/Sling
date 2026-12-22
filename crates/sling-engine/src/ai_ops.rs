use std::path::PathBuf;
use std::sync::Arc;

use sling_core::{JsonHttpClient, SlingResult};

use crate::{
    IndexSnapshot, SlingEngine,
    ai::{self, AiEnrichReport, AiEnrichScope, AiProbeResult},
    store::AiEnrichmentRecord,
};

impl SlingEngine {
    /// Probes the configured (or candidate) AI endpoint via `GET {base_url}/models` off the UI thread.
    pub fn probe_ai_endpoint(
        &self,
        base_url: &str,
        local_only: bool,
        http: &dyn JsonHttpClient,
        api_key: Option<&str>,
    ) -> SlingResult<AiProbeResult> {
        ai::probe_endpoint(base_url, local_only, api_key, http)
    }

    /// Runs privacy-sanitized AI auto-classification & summary enrichment via an OpenAI-compatible
    /// endpoint, persisting each completed batch incrementally so partial progress survives errors.
    pub fn enrich_with_ai(
        &self,
        http: &dyn JsonHttpClient,
        api_key: Option<&str>,
    ) -> SlingResult<(AiEnrichReport, Arc<IndexSnapshot>)> {
        self.enrich_with_ai_scoped(AiEnrichScope::UnenrichedOnly, http, api_key)
    }

    /// Runs privacy-sanitized AI classification for the requested [`AiEnrichScope`], strictly
    /// organizing apps into the user's current `config.categories` groups.
    pub fn enrich_with_ai_scoped(
        &self,
        scope: AiEnrichScope,
        http: &dyn JsonHttpClient,
        api_key: Option<&str>,
    ) -> SlingResult<(AiEnrichReport, Arc<IndexSnapshot>)> {
        let (ai_cfg, categories, portable_roots) = {
            let guard = self.config.read();
            let roots: Vec<PathBuf> = guard
                .portable_roots
                .iter()
                .map(|r| r.path.clone())
                .collect();
            (guard.ai.clone(), guard.categories.clone(), roots)
        };
        let current = self.snapshot();
        let mut pe_cache = self.store.lock().load_pe_cache().unwrap_or_default();
        let candidates = ai::build_sanitized_candidates(
            &current.entries,
            &ai_cfg,
            &categories,
            &portable_roots,
            scope,
            Some(&mut pe_cache),
        );
        // Persist newly parsed PE entries via non-destructive upsert BEFORE HTTP I/O so
        // concurrent rescans can never have their `pe_cache` wiped by a stale snapshot.
        if pe_cache.is_dirty() {
            let _ = self.store.lock().upsert_pe_cache(&pe_cache);
        }

        let report = ai::enrich_candidates_via_http_batched(
            current.entries.len(),
            candidates,
            &ai_cfg,
            &categories,
            http,
            api_key,
            &mut |batch| {
                // Re-validate each record's category against live `config.categories` so a
                // category deleted while HTTP was in flight is never written back into SQLite.
                let live_cats = self.config.read().categories.clone();
                let validated: Vec<AiEnrichmentRecord> = batch
                    .iter()
                    .cloned()
                    .map(|mut rec| {
                        rec.category = rec
                            .category
                            .as_deref()
                            .and_then(|c| sling_core::normalize_category_id(c, &live_cats));
                        rec
                    })
                    .collect();
                let mut store = self.store.lock();
                store.upsert_ai_enrichments(&validated)
            },
        )?;
        let store = self.store.lock();
        let snap = self.publish_locked(&store, 0)?;
        Ok((report, snap))
    }
}

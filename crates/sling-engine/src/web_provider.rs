use std::sync::Arc;

use parking_lot::RwLock;
use sling_core::{
    ProviderResult, ResultProvider, SlingConfig, match_everything_query, match_web_query,
};

/// Built-in live-configurable Web Search & Direct URL [`ResultProvider`].
///
/// Reads `Arc<RwLock<SlingConfig>>` on demand so adding, toggling, or removing search prefixes
/// in Settings takes effect instantaneously with zero re-registration or disk I/O.
pub struct WebSearchProvider {
    config: Arc<RwLock<SlingConfig>>,
}

impl WebSearchProvider {
    pub fn new(config: Arc<RwLock<SlingConfig>>) -> Self {
        Self { config }
    }
}

impl ResultProvider for WebSearchProvider {
    fn name(&self) -> &'static str {
        "web-search"
    }

    fn query(&self, input: &str) -> Vec<ProviderResult> {
        let cfg = self.config.read();
        if !cfg.web_shortcuts_enabled {
            return Vec::new();
        }
        // Yield cleanly to Everything file search if the active input matches its prefix.
        if match_everything_query(input, &cfg.everything).is_some() {
            return Vec::new();
        }
        let Some(hit) = match_web_query(input, &cfg.web_shortcuts) else {
            return Vec::new();
        };
        let (id, title) = if hit.is_direct_url {
            ("web::direct".to_string(), hit.name)
        } else {
            (
                format!("web::{}", hit.keyword),
                format!("{}: {}", hit.name, hit.term),
            )
        };
        vec![ProviderResult::open_url(
            id,
            title,
            hit.url.clone(),
            hit.url,
        )]
    }
}

#[cfg(test)]
mod tests {
    use sling_core::{ProviderAction, WebShortcut};

    use super::*;

    #[test]
    fn resolves_live_web_shortcuts_and_yields_to_everything_prefix() {
        let cfg = Arc::new(RwLock::new(SlingConfig::default()));
        let provider = WebSearchProvider::new(Arc::clone(&cfg));

        let hits = provider.query("gh sling launcher");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "GitHub: sling launcher");
        assert_eq!(
            hits[0].action,
            ProviderAction::OpenUrl("https://github.com/search?q=sling%20launcher".into())
        );

        let direct = provider.query("https://example.com/docs");
        assert_eq!(direct.len(), 1);
        assert_eq!(direct[0].id, "web::direct");

        // Adding a custom shortcut takes effect live without re-registering.
        cfg.write().web_shortcuts.push(WebShortcut {
            keyword: "mdn".into(),
            name: "MDN".into(),
            url_template: "https://developer.mozilla.org/search?q={query}".into(),
            enabled: true,
        });
        let mdn = provider.query("mdn grid");
        assert_eq!(mdn.len(), 1);
        assert_eq!(
            mdn[0].action,
            ProviderAction::OpenUrl("https://developer.mozilla.org/search?q=grid".into())
        );

        // If a web shortcut shares the Everything prefix while Everything is enabled, yield cleanly.
        cfg.write().web_shortcuts.push(WebShortcut {
            keyword: "f".into(),
            name: "Collide".into(),
            url_template: "https://example.com/?q={query}".into(),
            enabled: true,
        });
        assert!(provider.query("f report.pdf").is_empty());

        // Disabling web shortcuts silences all results.
        cfg.write().web_shortcuts_enabled = false;
        assert!(provider.query("gh sling").is_empty());
    }
}

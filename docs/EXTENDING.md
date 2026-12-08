# Extending Sling with Custom `ResultProvider`s

> 中文版：[EXTENDING.zh-CN.md](./EXTENDING.zh-CN.md)

Sling keeps its core focused and ultra-lightweight while offering a clean, pure-Rust extension boundary via [`ResultProvider`](../crates/sling-core/src/traits.rs) so new micro-tools (such as web quick-search prefixes, browser bookmarks, clipboard history, or Everything SDK queries) can be added without bloating the UI thread or breaking workspace isolation.

---

## 1. The Extension Contract

Defined in `crates/sling-core/src/traits.rs`:

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProviderAction {
    #[default]
    Copy,
    OpenUrl(String),
    OpenPath(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderResult {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub copy_text: Option<String>,
    pub action: ProviderAction,
}

pub trait ResultProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn query(&self, input: &str) -> Vec<ProviderResult>;
}
```

### Non-Negotiable Architecture Rules
1. **Pure Rust in `sling-core` / `sling-engine`**: Providers living in `crates/sling-engine/src/providers.rs` (or a submodule under `providers/`) must never import `gpui*`, `windows*`, or `winreg`.
2. **Sub-2 ms Latency on Keystroke**: `ResultProvider::query(&self, input)` is evaluated synchronously on every keystroke. Perform **zero** disk I/O, SQLite queries, or network requests inside `query()`. Preload data into an immutable `Arc<...>` snapshot in the background if needed.
3. **Win32 Isolation**: If executing a provider result requires OS/Win32 APIs (e.g. launching a URL, querying Everything IPC, reading the clipboard), route it via a clean URI scheme (like `sling://cmd/*`) handled inside `crates/sling-win` behind an `AppExecutor` / platform trait.
4. **Bilingual Ready**: Keep provider IDs stable (e.g. `web::gh`) and format user-visible labels/toasts through `crates/sling-ui/src/i18n/` so both Simplified Chinese and English stay synchronized.

---

## 2. Minimal Example: Custom Quick-Search Prefix Provider

> Built-in web shortcuts (`g`, `bd`, `bi`, `gh`, `b`, `zh`, `cr`) and direct `http(s)://` URLs are already powered by `WebSearchProvider` (`crates/sling-engine/src/web_provider.rs`) and editable in **Settings → Extensions**.

Suppose you want `wiki rust` to offer an instant Wikipedia lookup card that opens directly in the default browser via `ProviderAction::OpenUrl`:

```rust
use sling_core::{percent_encode_query, ProviderResult, ResultProvider};

#[derive(Clone, Debug, Default)]
pub struct WikiSearchProvider;

impl ResultProvider for WikiSearchProvider {
    fn name(&self) -> &'static str {
        "wiki-search"
    }

    fn query(&self, input: &str) -> Vec<ProviderResult> {
        let trimmed = input.trim();
        let Some(term) = trimmed.strip_prefix("wiki ").map(str::trim) else {
            return Vec::new();
        };
        if term.is_empty() {
            return Vec::new();
        }
        let encoded = percent_encode_query(term);
        let url = format!("https://en.wikipedia.org/wiki/Special:Search?search={encoded}");
        vec![ProviderResult::open_url(
            "wiki::search",
            format!("Search Wikipedia for \"{term}\""),
            url.clone(),
            url,
        )]
    }
}
```

### Three Integration Patterns

| Pattern | When to Use | Examples in Sling |
| :--- | :--- | :--- |
| **Dynamic `ResultProvider::query`** | Instant computed or actionable cards derived directly from live input text (`Copy`, `OpenUrl`, `OpenPath`) | `CalculatorProvider` (`crates/sling-engine/src/providers.rs`), `WebSearchProvider` (`crates/sling-engine/src/web_provider.rs`) |
| **Indexed `SourceKind::Command` Catalog** | Discoverable commands that benefit from fuzzy/Pinyin matching, Frecency ranking, and Inspector details | `SystemCommandProvider::catalog_entries()` (`crates/sling-engine/src/providers.rs`) |
| **Async Platform Backend Trait** | Sub-millisecond IPC or OS queries that must run off the UI thread with debouncing | `FileSearchBackend` / `EverythingClient` (`crates/sling-win/src/everything/`) |

---

## 3. Wiring & Verification Checklist

1. **Add & register the provider**:
   - Place pure-Rust provider logic in `crates/sling-engine/src/providers.rs` (or a dedicated module like `web_provider.rs` to keep every production file `<= 450` lines).
   - Register it at startup via `engine.register_provider(Arc::new(WikiSearchProvider))` (idempotent by `ResultProvider::name()`, removable via `engine.unregister_provider(name)`, backed by a zero-allocation `Arc<[Arc<dyn ResultProvider>]>` snapshot).
   - Custom providers automatically render as top-of-list interactive cards in `sling-ui` (`provider-card-<id>`) via `engine.query_custom_providers(query)` with unified `↑`/`↓` keyboard navigation across cards and app rows. Clicking or pressing `Enter` executes `ProviderAction::Copy` (copies `copy_text`), `ProviderAction::OpenUrl` (validated by `is_safe_web_url` before shell launch), or `ProviderAction::OpenPath` (validated by `is_safe_local_file_path`) with a bilingual status toast.
2. **Expose localized UI strings** in `crates/sling-ui/src/i18n/` (`mod.rs`, `zh.rs`, `en.rs`, or `commands.rs`)—never leak hardcoded single-language copy from lower crates into English/Chinese UI modes.
3. **Add unit tests** inside `crates/sling-engine` covering prefix boundaries, empty input, and adversarial/malformed inputs.
4. **Add a headless GPUI flow test** in `crates/sling-ui/tests/ui_flows.rs` verifying keyboard invocation, `Esc` dismissal, and both `ZhCn` / `EnUs` modes.
5. **Run the full guardrail gate** before opening a PR:

```powershell
pwsh -File scripts/check-guardrails.ps1
cargo test --workspace
```

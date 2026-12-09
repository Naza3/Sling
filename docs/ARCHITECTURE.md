# Sling Global Architecture Design

> 中文版：[ARCHITECTURE.zh-CN.md](./ARCHITECTURE.zh-CN.md)

## 1. Cargo Workspace Topology (Strict Unidirectional DAG)

```text
                    +-------------------------------+
                    |       apps/sling (bin)        |  Composition root, single-instance,
                    |                               |  hotkey/tray bridge, window lifecycle
                    +-------+---------------+-------+
                            |               |
            +---------------v---+       +---v-------------------+
            |  crates/sling-ui  |       |   crates/sling-win    |  Win32/COM/WinRT: .lnk, UWP,
            |   (gpui-kit UI)   |       |  (Windows Platform)   |  icons, hotkeys, tray, runas/CWD
            +--------+----------+       +-----------+-----------+
                     |                              |
            +--------v------------------------------v-----------+
            |               crates/sling-engine                 |  Orchestrator: concurrent scan,
            |   SQLite(WAL), Arc<IndexSnapshot>, IconPipeline,  |  notify watcher, Frecency writes,
            |   ResultProvider registry, background worker pool |  delta push to GPUI UI
            +--------+------------------------------+-----------+
                     |                              |
      +--------------v----------+       +-----------v-----------+
      |  crates/sling-search    |       | crates/sling-portable |  Pure Rust: PE header parser,
      |  nucleo + Pinyin +      |       | heuristic scorer,     |  appinfo.ini / .sling.toml,
      |  Frecency + Calc        |       | root-relative paths   |  blacklist & volume mapping
      +--------------+----------+       +-----------+-----------+
                     |                              |
                     +--------------+---------------+
                                    v
                    +-------------------------------+
                    |       crates/sling-core       |  Domain types, AppId, traits, config,
                    |   (Zero heavy dependencies)   |  StoragePaths (Standard / Self-Portable)
                    +-------------------------------+
```

### Crate Responsibilities
- **`sling-core`**: Canonical data models (`AppId`, `AppEntry`, `UserOverride`, `SourceKind`, `Category`, `LaunchSpec`, `IconKey`, `SlingConfig`), platform traits (`AppDiscoverer`, `IconExtractor`, `AppExecutor`), `ResultProvider` trait, and `StoragePaths::detect()` (5A portable mode).
- **`sling-portable`**: Pure Rust portable-app classifier. Zero-copy PE header inspection (`pelite` / minimal reader), directory walker with blacklist pruning, explainable `ScoreBreakdown`, PortableApps `appinfo.ini` / Scoop `manifest.json` / `.sling.toml` parsers, and root-relative path / volume serial resolution.
- **`sling-search`**: Pure Rust in-memory search & ranking engine. Precomputed Pinyin + initials per entry, `nucleo-matcher` fuzzy matching with match highlight spans, Frecency decay + `(query -> app_id)` exact memory boost, scope/prefix filtering, and inline calculator evaluator.
- **`sling-win`**: Isolated Windows 10/11 integration (`windows-rs`). Start Menu `.lnk` (`IShellLinkW`), Registry `App Paths`, UWP/MSIX (`shell:AppsFolder` via `IShellItem`), icon extraction (`.lnk` -> PE largest icon -> `IShellItemImageFactory`), `ShellExecuteExW` / `CreateProcessW` with mandatory `CWD` & `runas`, global hotkey (`RegisterHotKey` + optional double-Ctrl hook), cursor-monitor window placement, blur-to-hide, system tray, and named Mutex single-instance guard.
- **`sling-engine`**: Single source of truth and async coordinator.
  - **Read Path (Lock-Free UI)**: Publishes immutable `Arc<IndexSnapshot>` (merged discovered entries + user overrides + prebuilt search structures). UI never touches SQLite or filesystem.
  - **Write Path (Background)**: SQLite WAL persistence, debounced `notify` (`ReadDirectoryChangesW`, 300ms coalesce) incremental rescans, and bounded worker pool for async icon decoding/caching.
- **`sling-ui`**: `gpui-kit` presentation layer. Dual-mode state machine (`SearchList` ⇄ `CategoryGrid`), Linear × Raycast Obsidian/Light themes, bounded scrollable result list (`MAX_RENDERED_ITEMS = 80`), collapsible Inspector drawer, `Ctrl+K` Actions popover, Settings modal, and drag-and-drop onboarding. Uses `gpui_kit::assets::icon_assets!` (~41 UI icons) + pure-memory UI lookup backed by disk-cached PNG app icons.
- **`apps/sling`**: Thin entry point wiring `StoragePaths`, single-instance activation, `sling-engine`, `sling-win` tray/hotkey loop, zero-polling event-driven `AsyncSignalQueue`/`AsyncFlag` dispatch, and pre-warmed hidden `sling-ui` window.

---

## 2. Core Data Flow & Concurrency Model

```text
[Startup < 40ms]
  StoragePaths::detect() -> Load SQLite Snapshot -> Build SearchIndex -> Publish Arc<IndexSnapshot>
  -> Pre-warm hidden GPUI window (ready for instant Alt+Space)
  -> Spawn background reconciliation scan + start notify watcher

[Keystroke < 2ms]
  InputState::Change -> In-memory sling-search query over Arc<IndexSnapshot>
  -> Zero disk/DB I/O -> GPUI diff & GPU redraw

[Icon Load (Zero Scroll Jank)]
  UI requests IconKey -> Memory LRU hit? render
  -> Disk cache hit (data/cache/icons/<hash>.webp)? async decode -> notify
  -> Cache miss? enqueue bounded IconWorker -> extract via sling-win -> write cache -> emit IconReady
```

---

## 3. Portable PE Heuristic Engine (`sling-portable`)

Every candidate `.exe` receives an explainable `ScoreBreakdown` (surfaced in Inspector for easy tuning):
1. **Hard Reject**:
   - Directory segments matching ignore list (`node_modules`, `locales`, `jre`, `resources`, `__pycache__`, `cache`, `temp`, `redist`, `drivers`).
   - File stem matching blacklist (`unins*`, `*setup*`, `*update*`, `*updater*`, `*helper*`, `crashpad*`, `vc_redist*`, `elevate*`, `bugreport*`).
2. **Metadata Override (`+100`)**: Explicitly referenced by `AppInfo/appinfo.ini`, Scoop `manifest.json`, or `.sling.toml`.
3. **PE Header Signals (read first few KB only, never execute)**:
   - `IMAGE_SUBSYSTEM_WINDOWS_GUI`: **`+40`** (`CUI`: `-30` unless marked CLI root / Scoop).
   - Embedded high-res icon resource (`>= 32px`): **`+25`** (no icon: `-20`).
   - Valid `VS_VERSION_INFO` (`ProductName` / `FileDescription` used as clean display name): **`+10`**.
4. **Structural Signals**:
   - File stem matches/contains parent folder name (e.g. `PotPlayer/PotPlayerMini64.exe`): **`+20`**.
   - Depth penalty relative to portable app folder: depth 0/1 **`+15`**, each deeper level **`-10`**.
5. **Selection Rule**: Candidates with `score >= 50` pass; within each app folder, keep top primary candidate plus secondary GUI tools scoring `>= 75` (supports multi-tool suites like Office/Sysinternals).

---

## 4. Storage Layout & SQLite Schema (5A Self-Portable)

### Directory Resolution (`StoragePaths`)
- **Portable Mode**: Activated if `<exe_dir>/portable` file OR `<exe_dir>/data/` directory exists → root = `<exe_dir>/data/`.
- **Standard Mode**: Default → root = `%LOCALAPPDATA%\Sling\`.
- Layout:
  - `config.toml` — Human-readable settings (hotkeys, theme, portable roots, blacklists)
  - `sling.db` — SQLite WAL database
  - `cache/icons/` — Content-addressed (`hash(path + mtime)`) PNG/WebP icons

### Core Tables (Separating Discovery from User Overrides)
- `portable_roots (root_id, label, path, volume_serial, max_depth, enabled)`
- `discovered_apps (app_id, source_kind, name, display_name, target_path, rel_path, root_id, working_dir, args, version, pe_score, icon_key, last_seen_at)`
- `user_overrides (app_id, custom_name, aliases_json, category, tags_json, custom_args, custom_cwd, pinned, hidden, sort_order)`
- `usage_stats (app_id, launch_count, last_launched_at, frecency_score)`
- `query_memory (normalized_query, app_id, hit_count, last_used_at)`

> **Stable `AppId` Design**:
> - Portable items: `portable::<root_id>::<normalized_rel_path>` (survives USB drive-letter changes via `volume_serial` rebinding).
> - Start Menu / Installed: `lnk::<canonical_path_hash>` or `apppath::<exe_name>`.
> - UWP: `uwp::<aumid>`.
> - Scoop: `scoop::<app_name>::<bin_name>`.

---

## 5. Dual-Mode UI State Machine (`2B`)

```text
                Ctrl+G / Header Toggle
  +--------------------+  <==========>  +--------------------------+
  |  Mode: SearchList  |                |  Mode: CategoryGrid      |
  |  - Filter pills    |                |  - Sidebar/Top category  |
  |  - Grouped virtual |                |    groups (Portable dirs |
  |    list            |                |    & custom tags)        |
  |  - Inline Calc/Cmd |                |  - Tactile icon cards    |
  |  - Inspector pane  |                |  - Drag & drop .exe/dir  |
  +--------------------+                +--------------------------+
              \                                      /
               +-------- Shared Overlays -----------+
               |  - Actions Popover (Ctrl+K)        |
               |  - Settings Modal (Ctrl+,)         |
               |  - Edit Alias/Category Dialog      |
               +------------------------------------+
```

---

## 6. Key Architecture Decision Records (ADRs)
- **ADR-01 Single-Process Native GPU (`Rust + gpui-kit` `gpui-fast`)**: Eliminates dual-process IPC lag and double memory footprint (lesson from Wox v2.5 migration off Flutter). Uses `gpui-kit` with `default-features = false, features = ["gpui-fast", "component", "assets"]` to compile exclusively against the `gpui-fast` backend (zero `gpui-pre` build overhead) while embedding `apps/sling/sling.manifest.xml` (`PerMonitorV2`, `SegmentHeap`, `Common-Controls 6.0`) together with `sling.ico` and `VERSIONINFO` in a single host `.res` (`apps/sling/sling.rc`) as required by `gpui-fast`'s `windows-manifest-provided-by-host`.
- **ADR-02 Immutable `Arc<IndexSnapshot>`**: Guarantees sub-2ms keystroke latency and eliminates UI thread contention with background indexing/SQLite writes.
- **ADR-03 Selective `icon_assets!`**: Embeds only ~41 Lucide chrome icons instead of the entire icon set to keep UI assets lean (paired with ADR-18 whole-program Release slimming and memory compaction: `13.45 MiB` static Release binary bundling GPUI/DirectX/ICU4X/SQLite3, `33.98 MB` active Private WS, and `1.24 MB` background tray Private WS).
- **ADR-04 Trait-Isolated `sling-win`**: Keeps all Win32/COM/WinRT unsafe code in one crate so core crates compile in < 2s and run 100% offline tests.
- **ADR-05 Hidden Top-Level Win32 Shell Host (`WinShellHost`)**: Runs `RegisterHotKey` (with live rebinding), `Shell_NotifyIconW` tray menu, and `RegisterWindowMessageW` single-instance wake reception on a dedicated hidden `WS_OVERLAPPED | WS_EX_TOOLWINDOW` Win32 message loop registered via `WNDCLASSEXW` with Sling's big/small icons (top-level rather than `HWND_MESSAGE` so `HWND_BROADCAST` delivers cleanly), bridging UI actions through `LauncherCallbacks` without coupling `sling-ui` to `sling-win`. Process-wide identity is locked via `SetCurrentProcessExplicitAppUserModelID("Sling.Launcher")`, and the main GPUI window always opens hidden first so `NativeWindowHandle::apply_tool_window_style` clears `WS_EX_APPWINDOW` and sets `WS_EX_TOOLWINDOW` before first reveal (zero Taskbar button / Alt+Tab clutter, matching PowerToys Run / Flow Launcher / Listary / uTools) while preserving a transparent `"Sling"` titlebar (`TitlebarOptions`) and both class-level (`GCLP_HICON`/`GCLP_HICONSM`) and window-level (`WM_SETICON`) icons refreshed across reveal and Win10 frame transitions.
- **ADR-06 Pluggable `ResultProvider` Registry & USB Volume Rebinding**: Built-in micro-tools (`CalculatorProvider`, `SystemCommandProvider` routing `sling://cmd/*` to Win32 APIs) and future community extensions register dynamically in `SlingEngine` via `register_provider(Arc<dyn ResultProvider>)` (idempotent by `name()`, discoverable via `provider_names()`, dispatched in `query_providers`); portable root paths are resolved purely in `sling-portable::resolve_root_path` against `VolumeMount` snapshots queried via Win32 `GetVolumeInformationW`.
- **ADR-07 Multi-Arch PE Collapse & Host Matching**: `sling-portable` parses COFF `Machine` (`X86`/`X64`/`Arm64`), drops host-incompatible binaries, and collapses multi-arch siblings inside each portable app folder by canonical stem/subpath while preserving pure 32-bit-only tools and distinct multi-tool suites.
- **ADR-08 User-Session Residency Modes (No Session 0 Service)**: Because Windows Services run in isolated Session 0 (cannot render GPUI, bind user `RegisterHotKey`, or host tray icons) and break 5A USB portability, Sling offers three live-switchable user-session residency modes (`Tray`, `BackgroundSilent`, `OnDemand`) on a single zero-polling process.
- **ADR-09 Privacy-First Offline-Then-API AI Enrichment**: AI metadata lives in a separate `ai_enrichment` SQLite table (`user_overrides > ai_enrichment > discovered_apps`). Built-in offline catalog covers common apps at zero network cost; optional OpenAI-compatible HTTP enrichment (local Ollama/LM Studio or cloud) transmits only redacted `(idx, name, exe, pe_desc)` tuples, supports a hard loopback-only lock, stores API keys encrypted via Windows DPAPI, and pre-indexes keywords+Pinyin for `< 2ms` in-memory functional search.
- **ADR-10 Native Win10/Win11 Client-Area Glass, Theme-Synced Typography & Safe Source-Aware Removal**: Frameless GPUI windows wrap content in `gpui_kit::base::Root::new(...).bg(transparent_black())` so `gpui-component`'s default opaque `RootPlugin` surface never masks the DirectComposition alpha channel, and map all translucent materials to `MicaBackdrop` so DirectX clears to `[0.0; 4]` without invoking `gpui-fast-windows`'s `accent_flags = 0` path. `NativeWindowHandle::apply_backdrop` probes Win11 `DWMWA_SYSTEMBACKDROP_TYPE` first and extends `DwmExtendFrameIntoClientArea(-1)` only on Win11; on Windows 10 (1809–22H2) and `Blur` it keeps zero frame margins (avoiding Win10's opaque titlebar fill and ghost caption `×`), strips `WS_CAPTION | WS_THICKFRAME` and `WS_EX_WINDOWEDGE | WS_EX_DLGMODALFRAME` while preserving exact client rect origin/size (eliminating the 8px L/R/B invisible non-client border that WCA would otherwise blur outside the client area, and restoring it cleanly on `Solid` / Win11 DWM modes), and invokes `SetWindowCompositionAttribute(WCA_ACCENT_POLICY)` with `accent_flags = 2` directly (re-applied after `ShowWindow`). Independent font size (`12–22px`) and UI scale (`75%–150%`) write directly to `Theme::global_mut(cx).font_size`. Right-click context menus anchor to the pointer with automatic viewport edge flipping (`Ctrl+K` stays docked bottom-right), and source-aware uninstall/trash isolates all OS shell/Registry operations inside `sling-win::uninstall` restricting portable Recycle Bin deletion (`SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)`) strictly to the single top-level app directory inside a configured portable root.
- **ADR-11 Dual Launcher Layout Modes, Recent-First Empty Ranking & Click-to-Record Global Hotkey**: `SlingConfig.layout_mode` supports `Standard` (Detail) and `Compact` (Raycast-style single bar). In `Standard`, empty-query ranking in `sling-search` enforces explicit tiers (`pinned +100_000` > `launched/recent +10_000 + frecency*10` tie-broken by `last_launched_at` > unlaunched apps) and `sling-ui` renders a top `最近常用 · RECENT` section right below `置顶常用 · PINNED`. In `Compact`, `NativeWindowHandle::position_and_size_on_cursor_monitor` anchors the window's top Y using the full-height upper-third reference (`anchor_full_h`) while sizing to `compact_bar_logical_height` (with `compute_physical_outer_size` allowing heights down to `44px`), so subsequent `resize_client_logical` (`SWP_NOMOVE`) calls expand strictly downward on input/settings/grid with zero search-bar jump and collapse cleanly when cleared. Global hotkey rebinding uses mouse-down arming on `settings-hotkey-recorder`, sending `WM_SUSPEND_HOTKEY` to temporarily unregister the live Win32 hotkey while installing GPUI's pre-binding `cx.intercept_keystrokes` listener (`sling-ui::hotkey_capture` + `sling-win::hotkey` with OEM key support); any `Esc`, blur, window deactivation, click-outside, or failed `RegisterHotKey` automatically restores the prior hotkey.
- **ADR-12 Rolling File Diagnostics, Complete Bilingual i18n, Supply-Chain Policy & Dual Package Distribution**: Because Windows GUI release builds (`#![windows_subsystem = "windows"]`) detach `stderr`, `sling-core::diagnostics` provides a pure-Rust size-bounded rolling logger (`<root>/logs/sling.log`, `512 KiB` cap + single `.1` rotated backup with lock-safe truncation fallback and single-line/16 KiB sanitization), one-shot startup milestone telemetry (`startup_ready` / `first_scan_done` / `icon_warmup_done`, paired with the zero-dependency `scripts/bench-runtime.ps1` harness using locale-independent Win32 `PROCESS_MEMORY_COUNTERS_EX2` + `GetGuiResources` and `WM_COMMAND` signaling), a global `std::panic::set_hook` crash writer, and a privacy-sanitized `format_diagnostic_summary` formatter (omitting personal paths, usernames, app names, and secrets). UI internationalization uses `LanguagePreference` (`Auto`/`ZhCn`/`EnUs`) in `SlingConfig`, Windows UI display-language probing via `sling-win::detect_system_locale()` (`GetUserPreferredUILanguages` with `GetUserDefaultLocaleName` fallback), compile-time typed `sling-ui::i18n` tables (including `i18n/commands.rs` for localized built-in commands and structured `UninstallKind` toasts), ASCII-safe Scoop confirmation prompts, and atomic `WinShellHost::set_language` synchronization (`shell_host/{mod,tray}.rs`) so both GPUI views and the native Win32 tray menu update live with zero extra crates. `SettingsTab::About` exposes active paths, background-thread Open Data/Logs Folder actions (with temporary `HWND_TOPMOST` yield), and one-click sanitized diagnostic copying. Supply-chain compliance is enforced via `deny.toml` + `.github/workflows/security.yml` (`cargo-deny` + `cargo-audit` across Windows `x64`/`ARM64`). Distribution distinguishes package-manager semantics cleanly: `packaging/scoop/sling.json` targets the self-portable ZIP with `"persist": "data"`, while `packaging/winget/*.yaml` (`InstallerType: zip`, `NestedInstallerType: portable`) targets the Standard ZIP so `winget upgrade` never wipes `%LOCALAPPDATA%\Sling`.
- **ADR-13 Single Focus Authority & Non-Destructive Win32 Backdrop/Focus Pipeline**: Because `gpui-fast-windows`'s `WM_LBUTTONDOWN` handler never invokes Win32 `SetFocus` and `gpui-fast`'s `.track_focus` automatically steals focus on any bubbled `MouseDownEvent` (all mouse buttons), Sling removes `.track_focus` from `sling-root` and centralizes focus ownership in `sling-ui::launcher::focus_ops` (`FocusDomain::{MainSearch, Settings(SettingsTab), HotkeyRecorder, MetadataEditor}`). `modal_focus_handle` attaches strictly to modal cards (`settings-modal-card` / `metadata-modal-card`, keeping `Esc`/`Ctrl+,` alive on input-less `About` tabs and during hotkey recording), `drag-header-handle` uses native `WindowControlArea::Drag` (keeping `search-input` and header buttons true `HTCLIENT`), all modal/popover/search wrappers intercept all mouse buttons via `on_any_mouse_down`, and three self-healing observers (`cx.on_focus_lost`, `cx.on_blur(&search_input)`, `cx.observe_window_activation`) reconcile any drift back to `search_input`. At the Win32 layer (`sling-win::window_ctrl::{backdrop,frame,focus}`), Win11 22H2+ switches among `Acrylic`/`Mica`/`MicaAlt`/`Solid` touch pure DWM attributes with zero `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` churn; all deferred backdrop, resize, topmost, and focus callbacks run outside `&mut App` borrow with generation coalescing (`backdrop_gen`/`resize_gen`/`topmost_gen`/`focus_gen`); and `NativeWindowHandle::ensure_keyboard_focus` / `focus_if_visible` enforce `GetFocus() == hwnd` after frame changes, reveals (including UIPI elevated-foreground fallback), cancelled native dialogs, and external drops.
- **ADR-14 Canonical Cross-Source Deduplication & Lossless User-Equity Migration**: Rather than doing premature raw-path drops inside `sling-win`, Sling centralizes deduplication in `sling-engine::dedup` (`mod.rs`, `signals.rs`, `synonyms.rs`) controlled by `SlingConfig.deduplication_policy` (`PortableFirst` default / `InstalledFirst` / `ExactPathOnly`, zero SQLite schema migration). Discoverers enrich in-memory `AppEntry.{resolved_target, distinct_instance}` signals (`start_menu.rs` isolates Chrome/Edge PWAs, custom browser profiles, and script wrappers while resolving Squirrel `Update.exe --processStart <App.exe>` to the highest semver `app-*` executable; `scoop.rs` parses sibling `.shim` `path = ...`). The 3-stage pipeline runs: (1) exact `AppId` collapse; (2) Tier 1 unconditional physical-path equivalence (stripping `\\?\`, resolving Windows junctions/short paths via cached `fs::canonicalize`); (3) Tier 2 logical equivalence (skipped under `ExactPathOnly`) via a qualifier-aware Disjoint-Set Union (`EditionQualifiers` preserves side-by-side channels like `Insiders`/`Canary`/`Beta`/`Dev` and differing explicit versions like `Python 3.11` vs `3.12` even across transitive bridge nodes) matching 1-app-per-row bilingual synonyms, normalized exe stems, and normalized display names while excluding generic names/stems and `distinct_instance` shortcuts; and (4) policy-driven winner election (`Portable > Scoop > StartMenu > UWP > Registry` or `StartMenu > UWP > Scoop > Portable > Registry`) with bilingual alias fusion (`sling-search` precomputes Hanzi alias Pinyin so absorbed Chinese names match Pinyin queries) and atomic idempotent `Store::migrate_merged_user_data` transferring `usage_stats`, `query_memory`, `pinned`, custom aliases/category/cwd, and LLM enrichment from losers onto winners while deliberately never propagating `hidden`.
- **ADR-15 Zero-Bloat Extensions: Actionable `ResultProvider` & Zero-DLL Everything IPC**: Milestone 6 extends Sling's daily reach with zero resident bloat or third-party binary DLLs: (1) `ProviderResult` gains `ProviderAction::{Copy, OpenUrl, OpenPath}`, guarded end-to-end by `sling_core::is_safe_web_url` (strict `http(s)://`, concrete host, zero whitespace/control chars) and `is_safe_local_file_path` (absolute path, non-`sling://`/non-`shell:`), backed by live-config `WebSearchProvider` (`Arc<RwLock<SlingConfig>>`) and unified keyboard selection across provider cards and app rows; (2) an earlier optional Raw Input double-tap modifier wake prototype (`M6.2`) was retired in M6.7 (`sling-core::double_tap`, `sling-win::shell_host::raw_input`, and `Win32_UI_Input` removed) to keep `WinShellHost` minimal while preserving backward-compatible `config.toml` deserialization; (3) instant NTFS file search (`sling-win::everything::{mod,protocol}`) speaks Voidtools Everything's native `WM_COPYDATA` IPC (`QUERY2W` with distinct-token `QUERYW` fallback across both 1.4 and 1.5a window classes) using `ReplyWindowGuard` (`Box<RefCell<ReplySlot>>`), non-deadlocking `SMTO_ABORTIFHUNG`, UIPI `ChangeWindowMessageFilterEx`, and a 45 ms debounced background worker in `sling-ui::launcher::file_search_{ops,view}` so the UI thread never blocks; and (4) `DedupMergeRecord` is captured atomically inside `store.lock()` onto `IndexSnapshot.dedup_merges` for transparent inspection alongside the new `SettingsTab::Extensions` configuration surface.
- **ADR-16 Zero-Daemon Non-Intrusive Version Update Check**: Rather than shipping a resident updater daemon, timer loop, or third-party HTTP/SemVer crates, Sling checks `GET https://api.github.com/repos/Naza3/Sling/releases/latest` strictly on demand (manual click in Settings → About) or at most once every 7 days (`UpdateConfig.last_checked_epoch_secs`, toggleable via `auto_check_enabled`, with 12h offline retry backoff and >1h forward clock-skew recovery) only when the user opens Settings/About—introducing zero network traffic on startup or daily `Alt+Space` use. `sling-core::update` provides strict SemVer 2.0.0 parsing (leading-zero rejection, overflow-free numeric pre-release ordering, validated `+build` metadata) and a strict canonical release URL allowlist (`https://github.com/Naza3/Sling/releases`, `/latest`, or `/tag/<safe-tag>`, rejecting `%2e%2e` WHATWG traversal, `?`/`#`, and `/download/`); `sling-engine::update` parses GitHub Release JSON and classifies leading HTTP status codes directly from `SlingError::Platform` without response-body spoofing; `sling-win::http::{mod,url}` extends native `WinHttpClient` with `get_json` (fail-closed `REDIRECT_POLICY_NEVER`, mandatory status query verification, 4 KiB error-body cap, 2 MiB 2xx cap, locale-neutral errors); and `sling-ui` (`update_ops.rs` + `about_updates.rs`) promotes in-flight passive checks to manual seamlessly and launches only allowlisted release pages in the default browser.
- **ADR-17 Zero-Daemon Portable Self-Update & Atomic Release Automation (Plan A + Plan B2)**: To give Portable users modern automatic-download + quit-to-install ergonomics without a resident updater service or new external crate downloads, Sling extends ADR-16 behind a pure-Rust `UpdateInstaller` trait (`sling-core::traits` + `sling-core::update_install`) implemented in `sling-win::updater::{mod,sha256,zip_extract,apply,cleanup}` and `sling-win::http::download`:
  - **Transport & Proxy**: `download_bytes_with_redirect_allowlist` enforces `WINHTTP_OPTION_REDIRECT_POLICY_NEVER` with manual max-3-hop validation strictly restricted to `github.com/Naza3/Sling/releases/download/...` and GitHub official release CDN hosts (`objects.githubusercontent.com`, `release-assets.githubusercontent.com`, `github-releases.githubusercontent.com`) with cookies/auth disabled. It inherits Windows system proxy (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`) first and falls back to validated `HTTPS_PROXY`/`HTTP_PROXY` environment variables only on transport errors (caching the active proxy across redirect hops).
  - **Integrity & Extraction**: Downloads both the release ZIP and `SHA256SUMS.txt`, hashes via native Windows CNG (`bcrypt.dll`), parses checksums with BOM stripping and duplicate-conflict rejection, and extracts the single top-level `sling.exe` via pure-Rust `miniz_oxide` + `crc32fast` (already in `Cargo.lock`, zero new lockfile downloads) enforcing EOCD single-disk bounds, Central Directory exact span, strict `entry.uncomp_size <= 64 MiB` deflate cap, CRC-32 match, and host COFF PE (`MZ`/`PE\0\0`/architecture) validation before writing atomically into `<root>/updates/v<ver>/`.
  - **Rollback-Safe Exit-to-Install & Package-Manager Guard**: In 5A Portable mode (when `auto_check_enabled` is on), Sling auto-stages verified updates in the background and surfaces a subtle footer pill + About "Quit & Install" button (Standard writable installs stage on explicit user click; Scoop/WinGet installs—including custom `$SCOOP` roots—never self-overwrite and offer one-click copy of `scoop update sling` / `winget upgrade Naza3.Sling`). Clicking "Quit & Install" re-verifies the staged PE + SHA-256 and spawns staged `sling.exe --apply-update --pid <pid> --target <exe> --sha256 <hex> --parent-created <ft>` before quitting; the helper (`apps/sling/src/runtime.rs` + `updater/apply.rs`) runs before `SingleInstanceGuard`, preserves 5A portable log isolation via `StoragePaths::detect_for_dir`, rejects reparse points / UNC / device / system-root / `CurDir` / `ParentDir` / repeated-separator targets, verifies parent PID creation time (`GetProcessTimes`) against PID reuse while waiting for exit, performs an atomic rename swap with explicit `backed_up` state and retry rollback, re-verifies post-swap SHA-256, strips `\\?\` verbatim prefixes, and relaunches with `--post-update` (which allows a 2.5 s `SingleInstanceGuard` mutex-teardown retry window and cleans up `sling.exe.old` / stale `updates/` directories in a background thread via `updater/cleanup.rs`).
  - **Atomic Release Bumper (`scripts/prepare-release.ps1`)**: Validates SemVer 2.0.0 and calendar dates, updates `Cargo.toml`, `Cargo.lock` (`--offline`), `packaging/scoop/sling.json` (preserving `autoupdate`'s `v$version`), all 4 `packaging/winget/*.yaml` manifests, and archives `[Unreleased]` in `CHANGELOG.md` + `CHANGELOG.zh-CN.md`, runs version-sync tests, previews bilingual release notes, and optionally executes `git commit --only -m "chore(release): release vX.Y.Z"` + annotated tag.
- **ADR-18 Release Binary Slimming, Window-First Cold Start & Low-Memory Virtualized UI (M6.7)**:
  - **Lossless Release Slimming (`32.58 → 13.45 MiB`, `-58.7%`)**: `[profile.release]` uses `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, and `opt-level = "z"` for whole-program dead-code elimination across `gpui-fast`/`gpui-component`/`image`/`sqlite3`/`windows` without UPX or nightly `build-std`, while pinning `[profile.release.package.sling-search]` and `[profile.release.package.sling-portable]` to `opt-level = 3` so fuzzy search and PE parsing keep peak throughput.
  - **Window-First Parallel Startup (`270 → 219 ms` internal / `252.8 ms` wall P50)**: `apps/sling/src/main.rs` + `startup.rs` run `SlingEngine::bootstrap` + `detect_system_locale()` on a parallel `sling-bootstrap` thread overlapped with `gpui_kit::application()` + `gpui_kit::init(cx)` (hiding the ~20 ms engine bootstrap completely behind Windows DirectWrite init), call `Theme::change` before `open_window`, queue `WinShellHost` `Shell_NotifyIconW` (`WM_SET_TRAY_VISIBLE`) asynchronously onto `shell_wnd_proc`, defer `DirectoryWatcher` (`WatcherState` single-mutex handoff) & post-update artifact cleanup past Frame-1, and delay cached-start rescans by a grace window (`900 ms` fg / `150 ms` bg, bypassed immediately on manual rescan). `Store::open` (`store/schema.rs`) skips DDL & WAL header writes when `user_version >= 2` and all 6 core tables exist in `sqlite_master` (wrapping cold/self-heal DDL in `BEGIN IMMEDIATE; ... COMMIT;`), `IconCache::warm_from_disk` performs a lock-free single `read_dir` pass verifying `is_file()`, and `WindowsPlatform::discover` + `SlingEngine::refresh_with_volumes` parallelize independent sources via `std::thread::scope` while preserving deterministic merge order. Remaining ~200 ms cold-start time is strictly Windows DirectWrite + D3D11/DirectComposition device/swapchain initialization.
  - **Viewport Virtualization, `64×64` Lazy Icons & Idle Memory Compaction**: `sling-ui::launcher::list_view` renders Calc cards, Provider cards, section headings, and app rows inside a single `gpui-kit` `v_virtual_list` (`VirtualListScrollHandle`, exact `rem_px`-scaled heights, `.overflow_hidden()`). Icon extraction uses `64×64` PNGs (`v64|` key prefix, `-55.6%` RGBA/GPU atlas footprint, with automatic once-per-session pruning of stale `v96|` files and non-active `.tmp` files), caps startup warmup to top-32 items, and resolves off-screen SearchList & CategoryGrid icons lazily on a scoped STA OS thread deduplicated via `IconCache::in_flight` (`InFlightGuard`). `UiItem` adopts zero-copy `SharedString`, `SearchDocument` compacts vectors (`shrink_to_fit()`), SQLite runs with `cache_size = -1000` + `temp_store = MEMORY` + `wal_checkpoint(PASSIVE)` + `PRAGMA shrink_memory`, `SlingLauncher::prepare_for_hide` symmetrically drops modals/overlays/file-search state and flushes dirty config across all hide paths, and `IdleMemoryCompactor` (`TrimCmd::{Cancel, Schedule}` + cancellable `Task<()>`) shrinks engine/SQLite caches and trims process working set when hidden (`33.98 MB` active Private WS, `1.24 MB` background tray Private WS, `0%` idle CPU, `15.9 ms` P50 wake latency).

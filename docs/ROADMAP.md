# Sling Development Roadmap

> 中文版：[ROADMAP.zh-CN.md](./ROADMAP.zh-CN.md)

Each milestone is independently buildable, testable (`cargo test --workspace`), and shippable for AI-driven incremental development.

## Milestone 0 — Workspace Refactor & Foundation (`[Completed]`)
- [x] Convert repo to 6-crate Cargo Workspace (`apps/sling`, `crates/sling-{core,portable,search,win,engine,ui}`).
- [x] Migrate existing Linear × Raycast UI Demo cleanly into `sling-ui` + `apps/sling`.
- [x] Replace `AllAssets` with `gpui_kit::assets::icon_assets!` selective UI icons.
- [x] Implement `StoragePaths` (5A Self-Portable detection) & `SlingConfig` (`config.toml`) in `sling-core`.
- [x] Configure release profile (`lto = "thin"`, `strip = "symbols"`) and verify `cargo clippy` + `cargo test` green.

## Milestone 1 — Real Discovery & Portable PE Engine (`[Completed]` · `V1 Core`)
- [x] Implement `sling-portable`: PE header reader (`Subsystem`, icon resource check, `VersionInfo`), heuristic `ScoreBreakdown`, blacklist filters, and offline unit test suite.
- [x] Implement `sling-win` discoverers: Start Menu `.lnk`, Registry `App Paths`, UWP/MSIX (`shell:AppsFolder`), Scoop (`apps`/`shims`).
- [x] Implement `sling-engine`: SQLite (WAL) schema, discovered vs. user-override merge, `Arc<IndexSnapshot>` publisher, `notify` debounced watcher.
- [x] Connect `sling-ui` to live `IndexSnapshot` (replacing mock sample data).

## Milestone 2 — Search Brain, Async Native Icons & Real Launch (`[Completed]` · `V1 Usable`)
- [x] Implement `sling-search`: `nucleo-matcher` fuzzy matching + highlight spans, Chinese Pinyin (full + initials + polyphones), Frecency decay + `(query -> app_id)` memory.
- [x] Implement `sling-win` icon extractor + `sling-engine` async memory/disk PNG icon pipeline.
- [x] Implement `sling-win` executor: portable-safe `CWD`, custom args, `runas` admin elevation, open containing folder.
- [x] Wire persistent `Ctrl+K` actions: Pin, Hide (blacklist), Edit Alias/Category (`Ctrl+E`), Copy Path.

## Milestone 3 — Windows Native Ergonomics (`[Completed]` · `V1.0 Ship`)
- [x] Pre-warmed hidden window (`--background`) + global hotkey (`Alt+Space` & customizable parser).
- [x] Active cursor-monitor upper-third positioning + Win11 rounded corners + blur-to-hide + crisp multi-DPI support.
- [x] Native system tray icon/menu, single-instance named Mutex (re-launch wakes existing window), optional launch-at-startup (`HKCU\...\Run`).
- [x] 2,000-item search latency guardrail test & Release profile audit.

## Milestone 4 — Dual-Mode Category Grid & Power Features (`[Completed]` · `V1.5 / V2`)
- [x] Implement **Portable Category Grid Drawer (`Ctrl+G`)** with auto folder/tag grouping & drag-and-drop `.exe`/folder onboarding.
- [x] Built-in Settings view (`Ctrl+,`): manage portable roots, blacklists, hotkey, theme, auto-start.
- [x] Portable metadata specs (`appinfo.ini`, `manifest.json`, `.sling.toml`) + USB volume serial relative-path rebinding.
- [x] Built-in `ResultProvider` micro-tools: Instant Calculator, System Commands (Lock/Sleep/Restart Explorer/Empty Recycle Bin), Rescan.
- [x] `gpui-kit` headless UI integration test suite covering search, `Ctrl+K`, and `Ctrl+G` flows.

## Verified Release Audit (M0–M4 Complete)
| Check | Result |
| --- | --- |
| Formatting & Lints | `pwsh -File scripts/check-guardrails.ps1` clean (`undocumented_unsafe_blocks = "deny"`, `clippy -D warnings`) |
| Automated Test Suite | **61 passed / 0 failed** (`core` 9, `portable` 14, `search` 12, `win` 14, `engine` 7, `ui` 1 unit + 4 headless UI integration tests) |
| 2,000-Item Search Latency (`--release`) | **< 1 ms** (`searches_two_thousand_documents_quickly` finished in `0.00s`) |
| Single-Instance & `--background` Smoke | Passed (`P1_ALIVE=True`, second instance wakes existing window and exits `0`) |
| Release Binary (`sling.exe`) | **26.63 MB** (`lto = "thin"`, `strip = "symbols"`, `codegen-units = 1`, single static exe with GPUI/DirectX/SQLite/selective `icon_assets!`) |
| Background Idle Footprint (`--background`) | **37.41 MB** private bytes (`71 MB` working set incl. shared Win32/D3D11 DLLs after full discovery) |

## Milestone 5 — Smart Multi-Arch, Glass Scaling, Residency & Privacy-First AI (`[Completed]` · `V2.0`)
- [x] **M5.1 — Multi-Arch PE Deduplication & High-Fidelity Original Icons**: Parse COFF `Machine` (`x86`/`x64`/`ARM64`), filter incompatible architectures and collapse multi-arch siblings (e.g. 32-bit vs 64-bit) to host-native binary; upgrade to 96×96 original icons with `.ico`/PE fallback and 4-worker priority warm-up pool.
- [x] **M5.2 — Proportional Scaling, Win11 Acrylic Glass & Residency Modes**: Vector `rem` scaling (`75%–150%` + `Ctrl+=`/`-`/`0`), Win11 Acrylic default frosted glass (`76%` opacity) + Mica/MicaAlt/Blur/Solid & live opacity controls, and live residency switching (`Tray` / `BackgroundSilent` / `OnDemand`).
- [x] **M5.3 — Privacy-First AI Classification, Summaries & Functional Search**: Built-in zero-network common-app catalog + zero-dependency WinHTTP OpenAI-compatible enricher (local `Ollama`/`LM Studio` & cloud APIs) with strict path/PII redaction, loopback-only lock, Windows DPAPI encrypted secret storage, `user_overrides > ai_enrichment > discovered_apps` priority, Inspector arch/keyword badges, and `< 2ms` in-memory functional + Pinyin search. *(Optional tool-less CLI/ACP adapter deferred to M6.)*
- [x] **M5.4 — Real-Machine Glass, Typography, Right-Click Uninstall & Layout Polish (`V2.1`)**:
  - Real Windows 10 & Windows 11 frosted glass: clear `gpui-component` opaque `Root` (`Root::bg(transparent_black())`), probe Win11 `DWMWA_SYSTEMBACKDROP_TYPE` before calling `DwmExtendFrameIntoClientArea(-1)` (so Windows 10 keeps zero client margins with no opaque white frame or ghost caption `×`), strip the Win32 `WS_CAPTION | WS_THICKFRAME` & `WS_EX_WINDOWEDGE` non-client frame on Win10 / WCA `Blur` paths (eliminating the 8px L/R/B outer frosted halo while preserving exact client geometry), and apply `user32.dll::SetWindowCompositionAttribute(WCA_ACCENT_POLICY)` with `accent_flags = 2` directly on Windows 10 (plus re-apply after `ShowWindow` for `--background` starts).
  - Continuous `10%–100%` opacity slider (`Slider`) with low-opacity-aware Light/Dark glass palette, independent `12–22px` font size slider synced to `Theme::global_mut(cx).font_size` (surviving every frame & Dark/Light theme toggle), and live `always_on_top` (`HWND_TOPMOST` / `HWND_NOTOPMOST`) toggle.
  - Cursor-anchored right-click context menu on list rows and grid cards (with automatic left/upward viewport edge clamping while `Ctrl+K` stays docked bottom-right) + safe source-aware uninstall / Recycle Bin (`SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` strictly scoped to the top-level portable app subfolder with native Windows confirmation, Registry `UninstallString`, `scoop uninstall`, and `ms-settings:appsfeatures` fallback).
  - Full modal hover & scroll-wheel occlusion (`.occlude()` + `.on_scroll`), scrollable right Inspector with pinned `Launch / Pin / Folder` footer bar, and FastStone Image Viewer (`图像查看`) vs. FastStone Capture (`截图设计`) catalog disambiguation.
- [x] **M5.5 — Dual Layout Modes (Detail / Raycast Compact Bar), Recent-First Empty View & Click-to-Record Hotkey (`V2.2`)**:
  - Added `LauncherLayoutMode` (`Standard` / `Compact`) in `SlingConfig` & Settings Appearance: **Standard (Detail)** opens full window and promotes recently/frequently launched apps into a top **`最近常用 · RECENT`** group right beneath Pinned (`pinned +100_000 > recent/frequent +10_000 + frecency > unlaunched`, tie-broken by `last_launched_at` with relative recency labels); **Compact (Raycast-style)** opens as a single search bar anchored at the full-window upper-third Y so typing smoothly expands results strictly downward with zero vertical jump and clearing collapses cleanly back to the single bar.
  - Replaced text-entry hotkey editing with a mouse-press **Click-to-Record Global Hotkey** pill (`settings-hotkey-recorder`): pressing mouse-down suspends the active Win32 `RegisterHotKey` (`WM_SUSPEND_HOTKEY`), captures real `Ctrl`/`Alt`/`Shift`/`Win` + key combinations (including `A-Z`, `0-9`, `F1-F24`, nav keys, and OEM punctuation) via `cx.intercept_keystrokes`, binds & persists immediately on key-down, and automatically cancels/restores the previous hotkey on `Esc`, focus blur, click-outside, or failed registration.
  - Added official **Kinetic Arc · Ceramic Portable** brand icon assets (`assets/icons/sling.{svg,png,ico}` with 7 multi-DPI frames `16–256px`), zero-dependency Windows SDK `rc.exe` resource embedding (`apps/sling/sling.rc` + `apps/sling/sling.manifest.xml` + `apps/sling/build.rs` with `VS_VERSION_INFO` and `PerMonitorV2` manifest), explicit `SetCurrentProcessExplicitAppUserModelID("Sling.Launcher")`, transparent `"Sling"` window title, `WNDCLASSEXW` + `WS_EX_TOOLWINDOW` on `SlingShellHost`, and dual class/window (`GCLP_HICON`/`GCLP_HICONSM` + `WM_SETICON`) `LR_SHARED` icon wiring refreshed across reveal and Win10 frame transitions for `sling.exe`, Task Manager, Taskbar/Alt+Tab, and system tray.
  - Switched `gpui-kit` to pure **`gpui-fast`** mode (`default-features = false, features = ["gpui-fast", "component", "assets"]`) across production builds and headless UI tests (eliminating duplicate `gpui-pre` compilation while preserving full `PerMonitorV2` / `SegmentHeap` / `Common-Controls 6.0` manifest embedding via `sling.rc`).
  - Configured the main launcher window as a floating **`WS_EX_TOOLWINDOW`** (clearing `WS_EX_APPWINDOW` while hidden before first reveal via `NativeWindowHandle::apply_tool_window_style`) so Sling never flashes or shows a Taskbar button or clutters `Alt+Tab`, matching mainstream launchers (PowerToys Run / Flow Launcher / Listary / uTools).
- [x] **M5.6 — Real-User Open-Source Readiness: Rolling Diagnostics, Bilingual UI, About Tab & Scoop Packaging (`V2.3`)**:
  - Added pure-Rust bounded rolling file logging (`<data>/logs/sling.log`, `512 KiB` cap + `.1` backup), process-wide `std::panic::set_hook` crash writer, and sanitized diagnostic summary formatting (`sling-core::diagnostics`), replacing `eprintln!` in GUI release builds.
  - Added live bilingual UI (`Auto / 简体中文 / English`) backed by `LanguagePreference` in `SlingConfig`, Windows UI display-language auto-detection (`GetUserPreferredUILanguages` with `GetUserDefaultLocaleName` fallback in `sling-win::locale`), zero-dependency compile-time `sling-ui::i18n` string tables, and real-time synchronization with the native Windows system tray menu (`WinShellHost::set_language`).
  - Added Settings **About & Diagnostics** tab (`SettingsTab::About`: version, `gpui-fast` backend, license, storage mode/paths, background-thread Open Data/Logs Folder, and one-click Copy Sanitized Diagnostics) plus a clickable first-run portable root onboarding banner (`portable-onboarding-banner`) when no portable roots are configured.
  - Added Scoop distribution manifest (`packaging/scoop/sling.json`, `"persist": "data"`) and automated hash-stamped `dist/sling.json` generation in `.github/workflows/release.yml`.
- [x] **M5.7 — Supply-Chain Compliance, WinGet Distribution, Complete Bilingual Polish & Contributor Extensibility (`V2.4`)**:
  - Added `deny.toml` (enforcing RustSec advisories, verified `MIT OR Apache-2.0`-compatible SPDX allowlist, `wildcards = "deny"`, and crates.io-only sources across Windows `x64`/`ARM64`) and `.github/workflows/security.yml` running `cargo-deny` + `cargo-audit` on PRs, pushes, and a weekly schedule.
  - Added multi-file WinGet v1.10 portable manifests (`packaging/winget/Sling.Sling*.yaml` targeting the Standard ZIP so `winget upgrade` preserves `%LOCALAPPDATA%\Sling`) with automated version/date/SHA256 stamping in `.github/workflows/release.yml` and version-parity tests.
  - Upgraded `UninstallOutcome` with structured `UninstallKind`, switched Scoop's `cmd.exe` confirmation prompt to locale-safe pure ASCII, and localized all built-in system command metadata and uninstall toasts (`sling-ui::i18n::commands`) with zero Chinese leakage in English mode.
  - Refactored `crates/sling-win/src/shell_host/` (`mod.rs` + `tray.rs`) and `crates/sling-ui/src/settings_modal/` (`mod.rs` + `footer.rs`) well below the 450-line modularity target, and published the bilingual `ResultProvider` contributor guide (`docs/EXTENDING.md` / `docs/EXTENDING.zh-CN.md`).

- [x] **M5.8 — Zero-Warning Workspace Modularity & Live Pluggable `ResultProvider` Registry (`V2.5`)**:
  - Eliminated **all** remaining production modularity warnings (`> 450` lines) across the entire 7-crate workspace by extracting cohesive submodules: `sling-portable/src/pe/{mod,rsrc}.rs`, `sling-win/src/uninstall/registry.rs`, `sling-engine/src/store/{mod,overrides}.rs`, `sling-engine/src/config_ops.rs`, `sling-ui/src/launcher/{keybindings,window_ops,hotkey_ops,provider_cards}.rs`, and `apps/sling/src/shell_loop.rs`.
  - Upgraded `SlingEngine` with a zero-allocation COW `Arc<[Arc<dyn ResultProvider>]>` registry (`register_provider`, `unregister_provider`, `provider_names`, `query_providers`, `query_custom_providers`) wired end-to-end into live `sling-ui` top cards with click/Enter clipboard copy, aligned with `docs/EXTENDING.md` and verified via headless GPUI integration tests.
- [x] **M5.9 — Single Focus Authority & Win32 Backdrop/Keyboard Focus Hardening (`V2.5.1`)**:
  - Eliminated probabilistic main-search input loss after switching backdrop materials in Settings and closed all root-level pointer/modal focus traps by removing the `sling-root` `.track_focus` focus black hole, introducing a centralized `FocusDomain` state machine (`sling-ui/src/launcher/focus_ops.rs`) with `cx.on_focus_lost` / `cx.on_blur` / `observe_window_activation` self-healing, upgrading `drag-header` to native `WindowControlArea::Drag`, and guarding all mouse buttons (`on_any_mouse_down`) across modals, popovers, and the search input.
  - Hardened `sling-win::window_ctrl` (`backdrop.rs`, `frame.rs`, `focus.rs`): eliminated redundant `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` / WCA churn among Win11 DWM materials (`Acrylic`/`Mica`/`MicaAlt`/`Solid`), coalesced async backdrop/topmost/focus callbacks outside `&mut App` borrow, and enforced Win32 `GetFocus() == hwnd` via `ensure_keyboard_focus` / `focus_if_visible` (with UIPI elevated-foreground fallback).
- [x] **M5.10 — Canonical Cross-Source Deduplication & Lossless User-Equity Migration (`V2.5.2`)**:
  - Eliminated duplicate entries when the same application exists across Start Menu, Portable roots, Scoop, UWP, and Registry by introducing `DeduplicationPolicy` (`PortableFirst` default / `InstalledFirst` / `ExactPathOnly`) in `sling-core`, enriching Start Menu (PWA/profile/script `distinct_instance` detection + Squirrel `Update.exe --processStart` resolution) and Scoop (`.shim` target parsing) in `sling-win`, and building a 3-stage deduplication pipeline in `sling-engine::dedup` (`mod.rs`, `signals.rs`, `synonyms.rs`).
  - Added bilingual alias fusion with Hanzi alias Pinyin indexing in `sling-search`, strict side-by-side edition/version guardrails (`VS Code` vs `Insiders`, `Chrome` vs `Canary`, `Python 3.11` vs `3.12`, FastStone suite separation), transactional idempotent SQLite user-data migration (`Store::migrate_merged_user_data`, transferring pins/frecency/query memory/custom overrides without propagating `hidden`), and a live Settings selector under Portable App Roots triggering immediate rescan.

### Milestone 5 Automated Verification Summary
- `pwsh -File scripts/check-guardrails.ps1`: **ALL SLING GUARDRAILS PASSED** (**0 modularity warnings**, Workspace DAG, `unsafe` isolated to `sling-win` with `undocumented_unsafe_blocks = "deny"`, `cargo fmt`, `clippy -D warnings`).
- `cargo test --workspace`: **138 passed / 0 failed** (`core` 17, `portable` 16, `search` 14, `win` 40, `engine` 28, `ui` 8 unit + 15 headless GPUI integration tests).

## Milestone 6 — Web Search, Double-Tap Wake, Zero-DLL Everything IPC & Dedup Audit (`[Done]` · `v0.2.0` Track)
- [x] **M6.1 — Web Search Shortcuts, Direct URLs & Actionable `ResultProvider` Cards**:
  - Added `ProviderAction::{Copy, OpenUrl, OpenPath}` to `ProviderResult` in `sling-core`, plus RFC 3986 percent-encoding, strict `http(s)://` URL safety validation (`is_safe_web_url`, rejecting untrimmed whitespace, empty hosts, and non-HTTP schemes), typed `WebShortcutError`, and `SlingConfig.web_shortcuts` (default `g` / `bd` / `bi` / `gh` / `b` / `zh` / `cr`).
  - Implemented live-config `WebSearchProvider` in `sling-engine` (`Arc<RwLock<SlingConfig>>` with zero re-registration) and unified keyboard navigation (`↑`/`↓`, `Enter`, `Ctrl+Shift+C`) across provider cards and app rows in `sling-ui`, eliminating a pre-existing double-`Enter` launch path (`InputEvent::PressEnter` vs. `ConfirmItem`).
- [x] **M6.2 — Asynchronous Win32 Raw Input Double-Tap Modifier Wake**:
  - Added pure-Rust `DoubleTapModifier` (`Disabled` / `Ctrl` / `Alt` / `Shift`) and deterministic `DoubleTapDetector` state machine in `sling-core::double_tap` rejecting key auto-repeat, `Ctrl+C`, `Alt+Shift`, `AltGr`, fast `Ctrl+Click`, and triple-tap double-fires while recovering cleanly from UAC/sleep-swallowed key-ups (`1500 ms` invalidation timeout + `WM_POWERBROADCAST`).
  - Integrated zero-allocation stack-buffered `WM_INPUT` (`RIDEV_INPUTSINK` registered strictly when enabled, `RIDEV_REMOVE` when off for zero idle wakeups) in `sling-win::shell_host::raw_input` with live hot-switching in Settings → General.
- [x] **M6.3 — Zero-DLL Pure-Win32 Everything Instant File Search (`WM_COPYDATA`)**:
  - Built pure-Win32 `EverythingClient` (`crates/sling-win/src/everything/{mod,protocol}.rs`) speaking official Everything IPC v2 (`EVERYTHING_IPC_COPYDATA_QUERY2W`) with automatic v1 (`QUERYW`) fallback, supporting both Everything 1.4 (`EVERYTHING_TASKBAR_NOTIFICATION`) and Everything 1.5a (`EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)`), UIPI `ChangeWindowMessageFilterEx`, `ReplyWindowGuard` (`Box<RefCell<ReplySlot>>`), non-deadlocking `SMTO_ABORTIFHUNG`, and fully bounds/count-capped safe decoders.
  - Wired debounced (`45 ms`) non-blocking background worker in `sling-ui::launcher::file_search_{ops,view}` triggered by `<prefix> <query>` (default `f `), supporting `↑`/`↓` selection, `Enter` open, `Ctrl+O` Explorer reveal, `Ctrl+Shift+C` path copy, and graceful unavailable notice.
- [x] **M6.4 — Settings Extensions Tab & Transparent Cross-Source Dedup Audit**:
  - Added 4th Settings tab (`SettingsTab::Extensions` — responsive at `12–22 px` font size with `FocusDomain` reconciliation) to toggle/edit Everything trigger prefix and manage/add/toggle/delete/reset Web Search prefixes with prefix-collision notices.
  - Surfaced `DedupMergeRecord` in `IndexSnapshot.dedup_merges` (published atomically inside `store.lock()`) and rendered a live scrollable audit list (`settings-dedup-merges`) under Settings → Deduplication Policy.
- [x] **M6.5 — Non-Intrusive GitHub Releases Version Update Check (Zero Updater Daemon)**:
  - Added pure-Rust SemVer 2.0.0 comparator, strict canonical GitHub Releases URL allowlist (`is_trusted_release_url` rejecting `%2e%2e` traversal and untrusted paths), and `UpdateConfig` cadence/skip state in `sling-core::update`, paired with GitHub Releases JSON parsing & leading HTTP status classification in `sling-engine::update` and zero-dependency `WinHttpClient::get_json` (split cleanly into `sling-win/src/http/{mod,url}.rs` with fail-closed `REDIRECT_POLICY_NEVER` and capped error reads).
  - Built non-intrusive update UI (`sling-ui/src/launcher/update_ops.rs` & `settings_modal/about_updates.rs`): subtle About tab dot when an unskipped update is available, top-of-About release banner with one-click browser download + storage-mode package hint + Skip Version, compact 7-day low-frequency toggleable control card preserving instant diagnostic button visibility above the fold, and in-flight passive-to-manual request promotion.
- [x] **M6.6 — Atomic Release Version Bumper (Plan A) & Portable Auto-Download Exit-to-Install Self-Update (Plan B2)**:
  - Added [`scripts/prepare-release.ps1`](../scripts/prepare-release.ps1) with strict SemVer 2.0.0 + calendar-date validation, atomic bumping across `Cargo.toml`, `Cargo.lock` (`--offline`), `packaging/scoop/sling.json` (preserving `autoupdate`'s `v$version` template), all 4 `packaging/winget/*.yaml` files, and bilingual `CHANGELOG*.md` archiving, plus `-DryRun`, in-process bilingual release notes preview, version-sync test execution, and `-Commit` atomic tag creation.
  - Built the end-to-end zero-daemon B2 self-update pipeline across `sling-core::update_install`, `sling-win::http::download`, `sling-win::updater::{mod,sha256,zip_extract,apply,cleanup}`, `sling-ui::launcher::update_install_ops`, and `apps/sling/src/runtime.rs`: portable-mode automatic background staging with footer pill & About "Quit & Install", standard-mode one-click download, Scoop/WinGet safe upgrade command copy, WinHTTP allowlisted redirects with system proxy + `HTTPS_PROXY` transport fallback, Windows CNG SHA-256 verification against `SHA256SUMS.txt`, pure-Rust memory-bounded ZIP extraction (`miniz_oxide` + `crc32fast`, host COFF PE check), rollback-safe `--apply-update` swapper (PID creation-time verification, reparse-point & system-tree guards, 5A portable helper log isolation), and `--post-update` mutex retry + startup cleanup.

### Milestone 6 Automated Verification Summary
- `pwsh -File scripts/check-guardrails.ps1`: **ALL SLING GUARDRAILS PASSED** (**0 modularity warnings**, strict Workspace DAG, `unsafe` isolated to `sling-win` with `undocumented_unsafe_blocks = "deny"`, `cargo fmt`, `clippy -D warnings`).
- `cargo test --workspace`: **178 passed / 0 failed** (`core` 31, `portable` 16, `search` 14, `win` 54, `engine` 32, `ui` 8 unit + 23 headless GPUI integration tests).

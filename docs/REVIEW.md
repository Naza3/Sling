# Sling Code Review Protocol & Quality Gate

> 中文版：[REVIEW.zh-CN.md](./REVIEW.zh-CN.md)

Sling is designed for long-term AI-driven continuous development. To prevent silent regressions across Win32 `unsafe` code, background concurrency, adversarial binary parsing, and GPUI UX fidelity, every major milestone or release follows this **5-Tier Risk-Weighted Review Protocol**.

---

## 1. Five-Tier Risk-Weighted Review Pyramid

| Tier | Scope | Verification Focus | Priority |
| :--- | :--- | :--- | :---: |
| **L0 · Automated Deterministic Gate** | Full workspace (`scripts/check-guardrails.ps1`) | Strict Workspace DAG, `unsafe` isolation (`sling-win` only), `[workspace.lints]` (`undocumented_unsafe_blocks = "deny"`), file modularity budget (`<= 450` soft / `<= 600` hard), `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. | Always-on |
| **L1 · Win32 `unsafe` & OS Safety** | `crates/sling-win/**`, `apps/sling/src/main.rs` | `SAFETY:` invariants, pointer/buffer lifetimes, COM/GDI RAII cleanup, multi-monitor negative coordinates & high-DPI bounds, `TaskbarCreated` tray recovery, hotkey rollback on conflict, destructive system command confirmation. | **P0** |
| **L2 · Concurrency, UI Non-Blocking & SQLite** | `crates/sling-engine/**`, UI↔Engine boundary | Zero synchronous disk/SQLite/Win32 I/O on GPUI render/event thread (Guardrail #3), monotonic snapshot publication under lock, discoverer fault isolation, `AppId` deduplication, SQLite `WAL` + `busy_timeout` + `user_version`, zero-polling event-driven async loops. | **P0 / P1** |
| **L3 · Pure Core, Adversarial Input & Search** | `crates/sling-core/**`, `sling-portable/**`, `sling-search/**` | Path traversal & symlink escape defense in `.sling.toml` / `appinfo.ini` / `manifest.json`, malformed PE bounds / `checked_add` / `VS_VERSION_INFO` `wValueLength`, USB volume serial priority, Unicode normalization consistency, bounded overflow-safe calculator, corrupt `config.toml` recovery. | **P1** |
| **L4 · UX Fidelity, Modularity & Spec Alignment** | `crates/sling-ui/**`, `docs/**` | Visual vs keyboard navigation order in `CategoryGrid`, advertised vs bound shortcuts, preference persistence, modal focus isolation, modularity compliance, bilingual doc alignment. | **P1 / P2** |

---

## 2. Five-Phase AI Review Loop

1. **Mechanical Pre-Flight**: Run `pwsh -File scripts/check-guardrails.ps1` to establish objective L0 metrics before spending reasoning budget.
2. **Domain-Isolated Audit**: Audit the 4 domains (`Win32/unsafe`, `Concurrency/Engine`, `Core/PE/Search`, `UI/Spec`) independently so context dilution and author blind spots are eliminated.
3. **Evidence-Backed Triage**: Every finding must cite `file:line`, root cause, concrete trigger, and minimal fix, ranked strictly as `P0` (release blocker), `P1` (must-fix defect/guardrail violation), `P2` (modular refactor/drift), or `P3` (polish).
4. **Test-First Atomic Hardening**: Write a regression unit or headless GPUI test for every `P0`/`P1` finding, commit atomically per scope (`fix(win)`, `fix(portable)`, `fix(engine)`, `fix(search)`, `fix(ui)`), and isolate structural refactors (`refactor(ui)`).
5. **Guardrail Institutionalization**: Promote recurring defect classes into permanent lints (`[workspace.lints]`) and `scripts/check-guardrails.ps1`.

---

## 3. Release Gate Criteria

- `P0 = 0`, all `P1` items resolved with regression tests.
- `pwsh -File scripts/check-guardrails.ps1` exits `0`.
- `cargo test --workspace` green (including headless `gpui-kit` UI integration tests).
- Release binary smoke test passes (`--background` + single-instance wake + clean exit).

---

## 4. Completed M0–M4 Hardening Audit Summary

The initial full-repository review across M0–M4 identified and resolved **7 P0 blockers, 13 P1 defects, 6 P2 refactors/guardrails, and 3 P3 polish items** across 7 atomic commits, expanding the automated test suite from **48 → 61 passing tests** (`core` 9, `engine` 7, `portable` 14, `search` 12, `win` 14, `ui` 1 unit + 4 headless UI integration tests):

- **Win32 & Safety (`e73b90d`, `562191e`)**: Fixed `SWP_NOMOVE` window-reset bug, high-DPI `clamp` panic, GDI icon buffer overflow guard, native Recycle Bin confirmation dialog, `TaskbarCreated` tray recovery, synchronous hotkey rebinding with rollback, `GetDriveTypeW` fixed/removable filtering, `.lnk` argument preservation, `CommandLineToArgvW` backslash escaping, and 100% documented `unsafe` blocks.
- **Portable & PE (`ab6eac0`)**: Blocked metadata path traversal/symlink escapes, prioritized USB volume serial matching, hardened PE `OptionalHeader` / `checked_add` bounds and `VS_VERSION_INFO` `wValueLength` parsing.
- **Core, Engine & Search (`7a85125`, `d85d029`)**: Added corrupt `config.toml` backup/recovery, `AppId` deduplication + `INSERT OR REPLACE`, serialized `store` + `snapshot` publication, discoverer fault isolation, pure-memory UI icon cache lookup, unique icon temp paths, trailing-edge `DirectoryWatcher` with dynamic `watch_dir`, SQLite `busy_timeout` + `user_version` + bounded `query_memory`, and a bounded multi-operator overflow-safe calculator.
- **UI, App & Modularity (`288c956`, `7ddcfbc`)**: Offloaded all UI-thread disk/registry/config I/O, replaced perpetual 50 Hz / 250 ms polling loops with zero-polling `AsyncSignalQueue`/`AsyncFlag`, aligned `CategoryGrid` visual and keyboard navigation (`Left`/`Right`/`Up`/`Down`), bound `Ctrl+Shift+Enter` (`RunAsAdmin`), persisted theme/inspector/view/autostart preferences, made blacklist scrollable, and split the 1,943-line `launcher.rs` monolith into 7 focused submodules under `crates/sling-ui/src/launcher/`.

---

## 5. Completed Milestone 5 Hardening Audit Summary

The 5-tier post-Milestone-5 audit identified and resolved **3 P0 blockers, 5 P1 defects, and 3 P2 reliability fixes** across atomic scoped commits, expanding the automated test suite from **75 → 79 passing tests** (`core` 9, `portable` 16, `search` 13, `win` 20, `engine` 14, `ui` 1 unit + 6 headless UI integration tests):

- **Win32 Security, DPAPI & Tray (`f60e12c`)**: Hardened `WinHttpClient` with direct loopback proxy bypass (`WINHTTP_ACCESS_TYPE_NO_PROXY`), disabled HTTP 301/302 redirect following (`WINHTTP_OPTION_REDIRECT_POLICY_NEVER`), blocked CRLF header injection in Bearer tokens, enforced strict URL/authority validation, upgraded `DpapiSecretStore` writes to atomic NTFS replacement (`MoveFileExW`), converged `WM_SET_TRAY_VISIBLE` against atomic desired state, guarded `ExtractIconExW` `u32::MAX` failure returns, and prioritized PortableApps `AppInfo/appicon.ico`.
- **Portable ARM64 Multi-Arch (`dfc1838`, `409d947`)**: Added Sysinternals `*64a.exe` ARM64 suffix recognition so `procexp64a` / `procexp64` / `procexp` collapse cleanly to the host-native binary on ARM64 Windows.
- **Privacy-First AI, Offline Catalog & Functional Search (`5b7c659`)**: Closed IPv6/port bypasses in `is_loopback_url`, enforced exact directory-boundary checks for `excluded_roots`, added per-batch incremental SQLite persistence so mid-run AI failures preserve completed batches, fixed offline catalog suffix stripping & stem-only disambiguation for common words (`code`/`files`/`fork`/`arc`/`zen`), stopped indexing boilerplate discovered descriptions as functional summaries, and scoped functional Pinyin indexing to concise keywords to eliminate 2-letter false-positive noise.
- **UI Race, Masking & Win11 Backdrop (`b890211`)**: Eliminated the `trigger_ai_enrichment` vs `save_ai_settings` DPAPI write/read race by persisting newly typed API keys sequentially inside the enrichment task, enabled password masking + reveal toggle (`Eye`/`EyeOff`) for API key input, and cleared prior Win32 `ACCENT_ENABLE_ACRYLICBLURBEHIND` state when switching live from Acrylic/Blur to Mica/MicaAlt.

---

## 6. Completed Milestone 5.4 (`V2.1`) Hardening Audit Summary

The 5-tier post-M5.4 audit across commits `0aee06f..8cf0f6a` identified and resolved **3 P0 destructive-safety blockers, 11 P1 defects, 8 P2 UX/modularity fixes, and 4 P3 polish items** across 3 atomic scoped commits, expanding the automated test suite from **86 → 94 passing tests** (`core` 9, `portable` 16, `search` 13, `win` 30, `engine` 15, `ui` 3 unit + 8 headless GPUI integration tests):

- **Core & Engine Persistence / Catalog (`cbe7e9f`)**: Upgraded `SlingConfig::save` to atomic sibling temp-file replacement, released `SlingEngine::update_config`'s `RwLockWriteGuard` before disk I/O (Guardrail #3), replaced `INSERT OR IGNORE` with transactional `sync_offline_catalog_enrichments` so catalog fixes (e.g. FastStone disambiguation) refresh existing SQLite DBs while preserving LLM rows and user overrides, added version-suffix/separator/`.lnk`-alias matching, and split the 597-line `catalog.rs` into 3 modular files (`catalog/{mod,entries_desktop,entries_dev}.rs`).
- **Win32 Uninstall Safety & Window Lifecycle (`37e4d61`)**: Split `uninstall/` (`mod.rs` + `portable.rs`) and `window_ctrl/` (`mod.rs` + `backdrop.rs`); closed system-subdir, relative/UNC permanent-delete, deep `..`, disabled-root, nested-root, and reparse-point/junction bypasses in portable Recycle Bin deletion (`FOF_ALLOWUNDO | FOF_WANTNUKEWARNING`, canonical containment, USB `volume_serial` rebinding, cancel codes `0x75`/`1223`, STA COM); hardened Registry `UninstallString` matching (deepest non-generic `InstallLocation`, `SystemComponent`/`NoRemove` filtering, `%ENV%` expansion, boundary-aware `split_command_line`, `MsiExec /I -> /X`, `System32` binary resolution) and Scoop uninstall (`-g`, custom `$SCOOP`, flag-injection guard, confirmation); fixed Win11 `DWMWA_SYSTEMBACKDROP_TYPE` ordering, `--background` `CW_USEDEFAULT` cold-start sizing, live-inset `resize_client_logical`, `GetWindowLongW` error checking, and single-shot `AdjustWindowRectExForDpi` frame restoration.
- **UI Occlusion, Shortcuts, Dialog Races & Layout (`84f779b`)**: Extracted `actions_popover.rs` with full-viewport `.inset_0().occlude()` backdrop + hover target lock (`!show_actions`), bound `Ctrl+Shift+Del` (`UninstallAppAction`) to match the UI badge, added modal guards to all 6 app-action shortcuts and `cx.propagate()` for modal `Tab`/Slider arrow keys, fixed `HWND_TOPMOST` dialog occlusion + re-entrancy + `suppress_blur_until` grace window + structured `UninstallOutcome`, added `Scrollbar::vertical` to Settings tabs, fixed 22px/long-name horizontal truncation, lifted Light modal & low-opacity (`10%–45%`) contrast, reset Inspector scroll on selection change, hid Pin/Folder on `SourceKind::Command`, flushed dirty slider edits on close/quit, synced `opacity_slider`, and added the `75%` scale preset.

---

## 7. Compact Mode (`V2.2`) Hardening Audit Summary

Post-M5.5 review of the Raycast-style Compact single-bar mode resolved **4 P0 blockers and 5 P1 UX/lifecycle defects** with **100 passing tests / 0 failed**:

- **GPUI `AppCell::try_borrow_mut()` Re-Entrancy Fix (`P0-1`)**: Deferred all Win32 `SetWindowPos` / `apply_backdrop` / `ShowWindow(SW_HIDE)` calls out of `&mut App` callbacks via `cx.foreground_executor().spawn(...)` with a monotonic coalescing generation counter (`resize_gen`) and moved cold-start positioning out of `cx.open_window`, ensuring synchronous Win32 `WM_SIZE` -> `platform_window.on_resize` -> `window.bounds_changed(cx)` always updates GPUI's `viewport_size` instead of freezing at 58px or 548px.
- **Hidden-State Reveal & Cross-DPI Guard (`P0-2`, `P0-3`, `P0-4`)**: Reordered `show_launcher_window` with explicit `RevealIntent::{Default, ToggleGrid, OpenSettings}` to prepare UI state while still hidden before positioning & showing (eliminating stale-query and 58px->548px tray flashes), reset `view_mode` & `filter` when switching to Compact mode, and added post-move `GetWindowRect` calibration in `position_and_size_on_cursor_monitor` against cross-DPI `WM_DPICHANGED` rect stomps.
- **Self-Healing Size Sync & Compact UX Polish (`P1-1..5`)**: Added O(1) self-healing `sync_window_size` reconciliation in `render()` (covering IME, `Input` clear `×`, and `EditMetadata`), skipped list/grid/calc computation while collapsed, guarded `SelectUp`/`SelectDown` when collapsed, refined the `Esc` ladder (Grid -> Compact bar; whitespace-only -> dismiss), hid dead `btn-inspector` while surfacing a compact inline toast pill in the collapsed header, and stopped temporary Compact `Ctrl+G` from overwriting `cfg.default_view`.

---

## 8. P1 Open-Source Readiness (`V2.3`) Hardening Audit Summary

Post-P1 5-tier audit of commits `1e79b4f..1da948b` identified **0 P0 blockers, 4 P1 defects, 5 P2 improvements, and 2 P3 polish items**, and resolved all 4 P1s plus high-impact P2/P3 items with regression tests (**113 passed / 0 failed**: `core` 15, `portable` 16, `search` 14, `win` 37, `engine` 15, `ui` 6 unit + 10 headless GPUI integration tests):

- **Bounded Log Rotation & Line Sanitization (`P1-2`)**: Normalized `\r\n`/`\n` into single-line log records, capped single message payloads at `16 KiB` on UTF-8 char boundaries, and fell back to truncating the active log whenever `sling.log.1` rename fails on Windows (preventing unbounded log growth when an external editor locks the backup).
- **Startup Diagnostic Coverage & Display-Language Probing (`P1-3`, `P2-1`)**: Logged previously swallowed failures in `start_watcher`, `WinShellHost::start`, and initial `RegisterHotKey` conflict detection; upgraded `sling-win::detect_system_locale()` to query `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)` (Windows display language) first with `GetUserDefaultLocaleName` fallback.
- **Onboarding Scroll, 22px 3-Tab Header, Explorer Topmost & Async UI Hygiene (`P1-1`, `P1-4`, `P2-2`, `P2-3`, `P3-1`)**: Added `open_settings_at_roots` (`scroll_to_item(2)`) so clicking the first-run onboarding banner or portable summary scrolls Portable App Roots directly into view; hardened the 3-tab Settings header (`min_w_0` + `truncate` + `flex_none`) against 22px clipping; temporarily lowered `HWND_TOPMOST` when opening Data/Logs Explorer folders (auto-restored on window reactivation or Settings close); eliminated stale pre-await `lang` captures in async handlers; and synced `ai_api_key_input` placeholder live via `cx.spawn_in`.
- **Release Tag Version Guard (`P3-2`)**: Added an automated check in `.github/workflows/release.yml` asserting the Git tag matches the compiled binary's embedded `VERSIONINFO.ProductVersion` before publishing ZIPs and `sling.json`.

---

## 9. P2 Supply-Chain, WinGet & Bilingual (`V2.4`) Hardening Audit Summary

Post-P2 5-tier audit of commits `2ee8906..84afc3a` (including live `winget validate --manifest packaging\winget` and `target/release/sling.exe` PE `VERSIONINFO` inspection) identified and resolved **2 P0 CI/release blockers, 3 P1 defects, and 2 P2 polish items** (**115 passed / 0 failed**):

- **Release 4-Part `VERSIONINFO` Tag Parity & Live WinGet Validation (`P0-1`)**: Fixed `.github/workflows/release.yml` comparing 3-part `$ver` (`"0.1.0"`) directly against Windows 4-part `VERSIONINFO.ProductVersion` (`"0.1.0.0"`), which would have aborted every release; now verifies both `Cargo.toml` package version == `$ver` and PE `ProductVersion == "$baseVer.0"`, and runs `winget validate --manifest dist/winget` prior to publishing.
- **Transitive Unmaintained Scope in `deny.toml` (`P0-2`)**: Scoped `[advisories]` to `unmaintained = "workspace"` (verified by unit test in `sling-core`) so upstream transitive crates pulled by `gpui-kit` (`instant 0.1.13`, `paste 1.0.15`) do not fail `security.yml` while keeping vulnerabilities, unsoundness, and direct unmaintained dependencies strictly enforced.
- **`cargo-deny` CLI Order, Locale-Neutral Win32 Errors & Live i18n UI Assertions (`P1-1`, `P1-2`, `P1-3`)**: Fixed `CONTRIBUTING.md` (`cargo deny --locked check`), normalized the remaining 8 hardcoded Chinese `SlingError::Platform` diagnostics in `crates/sling-win/src/uninstall/{mod,portable}.rs` to clean ASCII with test assertions, and added live headless `gpui-fast` UI assertions in `ui_flows.rs` verifying English `CMD_LOCK_ID` metadata and English portable Recycle Bin toast output.
- **22px Settings Footer Hardening & Safe URL Encoding Example (`P2-1`, `P2-2`)**: Added `.flex_none()` + `.whitespace_nowrap()` to `settings_modal/footer.rs` toggle pills and Done button (verified at 22px in `ui_flows.rs`), and upgraded the `docs/EXTENDING*.md` sample provider to RFC 3986 percent-encoding.

---

## 10. P3 Zero-Warning Modularity & Live `ResultProvider` (`V2.5`) Audit Summary

Post-P3 5-tier audit of commits `7a824df..e11b2e2` verified 100% behavioral fidelity across all 8 modularity splits (`0` warnings workspace-wide) and resolved **1 P1 end-to-end gap and 2 P2 improvements** (**117 passed / 0 failed**: `core` 16, `portable` 16, `search` 14, `win` 37, `engine` 16, `ui` 7 unit + 11 headless GPUI integration tests):

- **End-to-End Live `ResultProvider` UI Wiring (`P1-1`)**: Connected `SlingEngine::query_custom_providers` directly into `sling-ui` (`launcher/list_view.rs`, `launcher/provider_cards.rs`, `launcher/actions.rs`) so any custom `ResultProvider` registered at runtime immediately renders top-of-list interactive cards (`provider-card-<id>`) supporting click and `Enter` clipboard copy with bilingual status toasts, verified end-to-end in `ui_flows.rs`.
- **Zero-Allocation COW Provider Snapshot & Unregister API (`P2-1`)**: Upgraded `SlingEngine::providers` from `RwLock<Vec<...>>` to `RwLock<Arc<[Arc<dyn ResultProvider>]>>` (single `Arc::clone` per keystroke with zero Vec heap allocation) and added `unregister_provider(&self, name: &str) -> bool`.
- **Modularity Headroom (`P2-2`)**: Moved `apply_snapshot` / `refresh_icons` / `set_scanning` / `project_items` into `launcher/query.rs` and `render_calc_card` / `render_provider_card` into `launcher/provider_cards.rs`, bringing `launcher/mod.rs` down from 449 to `400` lines while keeping every production file across the entire workspace strictly `<= 450` lines.

---

## 11. Keyboard Input & Backdrop Focus Hardening (`V2.5.1`) Audit Summary

Full-stack forensic audit across `Win32 -> gpui-fast-windows -> gpui-fast -> gpui-component -> sling-ui` resolved **6 root causes of main-input character loss and modal shortcut failure**, followed by a second adversarial review pass resolving **1 P0 real-Windows hit-test regression, 2 P1 defects, and 2 P2 refinements** (**122 passed / 0 failed**: `core` 16, `portable` 16, `search` 14, `win` 38, `engine` 16, `ui` 8 unit + 14 headless GPUI integration tests):

- **Win32 Backdrop & OS Keyboard Focus Pipeline (`sling-win::window_ctrl/{backdrop,frame,focus}.rs`)**: Eliminated unnecessary `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` / WCA calls across Win11 22H2+ native DWM materials (`Acrylic`/`Mica`/`MicaAlt`/`Solid`), skipped redundant post-show backdrop/icon refreshes on Win11 DWM paths, added `NativeWindowHandle::ensure_keyboard_focus` (guarding `GetFocus() == hwnd` after backdrop/resize changes since `gpui-fast-windows`'s `WM_LBUTTONDOWN` never calls `SetFocus`) and `focus_if_visible` (with balanced-Alt UIPI elevated-foreground fallback), and coalesced all deferred backdrop/topmost/focus operations outside `&mut App` borrow (`backdrop_gen`/`topmost_gen`/`focus_gen`).
- **Single Focus Authority & Self-Healing UI (`sling-ui::launcher/focus_ops.rs`)**: Removed the `.track_focus(&self.focus_handle)` black hole from `sling-root`, scoped `modal_focus_handle` exclusively to modal cards (`settings-modal-card` / `metadata-modal-card` so `About` tab & hotkey recorder never drop `Esc`/`Ctrl+,`), upgraded `drag-header` to native `WindowControlArea::Drag`, switched modal/popover/search wrappers to all-button `on_any_mouse_down` interception, and wired `cx.on_focus_lost`, `cx.on_blur(&search_input)`, `observe_window_activation`, cancelled `UninstallOrTrash`, and `handle_external_drop` through `reconcile_focus`.
- **Automated Regression Coverage & Review Pass #2 Hardening**: Scoped `WindowControlArea::Drag` strictly to the dedicated left `drag-header-handle` (keeping `search-input` and header buttons true `HTCLIENT` for Win32 `SetCapture`, text drag-selection, and zero `WM_NCRBUTTONUP` system-menu popups) while extracting `launcher/footer.rs` for modularity headroom; unified all translucent materials onto `MicaBackdrop` and gated `window.set_background_appearance` on `next != prev` to eliminate 1-frame Mica flashes among glass styles; stopped `OnDemand` external uninstallers from having focus/topmost stolen back; guarded UIPI `SendInput(VK_MENU)` with `GetAsyncKeyState`; skipped redundant `blink_cursor` restarts when already focused; and verified all invariants with 3 end-to-end headless GPUI test suites (`ui_flows.rs`) plus `sling-ui::theme` and `sling-win::window_ctrl` unit tests.

---

## 12. Canonical Cross-Source Deduplication (`V2.5.2`) Audit Summary

End-to-end design and adversarial post-implementation review of cross-source deduplication (`Portable` / `Scoop` / `Start Menu` / `UWP` / `Registry`) resolved duplicate app display and closed **5 P1 and 4 P2 findings** while enforcing strict anti-false-merge and user-equity safety invariants (**137 passed / 0 failed**: `core` 17, `portable` 16, `search` 14, `win` 40, `engine` 27, `ui` 8 unit + 15 headless GPUI integration tests):

- **Strict 1-App-Per-Row Synonyms & Side-by-Side Multi-Version Guard (`P1-1`, `P2-1`)**: Verified `catalog/entries_*.rs` groups multiple apps per role category (e.g. Chrome + Edge + Firefox, WeChat + QQ + Discord), so `dedup/synonyms.rs` uses a dedicated exact-match 1-app-per-row synonym table (`CANONICAL_APP_SYNONYMS`, normalizing `-`/`_` stems such as `clash-verge`/`7-zip`/`cpu-z`). `dedup/mod.rs` partitions Tier 2 buckets by channel and explicit version: when `>= 2` explicit versions coexist (`Python 3.11` & `Python 3.12`), unversioned entries match ONLY via `entry.version` (`metadata_version`) and never arbitrarily overwrite the wrong version; Tier 1 `EditionQualifiers::merge_from` also preserves `channel`.
- **Discoverer Signal Hardening, Boilerplate Accuracy & Alias Pinyin (`P1-2`, `P1-3`, `P1-5`, `P2-2`, `P2-3`)**: Removed premature raw-path drops in `WindowsPlatform::discover`; hardened `start_menu.rs` Squirrel parsing with strict `--processstart` token boundaries (avoiding `--processStartArgs` & path traversal) and removed `--new-window` from `is_distinct_shortcut`; upgraded `scoop.rs` `.shim` parsing (`parse_scoop_shim_meta`) to mark parameterized shims (`args` non-empty) as `distinct_instance = true`; matched actual `registry.rs`/`uwp.rs` boilerplate prefixes in `is_boilerplate_desc`; switched `config_ops.rs` to `effective_target_path()` and removed the redundant `path.exists()` syscall before `fs::canonicalize`; and added Hanzi alias Pinyin indexing in `sling-search`.
- **Lossless Idempotent SQLite Migration, UI Sync & Diagnostics (`P1-4`, `P2-4`)**: Implemented single-transaction `Store::migrate_merged_user_data` (merging `usage_stats`, `query_memory`, `pinned`, custom aliases/category/cwd, upgrading `offline-catalog` rows to migrated LLM `ai_enrichment`, clearing migrated loser rows for idempotency, and never propagating `hidden`), wired the 3-mode selector (`PortableFirst` / `InstalledFirst` / `ExactPathOnly`) under Settings -> Portable App Roots with live config sync (`open_settings_inner`/`apply_snapshot`) and sanitized diagnostic reporting (`sling-core::diagnostics`), locked end-to-end in `sling-engine` + `ui_flows.rs`.

### 2026-12-08 (Milestone 6 — Pre-Commit Independent Adversarial Subagent Audit)
An independent read-only reviewer subagent audited all Milestone 6 modules (`sling-core`, `sling-engine`, `sling-win`, `sling-ui`, `apps/sling`), surfacing **2 P0, 7 P1, 6 P2, and 5 Low** findings—all fixed and regression-locked prior to commit (**153 passing tests, 0 modularity warnings**):
- **Everything IPC Lifetime & Synchronous Deadlock (`P0-1`, `P0-2`, `P1-6`, `P2-4`, `P2-6`)**: Replaced stack-owned `ReplySlot` + reverse-order guard with `ReplyWindowGuard` owning `Box<RefCell<ReplySlot>>` (clearing `GWLP_USERDATA` + destroying `HWND` strictly before drop; using `try_borrow_mut()` in `reply_wnd_proc`), removed `SMTO_BLOCK` from `SendMessageTimeoutW` so synchronous Everything `WM_COPYDATA` replies never deadlock, allocated a distinct token on v2→v1 fallback, bounded decoded item counts + NUL-string lengths (`32_768` units), and surfaced failed IPC queries accurately as unavailable.
- **Scheme/Path Execution Guards & Win32 Loop/Raw Input Safety (`P1-1`, `P1-2`, `P1-3`)**: Enforced `is_safe_web_url` (rejecting untrimmed whitespace, empty hosts, and hostless templates) and `is_safe_local_file_path` (absolute local paths, non-`sling://`/non-`shell:`) across `provider_cards.rs`, `file_search_ops.rs`, and `everything/protocol.rs`; changed `GetMessageW` loops to `.0 > 0` (preventing `-1` spin loops) with abnormal-exit `GWLP_USERDATA` cleanup; updated `WM_INPUT` to call `DefWindowProcW`, verify `RAWKEYBOARD` byte length, reject sibling modifier chords (`Win`/`Alt+Shift`/`AltGr`) and fast mid-hold `Ctrl+Click` via `GetAsyncKeyState` bit 0, reset on `WM_POWERBROADCAST`, and auto-expire UAC-swallowed `InvalidatedUntilUp` after `1500 ms`.
- **UI State Machine, Double-Enter Fix & Bilingual Polish (`P1-4`, `P1-5`, `P1-7`, `P2-1`–`P2-5`, Low)**: Guarded `Ctrl+K` / footer actions button when no app actions exist, scoped `is_file_search_active()` strictly to `ViewMode::SearchList`, moved `last_dedup_merges` assignment inside `store.lock()`, eliminated duplicate `Enter` launches by removing redundant `InputEvent::PressEnter` handling in `launcher/mod.rs` (locked via `assert_eq!(launched.len(), 1)`), localized typed `WebShortcutError`/badges/direct-URL titles, verified all 4 Settings tabs fit without overflow at `22 px`, and eliminated duplicate per-frame `query_custom_providers` calls.

### Independent Pre-Commit Audit — Non-Intrusive Update Check (M6.5)

An independent read-only subagent audited the M6.5 non-intrusive GitHub Releases update check across all crates and identified **1 P0, 5 P1, 4 P2, and 5 Low** issues — all resolved and locked with unit + headless GPUI tests (**163/163 tests passing, 0 modularity warnings**):
- **Release URL Allowlist (`P0-1`)**: Replaced substring `..` denylist in `is_trusted_release_url` with a strict path allowlist (`/releases`, `/releases/latest`, `/releases/tag/<safe-tag>`) rejecting `%2e%2e` WHATWG URL traversal, `?`/`#` smuggling, backslashes, and direct `/download/` triggers.
- **WinHTTP & Status Parsing Hardening (`P1-2`, `P1-5`, `P2-3`, Low-3/4)**: Split `crates/sling-win/src/http/{mod,url}.rs` to preserve modularity headroom, failed closed if `WinHttpSetOption(REDIRECT_POLICY_NEVER)` or `WinHttpQueryHeaders` fails, capped non-2xx error body reads to 4 KiB so oversized 404/403 pages still report exact status codes, clamped resolve/connect timeouts to caller budget, switched WinHTTP errors to locale-neutral ASCII, and matched `SlingError::Platform` leading `HTTP <code>` directly so 5xx bodies cannot spoof `404`/`403`.
- **SemVer, Overflow Safety & Cadence (`P1-1`, `P1-3`, `P2-2`, Low-2)**: Enforced `UNIX_EPOCH.checked_add(...)` preventing Windows `FILETIME` overflow panics on oversized `last_checked_epoch_secs`, rejected SemVer leading zeros + invalid `+build` with overflow-free numeric pre-release ordering (`Ord`/`Eq` consistent), added >1h forward clock-skew recovery and 12h passive failure backoff (supporting multi-week tray uptime), and validated cached `last_seen_published_date`.
- **UI Promotion, Cache Hygiene & Layout (`P1-4`, `P2-1`, `P2-4`, Low-1)**: Promoted in-flight passive checks to manual when clicking "Check Now" (single HTTP GET, full feedback), cleared stale `last_seen_*` on `NoReleasePublished`, reset transient `Available` on Settings reopen so skipped versions stay quiet, matched `skipped_version` via `SemVer::parse`, placed the compact Updates card below the 3 diagnostic buttons (while lifting the new-version banner to top of About when available), eliminated redundant per-frame `engine.config()` clones, and verified English `22 px` layout with `settings-tab-about-badge` + `settings-esc-kbd` visible.

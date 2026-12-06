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
| Formatting & Lints | `cargo fmt --all -- --check` & `cargo clippy --workspace --all-targets -- -D warnings` clean |
| Automated Test Suite | **48 passed / 0 failed** (`core` 8, `portable` 10, `search` 10, `win` 10, `engine` 6, `ui` 1 unit + 3 headless UI integration tests) |
| 2,000-Item Search Latency (`--release`) | **< 1 ms** (`searches_two_thousand_documents_quickly` finished in `0.00s`) |
| Single-Instance & `--background` Smoke | Passed (`P1_ALIVE=True`, second instance wakes existing window and exits `0`) |
| Release Binary (`sling.exe`) | **26.63 MB** (`lto = "thin"`, `strip = "symbols"`, `codegen-units = 1`, single static exe with GPUI/DirectX/SQLite/selective `icon_assets!`) |
| Background Idle Footprint (`--background`) | **37.41 MB** private bytes (`71 MB` working set incl. shared Win32/D3D11 DLLs after full discovery) |

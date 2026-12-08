# Changelog

All notable changes to **Sling** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Supply-Chain Security & License Compliance**: Added workspace `deny.toml` (enforcing RustSec advisories, verified permissive/weak-copyleft SPDX licenses, `wildcards = "deny"`, and crates.io-only sources across Windows `x64` & `ARM64` targets) plus a dedicated `.github/workflows/security.yml` running `cargo-deny` and `cargo-audit` on PRs, pushes, and a weekly schedule.
- **WinGet Portable Manifests**: Added multi-file WinGet v1.10 manifests under `packaging/winget/` (`InstallerType: zip` + `NestedInstallerType: portable` targeting the Standard ZIP so `winget upgrade` preserves `%LOCALAPPDATA%\Sling`) with automated version/date/SHA256 stamping in `.github/workflows/release.yml` and version-parity tests.
- **Pluggable `ResultProvider` Registry**: Added runtime `SlingEngine::register_provider(Arc<dyn ResultProvider>)` (idempotent replacement by provider name) and `SlingEngine::provider_names()` so built-in and community extensions dispatch dynamically through `query_providers`.
- **Contributor Extension Guide**: Added bilingual [`docs/EXTENDING.md`](./docs/EXTENDING.md) and [`docs/EXTENDING.zh-CN.md`](./docs/EXTENDING.zh-CN.md) documenting how to implement and register pure-Rust `ResultProvider` extensions without violating workspace guardrails.
- **Rolling File Logging & Crash Diagnostics**: Added a zero-dependency bounded rolling logger (`<data>/logs/sling.log`, 512 KiB cap + single `.1` rotated backup) and process-wide `std::panic::set_hook` crash writer in `sling-core::diagnostics`, replacing `eprintln!` in GUI release builds.
- **Live Bilingual UI (`Auto / 简体中文 / English`)**: Added `LanguagePreference` (`auto` / `zh_cn` / `en_us`) in `SlingConfig`, Windows UI display-language probing (`GetUserPreferredUILanguages` with `GetUserDefaultLocaleName` fallback), compile-time typed `sling-ui::i18n` string tables, structured `UninstallKind` localized toasts, localized built-in system command metadata, ASCII-safe Scoop confirmation prompts, and live switching across the launcher, settings, and native Windows system tray menu.
- **Settings "About & Diagnostics" Tab & First-Run Onboarding**: Added `SettingsTab::About` showing version, `gpui-fast` backend, license, storage mode, active paths, and one-click Open Data Folder / Open Logs Folder / Copy Sanitized Diagnostics buttons, plus a clickable first-run banner when no portable roots are configured yet.
- **Scoop Package Manifest**: Added `packaging/scoop/sling.json` (`persist: "data"`, `bin: "sling.exe"`, `autoupdate` via `SHA256SUMS.txt`) and automated hash-populated `sling.json` generation in `.github/workflows/release.yml`.

### Changed
- **Zero-Warning Workspace Modularity**: Split all remaining production files above the 450-line soft target (`crates/sling-portable/src/pe/{mod,rsrc}.rs`, `crates/sling-win/src/uninstall/registry.rs`, `crates/sling-win/src/shell_host/{mod,tray}.rs`, `crates/sling-engine/src/store/{mod,overrides}.rs`, `crates/sling-engine/src/config_ops.rs`, `crates/sling-ui/src/settings_modal/footer.rs`, `crates/sling-ui/src/launcher/{keybindings,window_ops,hotkey_ops}.rs`, `crates/sling-ui/src/i18n/commands.rs`, and `apps/sling/src/shell_loop.rs`)—achieving **0 modularity warnings** across the entire workspace.
- **GPUI Fast Backend**: Switched `gpui-kit` to pure `gpui-fast` mode (`default-features = false, features = ["gpui-fast", "component", "assets"]`) with host-embedded `PerMonitorV2` / `SegmentHeap` / `Common-Controls 6.0` Windows manifest (`apps/sling/sling.manifest.xml`).
- **Floating Tool-Window Mode**: Configured the main launcher window as `WS_EX_TOOLWINDOW` (clearing `WS_EX_APPWINDOW` while hidden prior to first reveal) so Sling never flashes or shows a Taskbar button or clutters `Alt+Tab`.
- **Dual Launcher Layout Modes**: Added **Standard Detail Mode** (with Recent-First ranking under `最近常用 · RECENT`) and **Raycast-style Compact Bar** (upper-third anchored single search bar that expands strictly downward on input).
- **Click-to-Record Global Hotkey**: Replaced text hotkey input with mouse-press global hotkey capture (`WM_SUSPEND_HOTKEY` + `cx.intercept_keystrokes`) supporting standard and OEM keys with automatic rollback on cancel or conflict.
- **Official Brand Icon & Windows Identity**: Added multi-DPI **Kinetic Arc · Ceramic Portable** icon assets (`16–256px`), dynamic Cargo-synced `VS_VERSION_INFO` in `sling.rc`, explicit `SetCurrentProcessExplicitAppUserModelID("Sling.Launcher")`, and class/window icon binding across `sling.exe`, Task Manager, and system tray.
- **Real Win10 / Win11 Frosted Glass & Typography Controls**: Native Acrylic / Mica / MicaAlt / Blur / Solid backdrops with `10%–100%` opacity slider, `75%–150%` proportional vector scaling, `12–22 px` independent font size slider, and live Always-on-Top toggle.
- **Privacy-First AI Functional Search**: Built-in zero-network common-app catalog + optional OpenAI-compatible HTTP enricher (local Ollama/LM Studio or cloud) with loopback-only lock, path/PII redaction, and Windows DPAPI secret storage.
- **Multi-Arch PE Deduplication & High-Fidelity Icons**: COFF `Machine` (`x86`/`x64`/`ARM64`) filtering and sibling collapsing, 96×96 original icon extraction with `.ico` sidecar fallback, and 4-worker priority warm-up pool.
- **Dual-Mode Category Grid & Safe Uninstall**: `Ctrl+G` Portable Category Grid with drag-and-drop onboarding, cursor-anchored right-click context menus, and source-aware safe uninstall / Recycle Bin (`FOF_ALLOWUNDO` strictly scoped to top-level portable app subfolders).
- **Open-Source Launch Infrastructure**: Dual `MIT OR Apache-2.0` license files, bilingual `README`, `CONTRIBUTING`, `SECURITY`, GitHub issue/PR templates, and Windows GitHub Actions CI & automated Release workflows.

## [0.1.0] - 2026-12-07

### Added
- Initial 6-crate Cargo workspace (`sling-core`, `sling-portable`, `sling-search`, `sling-win`, `sling-engine`, `sling-ui`, `apps/sling`) enforcing strict unidirectional DAG and isolated Win32 `unsafe` code.
- Pure-Rust portable PE heuristic scanner, `appinfo.ini` / Scoop `manifest.json` / `.sling.toml` metadata parsers, and USB volume serial relative-path rebinding.
- Windows multi-source discovery (Start Menu `.lnk`, UWP/MSIX, Scoop, Registry `App Paths`) with SQLite WAL persistence, immutable `Arc<IndexSnapshot>` UI reads, and debounced `notify` file watching.
- In-memory fuzzy + Chinese Pinyin search (`nucleo-matcher`), Frecency ranking, `(query -> app_id)` memory boost, inline calculator, and built-in system commands.
- 5A self-portable storage detection (`portable` marker or `data/` directory beside `sling.exe`), single-instance named Mutex guard, global hotkey, and native Windows tray menu.

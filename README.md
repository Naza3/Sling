<p align="center">
  <img src="assets/icons/sling.png" width="96" height="96" alt="Sling Logo" />
</p>

<h1 align="center">Sling</h1>

<p align="center">
  <strong>A lightweight, single-process, GPU-accelerated Windows app &amp; portable-package launcher built with Rust + <code>gpui-kit</code> (<code>gpui-fast</code>).</strong>
</p>

<p align="center">
  English | <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="./LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License: MIT OR Apache-2.0" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6.svg" alt="Platform: Windows 10 / 11" />
  <img src="https://img.shields.io/badge/rust-1.88%2B%20(edition%202024)-orange.svg" alt="Rust 1.88+" />
</p>

---

## Why Sling?

Most Windows launchers treat portable software folders (`D:\Portable`, USB drives, Scoop, green apps) as second-class citizens—dumping dozens of `uninstall.exe`, `updater.exe`, and `helper.exe` binaries into search results or breaking when a portable drive letter changes.

**Sling** is built from the ground up for Windows power users who mix installed apps with large portable toolboxes:

- **Native GPU Performance (`Rust + gpui-fast`)** — Single native process with zero Electron/WebView overhead, lock-free immutable `Arc<IndexSnapshot>` reads (`< 2 ms` keystroke filtering across 2,000+ entries), and zero idle CPU polling.
- **Smart Portable PE Heuristic Engine** — Inspects PE headers read-only (GUI vs. CUI subsystem, COFF architecture `x64`/`x86`/`ARM64` deduplication, embedded icon resources, `VS_VERSION_INFO`, folder-name similarity, and depth scoring) alongside `AppInfo/appinfo.ini`, Scoop `manifest.json`, and `.sling.toml`.
- **Canonical Cross-Source Deduplication** — Automatically collapses duplicate entries when the same app exists in Start Menu, Portable folders, Scoop, UWP, or Registry (`PortableFirst` / `InstalledFirst` / `ExactPathOnly` in Settings), preserves PWAs, side-by-side channels (`Insiders`/`Canary`), and multi-version installs (`Python 3.11` vs. `3.12`), fuses bilingual aliases with Pinyin indexing, and losslessly migrates pins and launch history.
- **USB & Drive-Letter Resilient** — Tracks portable roots by Windows volume serial number + normalized relative paths so pins, aliases, categories, and frecency survive USB drive-letter changes.
- **Portable-Safe Launching** — Always binds working directory (`CWD`) to the target `.exe` parent directory (unless explicitly overridden) and supports `Ctrl+Shift+Enter` UAC elevation (`runas`).
- **Dual Layout & Visual Category Grid** — Switch between **Standard Detail Mode** (with Recent-First ranking + Inspector pane), **Raycast-style Compact Bar**, and **Portable Category Grid (`Ctrl+G`)** with drag-and-drop onboarding.
- **Chinese Pinyin, Web Prefixes & Zero-DLL Everything Search** — Full Pinyin, initials, polyphones (`wyy` → NetEase Cloud Music, `suoping` → Lock Screen), inline calculator (`128 * 4`), customizable web search prefixes (`g`, `gh`, `bd`, `bi`, `b`, `zh`, `cr`) & direct `https://` URLs, zero-DLL native Everything IPC file search (`f <query>` for Everything 1.4 / 1.5a), and privacy-first offline + optional OpenAI-compatible AI functional tags.
- **Native Win10 / Win11 Glass & Floating Ergonomics** — Real Acrylic / Mica / MicaAlt / Blur / Solid backdrops with continuous opacity (`10%–100%`), proportional vector scaling (`75%–150%`), independent font size (`12–22 px`), floating `WS_EX_TOOLWINDOW` (no Taskbar / `Alt+Tab` clutter), click-to-record global hotkeys, and optional zero-lag Raw Input double-tap modifier wake (`Ctrl` / `Alt` / `Shift`).
- **Bilingual UI & Diagnostics Built-In** — Live `Auto / 简体中文 / English` switching (auto-detecting Windows display locale and updating the native system tray menu in real time), bounded rolling logs + crash panic capture (`logs/sling.log`), and a Settings **About & Diagnostics** tab with one-click sanitized report copy.
- **Self-Portable by Design (5A)** — Drop an empty `portable` file or `data/` folder beside `sling.exe` and all config, SQLite DB, icon caches, and rolling logs stay self-contained; otherwise stores under `%LOCALAPPDATA%\Sling`.

---

## Discovery Sources

| Source | Mechanism | Notes |
| --- | --- | --- |
| **Portable Roots** | Pure-Rust PE header & heuristic scorer | Multi-arch collapse (`x64`/`ARM64`/`x86`), blacklist pruning, USB volume serial rebinding |
| **Start Menu** | Win32 `IShellLinkW` (`.lnk`) | Preserves target, arguments, working directory, and custom icons |
| **UWP / MSIX** | `shell:AppsFolder` (`IShellItem`) | Native Windows Store & packaged apps |
| **Scoop** | `apps/` & `shims/` + `manifest.json` | User and global Scoop installations |
| **Registry `App Paths`** | `HKLM` / `HKCU` App Paths | Classic Win32 registered tools |
| **Built-in Providers** | `ResultProvider` & Everything IPC | Inline calculator, customizable web search prefixes (`g`/`gh`/`bd`…), direct `http(s)://` URLs, zero-DLL Everything file search (`f `), and system commands |

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Alt + Space` *(customizable)* | Toggle Sling on the active cursor monitor |
| `Enter` | Launch selected app / copy calculator result |
| `Ctrl + Shift + Enter` | Launch selected app as Administrator (`runas`) |
| `Ctrl + K` / Right-click | Open Actions Popover (Pin, Edit, Open Folder, Copy Path, Hide, Uninstall / Trash) |
| `Ctrl + G` | Toggle Portable Category Grid Drawer |
| `Ctrl + I` | Toggle Inspector side pane |
| `Ctrl + E` | Edit alias, category, arguments, and working directory |
| `Ctrl + P` | Pin / Unpin selected item |
| `Ctrl + ,` | Open Settings modal |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | Zoom UI scale (`75%–150%`) / reset to `100%` |
| `Esc` | Step back (overlay → clear query → hide window) |

---

## Self-Portable Mode

Sling automatically detects its storage mode at startup:

- **Portable Mode**: Create an empty file named `portable` (or a `data/` directory) next to `sling.exe`. All files stay in `<exe_dir>/data/`:
  - `config.toml` — Human-readable settings
  - `sling.db` — SQLite WAL index & user overrides
  - `cache/icons/` — Content-addressed PNG icon cache
  - `logs/sling.log` — Bounded rolling runtime & crash log (`512 KiB` + `.1` backup)
- **Standard Mode** *(default)*: Stores the same structure in `%LOCALAPPDATA%\Sling\`.

Pass `--background` to launch pre-warmed and hidden in the system tray (used automatically by the optional Launch-at-Startup setting).

### Installing via Scoop or WinGet

Each GitHub Release publishes ready-to-use manifests stamped with real version numbers and SHA256 checksums:

- **Scoop (Self-Portable + `persist: "data"`)** — templated from [`packaging/scoop/sling.json`](./packaging/scoop/sling.json):
  ```powershell
  scoop install https://github.com/<owner>/Sling/releases/latest/download/sling.json
  ```
- **WinGet (Portable ZIP -> `%LOCALAPPDATA%\Sling`)** — multi-file v1.10 manifests templated from [`packaging/winget/`](./packaging/winget/) targeting the standard archive so `winget upgrade` always preserves your settings and SQLite index.

> **SmartScreen Notice**: Open-source release binaries are currently unsigned. On first launch Windows SmartScreen may show *"Windows protected your PC"*—verify the SHA256 against `SHA256SUMS.txt` on the Release page and choose **More info → Run anyway** (or build from source below).

---

## Privacy & Safety Guarantees

- **Zero Telemetry**: Sling sends zero analytics or background network requests.
- **Offline-First AI Enrichment**: Common apps are categorized via a built-in zero-network catalog. Optional OpenAI-compatible HTTP enrichment (works with local Ollama / LM Studio or cloud endpoints) enforces a loopback-only lock by default, transmits only redacted `(idx, name, exe, pe_desc)` tuples (never local paths or aliases), and encrypts API keys using Windows DPAPI (`CryptProtectData`).
- **Safe Uninstall / Recycle Bin**: Portable deletion (`SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)`) is strictly guarded to a single top-level app subfolder inside a configured portable root, resolves reparse points/junctions, and always displays the native Windows confirmation dialog.
- **Automated Supply-Chain Auditing**: [`deny.toml`](./deny.toml) and [`.github/workflows/security.yml`](./.github/workflows/security.yml) continuously enforce RustSec advisories (`cargo-audit` + `cargo-deny`), SPDX license compliance (`MIT OR Apache-2.0` compatible), no wildcard deps, and crates.io-only sources across Windows `x64` and `ARM64` targets.

---

## Building from Source

### Prerequisites

- **OS**: Windows 10 (1809+) or Windows 11 (`x86_64` or `aarch64`)
- **Rust**: `1.88+` (Edition 2024; verified on `1.100`)
- **Windows 10/11 SDK**: Required for `rc.exe` (embedding icon/version/manifest resources) and `fxc.exe` (compiling `gpui-fast` HLSL shaders in release builds)

### Build & Run

```powershell
# Debug build & run
cargo run --bin sling

# Optimized Release build (single static exe)
cargo build --release --bin sling

# Run in background tray mode
.\target\release\sling.exe --background
```

### Verification & Guardrails

```powershell
# Architecture DAG, unsafe isolation, formatting & clippy (-D warnings)
pwsh -File scripts/check-guardrails.ps1

# Full workspace test suite (pure core + Win32 + headless gpui-fast UI tests)
cargo test --workspace

# Reproducible Windows runtime benchmark (cold start, Private WS memory, handles, idle CPU & wake latency)
pwsh -File scripts/bench-runtime.ps1
```

---

## Documentation

- [Architecture Design](./docs/ARCHITECTURE.md) ([中文](./docs/ARCHITECTURE.zh-CN.md))
- [Requirements & Product Direction](./docs/REQUIREMENTS.md) ([中文](./docs/REQUIREMENTS.zh-CN.md))
- [Development Roadmap](./docs/ROADMAP.md) ([中文](./docs/ROADMAP.zh-CN.md))
- [Code Review Protocol & Audit Log](./docs/REVIEW.md) ([中文](./docs/REVIEW.zh-CN.md))
- [Extending Sling (`ResultProvider` Guide)](./docs/EXTENDING.md) ([中文](./docs/EXTENDING.zh-CN.md))
- [Changelog](./CHANGELOG.md) ([中文](./CHANGELOG.zh-CN.md)) · [Contributing](./CONTRIBUTING.md) · [Security Policy](./SECURITY.md)

---

## License

Dual-licensed under either of:

- [MIT License](./LICENSE-MIT)
- [Apache License, Version 2.0](./LICENSE-APACHE)

at your option.

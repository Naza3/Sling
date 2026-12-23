<div align="center">
  <img src="./assets/icons/sling.png" width="84" height="84" alt="Sling Logo" />

  <h1>Sling</h1>

  <p>
    <strong>Native GPU-accelerated Windows launcher built for installed apps and portable toolboxes.</strong>
  </p>

  <p>
    English · <a href="./README.zh-CN.md">简体中文</a> ·
    <a href="https://github.com/Naza3/Sling/releases/latest"><strong>Download</strong></a> ·
    <a href="./CHANGELOG.md">Changelog</a> ·
    <a href="./docs/ARCHITECTURE.md">Architecture</a>
  </p>

  <p>
    <a href="https://github.com/Naza3/Sling/releases/latest"><img src="https://img.shields.io/github/v/release/Naza3/Sling?style=flat-square&label=release&color=10B981&labelColor=131722" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-5E6AD2?style=flat-square&labelColor=131722" alt="Windows 10 / 11" />
    <img src="https://img.shields.io/badge/Rust%20%2B%20GPUI-1.89%2B-38BDF8?style=flat-square&labelColor=131722" alt="Rust 1.89+ and GPUI" />
    <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MITNC--1.0-EF4444?style=flat-square&labelColor=131722" alt="License: MITNC-1.0" /></a>
  </p>
</div>

<br />

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/branding/hero-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/branding/hero-light.svg" />
    <img src="./assets/branding/hero-dark.svg" alt="Sling Floating Glass Launcher Preview" width="100%" />
  </picture>
</p>

<br />

<div align="center">

| **`~13.5 MiB`** | **`< 2 ms`** | **`~16 ms`** | **`0 WebView`** |
| :---: | :---: | :---: | :---: |
| Single static `.exe` (`lto="fat"`) | Pinyin + fuzzy across 2K+ apps | Hotkey wake latency (P50) | Pure Rust + `gpui-fast` GPU |

</div>

<br />

## Morphing Layouts & Studio Workbench

Switch effortlessly between **Standard Detail**, distraction-free **Zen Compact**, taskbar-covering **Fullscreen Launchpad (`F11`)**, **Category Grid (`Ctrl+G`)**, and an on-demand resizable **7-Section Settings Studio (`Ctrl+,`)**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/branding/modes-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/branding/modes-light.svg" />
    <img src="./assets/branding/modes-dark.svg" alt="Sling Compact Bar, Fullscreen Launchpad, and Settings Studio" width="100%" />
  </picture>
</p>

<br />

## Why Sling

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Portable First-Class Citizen</strong><br />
      Read-only PE header scoring filters <code>unins*</code>, <code>helper*</code>, and iconless CLI noise, collapses <code>x64</code>/<code>ARM64</code>/<code>x86</code> siblings to your native OS architecture, binds <code>CWD</code> to the target folder, and survives USB drive-letter changes via volume serials.
    </td>
    <td width="50%" valign="top">
      <strong>Canonical Cross-Source Dedup</strong><br />
      Unifies Start Menu (including MSI advertised shortcuts), Portable roots, Scoop, UWP/MSIX, and Windows Registry under configurable policies while preserving PWAs, side-by-side channels, multi-version tools, pins, and launch history.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Pinyin, Web Prefixes &amp; Everything IPC</strong><br />
      Full, initial, and polyphone Chinese Pinyin (<code>wyy</code>, <code>suoping</code>), inline calculator (<code>128 * 32</code>), customizable web prefixes (<code>g</code>, <code>gh</code>, <code>bd</code>…) &amp; direct URLs, plus zero-DLL native Everything 1.4/1.5a file search (<code>f &lt;query&gt;</code>).
    </td>
    <td width="50%" valign="top">
      <strong>Native Win10 / Win11 Glass &amp; Ergonomics</strong><br />
      True Acrylic, Mica, MicaAlt, and Blur with <code>10%–100%</code> opacity, <code>75%–150%</code> GPU vector scaling, 5-step first-run Welcome Studio, drag-to-reorder categories, click-to-record hotkeys, and zero-VRAM idle release.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Offline-First &amp; Optional Local AI</strong><br />
      Built-in zero-network app taxonomy works completely offline. Optional OpenAI-compatible enrichment (Ollama, LM Studio, or cloud) locks to loopback by default, strips local paths/PII, and encrypts API keys via Windows DPAPI.
    </td>
    <td width="50%" valign="top">
      <strong>5A Self-Portable &amp; Safe Self-Update</strong><br />
      Drop an empty <code>portable</code> file or <code>data/</code> directory beside <code>sling.exe</code> to stay 100% self-contained. Built-in SHA-256 verified exit-to-install updates require zero background daemon and send zero telemetry.
    </td>
  </tr>
</table>

<br />

## Quick Start

- **Direct Download**: Grab `sling-v*-windows-x64.zip` *(Standard -> `%LOCALAPPDATA%\Sling`)* or `sling-v*-windows-x64-portable.zip` *(5A Self-Portable -> `<exe_dir>\data\`)* from [**GitHub Releases**](https://github.com/Naza3/Sling/releases/latest).
- **Scoop** *(Self-Portable with persisted `data/`)*:
  ```powershell
  scoop install https://github.com/Naza3/Sling/releases/latest/download/sling.json
  ```
- **WinGet**: Ready-to-use v1.10 manifests are published alongside every release ([`packaging/winget/`](./packaging/winget/)) targeting the Standard ZIP so upgrades always preserve your settings and SQLite index.

> [!NOTE]
> Open-source release binaries are currently unsigned. On first run, verify the archive against `SHA256SUMS.txt` on the Release page and click **More info → Run anyway** in SmartScreen (or build from source below). Pass `--background` to start pre-warmed in the system tray.

<br />

## Reference

<details>
<summary><strong>Keyboard Shortcuts</strong></summary>

<br />

| Shortcut | Action |
| --- | --- |
| `Alt + Space` *(customizable)* | Toggle Sling on the active cursor monitor |
| `Enter` / `Ctrl + Shift + Enter` | Launch selected app / launch as Administrator (`runas`) |
| `F11` | Toggle edge-to-edge Fullscreen Launchpad |
| `Ctrl + G` | Toggle Portable Category Grid Drawer |
| `Ctrl + K` / Right-click | Open Actions Popover (Pin, Move Category, Edit, Open Folder, Copy Path, Hide, Uninstall) |
| `Ctrl + I` | Toggle Inspector side pane |
| `Ctrl + E` / `Ctrl + P` | Edit alias, category, arguments &amp; CWD / Pin or Unpin |
| `Ctrl + ,` | Open standalone resizable Settings window |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | Zoom UI vector scale (`75%–150%`) / reset to `100%` |
| `Esc` | Step back (close overlay → clear query → hide window) |

*Tip: Type `welcome` anytime to reopen the 5-step Welcome Studio.*

</details>

<details>
<summary><strong>Discovery Sources &amp; 5A Storage Layout</strong></summary>

<br />

| Source | Mechanism | Highlights |
| --- | --- | --- |
| **Portable Roots** | Pure-Rust PE header scorer + incremental `pe_cache` | Native arch collapse (`x64`/`ARM64`/`x86`), `appinfo.ini` / `.sling.toml`, USB volume-serial rebinding |
| **Start Menu** | Win32 `IShellLinkW` + lazy `msi.dll` | Resolves MSI advertised shortcut targets while preserving native `.lnk` launch &amp; icons |
| **UWP / MSIX** | `shell:AppsFolder` (`IShellItem`) | Strict MSIX AUMID validation for Microsoft Store &amp; packaged apps |
| **Scoop** | `apps/` &amp; `shims/` + `manifest.json` | User and global installations with junction-safe deduplication |
| **Registry (`App Paths` &amp; `Uninstall`)** | `HKLM` / `HKCU` App Paths + GUI `Uninstall` fallback | Classic Win32 tools &amp; desktop-only GUI apps with strict PE / CLI / cache noise filtering |
| **Built-in Providers** | `ResultProvider` trait &amp; Everything IPC | Calculator, customizable web prefixes, direct URLs, Everything file search (`f `), system commands |

Storage layout (`<exe_dir>/data/` when a `portable` file or `data/` folder exists beside `sling.exe`; otherwise `%LOCALAPPDATA%\Sling\`):
`config.toml` · `sling.db` *(SQLite WAL)* · `cache/icons/` *(content-addressed 64×64 PNG)* · `logs/sling.log` *(512 KiB rolling + crash hook)*.

</details>

<details>
<summary><strong>Privacy, Safety &amp; Supply-Chain Guarantees</strong></summary>

<br />

- **Zero Telemetry**: Zero analytics, zero background phoning home; version update checks are optional and manual/7-day throttled against GitHub Releases only.
- **Privacy-First AI**: Loopback-only lock by default; transmits only redacted `(idx, name, exe, pe_desc)` tuples (never local paths or aliases); API keys encrypted via Windows DPAPI (`CryptProtectData`).
- **Guarded Uninstall / Recycle Bin**: Portable deletion (`FOF_ALLOWUNDO`) is strictly confined to a single top-level subfolder inside a configured portable root, checks reparse points/junctions, and always shows the native Windows confirmation dialog.
- **Continuous Supply-Chain Auditing**: [`deny.toml`](./deny.toml) and [`.github/workflows/security.yml`](./.github/workflows/security.yml) enforce `cargo-audit` + `cargo-deny`, SPDX license checks, and crates.io-only sources across Windows `x64` and `ARM64`.

</details>

<details>
<summary><strong>Build from Source &amp; Verification</strong></summary>

<br />

**Prerequisites**: Windows 10 (1809+) or Windows 11 (`x86_64` / `aarch64`), Rust `1.89+` (Edition 2024), Windows 10/11 SDK (`rc.exe` + `fxc.exe`).

```powershell
# Run in Debug mode
cargo run --bin sling

# Build single static Release executable (~13.5 MiB)
cargo build --release --bin sling

# Architecture DAG, unsafe isolation, fmt & clippy (-D warnings)
pwsh -File scripts/check-guardrails.ps1

# Full workspace test suite (pure core + Win32 + headless gpui-fast UI tests)
cargo test --workspace

# Reproducible Windows runtime benchmark
pwsh -File scripts/bench-runtime.ps1
```

</details>

<br />

---

<p align="center">
  <a href="./docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="./docs/REQUIREMENTS.md">Requirements</a> ·
  <a href="./docs/ROADMAP.md">Roadmap</a> ·
  <a href="./docs/REVIEW.md">Review Protocol</a> ·
  <a href="./docs/EXTENDING.md">Extending</a> ·
  <a href="./CONTRIBUTING.md">Contributing</a> ·
  <a href="./SECURITY.md">Security</a>
</p>

<p align="center">
  Licensed solely under the <a href="./LICENSE"><strong>MIT + NO CLAUDE License (MITNC-1.0)</strong></a> (<code>LicenseRef-MITNC-1.0</code>).
</p>

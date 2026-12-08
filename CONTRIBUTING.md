# Contributing to Sling

Thank you for your interest in contributing to **Sling**! This document outlines the architecture rules, local development workflow, and pull request standards.

---

## Development Prerequisites

- **Operating System**: Windows 10 (1809+) or Windows 11 (`x86_64` or `aarch64`)
- **Rust Toolchain**: `1.88+` (Edition 2024) with `rustfmt` and `clippy`
- **Windows 10/11 SDK**:
  - `rc.exe` (used by `apps/sling/build.rs` to embed `sling.ico`, `sling.manifest.xml`, and `VERSIONINFO`)
  - `fxc.exe` (used by `gpui-fast-windows` to compile HLSL shaders in `--release` builds)

---

## Architecture Guardrails

Sling enforces a strict unidirectional Cargo workspace DAG and pure-core testability:

```text
apps/sling -> sling-ui + sling-win -> sling-engine -> sling-search + sling-portable -> sling-core
```

Please follow these non-negotiable rules on every change:

1. **No circular or upward workspace dependencies.**
2. **Pure Core Testability**: `sling-core`, `sling-portable`, `sling-search`, and `sling-engine` must stay pure Rust with **zero** GPUI or Win32 dependencies.
3. **`unsafe` Isolation**: All `unsafe` blocks must live strictly inside `crates/sling-win/src/` and include an explicit `// SAFETY:` comment (`undocumented_unsafe_blocks = "deny"`).
4. **Never Block the UI Thread**: Disk scanning, PE parsing, SQLite I/O, icon extraction, HTTP calls, and process spawning run off the GPUI render thread.
5. **Separate Discovery from Overrides**: Rescans overwrite discovered records only; user pins, aliases, categories, blacklists, and Frecency stay in override/usage tables keyed by stable `AppId`.
6. **Windows Portable Launch Rule**: Always bind the child process working directory (`CWD`) to the target `.exe` parent directory unless overridden by `.lnk` or user configuration.
7. **Lean Assets & Modularity**: Use `gpui_kit::assets::icon_assets!` for UI chrome icons and keep production files modular (`<= 450` lines soft target, `<= 600` lines hard cap).

---

## Local Verification Checklist

Before opening a pull request, run both commands locally and ensure they exit `0`:

```powershell
# 1. Enforces DAG, unsafe isolation, file modularity, rustfmt, and clippy (-D warnings)
pwsh -File scripts/check-guardrails.ps1

# 2. Runs all unit tests + headless gpui-fast UI integration tests
cargo test --workspace

# 3. Optional: Verify RustSec advisories, SPDX licenses, bans, and sources locally (enforced in CI)
cargo deny check --locked
```

For significant architectural or milestone changes, update both English and Chinese docs under `docs/` (`ARCHITECTURE`, `ROADMAP`, `REVIEW`).

Want to add a new built-in command or micro-tool (e.g. web search prefix, bookmarks, Everything)? See the [Provider Extension Guide](./docs/EXTENDING.md) ([中文](./docs/EXTENDING.zh-CN.md)).

---

## Commit Convention

Use [Conventional Commits](https://www.conventionalcommits.org/):

```text
<type>(<scope>): <concise imperative summary>
```

- **Types**: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `chore`, `build`, `ci`
- **Scopes**: `workspace`, `core`, `portable`, `search`, `win`, `engine`, `ui`, `app`, `roadmap`, `docs`

Keep commits atomic: bundle each logical change with its regression tests and corresponding doc updates.

---

## Licensing

By contributing to Sling, you agree that your contributions will be dual-licensed under the [MIT License](./LICENSE-MIT) and the [Apache License, Version 2.0](./LICENSE-APACHE).

# Sling — AI Continuous Development Guide

Sling is a lightweight, high-performance Windows-first app & portable-package launcher built with **Rust + gpui-kit (GPUI)** in a Linear × Raycast aesthetic.

## Core Product Positioning (Locked)
- **Platform**: Windows 10/11 deep-first (`sling-win` isolated behind `sling-core` traits).
- **UX**: Dual-mode — Keyboard Search Flow + Portable Category Grid Drawer (`Ctrl+G`).
- **Portable Strategy**: Smart read-only discovery + PE heuristic + auto CWD + user overrides (not a package/archive manager in V1).
- **Scope**: Focused, ultra-light launcher; keep V1 restrained, extend via `ResultProvider` trait.
- **Self-Portable**: If `portable` file or `data/` directory exists beside `sling.exe`, store all config, DB, and caches locally; otherwise use `%LOCALAPPDATA%\Sling`.

## Architecture Guardrails
1. **Strict Workspace DAG**: `apps/sling` → `sling-ui` + `sling-win` → `sling-engine` → `sling-search` + `sling-portable` → `sling-core`. Never introduce circular or upward dependencies.
2. **Pure Core Testability**: `sling-core`, `sling-portable`, and `sling-search` MUST stay pure Rust with zero GPUI or Win32 dependencies so `cargo test` runs fast and deterministically.
3. **Never Block UI Thread**: All disk scanning, PE parsing, SQLite I/O, icon extraction, and process spawning run off the GPUI render thread. UI reads immutable `Arc<IndexSnapshot>`.
4. **Separate Discovery from Overrides**: Rescans overwrite discovered records only; pins, aliases, categories, blacklists, and Frecency live in user-override tables keyed by stable `AppId`.
5. **Asset & Memory Discipline**: Use `gpui_kit::assets::icon_assets!` for UI chrome icons instead of `AllAssets`. Keep files modular (< ~350 lines per file where practical).
6. **Windows Portable Launch Rule**: Always set working directory (`CWD`) to the target `.exe` parent directory unless overridden by `.lnk` or user config.

## Git Conventions
- **Commit Format** (Conventional Commits): `<type>(<scope>): <concise imperative summary>`
  - Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `chore`, `build`
  - Scopes: `workspace`, `core`, `portable`, `search`, `win`, `engine`, `ui`, `app`, `roadmap`, `docs`
- **Atomic Commits**: Commit each completed subtask together with its unit tests and corresponding bilingual doc updates. Never mix unrelated refactors and feature work in one commit.
- **Branching**: `main` stays always buildable and green (`fmt` + `clippy` + `test`). Use `feat/<topic>` or `fix/<topic>` for larger changes when working in parallel.
- **No Junk Files**: Never commit `/target/`, `*.log`, local `data/` caches, or temporary debug artifacts.

## Verification Checklist (Every Milestone / PR)
- `pwsh -File scripts/check-guardrails.ps1` (enforces DAG, `unsafe` isolation, file modularity, `fmt`, and `clippy -D warnings` with `undocumented_unsafe_blocks = "deny"`)
- `cargo test --workspace`
- Update both English and Chinese docs (`docs/ROADMAP.md` & `docs/ROADMAP.zh-CN.md`), and record significant design changes in `docs/ARCHITECTURE.md` & `docs/ARCHITECTURE.zh-CN.md`.

## Key Project Docs (Bilingual)
- `docs/REQUIREMENTS.md` / `docs/REQUIREMENTS.zh-CN.md` — Locked directions & prioritized feature backlog
- `docs/ARCHITECTURE.md` / `docs/ARCHITECTURE.zh-CN.md` — Workspace layout, data flow, PE heuristic, DB schema & ADRs
- `docs/ROADMAP.md` / `docs/ROADMAP.zh-CN.md` — Phased milestones (M0–M4) and acceptance criteria
- `docs/REVIEW.md` / `docs/REVIEW.zh-CN.md` — 5-tier code review protocol, release gate & hardening audit log
- `AGENTS.zh-CN.md` — Chinese mirror of this guide

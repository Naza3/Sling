# Sling Requirements Baseline

> 中文版：[REQUIREMENTS.zh-CN.md](./REQUIREMENTS.zh-CN.md)

## 1. Confirmed Product Directions
| # | Dimension | Decision |
| :- | :--- | :--- |
| 1 | Target Platform | **1A** — Windows 10/11 deep-first (Win32/COM/UWP/PE/Mica/Blurred), platform traits kept clean |
| 2 | Interaction Mode | **2B** — Dual-mode: Keyboard Search Flow + Portable Category Grid Drawer (`Ctrl+G`) |
| 3 | Portable Strategy | **3A** — Smart discovery, PE heuristic filtering, auto CWD, manual override/hide (no heavy archive manager in V1) |
| 4 | Feature Boundary | **4A** — Focused ultimate launcher (low memory, restrained scope, `ResultProvider` reserved for light extensions) |
| 5 | Self-Portability | **5A** — First-class portable mode (`portable` marker or `data/` folder next to executable) |

## 2. Prioritized Functional Requirements

### A. Discovery & Portable Intelligence
- **A1** `[P0]` Installed apps: Start Menu `.lnk` (System + User), Registry `App Paths`, UWP/MSIX (`shell:AppsFolder`)
- **A2** `[P0]` Package managers: Scoop (`apps` / `shims`), optional Winget supplemental discovery
- **A3** `[P0]` Portable root directories: Multi-root config, max depth, folder/file blacklists
- **A4** `[P0]` PE Header Heuristic Scorer: Subsystem (`GUI` vs `CUI`), icon resources, `VersionInfo`, depth/folder-name affinity; auto-filter `unins*`/`update*`/`*helper*`/`crashpad*`
- **A5** `[P1]` Portable metadata specs: PortableApps `appinfo.ini`, Scoop `manifest.json`, custom `.sling.toml`
- **A6** `[P0]` Manual curation: One-click hide/blacklist false positives, drag-and-drop `.exe`/folder onboarding, custom aliases & tags
- **A7** `[P1]` Removable media resilience: Root-relative paths + volume serial tracking (survives USB drive-letter changes)
- **A8** `[P0]` Instant cache & live watcher: SQLite (WAL) instant startup load + background reconciliation + `notify` incremental updates

### B. Search, Ranking & Memory
- **B1** `[P0]` Sub-3ms fuzzy matching (`nucleo-matcher`) with matched-character highlighting
- **B2** `[P0]` Chinese Pinyin search (full pinyin, initials, polyphones)
- **B3** `[P0]` Frecency dynamic ranking + `(query -> app_id)` exact selection memory boost
- **B4** `[P1]` Scope filtering (`All` / `Portable` / `Installed` / `Scoop`) via `Tab` pills & quick prefixes (e.g. `p `)

### C. Visuals & Dual-Mode UX (Linear × Raycast)
- **C1** `[P0]` Async native icon pipeline (`.lnk` → PE high-res → `IShellItemImageFactory`), disk PNG/WebP cache
- **C2** `[P0]` Borderless Blurred/Mica window, Obsidian Dark & Linear Light themes (follow system), collapsible Inspector
- **C3** `[P0]` Floating Actions Popover (`Ctrl+K`): Launch, Run as Admin, Open Folder, Copy Path, Pin, Edit Alias/Category, Hide
- **C4** `[P1]` Built-in Settings view: Manage portable roots, blacklist rules, hotkey, theme, auto-start
- **C5** `[P1]` **Portable Category Grid Drawer (`Ctrl+G`)** *(promoted by 2B)*: Group portable & pinned tools by folder/category in a scannable icon grid with drag-and-drop support

### D. Window Lifecycle & OS Integration
- **D1** `[P0]` Global hotkey (`Alt+Space` / customizable, optional double-`Ctrl`) + hide on focus loss
- **D2** `[P0]` Pre-warmed hidden window, active-cursor monitor positioning, crisp multi-DPI scaling
- **D3** `[P0]` Portable-safe executor: auto `CWD = exe_dir`, custom args, UAC elevation (`runas`)
- **D4** `[P0]` System tray menu + single-instance guard + optional launch-at-startup
- **D5** `[P0]` **Self-Portable Mode** *(promoted by 5A)*: Local `data/` storage when marker exists

### E. Micro-Tools & Extensibility
- **E1** `[P1]` Built-in micro-commands: Instant calculator, system commands (Lock/Sleep/Restart Explorer/Empty Recycle Bin), Rescan
- **E2** `[P2]` Web quick-search prefixes (`gh`, `g`, custom URL templates)
- **E3–E5** `[P2]` Everything SDK file search, clipboard history, lightweight external script/plugin providers

### F. Engineering & Performance Guardrails (AI Long-Term Dev)
- **F1** `[P0]` 6-crate Cargo Workspace with strict unidirectional dependency DAG
- **F2** `[P0]` Automated offline unit tests (`core`/`portable`/`search`) + `gpui-kit` headless UI tests
- **F3** `[P0]` Persistent repo docs (`AGENTS.md`, `REQUIREMENTS.md`, `ARCHITECTURE.md`, `ROADMAP.md`)
- **F4** `[P0]` Performance budgets: Hotkey-to-frame `< 30ms`, Search (2k items) `< 2ms`, Release Idle RAM `< 35MB`, Binary `< 15MB`

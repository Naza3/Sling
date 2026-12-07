# Sling — AI 长期持续开发指南

> English version: [AGENTS.md](./AGENTS.md)

Sling 是一款基于 **Rust + gpui-kit (GPUI)**、采用 Linear × Raycast 现代美学的 Windows 优先轻量级高性能应用与便携包启动器。

## 核心产品定位（已锁定）
- **目标平台**：Windows 10/11 深度优先（`sling-win` 收口在 `sling-core` Trait 之后）。
- **交互形态**：双形态 — 键盘搜索流 + 便携分类网格抽屉（`Ctrl+G`）。
- **便携策略**：只读智能发现 + PE 启发式评分 + 自动绑定 `CWD` + 用户覆盖层（V1 不做重型压缩包管理器）。
- **能力边界**：克制、超轻量启动器；通过 `ResultProvider` Trait 预留轻量扩展点。
- **自身便携**：若 `sling.exe` 同级存在 `portable` 标记文件或 `data/` 目录，所有配置、数据库与缓存全部存本地；否则使用 `%LOCALAPPDATA%\Sling`。

## 架构红线（不可违背）
1. **严格单向 Workspace DAG**：`apps/sling` → `sling-ui` + `sling-win` → `sling-engine` → `sling-search` + `sling-portable` → `sling-core`。严禁反向或循环依赖。
2. **纯核心可测试性**：`sling-core`、`sling-portable`、`sling-search` 必须保持纯 Rust，严禁引入 GPUI 或 Win32 依赖，确保 `cargo test` 离线极速通过。
3. **严禁阻塞 UI 线程**：一切磁盘扫描、PE 解析、SQLite 读写、图标提取与进程启动均在后台线程执行；UI 只读不可变 `Arc<IndexSnapshot>`。
4. **发现数据与用户覆盖分离**：目录重扫只刷新自动发现记录；置顶、别名、分类、黑名单与 Frecency 热度存储在以稳定 `AppId` 关联的用户覆盖表中。
5. **资源与模块化纪律**：界面图标一律使用 `gpui_kit::assets::icon_assets!` 按需嵌入，禁止使用 `AllAssets`。尽量保持单文件精简（约 350 行以内）。
6. **Windows 便携启动铁律**：启动便携 `.exe` 时默认将工作目录（`CWD`）设为目标 `.exe` 所在目录（除非 `.lnk` 或用户配置显式覆盖）。

## Git 提交与协作规范
- **提交信息格式**（Conventional Commits）：`<type>(<scope>): <简洁动词短语>`
  - Type：`feat`、`fix`、`refactor`、`perf`、`test`、`docs`、`chore`、`build`
  - Scope：`workspace`、`core`、`portable`、`search`、`win`、`engine`、`ui`、`app`、`roadmap`、`docs`
- **原子提交原则**：每完成一个小任务即独立提交（包含对应单元测试与双语文档更新），禁止把无关重构与功能改动混在一次提交中。
- **分支约定**：`main` 分支始终保持可编译、全绿灯（`fmt` + `clippy` + `test`）；较大改动可拉出 `feat/<topic>` 或 `fix/<topic>` 分支。
- **纯净仓库**：严禁提交 `/target/`、`*.log`、本地 `data/` 缓存或临时调试文件。

## 每次里程碑 / 提交必查清单
- `pwsh -File scripts/check-guardrails.ps1`（一键校验单向 DAG、`unsafe` 隔离、单文件行数红线、`cargo fmt` 与开启 `undocumented_unsafe_blocks = "deny"` 的 `clippy -D warnings`）
- `cargo test --workspace`
- 同步更新中英文双份文档（`docs/ROADMAP.md` & `docs/ROADMAP.zh-CN.md`，重大设计变更同步记录至 `docs/ARCHITECTURE*.md`）。

## 核心项目文档（中英双语）
- 需求基线：[docs/REQUIREMENTS.zh-CN.md](./docs/REQUIREMENTS.zh-CN.md) / [docs/REQUIREMENTS.md](./docs/REQUIREMENTS.md)
- 架构设计：[docs/ARCHITECTURE.zh-CN.md](./docs/ARCHITECTURE.zh-CN.md) / [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)
- 研发路线：[docs/ROADMAP.zh-CN.md](./docs/ROADMAP.zh-CN.md) / [docs/ROADMAP.md](./docs/ROADMAP.md)
- 审查规范：[docs/REVIEW.zh-CN.md](./docs/REVIEW.zh-CN.md) / [docs/REVIEW.md](./docs/REVIEW.md)

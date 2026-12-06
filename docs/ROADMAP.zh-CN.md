# Sling 分阶段研发路线图

> English version: [ROADMAP.md](./ROADMAP.md)

每个里程碑均保持**可独立编译、可自动化测试（`cargo test --workspace`）、可运行验收**，适合 AI 长期增量迭代。

## Milestone 0 — Workspace 工程重构与底座搭建（`[已完成]`）
- [x] 将当前单 crate 工程重构为 6-Crate Cargo Workspace（`apps/sling`、`crates/sling-{core,portable,search,win,engine,ui}`）。
- [x] 将现有 Linear × Raycast UI Demo 完整迁移至 `sling-ui` + `apps/sling`。
- [x] 使用 `gpui_kit::assets::icon_assets!` 按需嵌入约 35 个界面图标，替换全量 `AllAssets`。
- [x] 在 `sling-core` 中落地 `StoragePaths`（5A 自身便携模式自动探测）与 `SlingConfig`（`config.toml`）。
- [x] 配置 Release 编译优化（`lto = "thin"`、`strip = "symbols"`），建立 `cargo fmt` / `clippy` / `test` 绿灯基线。

## Milestone 1 — 真实多源发现与便携 PE 引擎（`[已完成]` · `V1 核心`）
- [x] 实现 `sling-portable`：PE 头解析（`Subsystem`、图标资源、`VersionInfo`）、可解释评分 `ScoreBreakdown`、黑名单过滤与完整离线单元测试。
- [x] 实现 `sling-win` 多源发现：开始菜单 `.lnk`、注册表 `App Paths`、UWP/MSIX（`shell:AppsFolder`）、Scoop（`apps`/`shims`）。
- [x] 实现 `sling-engine`：SQLite (WAL) 双表存储（发现层与用户覆盖层分离）、`Arc<IndexSnapshot>` 快照发布、`notify` 防抖增量监听。
- [x] 将 `sling-ui` 接入真实 `IndexSnapshot`，替换演示用静态数据。

## Milestone 2 — 搜索大脑、异步原生图标与真实启动（`[已完成]` · `V1 可用`）
- [x] 实现 `sling-search`：`nucleo-matcher` 模糊匹配与高亮区间、中文全拼/首字母/多音字检索、Frecency 衰减与 `(query -> app_id)` 记忆置顶。
- [x] 实现 `sling-win` 原生图标提取 + `sling-engine` 异步内存 / 磁盘 PNG 图标缓存管线。
- [x] 实现 `sling-win` 启动执行层：便携安全 `CWD` 自动绑定、自定义参数、`runas` 管理员提权、打开所在目录。
- [x] 持久化 `Ctrl+K` 全部操作：置顶、隐藏（拉黑）、编辑别名/分类（`Ctrl+E`）、复制路径。

## Milestone 3 — Windows 原生手感极致打磨（`[已完成]` · `V1.0 正式可用`）
- [x] 启动预渲染隐藏窗口（`--background`）+ 全局热键（`Alt+Space` 及自定义解析器）。
- [x] 鼠标所在显示器中上黄金位置弹出 + Win11 圆角 + 失焦自动隐藏 + 多屏高 DPI 清晰适配。
- [x] 原生系统托盘菜单、命名 Mutex 单实例保护（重复启动直接唤出已有窗口）、可选开机自启（`HKCU\...\Run`）。
- [x] 2,000 条检索延迟护栏单测与 Release 编译优化核验。

## Milestone 4 — 双形态分类网格与进阶体验（`[已完成]` · `V1.5 / V2`）
- [x] 实现 **便携分类网格抽屉（`Ctrl+G`）**：按便携目录 / 自定义标签分组平铺展示，支持拖入 `.exe` / 文件夹一键收录。
- [x] 内置可视化设置页（`Ctrl+,`）：管理便携根目录、黑名单、热键、主题与自启。
- [x] 便携元数据规范支持（`appinfo.ini`、`manifest.json`、`.sling.toml`）与 U 盘卷标相对路径自适应重定位。
- [x] 内置 `ResultProvider` 微命令：即时计算器、系统命令（锁屏/休眠/重启资源管理器/清空回收站）、手动重建索引。
- [x] 补充 `gpui-kit` 无头 UI 集成测试，覆盖搜索、`Ctrl+K` 与 `Ctrl+G` 核心交互链路。

## Release 实测验收基线（M0–M4 全里程碑达成）
| 验收项 | 实测结果 |
| --- | --- |
| 格式与静态检查 | `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets -- -D warnings` 零告警通过 |
| 自动化测试套件 | **48 项全通过 / 0 失败**（`core` 8、`portable` 10、`search` 10、`win` 10、`engine` 6、`ui` 1 单元 + 3 无头 UI 集成测试） |
| 2,000 条检索延迟（`--release`） | **< 1 ms**（`searches_two_thousand_documents_quickly` 耗时 `0.00s`） |
| 单实例与 `--background` 实机冒烟 | 通过（首实例后台常驻，二次启动唤醒已有窗口并以退出码 `0` 结束） |
| Release 单文件体积（`sling.exe`） | **26.63 MB**（启用 `lto = "thin"`、`strip = "symbols"`、`codegen-units = 1` 与按需 `icon_assets!`，内嵌 GPUI/DirectX/SQLite 无外置依赖） |
| 后台常驻内存（`--background`） | **37.41 MB** 私有内存（全量扫描并预热 GPU 窗口后工作集 `71 MB`，含系统共享 Win32/D3D11 DLL） |

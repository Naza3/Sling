# Sling 代码审查规范与质量门禁

> English version: [REVIEW.md](./REVIEW.md)

Sling 定位为 AI 长期持续开发的 Windows 原生启动器。为在高频迭代中守住 Win32 `unsafe` 内存安全、并发与 UI 非阻塞、对抗性二进制解析以及 GPUI 交互一致性，每个重要里程碑或发布前均执行本 **五层风险加权 Review 协议**。

---

## 1. 五层风险加权审查金字塔

| 层级 | 审查域 | 核心检查项 | 优先级 |
| :--- | :--- | :--- | :---: |
| **L0 · 机器确定性门禁** | 全工作区（`scripts/check-guardrails.ps1`） | 严格单向 Workspace DAG、`unsafe` 隔离（仅限 `sling-win`）、`[workspace.lints]`（`undocumented_unsafe_blocks = "deny"`）、单文件行数红线（`<= 450` 软线 / `<= 600` 硬线）、`cargo fmt`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。 | 常驻自动 |
| **L1 · Win32 `unsafe` 与系统安全** | `crates/sling-win/**`、`apps/sling/src/main.rs` | 逐处 `SAFETY:` 不变量证明、指针/宽字符缓冲区生命周期、COM/GDI RAII 释放、多屏负坐标与高 DPI 边界、`TaskbarCreated` 托盘重建、热键冲突自动回滚、高危系统命令原生确认。 | **P0** |
| **L2 · 并发、UI 非阻塞与 SQLite** | `crates/sling-engine/**`、UI↔Engine 边界 | 严禁 GPUI 渲染与事件线程同步磁盘/SQLite/Win32 I/O（护栏 #3）、锁内单调快照发布、发现源故障隔离、`AppId` 去重、SQLite `WAL` + `busy_timeout` + `user_version`、零轮询事件驱动异步循环。 | **P0 / P1** |
| **L3 · 纯核心、对抗输入与检索** | `crates/sling-core/**`、`sling-portable/**`、`sling-search/**` | `.sling.toml` / `appinfo.ini` / `manifest.json` 路径穿越与符号链接逃逸防护、畸形 PE 边界与 `checked_add` / `VS_VERSION_INFO` `wValueLength` 校验、U 盘卷标优先匹配、Unicode 归一化一致性、有界防溢出计算器、损坏 `config.toml` 自动备份恢复。 | **P1** |
| **L4 · UX 一致性、模块化与规范对齐** | `crates/sling-ui/**`、`docs/**` | `CategoryGrid` 视觉与键盘导航一致、UI 标注快捷键与实际绑定一致、偏好持久化、弹窗焦点隔离、文件模块化达标、中英文文档同步。 | **P1 / P2** |

---

## 2. 五阶段 AI 审查闭环

1. **机械预检**：先执行 `pwsh -File scripts/check-guardrails.ps1` 建立 L0 客观指标基线。
2. **分域并行审计**：将 `Win32/unsafe`、`并发/引擎`、`核心/PE/检索`、`UI/规范漂移` 四域独立审查，避免上下文稀释与作者自审盲区。
3. **证据驱动分级**：每条发现必须给出精确 `文件:行号 + 根因 + 触发场景 + 最小修复`，严格归类为 `P0`（发布阻塞）/ `P1`（必改缺陷/护栏违规）/ `P2`（重构与漂移）/ `P3`（微调建议）。
4. **测试先行原子修复**：所有 `P0`/`P1` 均先补齐单元或无头 UI 回归测试，再按 scope 原子提交（`fix(win)`、`fix(portable)`、`fix(engine)`、`fix(search)`、`fix(ui)`），结构重构独立为 `refactor(ui)`。
5. **门禁固化**：把暴露出的共性缺陷沉淀为 `[workspace.lints]` 与 `scripts/check-guardrails.ps1` 永久门禁。

---

## 3. 发布准出红线（Release Gate）

- `P0 = 0`，全部 `P1` 已修复并具备对应回归测试。
- `pwsh -File scripts/check-guardrails.ps1` 退出码为 `0`。
- `cargo test --workspace` 全量通过（含 `gpui-kit` 无头 UI 集成测试）。
- Release 二进制实机冒烟通过（`--background` + 单实例唤醒 + 干净退出）。

---

## 4. 首轮 M0–M4 深度硬化审计成果

首轮全仓库审查共检出并闭环修复 **7 项 P0 阻塞、13 项 P1 高危缺陷、6 项 P2 重构与门禁项、3 项 P3 体验微调**（共 7 个原子提交），自动化测试套件由 **48 项扩充至 61 项全绿**（`core` 9、`engine` 7、`portable` 14、`search` 12、`win` 14、`ui` 1 单元 + 4 无头 UI 集成测试）：

- **Win32 与系统安全（`e73b90d`、`562191e`）**：修复 `show_and_focus` 漏 `SWP_NOMOVE` 导致窗口重置 `(0, 0)`、修复高 DPI 小屏 `clamp` Panic、修复图标位图尺寸乘法溢出隐患、清空回收站改用 Windows 原生确认弹窗、支持 `TaskbarCreated` 重启资源管理器后托盘自恢复、实现热键冲突同步回滚与动态 Tooltip、`GetDriveTypeW` 过滤离线网络盘、保留 `.lnk` 启动参数、完善 `CommandLineToArgvW` 反斜杠转义并补齐全部 `SAFETY` 注释。
- **便携发现与 PE 解析（`ab6eac0`）**：封堵 `.sling.toml`/`appinfo.ini`/`manifest.json` 路径穿越与符号链接逃逸、修正 U 盘卷标重定位优先级、加固 PE `OptionalHeader` / `checked_add` 边界与 `VS_VERSION_INFO` `wValueLength` 校验（消除空 `ProductName` 误读下一字段）。
- **核心、引擎与检索（`7a85125`、`d85d029`）**：实现损坏 `config.toml` 自动备份恢复、`AppId` 跨源去重 + `INSERT OR REPLACE`、锁内单调快照发布消除 ABA 竞态、单发现源容错隔离、纯内存 UI 图标查询零系统调用、图标临时文件并发防踩踏、`DirectoryWatcher` 尾沿防抖与动态新增目录监听、SQLite `busy_timeout`/`user_version`/有界 `query_memory`，以及支持运算符优先级与括号的防溢出计算器。
- **UI、应用主循环与模块化（`288c956`、`7ddcfbc`）**：清除 UI 线程所有同步磁盘/注册表/配置 I/O、用零轮询 `AsyncSignalQueue`/`AsyncFlag` 替换 50Hz/250ms 后台轮询、统一 `CategoryGrid` 视觉与键盘方向导航、补齐 `Ctrl+Shift+Enter` 管理员启动、持久化主题/检视面板/视图模式/开机自启配置、黑名单改为可滚动视图，并将 1,943 行 `launcher.rs` 拆解为 `crates/sling-ui/src/launcher/` 下 7 个精简子模块。

---

## 5. Milestone 5 深度硬化审计成果

针对 Milestone 5（多架构收敛、毛玻璃缩放、常驻热切换与隐私优先 AI）执行五层审查，共检出并闭环修复 **3 项 P0 阻塞、5 项 P1 缺陷、3 项 P2 可靠性项**，自动化测试套件由 **75 项扩充至 79 项全绿**（`core` 9、`portable` 16、`search` 13、`win` 20、`engine` 14、`ui` 1 单元 + 6 无头 UI 集成测试）：

- **Win32 安全传输、DPAPI 与托盘（`f60e12c`）**：加固 `WinHttpClient` 对回环地址强制直连（`WINHTTP_ACCESS_TYPE_NO_PROXY`，绕过 Clash/v2ray/PAC 代理）、禁用 301/302 自动跳转（`WINHTTP_OPTION_REDIRECT_POLICY_NEVER`）、拦截 Bearer Token 中的 CRLF 头注入与非法 URL/userinfo；升级 `DpapiSecretStore` 使用 `MoveFileExW` 实现 NTFS 原子覆盖写盘；修复 `WM_SET_TRAY_VISIBLE` 并发状态收敛；补齐 `ExtractIconExW` 返回 `u32::MAX` 校验并优先读取 PortableApps `AppInfo/appicon.ico`。
- **ARM64 多架构收敛（`dfc1838`、`409d947`）**：补齐 Sysinternals `*64a.exe` 后缀识别，确保 ARM64 Windows 下 `procexp64a` / `procexp64` / `procexp` 正确收敛为单条目。
- **隐私 AI、离线词典与功能搜索精度（`5b7c659`）**：封堵 `is_loopback_url` 的 IPv6/端口绕过边界、为 `excluded_roots` 补齐目录分隔符边界校验、实现多批次 AI 富化按批增量持久化（中途超时/限流不丢已成功结果）、修复离线词典后缀裁剪顺序并限制 `code`/`files`/`fork`/`arc`/`zen` 等歧义词仅匹配可执行文件名、移除模板描述对功能搜索的污染，并将功能拼音预计算限定在精炼关键词以消除长句 2 字母误命中。
- **UI 竞态、密钥掩码与 Win11 材质热切换（`b890211`）**：消除点击「一键 AI 补全」时保存与读取 DPAPI 密钥的并发竞态（同一后台任务内严格先写后用）、为 API Key 输入框启用密码掩码与显隐切换（`Eye`/`EyeOff`）、并在从 Acrylic/Blur 切往 Mica/MicaAlt 时先重置旧合成策略消除叠加伪影。

---

## 6. Milestone 5.4（`V2.1`）深度硬化审计成果

针对 M5.4 批次提交（`0aee06f..8cf0f6a`）执行五层分域审查，共检出并闭环修复 **3 项 P0 破坏性安全阻断、11 项 P1 高危缺陷、8 项 P2 体验与模块化项、4 项 P3 细节打磨**（3 个原子提交），自动化测试套件由 **86 项扩充至 94 项全绿**（`core` 9、`portable` 16、`search` 13、`win` 30、`engine` 15、`ui` 3 单元 + 8 无头 GPUI 集成测试）：

- **核心与引擎持久化 / 词典拆分（`cbe7e9f`）**：升级 `SlingConfig::save` 为同目录临时文件原子替换；解除 `SlingEngine::update_config` 持写锁做磁盘 I/O 阻塞 UI 渲染的问题（Guardrail #3）；以事务级 `sync_offline_catalog_enrichments` 替代 `INSERT OR IGNORE`，确保旧 SQLite 数据库也能刷新离线词库纠偏（如 FastStone 拆分）同时完好保留 LLM 结果与用户覆盖；补齐版本号后缀/分隔符/`.lnk` 别名匹配，并将 597 行 `catalog.rs` 拆分为 `catalog/{mod,entries_desktop,entries_dev}.rs`。
- **Win32 卸载安全与窗口生命周期（`37e4d61`）**：拆分 `uninstall/`（`mod.rs` + `portable.rs`）与 `window_ctrl/`（`mod.rs` + `backdrop.rs`）；封堵便携回收站的系统子目录绕过、相对/UNC 路径跳过回收站永久删除、深层 `..`、禁用根目录、嵌套根目录误删与重解析点/联接点逃逸（启用 `FOF_ALLOWUNDO | FOF_WANTNUKEWARNING`、规范路径校验、USB 卷序列号实时重绑定、`0x75`/`1223` 取消码与 STA COM）；加固注册表卸载匹配（过滤 `SystemComponent`/`NoRemove` 与公共父目录、最长路径优先、`%ENV%` 展开、词边界命令拆分、`MsiExec /I -> /X`、`System32` 二进制绝对解析）与 Scoop 卸载（支持自定义 `$SCOOP` / `-g` 全局包、阻断 `-` 参数注入并增加确认提示）；修正 Win11 `DWMWA_SYSTEMBACKDROP_TYPE` 调用顺序、`--background` 冷启动 `CW_USEDEFAULT` 尺寸、基于实时边框偏移的 `resize_client_logical`、`GetWindowLongW` 报错校验与单次 `AdjustWindowRectExForDpi` 无闪烁框架还原。
- **UI 遮罩防劫持、快捷键隔离、弹窗竞态与布局对比度（`84f779b`）**：将操作菜单抽离为 `actions_popover.rs` 并增加全屏 `.inset_0().occlude()` 遮罩与悬停锁（杜绝移向菜单时误切目标软件或点外部误启动）；将卸载快捷键统一为实际绑定的 `Ctrl+Shift+Del`；为全部 6 项应用快捷键补齐弹窗守卫并为模态框下的 `Tab`/方向键补齐 `cx.propagate()`；解决默认置顶遮挡回收站确认框、重入并发与 `suppress_blur_until` 失焦误退竞态（配合结构化 `UninstallOutcome`）；为设置页补齐 `Scrollbar::vertical`、修复 22px 大字号与长程序名截断、提升浅色弹窗与低透明度对比度、切条目重置详情栏滚动、隐藏系统命令的置顶/目录按钮、退出/关设置时落盘滑块脏状态、同步不透明度滑块，并补齐 `75%` 缩放预设。

---

## 7. 简洁单栏模式（`V2.2`）专项硬化审计成果

针对 Raycast 风格简洁单栏模式专项审查，共修复 **4 项 P0 阻断与 5 项 P1 交互/生命周期缺陷**，保持 **100 项自动化测试全绿 / 0 失败**：

- **彻底根治 GPUI `AppCell::try_borrow_mut()` 重入导致视口卡死（`P0-1`）**：将所有在 `&mut App` 借用期内触发的 Win32 `SetWindowPos` / `apply_backdrop` / `ShowWindow(SW_HIDE)` 统一经 `cx.foreground_executor().spawn(...)` 延后到借用释放后的同一帧执行，并引入单调合并版本号 `resize_gen`；同步将冷启动定位移出 `cx.open_window`，彻底消除 `WM_SIZE` → `window.bounds_changed(cx)` 重入失败导致的空白大窗、设置页压扁与折叠视口残留。
- **隐藏态预处理零闪屏与跨 DPI 抗覆盖校准（`P0-2`、`P0-3`、`P0-4`）**：为 `show_launcher_window` 引入 `RevealIntent::{Default, ToggleGrid, OpenSettings}`，改为先在隐藏态清空旧状态/进入目标视图，再脱离 `App` 借用执行定位与显示（消除旧查询残留与托盘打开设置/网格的 58px→548px 闪跳）；切入简洁模式时自动重置网格与筛选标签；在 `position_and_size_on_cursor_monitor` 首次定位后复核 `GetWindowRect`，防止跨 DPI 触发 `WM_DPICHANGED` 被系统 `suggested_rect` 覆盖单栏高度。
- **自愈式尺寸同步与简洁单栏体验精修（`P1-1..5`）**：在 `render()` 顶部加入 O(1) 自愈式尺寸对账（覆盖中文 IME、输入框 `×` 清除与 `EditMetadata`）；折叠态跳过列表/网格/计算器构建并拦截 `↑`/`↓` 防止暗改选区；完善 `Esc` 阶梯（简洁网格先退回单栏、空白字符直接隐藏）；折叠态隐藏无效的详情栏按钮并在顶栏展示紧凑轻提示胶囊；简洁态临时按 `Ctrl+G` 不再改写 `config.toml` 的 `default_view`。

---

## 8. P1 开源就绪（`V2.3`）专项硬化审计成果

针对 P1 批次提交（`1e79b4f..1da948b`）执行五层分域审查，共检出 **0 项 P0 阻断、4 项 P1 应修缺陷、5 项 P2 体验/架构项与 2 项 P3 细节项**，已完成全部 4 项 P1 及核心 P2/P3 修复与回归测试，全工作区测试提升至 **113 项全通过 / 0 失败**（`core` 15、`portable` 16、`search` 14、`win` 37、`engine` 15、`ui` 6 单元 + 10 无头 GPUI 集成测试）：

- **滚动日志锁冲突截断保护与单行规范化（`P1-2`）**：将 `\r\n`/`\n` 统一规范化为单行记录，按 UTF-8 字符边界对单条消息做 `16 KiB` 上限截断；在 Windows 备份文件 `sling.log.1` 被外部占用导致重命名失败时降级清空重写当前日志，确保磁盘占用严格有界。
- **启动关键失败日志覆盖与显示语言精准探测（`P1-3`、`P2-1`）**：为 `start_watcher`、`WinShellHost::start` 及启动时 `RegisterHotKey` 冲突补齐 `log_warn`/`log_error`；将 `sling-win::detect_system_locale()` 升级为优先读取 Windows UI 显示语言（`GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)`），无值时再回退区域格式 `GetUserDefaultLocaleName`。
- **引导条直达目录区、22px 三标签防截断、目录置顶避让与异步状态同步（`P1-1`、`P1-4`、`P2-2`、`P2-3`、`P3-1`）**：新增 `open_settings_at_roots`（`scroll_to_item(2)`）让首次引导条与筛选栏快捷入口直达「便携软件根目录」输入区；为设置弹窗三标签顶栏补齐 `min_w_0`/`truncate`/`flex_none` 防 22px 溢出；点击打开数据/日志目录时临时退让 `HWND_TOPMOST` 并在回焦/关设置后自动恢复；消除异步回调中旧 `lang` 捕获，并通过 `cx.spawn_in` 实时刷新 `ai_api_key_input` 占位提示。
- **Release Tag 版本一致性门禁（`P3-2`）**：在 `.github/workflows/release.yml` 打包前校验发布 Tag 版本号与编译产物内嵌 `VERSIONINFO.ProductVersion` 一致，避免错打标签发布版本不匹配的压缩包与 Scoop 清单。

---

## 9. P2 供应链合规、WinGet 与双语收口（`V2.4`）专项硬化审计成果

针对 P2 批次提交（`2ee8906..84afc3a`）执行五层分域审查（并结合 `winget validate --manifest packaging\winget` 与实机 `target/release/sling.exe` PE `VERSIONINFO` 实测），共检出并闭环修复 **2 项 P0 发版/CI 必现阻断、3 项 P1 缺陷与 2 项 P2 细节项**，全工作区保持 **115 项全通过 / 0 失败**：

- **Release 四段式 `VERSIONINFO` 校验修复与 WinGet 产物门禁（`P0-1`）**：修复 `.github/workflows/release.yml` 直接将三段 Tag `$ver`（`"0.1.0"`）与四段 PE `ProductVersion`（`"0.1.0.0"`）比对导致首次发版必败的阻塞问题，改为同时校验 `Cargo.toml` 版本与四段 PE 版本，并在打包后执行 `winget validate --manifest dist/winget` 复核成品清单。
- **`deny.toml` 传递依赖未维护作用域校准（`P0-2`）**：在 `[advisories]` 显式配置 `unmaintained = "workspace"`（并在 `sling-core` 补充单测锁定），避免上游 `gpui-kit` 传递引入的 `instant 0.1.13` / `paste 1.0.15` 导致 `security.yml` 首跑误红，同时继续对全部漏洞、unsound 与工作区直接依赖严格阻断。
- **`cargo-deny` 命令语法、Win32 卸载报错与无头 UI 真实双语断言（`P1-1`、`P1-2`、`P1-3`）**：修正 `CONTRIBUTING.md` 全局参数顺序（`cargo deny --locked check`）；将 `crates/sling-win/src/uninstall/{mod,portable}.rs` 剩余 8 处硬编码中文 `SlingError::Platform` 统一为英文诊断并补充单测；在 `ui_flows.rs` 新增英文模式下 `CMD_LOCK_ID` 元数据零汉字泄露及便携卸载英文 Toast 真实端到端断言。
- **22px 设置底栏防挤压与扩展指南安全 URL 编码（`P2-1`、`P2-2`）**：为 `settings_modal/footer.rs` 右侧开关胶囊与完成按钮补齐 `.flex_none()` + `.whitespace_nowrap()`（并在 22px 无头测试中校验边界），并将 `docs/EXTENDING*.md` 示例升级为完整 RFC 3986 percent-encoding。

---

## 10. P3 零告警模块化与动态 `ResultProvider`（`V2.5`）专项审查成果

针对 P3 批次提交（`7a824df..e11b2e2`）执行五层审查，确认全工作区 8 处模块化拆分行为 100% 等价（**0 条模块化告警**），并检出闭环修复 **1 项 P1 端到端断层与 2 项 P2 性能/余量项**，自动化测试套件扩充至 **117 项全通过 / 0 失败**（`core` 16、`portable` 16、`search` 14、`win` 37、`engine` 16、`ui` 7 单元 + 11 无头 GPUI 集成测试）：

- **打通自定义 `ResultProvider` 端到端实机渲染链路（`P1-1`）**：将 `SlingEngine::query_custom_providers` 接入 `sling-ui`（`launcher/list_view.rs`、`launcher/provider_cards.rs`、`launcher/actions.rs`），使动态注册的自定义 Provider 在列表顶部即时呈现交互卡片（`provider-card-<id>`），支持点击与回车复制 `copy_text` 并弹出双语提示，同时在 `ui_flows.rs` 补齐注册/渲染/回车复制/卸载端到端无头测试。
- **零分配不可变 Provider 快照与卸载接口（`P2-1`）**：将 `SlingEngine::providers` 由 `RwLock<Vec<...>>` 升级为 `RwLock<Arc<[Arc<dyn ResultProvider>]>>`（击键查询仅单次 `Arc::clone` 零堆分配），并补齐 `unregister_provider(&self, name: &str) -> bool`。
- **关键文件模块化安全余量（`P2-2`）**：将 `apply_snapshot` / `refresh_icons` / `set_scanning` / `project_items` 迁入 `launcher/query.rs`，将 `render_calc_card` / `render_provider_card` 抽入 `launcher/provider_cards.rs`，将 `launcher/mod.rs` 从 449 行压降至 `400` 行，全工作区所有生产文件均稳居 `<= 450` 行。

---

## 11. 材质切换与全局键盘输入焦点硬化（`V2.5.1`）专项审计成果

针对 `Win32 -> gpui-fast-windows -> gpui-fast -> gpui-component -> sling-ui` 全链路深度审查，根治了 **6 类主输入框打字无字符与弹窗快捷键失灵根因**，并通过二次对抗复审闭环修复 **1 项 P0 实机命中测试回归、2 项 P1 缺陷与 2 项 P2 细节项**，自动化测试套件扩充至 **122 项全通过 / 0 失败**（`core` 16、`portable` 16、`search` 14、`win` 38、`engine` 16、`ui` 8 单元 + 14 无头 GPUI 集成测试）：

- **Win32 材质无震荡切换与 OS 键盘焦点守卫（`sling-win::window_ctrl/{backdrop,frame,focus}.rs`）**：Win11 22H2+ 下 `Acrylic`/`Mica`/`MicaAlt`/`Solid` 互切仅更新纯 DWM 属性，不再触发冗余 `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` / WCA 调用，且显窗后跳过 Win11 冗余补刷；新增 `ensure_keyboard_focus`（针对 `gpui-fast-windows` 点击不调用 `SetFocus` 的特性，在材质/尺寸变更后强制守卫 `GetFocus() == hwnd`）与 `focus_if_visible`（含管理员前景进程 UIPI 兜底），并将全部材质/置顶/焦点回调脱离 `&mut App` 借用执行且按版本号合并（`backdrop_gen`/`topmost_gen`/`focus_gen`）。
- **UI 单一焦点权威与三道自愈防线（`sling-ui::launcher/focus_ops.rs`）**：移除 `sling-root` 的 `.track_focus` 焦点黑洞，将 `modal_focus_handle` 收口至设置/元数据弹窗卡片（确保「关于」页与热键录制态 `Esc`/`Ctrl+,` 永不失效），顶栏升级为 Windows 原生 `WindowControlArea::Drag`，弹窗/遮罩/搜索栏统一用 `on_any_mouse_down` 拦截全鼠标按键，并通过 `cx.on_focus_lost`、`cx.on_blur(&search_input)`、`observe_window_activation` 以及卸载取消/外部拖入回调统一收敛至 `reconcile_focus`。
- **端到端焦点回归矩阵与二次复审收口**：将 `WindowControlArea::Drag` 严格限定在左侧独立 `drag-header-handle`（确保 `search-input` 与顶栏按钮保持原生 `HTCLIENT`、划词拖选与按钮捕获正常且右键不弹出系统菜单）并拆出 `launcher/footer.rs` 维持模块化余量；将全部半透明材质统一映射为 `MicaBackdrop` 且仅在 `next != prev` 时调用 `window.set_background_appearance` 消除玻璃材质互切的 1 帧 Mica 闪烁；修复 `OnDemand` 模式下外部卸载器启动后被抢焦/置顶覆盖的问题；为 UIPI `SendInput(VK_MENU)` 补充 `GetAsyncKeyState` 物理按键守卫并避免已聚焦时重复重启光标闪烁；配合 `ui_flows.rs` 3 组无头 GPUI 回归测试及 `sling-ui::theme` / `sling-win::window_ctrl` 单元测试全链路锁死。

---

## 12. 跨来源规范去重（`V2.5.2`）专项验收与对抗审查成果

针对开始菜单、便携包、Scoop、UWP 与注册表重复显示同一程序的问题完成端到端实现，并在二次对抗审查中闭环修复 **5 项 P1 与 4 项 P2 缺陷**，自动化测试套件扩充至 **137 项全通过 / 0 失败**（`core` 17、`portable` 16、`search` 14、`win` 40、`engine` 27、`ui` 8 单元 + 15 无头 GPUI 集成测试）：

- **严格一应用一行同义词表与多版本并存精确守卫（`P1-1`、`P2-1`）**：审查发现 `catalog/entries_*.rs` 按功能大类收纳多个软件，因此在 `dedup/synonyms.rs` 建立精确匹配同义词表 `CANONICAL_APP_SYNONYMS`（并对 `clash-verge`/`7-zip`/`cpu-z` 等连字符/下划线 stem 自动空格规范化）；`dedup/mod.rs` 按通道与显式版本分桶：当同通道并存 `>= 2` 个显式版本（如 `Python 3.11` 与 `3.12`）时，未带显式版本的条目仅在 `entry.version`（`metadata_version`）精确命中时归并，绝不任意吞并错误版本；同时补齐 Tier 1 `EditionQualifiers::merge_from` 的 `channel` 继承。
- **发现器边界硬化、模板描述精确判定与中文别名拼音（`P1-2`、`P1-3`、`P1-5`、`P2-2`、`P2-3`）**：移除 `WindowsPlatform::discover` 过早的原始路径截断；强化 `start_menu.rs` 的 Squirrel `--processstart` 严格词边界解析（规避 `--processStartArgs` 误命中及路径穿越）并将 `--new-window` 移出 `is_distinct_shortcut`；升级 `scoop.rs` 为 `parse_scoop_shim_meta`，使带非空 `args` 的参数化 shim 自动标记 `distinct_instance = true`；在 `is_boilerplate_desc` 精准匹配 `registry.rs`/`uwp.rs` 实际生成的模板前缀；将 `config_ops.rs` 切换至 `effective_target_path()` 并消除 `fs::canonicalize` 前冗余的 `path.exists()` 系统调用；在 `sling-search` 补齐中文别名拼音预索引。
- **幂等事务迁移、UI 状态同步与脱敏诊断一致化（`P1-4`、`P2-4`）**：在 `store/overrides.rs` 实现单事务幂等 `migrate_merged_user_data`（累加迁移启动次数/查询记忆与置顶/自定义别名分类，允许 loser 的 LLM `ai_enrichment` 升级 winner 的 `offline-catalog` 记录并清理旧行，绝不传递 `hidden`）；在设置页便携根目录下方接入三档切换（`便携优先 / 安装优先 / 仅同路径`），补齐 `open_settings_inner`/`apply_snapshot` 策略同步与 `sling-core::diagnostics` 脱敏策略字段输出，并由 `sling-engine` + `ui_flows.rs` 全链路锁死。

### 2026-12-08（Milestone 6 — 提交前独立只读对抗评审）
派发独立干净上下文评审子代理全量审查 Milestone 6 全部改动（`sling-core`、`sling-engine`、`sling-win`、`sling-ui`、`apps/sling`），共识别 **2 项 P0、7 项 P1、6 项 P2 与 5 项 Low** 问题，已在提交前全部闭环修复并通过回归测试（**153 项全绿、0 条模块化告警**）：
- **Everything IPC 内存安全与同步回复死锁根治（`P0-1`、`P0-2`、`P1-6`、`P2-4`、`P2-6`）**：以 `ReplyWindowGuard` 托管 `Box<RefCell<ReplySlot>>`（确保 `GWLP_USERDATA` 清零与 `DestroyWindow` 严格先于释放、`reply_wnd_proc` 采用 `try_borrow_mut()` 消除重入 `&mut` UB）；移除 `SendMessageTimeoutW` 的 `SMTO_BLOCK` 防止 Everything 同步 `WM_COPYDATA` 回复死锁；v2→v1 降级分配独立 token；为解码条数与 NUL 字符串长度加硬上限（`32_768` 字符），并在查询失败时准确上报不可用。
- **URL/路径执行安全守卫与 Win32 消息循环/Raw Input 硬化（`P1-1`、`P1-2`、`P1-3`）**：在 `provider_cards.rs`、`file_search_ops.rs` 与 `everything/protocol.rs` 全链路强制执行 `is_safe_web_url`（拒收首尾空白、空主机与无主机模板）与 `is_safe_local_file_path`（绝对本地路径，禁 `sling://` 与 `shell:`）；`GetMessageW` 统一改为 `.0 > 0` 防 `-1` 死循环并在异常退出时清理 `GWLP_USERDATA`；`WM_INPUT` 改走 `DefWindowProcW` 清理、校验 `RAWKEYBOARD` 长度、检测 `Win`/兄弟修饰键组合（拦截 `Alt+Shift` / `AltGr`）与极速 `Ctrl+点击`（`GetAsyncKeyState` 位 0）、监听 `WM_POWERBROADCAST` 休眠复位，并给失效态加 `1500 ms` UAC 丢抬起自愈。
- **UI 状态机、双重回车修复与双语收口（`P1-4`、`P1-5`、`P1-7`、`P2-1`–`P2-5`、Low）**：无应用操作时保护 `Ctrl+K`/底栏操作按钮防锁死；将 `is_file_search_active()` 严格限定在 `ViewMode::SearchList`；将 `last_dedup_merges` 赋值移入 `store.lock()` 保证原子快照一致；移除 `launcher/mod.rs` 重复的 `InputEvent::PressEnter` 订阅根治主搜索回车双触发缺陷（由 `assert_eq!(launched.len(), 1)` 回归锁死）；以强类型 `WebShortcutError` 补齐双语文案、验证 4 Tab 在 `22 px` 下零溢出，并消除单帧重复 `query_custom_providers`。

### 独立预提交审计 — 无侵入版本更新提示（M6.5）

已委派独立只读子代理完成 M6.5 无侵入版本更新提示全链路审计，共发现 **1 个 P0、5 个 P1、4 个 P2 与 5 个 Low** 问题，均已彻底修复并通过单元测试与无头 GPUI 回归锁死（**163/163 全绿、0 条模块化告警**）：
- **发布页 URL 严格白名单（`P0-1`）**：将 `is_trusted_release_url` 的 `..` 子串黑名单升级为严格路径白名单（仅放行 `/releases`、`/releases/latest` 与 `/releases/tag/<安全标签>`），彻底阻断 `%2e%2e` WHATWG 路径穿越、`?`/`#` 走私、反斜杠与直接 `/download/` 触发。
- **WinHTTP 与状态码分类硬化（`P1-2`、`P1-5`、`P2-3`、Low-3/4）**：拆分 `crates/sling-win/src/http/{mod,url}.rs` 保持充足模块化余量；`WinHttpSetOption(REDIRECT_POLICY_NEVER)` 或 `WinHttpQueryHeaders` 失败时直接拒绝（fail-closed）；非 2xx 响应体限读 4 KiB 确保超大 404/403 页面仍返回准确状态码；按调用超时钳制解析/连接超时；WinHTTP 错误改为语言中立 ASCII；并在 `sling-engine::update` 直接匹配 `SlingError::Platform` 首位 `HTTP <code>` 防止 5xx 响应体伪造 `404`/`403`。
- **SemVer、时间溢出与低频节流（`P1-1`、`P1-3`、`P2-2`、Low-2）**：`about_updates.rs` 改用 `UNIX_EPOCH.checked_add(...)` 根除 Windows `FILETIME` 大时间戳溢出 Panic；`SemVer` 严格拒收前导零与非法 `+build` 并采用无 `u64` 溢出的数值预发布比较（保证 `Ord`/`Eq` 一致）；新增 >1 小时前向时钟偏移自愈与 12 小时离线失败退避（兼顾托盘长驻数周的自动续检）；对缓存 `last_seen_published_date` 做日期格式净化。
- **交互提升、缓存清理与布局验证（`P1-4`、`P2-1`、`P2-4`、Low-1）**：被动检查进行中点击「检查更新」无缝提升为手动检查（仅 1 次 GET 且完整展示进度与提示）；`NoReleasePublished` 同步清空过期缓存；重开设置时复位瞬态 `Available` 避免已忽略版本常亮；`skipped_version` 统一按 `SemVer::parse` 比较；常态下将紧凑更新卡片置于 3 个诊断按钮下方、有新版本时在顶部展示高亮横幅；消除单帧重复 `engine.config()` 克隆，并验证英文 `22 px` 下 4 Tab + 红点 + `Esc` 零溢出。

### 独立预提交审计 — 原子发版脚本（方案 A）与便携自更新（M6.6 / 方案 B2）

已针对 `scripts/prepare-release.ps1` 与完整 B2 自更新链路（`sling-core`、`sling-win`、`sling-ui`、`apps/sling`）开展 3 轮独立只读子代理审计：第 1 轮闭环修复 **3 个 P0、7 个 P1、5 个 P2 与 5 个 Low**，第 2 轮闭环修复 **0 个 P0、2 个 P1、4 个 P2 与 3 个 Low**，第 3 轮定向复核给出干净 **PASS**（**178/178 全绿、0 条模块化告警**）：
- **自替换目标边界、重解析点与回滚安全（Pass 1 `P0-1`–`P0-3`、Pass 2 `P1-2`、`P2-1`–`P2-3`）**：强化 `is_safe_apply_update_target`，强制本地盘符且至少两级路径，拒绝 UNC/设备前缀（`\\`、`//`、`\\?\UNC\`、`\\.\`）、`CurDir`/`ParentDir`、重复或混合分隔符、系统保护根目录（`Windows`/`Program Files`/`ProgramData`）及 Scoop/WinGet 路径；强制校验 `--sha256`、`--parent-created`（`GetProcessTimes` 防 PID 复用）与严格参数解析（拒收重复/未知标志，出错返回退出码 `1`）；在暂存文件、目标文件与目标目录全程拦截重解析点；单次内存读取完成宿主 COFF PE 与 SHA-256 校验并在 `canon_target_dir` 内独占创建 `sling.exe.new.<pid>`；以显式 `backed_up: bool` 与多次重试回滚保护确保 `sling.exe` 移出后绝不误删 `sling.exe.old`；替换后忽略大小写二次核验 SHA-256、剥离 `\\?\` 原始前缀携带 `--post-update` 重启（2.5 s 单实例互斥锁重试）；拆分 `updater/cleanup.rs`（5×250 ms 重试并跳过重解析点）与 `apps/sling/src/runtime.rs::maybe_run_apply_update_helper`（通过 `StoragePaths::detect_for_dir` 完整保留 5A 便携日志隔离）。
- **发版脚本、代理回退与 ZIP 安全（Pass 1 `P1-1`–`P1-4`、`P2-2`/`P2-4`、Pass 2 `P1-1`、Low-1）**：修正 `scripts/prepare-release.ps1` 中 Scoop 精确标签正则以保留 `autoupdate` 的 `v$version`，为 `Set-StrictMode` 包裹 `@(...)` 管道数组、改用 `[datetime]::TryParseExact` 校验日历日期、用 `-replace '^[vV]', ''` 拒收 `vv0.2.0`，并修正 `git commit --only -m "..." -- $stagePaths` 参数顺序；WinHTTP `HTTPS_PROXY` 仅在传输层失败时回退并在后续跳转复用；ZIP 解压严封 `entry.uncomp_size <= 64 MiB`、中央目录严丝合缝与宿主 PE 校验；修复 `is_directory_writable` Windows 句柄释放顺序（先 `drop(file)` 再删除）并支持自定义 `$SCOOP` 根目录检测。
- **UI 状态同步与代际防竞态（Pass 1 `P1-5`–`P1-7`、`P2-5`、Pass 2 `P2-4`、Low-3）**：在 `reconcile_staged_or_auto_download` 与 `start_update_download` 同步引入 `reconcile_gen` 代际取消守卫（防止旧下载在 `UpToDate`/`NoReleasePublished`/`skip` 后反向复活 `ReadyToInstall`）；`footer-update-ready-pill` 严格受 `resolved_available` 门控；`launch_apply_on_exit` 失败即刻切入 `Failed` 状态支持重试；通过 `initial_tab` 消除打开设置时的重复校验；将中文发布页按钮文案统一为「查看发布页」，并通过 3 项新增无头 GPUI 集成测试（`tests/ui_flows.rs`）锁死全部正常与异常路径。

### 独立预提交审计 — 移除双击唤醒、Release 体积瘦身、冷启动与内存优化（M6.7）

已针对双击唤醒移除、Release 编译瘦身、窗口优先冷启动重构、虚拟列表迁移与空闲内存压缩全工作区改动（`sling-core`、`sling-search`、`sling-engine`、`sling-win`、`sling-ui`、`apps/sling`）执行 2 轮独立只读子代理审计：第 1 轮共检出 **0 个 P0、6 个 P1、5 个 P2 与 5 个 Low** 问题并全部闭环修复，第 2 轮复核给出干净 **PASS**（**0 P0、0 P1、0 代码 P2**，并顺手收口 2 条非阻塞 Low 建议；全工作区 **177/177 全绿、0 条模块化告警**）：
- **全路径隐藏清理对称、可即时取消空闲压缩与监听器原子移交（`P1-1`、`P1-2`、`P1-3`）**：新增 `SlingLauncher::prepare_for_hide`（先调用 `cancel_hotkey_recording` 再释放 `settings_modal` 保证全局热键必恢复、刷盘脏配置、清理弹窗/订阅/浮层、递增 `file_search_gen`），统一接入 `dismiss_or_quit`、外部卸载隐藏（`actions.rs`）与 `ShellCommand::ToggleWindow`（`shell_loop.rs` 在 `&mut App` 借用外调用）；将 `IdleMemoryCompactor` 重构为 `TrimCmd::{Cancel, Schedule}` + `drop(active_timer.take())` 彻底消除定时器队头阻塞；合并 `watcher_slot` 与 `pending_watch_dirs` 为单锁 `WatcherState` 且将全部 `watch_dir` 系统调用严格移出锁外。
- **统一虚拟列表布局、分类网格按需图标与无锁磁盘预热（`P1-4`、`P1-5`、`P1-6`、Low-1/2/3/5）**：将计算器卡片与扩展 Provider 卡片折叠进 `v_virtual_list`（按 `rem_px` 精确行高并加 `.overflow_hidden()`），根治 6 张卡片在 `22 px` 字号下压扁应用列表至 `0 px` 的回归；在 `render.rs` 为 `CategoryGrid` 接通缺失图标按需请求；将 `IconCache::warm_from_disk` 的 `read_dir` 与 `is_file()` 移出 `self.mem` 锁外严格守住护栏 #3；键盘回顶滚至第 `0` 行展示分组头；清理 `dismiss_or_quit` 前死吐司分配，并通过 2 项新增无头 GPUI 集成测试（`ui_flows.rs`）锁死全部交互。
- **SQLite 事务快路径、独立 STA 按需图标、旧缓存清理与串行托盘 IPC（`P2-1`–`P2-4`、Low-4、Pass 2 Low-1/2）**：拆出 `store/schema.rs`，仅当 `user_version >= 2 && table_count == 6` 才走跳过 DDL 快路径，冷启/自愈建表包裹在 `BEGIN IMMEDIATE` 事务内且不降级未来版本并补齐单测；将 `spawn_lazy_icon_loader` 隔离到独立作用域 STA 线程并加 `IconCache::in_flight` RAII 去重；新增首轮全扫后单次 `prune_stale_files` 清理遗留 `v96|` PNG 与非当前 PID 的 `.tmp`（同时从内存淘汰旧键）；`add_tray_icon` 返回 `bool` 且启动托盘注册经 `WM_SET_TRAY_VISIBLE` 串行进入 `shell_wnd_proc`（移除未用 `_initial_label`）；新增 `manual_rescan` 保障启动宽限期内手动重扫即时显示进度。
- **最终修复后实机基准（`scripts/bench-runtime.ps1 -Runs 5 -IdleSeconds 5`，147 条索引）**：Release 单文件 **`13.45 MiB`**（较 `32.58 MiB` 下降 `-58.7%`），缓存冷启动 **`219 ms` P50** 内部耗时（墙钟 **`252.8 ms`**，较 `270 ms` / ~`299 ms` 显著下降），活动窗口内存 **`33.98 MB` 私有工作集 / `42.47 MB` 提交内存**（较 `48.33 / 59.24 MB` 分别下降 29.7% / 28.3%），后台托盘常驻 **`1.24 MB` 私有工作集**（`0%` CPU、`0` 句柄漂移），托盘唤起延迟 **`15.9 ms` P50**。

### 独立预提交审计 — `DirectoryWatcher` 自触发死循环与噪声过滤修复

已针对便携目录监听器自反馈死循环修复（`sling-core`、`sling-portable`、`sling-engine`、`sling-ui`）开展 3 轮独立只读子代理审计：第 1 轮闭环修复 **0 P0、4 P1、6 P2 与 3 Low**，第 2 轮闭环修复 **1 P1 与 2 Low**，第 3 轮给出干净 **PASS**（**180/180 全绿、0 条模块化告警**）：
- **Windows/UNC/Unicode 词法规范化与别名安全的自身目录排除（Pass 1 `P1-1`/`P1-2`、`P2-2`/`P2-5`、Pass 2 Low-1/2）**：在 `sling-core::storage` 提取 `normalize_windows_path` / `path_has_prefix_normalized` / `push_normalized_path_variants`（统一斜杠、大小写无关 `\\?\UNC\` → `\\`、`. `/`..` 含多级 `..\..\` 折叠及 NTFS Unicode 小写折合）；在 `WatchFilter` 与 `PortableDiscoverer::scanner` 双向完成规范路径投影，无缝防穿透 `subst`/目录联接/8.3 短路径（含声明式 `decl.exe_path` 与空根保护）。
- **`ReadDirectoryChangesExW` 精准过滤、深度限定元数据与即时 `Drop`（Pass 1 `P1-3`/`P1-4`、`P2-1`/`P2-3`/`P2-4`/`P2-6`、Pass 2 `P1-1`、Low-1..3）**：拆分 `watcher/{mod,filter}.rs` 保持 `<= 450` 行；开启 `with_windows_extended_information(true)` 并带降级回退；优先处理 `event.need_rescan()`（`Flag::Rescan`）与被监控根目录自删除；支持 `RenameMode::Both`；在任何 `is_dir()` 回退前释放 `watched_roots.read()` 锁；将 `.sling.toml`/`manifest.json` 严格限定至 `rel_depth <= 2`、`appinfo.ini` 限定至 `rel_depth <= 4 && parent == "appinfo"`；将 `RenameFrom`/`Remove(Any)` 回退严控在 `rel_depth == 1`（彻底阻断 2 层便携软件原子保存与日志轮转误触发，同时由内核级 `CreateKind::Folder`/`RemoveKind::Folder` 覆盖 `<= 3` 层目录增删）；将 `ignored_dirs` 仅应用于便携根目录（保护开始菜单 `Resources\*.lnk`）；改用单 `WorkerMsg` 通道实现即时非阻塞 `Drop`；在 `toggle_portable_root_by_id` 重新启用根目录时补齐 `on_watch_dir`，并以单测与真实监听器测试（含排除目录内的 `.exe`）全面锁死。

### 独立预提交审计 — 重启后 `< 1s` 首次唤醒与机械硬盘友好常驻（M6.8）

已针对工作集清空移除、增量 PE 扫描缓存（`pe_cache`）、`BackgroundIoGuard`、WAL 截断、热键前置注册、Win11 DWM 材质缓存与 Top-32 内存图标预载（`sling-portable`、`sling-engine`、`sling-win`、`sling-ui`、`apps/sling`）开展 2 轮独立只读子代理审计：第 1 轮检出 **1 个 P0、3 个 P1、3 个 P2 与 4 个 Low** 并全部闭环修复，第 2 轮复核给出干净 **PASS**（**0 P0、0 P1、0 P2、0 Low；188/188 全绿、0 条模块化告警**）：
- **增量 PE 缓存一致性与容量防饱和（`P0-1`、`P1-1`、`P2-1`、Low-1/2/3）**：新增 `PeScanCache::begin_scan()` 在每轮 `discover_with_pe_cache` 入口重置 `seen`/`hits`/`misses`；拆分 `inspect_pe_file_io` 严格区分瞬时文件锁/共享冲突 `Err` 与真实非 PE `Ok(None)`，防止瞬时锁永久污染负缓存；升级为 `prune_orphaned(&preserved_roots)`（自动清理已删应用、已移除根目录与改盘符 U 盘旧记录同时保留离线/禁用根目录）并在满容量 `MAX_PE_CACHE_ENTRIES` 时淘汰未见项；补齐 `save_pe_cache` 错误告警日志，并在 SQLite 重开单测同时验证正/负（`valid_pe = 0`）记录往返。
- **Win11 DWM 缓存一致性、前置配置防覆写与预就绪退出（`P1-2`、`P1-3`、`P2-2`）**：`LAST_WIN11_DWM_BACKDROP` 仅在 `!force && dark_ok && margins_ok && backdrop_ok` 时写入缓存，`on_backdrop_change` 改走 `apply_backdrop_forced`，并在 `SlingLauncher::new` 订阅 `cx.observe_window_appearance` 防止系统 `WM_SETTINGCHANGE`（`ImmersiveColorSet`）或快速合并切换材质导致 DWM 状态陈旧；拆出 `startup::init_early_shell_host` 使前置读 `config.toml` 瞬时失败时回退由 `SlingEngine::bootstrap` 安全重试（绝不静默用默认配置覆写原文件，恢复后自动同步 `WinShellHost`）；在 `coalesce_pre_ready_commands` 中遇 `ShellCommand::Quit` 立即短路避免退出前闪窗。
- **非阻塞 WAL 截断与同线程嵌套优先级安全（`P2-3`、Low-4）**：`Store::checkpoint_truncate` 通过 3 条独立语句执行 `busy_timeout = 100` → `wal_checkpoint(TRUNCATE)` → 无条件恢复 `busy_timeout = 5000`；将全部干净退出路径（`SlingLauncher::quit_cleanly`、`shell_loop.rs`、`update_install_ops.rs`）的 `flush_config` + `checkpoint_wal` 卸载至 `background_executor` 严守护栏 #3，并扩充 `BackgroundIoGuard` 单测覆盖同线程嵌套进入/退出语义。

### 独立预提交审计 — 实时更新进度、代理停滞诊断与一键直连重试（M6.14）

已针对 M6.14 流式更新遥测、WinHTTP 代理探测与分层超时硬化及双形态进度 UI（`sling-core`、`sling-engine`、`sling-win`、`sling-ui` 与双语文档）开展 2 轮独立只读子代理审计：第 1 轮检出 **0 个 P0、8 个 P1、8 个 P2 与 6 个 Low** 并全部闭环修复，第 2 轮复核给出干净 **PASS**（**0 P0、0 P1、0 P2、0 Low；255/255 全绿、0 条模块化告警**）：
- **状态机、并发与原子内存序硬化（`P1-1`–`P1-3`、`P1-5`–`P1-7`、`P2-3`–`P2-5`、Low-1/4）**：修复下载途中发现更新版本触发的状态机死锁（`reconcile_staged_or_auto_download` 先取消并复位旧 `Downloading` 状态再推进 `reconcile_gen`，`start_update_download` 仅对同版本去重）；在 `resolved_available` 中令 `Checking`/`Error` 保持回退缓存版本以防止下载中点击检查更新导致进度条与底栏胶囊消失（手动下载已忽略版本时自动清除 `skipped_version`）；新增原子 `TransferProgressTracker::begin_downloading` 并修正 `snapshot()` 的 Release-Acquire 读取顺序（`stage` → `last_byte_ms` → `downloaded_bytes`）；在 `env_proxy` 回退前重置阶段至 `Connecting`，并在 `SpeedMeter` 中支持非单调字节回退重置、`u64::try_from` 溢出钳位及移除无用 `elapsed_secs` 消除 1 Hz 冗余重绘；新增 `UpdateTransferError::InstallLaunchFailed`（根绝本地拉起失败误报 GitHub 网络错误）与 `502..=504` 网关错误直连重试支持；封装 `ActiveUpdateCheck` 与 `Option<NetworkRouteInfo>` 消除被动转手动闪烁与首帧 `"直连"` 误闪，并在 `quit_cleanly` 通知取消活跃更新句柄。
- **WinHTTP 代理语义精确度、取消一致性与跨请求复用（`P1-4`、`P2-1`、`P2-2`、Low-2/3）**：将 `ERROR_WINHTTP_CANNOT_CONNECT → ProxyUnreachable` 严格限定于显式代理/PAC（`NetworkRouteInfo::is_explicit_proxy`），避免 Windows 默认开启 `AutoDetectWpad`（`fAutoDetect=1`）在普通直连 TCP 失败时误报代理软件未运行（同时保留直连重试入口）；修正 `extract_ie_proxy_endpoint` 对分协议 HTTPS/SOCKS 与无端口 `https://`（`:443`）的解析；在 `download.rs` 与 `typed_get.rs` 全部失败点统一补齐取消标志复查；通过 `download_bytes_streaming_with_cache` 跨 `SHA256SUMS.txt` 与 ZIP 复用有效 `HTTPS_PROXY` 避免双倍主超时；补齐 `12015`/`12176`/`12177`/`12179` 错误码分类。
- **窄屏 22px 布局保真与全量回归覆盖（`P1-8`、`P2-6`–`P2-8`、Low-5/6）**：将 `about_updates_card.rs` 状态行与全宽换行操作栏纵向排布，彻底消除 `680×500` / `22 px` 英文窄屏下的文案挤压与右边界溢出；为底栏胶囊截断文本补齐 `.flex_1().min_w_0()`（`footer.rs`）；为 `ProgressCircle` 补齐无障碍标签；全工作区生产文件 `<= 450` 行（0 告警）；更新双语文档与准确测试计数（`255` 项），并以 `sling-core`、`sling-win`、`sling-engine` 与无头 `ui_flows.rs` 回归测试全面锁死。

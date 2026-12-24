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
| 格式与静态检查 | `pwsh -File scripts/check-guardrails.ps1` 全绿（含 `undocumented_unsafe_blocks = "deny"` 与 `clippy -D warnings`） |
| 自动化测试套件 | **61 项全通过 / 0 失败**（`core` 9、`portable` 14、`search` 12、`win` 14、`engine` 7、`ui` 1 单元 + 4 无头 UI 集成测试） |
| 2,000 条检索延迟（`--release`） | **< 1 ms**（`searches_two_thousand_documents_quickly` 耗时 `0.00s`） |
| 单实例与 `--background` 实机冒烟 | 通过（首实例后台常驻，二次启动唤醒已有窗口并以退出码 `0` 结束） |
| Release 单文件体积（`sling.exe`） | **26.63 MB**（启用 `lto = "thin"`、`strip = "symbols"`、`codegen-units = 1` 与按需 `icon_assets!`，内嵌 GPUI/DirectX/SQLite 无外置依赖） |
| 后台常驻内存（`--background`） | **37.41 MB** 私有内存（全量扫描并预热 GPU 窗口后工作集 `71 MB`，含系统共享 Win32/D3D11 DLL） |

## Milestone 5 — 多架构去重、毛玻璃缩放、常驻形态与隐私优先 AI（`[已完成]` · `V2.0`）
- [x] **M5.1 — 多架构 PE 收敛与原生图标并发提速**：解析 PE COFF `Machine`（`x86`/`x64`/`ARM64`），剔除不兼容架构并将同便携包 32/64 位兄弟自动收敛为本机对应架构；升级 96×96 原始软件图标（`.ico` Sidecar + PE 降级提取 + 4 线程首屏优先并发池）。
- [x] **M5.2 — 矢量比例缩放、Win11 Acrylic 毛玻璃与三档常驻切换**：基于 GPUI `rem` 实现 `75%–150%` 无损等比缩放（`Ctrl+=`/`-`/`0`）；默认启用 Win11 Acrylic 毛玻璃（`76%` 透明度）并支持 Mica/MicaAlt/Blur/Solid 与透明度实时调节；支持 `系统托盘常驻 / 极简无托盘常驻 / 按需退出` 热切换。
- [x] **M5.3 — 隐私优先 AI 自动分类、功能简介与按功能搜索**：内置零联网常用软件离线功能词库 + 零外部依赖 WinHTTP OpenAI 兼容富化引擎（通吃本地 `Ollama`/`LM Studio` 与云端 API），严格执行路径/PII 脱敏、本地回环锁、Windows DPAPI 加密存储密钥、`user_overrides > ai_enrichment > discovered_apps` 分层、详情栏架构/功能标签，以及 `< 2ms` 纯内存按功能+拼音搜索。*（可选无工具 CLI/ACP 适配器规划至后续 M6 迭代。）*
- [x] **M5.4 — 实机毛玻璃渲染、无级滑块、右键卸载/回收站与布局精修（`V2.1`）**：
  - 修复真 Win10 / Win11 双系统毛玻璃渲染：清除 `gpui-component` `Root` 实色底；先探测 Win11 `DWMWA_SYSTEMBACKDROP_TYPE` 成功后再调用 `DwmExtendFrameIntoClientArea(-1)`（避免 Win10 客户端被非客户区纯白标题栏和幽灵关闭按钮 `×` 覆盖）；在 Win10 及 `Blur` 路径剥离 `WS_CAPTION | WS_THICKFRAME` 与 `WS_EX_WINDOWEDGE` 非客户区边框（消除左/右/下 8px 外溢毛玻璃边并保持客户区位置尺寸零漂移），并直接通过 `user32.dll::SetWindowCompositionAttribute(WCA_ACCENT_POLICY)` 以 `accent_flags = 2` 启用原生 Acrylic / Blur 毛玻璃（且 `--background` 首次唤起时自动补刷）。
  - 设置页升级 `10%–100%` 连续不透明度滑块（`Slider`）与低透明度自适应明暗玻璃配色、新增 `12–22px` 独立字体大小滑块并同步 `Theme::global_mut(cx).font_size`（彻底消除切主题与逐帧重置），以及可实时热切换的 `窗口置顶` 开关（`HWND_TOPMOST` / `HWND_NOTOPMOST`）。
  - 列表项与网格卡片支持鼠标右键**就地跟随指针位置**弹出操作菜单并自动在右/下边缘向内翻转防溢出（键盘 `Ctrl+K` 保持右下角快捷停靠）；新增按来源安全卸载 / 移入回收站（便携软件经 `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` 严格限定顶层子目录并弹出原生确认框，绝不误删根目录或系统目录；已安装调用注册表 `UninstallString`，Scoop 调用 `scoop uninstall`，UWP 跳转系统应用管理）。
  - 修复弹窗滚轮/悬停穿透（`.occlude()` + `.on_scroll` 拦截）、右侧详情栏改为独立滚动主体 + 底部常驻 `启动 / 置顶 / 目录` 按钮栏，并拆分离线词库 `FastStone Image Viewer`（`图像查看`）与 `FastStone Capture`（`截图设计`）。
- [x] **M5.5 — 双启动器形态（详情 / Raycast 简洁单栏）、空搜索最近常用置顶与鼠标按下热键录制（`V2.2`）**：
  - 在 `SlingConfig` 与设置页外观栏新增 `LauncherLayoutMode`（`详情模式` / `简洁单栏`）：**详情模式**保持完整窗口，并在无搜索词时将近期高频使用的软件优先聚合到 **`最近常用 · RECENT`** 分组紧随置顶展示（`置顶 +100_000 > 最近常用 +10_000 + frecency > 未启动应用`，按 `last_launched_at` 降序并显示相对使用时间）；**简洁模式（Raycast 风格）**唤起仅显示单行搜索栏，顶边锚定在完整窗口中上黄金位置，输入关键词后严格向下平滑展开下拉列表（搜索框零上下跳动），清空或按 `Esc` 后自动折叠回单栏。
  - 将设置页旧文本热键输入升级为**鼠标按下即录制的全局热键捕获控件**（`settings-hotkey-recorder`）：鼠标左键按下即暂停当前 Win32 `RegisterHotKey`（`WM_SUSPEND_HOTKEY`），通过 GPUI `cx.intercept_keystrokes` 拦截真实修饰键 + 主键组合（支持 `A-Z`、`0-9`、`F1-F24`、导航键及 OEM 符号键）并在按下瞬间绑定落盘；按 `Esc`、点击外部、焦点切入其他输入框、窗口失焦或热键冲突失败时自动取消并恢复原全局热键。
  - 集成全新 **弹射弧 · 钛银翡翠（Ceramic Portable）** 品牌图标体系（`assets/icons/sling.{svg,png,ico}`，内含 `16–256px` 7 档多 DPI 帧）、零第三方依赖的 Windows SDK `rc.exe` 单一资源编入（`apps/sling/sling.rc` + `apps/sling/sling.manifest.xml` + `apps/sling/build.rs`，同步写入 `VS_VERSION_INFO` 与 `PerMonitorV2` 清单）、进程级 `SetCurrentProcessExplicitAppUserModelID("Sling.Launcher")`、透明标题栏 `"Sling"` 窗口标题、`SlingShellHost` `WNDCLASSEXW` + `WS_EX_TOOLWINDOW`，以及在显隐与 Win10 边框切换后自动补刷的类/实例双层（`GCLP_HICON`/`GCLP_HICONSM` + `WM_SETICON`）`LR_SHARED` 图标绑定，完整覆盖 `sling.exe`、任务管理器、任务栏/Alt+Tab 与系统托盘。
  - 将 `gpui-kit` 切换为纯净 **`gpui-fast`** 模式（`default-features = false, features = ["gpui-fast", "component", "assets"]`），生产构建与无头 UI 测试全面运行在 `gpui-fast` 后端（不再重复编译 `gpui-pre`，并由宿主 `sling.rc` 统一提供 `PerMonitorV2` / `SegmentHeap` / `Common-Controls 6.0` 清单）。
  - 主启动器窗口切换为标准浮窗形态 **`WS_EX_TOOLWINDOW`**（首次显示前在隐藏态经 `NativeWindowHandle::apply_tool_window_style` 清除 `WS_EX_APPWINDOW` 并启用 `WS_EX_TOOLWINDOW`），呼出/启动均不再出现在任务栏且不污染 `Alt+Tab`，与 PowerToys Run / Flow Launcher / Listary / uTools 保持一致体验。
- [x] **M5.6 — 面向真实用户的开源就绪：滚动日志诊断、双语界面、关于页与 Scoop 分发（`V2.3`）**：
  - 新增纯 Rust 有界滚动文件日志（`<data>/logs/sling.log`，单文件上限 `512 KiB` + `.1` 备份）、全局 `std::panic::set_hook` 崩溃记录与脱敏诊断摘要格式化（`sling-core::diagnostics`），替换 Release GUI 无控制台场景下静默丢失的 `eprintln!`。
  - 新增实时热切换中英双语界面（`跟随系统 / 简体中文 / English`）：在 `SlingConfig` 新增 `LanguagePreference`，通过 `sling-win::locale`（优先 `GetUserPreferredUILanguages`，回退 `GetUserDefaultLocaleName`）自动探测 Windows 系统显示语言，配合零外部依赖编译期强类型 `sling-ui::i18n` 词表实时同步主界面、设置弹窗及原生系统托盘菜单（`WinShellHost::set_language`）。
  - 在设置页新增「关于与诊断」（`SettingsTab::About`），展示版本、`gpui-fast` 后端、协议、存储模式与路径，并提供后台线程「打开数据目录 / 打开日志目录」及一键「复制脱敏诊断信息」；空便携根目录首次运行时在列表顶部展示可点击的便携目录引导条（`portable-onboarding-banner`）。
  - 新增标准 Scoop 分发清单 `packaging/scoop/sling.json`（`persist: "data"` 升级无损保留配置与索引），并在 `.github/workflows/release.yml` 自动生成填充真实版本与 SHA256 的 `dist/sling.json`。
- [x] **M5.7 — 供应链合规审计、WinGet 分发、完整双语收口与社区扩展指南（`V2.4`）**：
  - 新增 `deny.toml`（覆盖 Windows `x64`/`ARM64` 依赖树的 RustSec 漏洞、兼容 `MIT OR Apache-2.0` 的 SPDX 协议白名单、`wildcards = "deny"` 与仅限 crates.io 源策略）及 `.github/workflows/security.yml`（PR、Push 与每周定时执行 `cargo-deny` + `cargo-audit`）。
  - 新增 WinGet v1.10 便携多文件清单（`packaging/winget/Sling.Sling*.yaml`，指向标准版 ZIP 以确保 `winget upgrade` 保留 `%LOCALAPPDATA%\Sling`），并在 `.github/workflows/release.yml` 自动填装版本、发布日期与 SHA256 随 Release 发布，配套版本一致性单测。
  - 升级 `UninstallOutcome` 为结构化 `UninstallKind`，将 Scoop 卸载确认终端提示改为跨代码页纯 ASCII，并在 `sling-ui::i18n::commands` 补齐全部内置系统命令与卸载 Toast 的中英双语映射（英文模式零中文残留）。
  - 将接近 600 行红线的 `crates/sling-win/src/shell_host/`（`mod.rs` + `tray.rs`）与 `crates/sling-ui/src/settings_modal/`（`mod.rs` + `footer.rs`）拆解至 450 行软目标以内，并发布双语 `ResultProvider` 扩展开发指南（`docs/EXTENDING.md` / `docs/EXTENDING.zh-CN.md`）。

- [x] **M5.8 — 全工作区零模块化告警与实时可插拔 `ResultProvider` 注册表（`V2.5`）**：
  - 彻底消化全工作区剩余全部 `> 450` 行生产文件模块化软告警，按职责拆分 `sling-portable/src/pe/{mod,rsrc}.rs`、`sling-win/src/uninstall/registry.rs`、`sling-engine/src/store/{mod,overrides}.rs`、`sling-engine/src/config_ops.rs`、`sling-ui/src/launcher/{keybindings,window_ops,hotkey_ops,provider_cards}.rs` 与 `apps/sling/src/shell_loop.rs`，实现 **0 告警**。
  - 在 `SlingEngine` 中实现零分配不可变快照 `Arc<[Arc<dyn ResultProvider>]>` 注册表（`register_provider` / `unregister_provider` / `provider_names` / `query_providers` / `query_custom_providers`），并端到端打通至 `sling-ui` 顶部交互卡片（点击/回车复制 `copy_text` 与双语提示），与 `docs/EXTENDING.zh-CN.md` 完全对齐且通过无头 GPUI 集成测试验证。
- [x] **M5.9 — 单一焦点权威架构与 Win32 材质/键盘焦点硬化（`V2.5.1`）**：
  - 根治在设置中切换材质后概率触发主输入框无法输入字符以及点击顶栏/卡片/空白/右键/切 Tab 引起的全量焦点失效问题：移除 `sling-root` 的 `.track_focus` 焦点黑洞，建立集中式 `FocusDomain` 状态机（`sling-ui/src/launcher/focus_ops.rs`）与 `cx.on_focus_lost` / `cx.on_blur` / `observe_window_activation` 三道自愈防线，将顶栏升级为 Windows 原生 `WindowControlArea::Drag`，并在弹窗/遮罩/搜索包装层用 `on_any_mouse_down` 拦截全部鼠标按键。
  - 硬化 `sling-win::window_ctrl`（`backdrop.rs`、`frame.rs`、`focus.rs`）：Win11 22H2+ 下在 `Acrylic`/`Mica`/`MicaAlt`/`Solid` 间切换零 `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` / WCA 震荡；材质、置顶与焦点回调统一脱离 `&mut App` 借用并按版本号合并；通过 `ensure_keyboard_focus` 与 `focus_if_visible`（含管理员前景窗口 UIPI 兜底）强制守卫 `GetFocus() == hwnd`。
- [x] **M5.10 — 跨来源规范去重与无损用户资产迁移（`V2.5.2`）**：
  - 根治同一软件在开始菜单、便携包目录、Scoop、UWP 与注册表中同时重复出现的问题：在 `sling-core` 新增 `DeduplicationPolicy`（`PortableFirst` 默认 / `InstalledFirst` / `ExactPathOnly`），在 `sling-win` 增强开始菜单（识别 PWA/浏览器多配置/脚本包装 `distinct_instance` 及解析 Squirrel `Update.exe --processStart`）与 Scoop（解析 `.shim` 真实目标路径），并在 `sling-engine::dedup`（`mod.rs`、`signals.rs`、`synonyms.rs`）实现物理路径 + 逻辑应用三阶段规范去重管线。
  - 在 `sling-search` 补充中文别名拼音索引使融合后的中英文名与拼音首字母全可检出；通过通道/版本防误并守卫精准保护 `VS Code` vs `Insiders`、`Chrome` vs `Canary`、`Python 3.11` vs `3.12` 及 FastStone 套件；实现单事务严格幂等的 `Store::migrate_merged_user_data` 无损迁移置顶/使用频率/查询记忆/自定义别名分类（且绝不传递 `hidden`），并在设置页便携根目录下方提供三档实时切换并自动重扫。

### Milestone 5 自动化验收汇总
- `pwsh -File scripts/check-guardrails.ps1`：**ALL SLING GUARDRAILS PASSED**（**0 条模块化软告警**、Workspace DAG、全 `unsafe` 隔离于 `sling-win` 且启用 `undocumented_unsafe_blocks = "deny"`、`cargo fmt`、`clippy -D warnings` 全绿）。
- `cargo test --workspace`：**138 项全通过 / 0 失败**（`core` 17、`portable` 16、`search` 14、`win` 40、`engine` 28、`ui` 8 单元 + 15 无头 GPUI 集成测试）。

## Milestone 6 — 网页直达前缀、免 DLL Everything 文件检索、便携自更新与极致性能优化（`[已完成]` · `v0.2.0` 路线）
- [x] **M6.1 — 网页直达、自定义搜索前缀与可执行 `ResultProvider` 卡片**：
  - 在 `sling-core` 为 `ProviderResult` 扩展 `ProviderAction::{Copy, OpenUrl, OpenPath}`，实现 RFC 3986 百分号编码、严格 `http(s)://` 安全网址校验（`is_safe_web_url`，拒收首尾空白、空主机与非 HTTP 协议）、强类型 `WebShortcutError` 及 `SlingConfig.web_shortcuts`（默认 `g` / `bd` / `bi` / `gh` / `b` / `zh` / `cr`）。
  - 在 `sling-engine` 实现共享实时配置的 `WebSearchProvider`（零重启生效），并在 `sling-ui` 打通顶部扩展卡片与列表的统一键盘导航（`↑`/`↓`、`Enter`、`Ctrl+Shift+C`），同时根治 `InputEvent::PressEnter` 与 `ConfirmItem` 双重触发 `Enter` 的潜伏缺陷。
- [x] **M6.2 — 双击修饰键全局唤起 *（已于 M6.7 精简下线）***：
  - 曾基于 Raw Input（`RIDEV_INPUTSINK`）实现原型，后于 M6.7 移除（清理 `sling-core::double_tap`、`sling-win::shell_host::raw_input` 与 `Win32_UI_Input` 特性）以保持 `WinShellHost` 极简，同时保留对旧版 `config.toml` 中 `double_tap_modifier` 的无损向后兼容反序列化。
- [x] **M6.3 — 免 DLL 原生 Win32 Everything 全盘文件秒搜（`WM_COPYDATA`）**：
  - 在 `crates/sling-win/src/everything/{mod,protocol}.rs` 实现零第三方 DLL 的纯 Win32 `EverythingClient`，支持 Everything IPC v2（`QUERY2W`）与自动 v1（`QUERYW`）降级，兼容 Everything 1.4 与 1.5 Alpha（`EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)`），配备 UIPI 消息放行、`ReplyWindowGuard`（`Box<RefCell<ReplySlot>>` 防释放序 UAF 与重入 UB）、非死锁 `SMTO_ABORTIFHUNG` 与全量边界/条数上限校验。
  - 在 `sling-ui::launcher::file_search_{ops,view}` 实现 `45 ms` 防抖的非阻塞后台查询（默认输入 `f 关键词` 触发），支持 `↑`/`↓` 选择、`Enter` 打开、`Ctrl+O` 资源管理器定位、`Ctrl+Shift+C` 复制路径及未运行友好提示。
- [x] **M6.4 — 设置页「扩展与检索」标签页与跨来源去重透明审计**：
  - 在设置弹窗新增第 4 个标签页 `SettingsTab::Extensions`（通过 `22 px` 最大字号防溢出校验并纳入 `FocusDomain` 单一焦点管理），支持 Everything 开关/触发前缀配置、网页前缀增删启停/恢复默认与同名冲突提醒。
  - 在 `IndexSnapshot.dedup_merges` 中原子发布（`store.lock()` 内）最近一次扫描的跨来源合并记录（`DedupMergeRecord`），在设置页去重策略下方直观展示 `胜出者 (来源) ← 合并项 (来源)` 审计明细。
- [x] **M6.5 — 无侵入 GitHub Releases 版本更新提示（零后台常驻服务）**：
  - 在 `sling-core::update` 实现纯 Rust SemVer 2.0.0 严格解析与比较、仓库 Releases 路径严格白名单（`is_trusted_release_url`，阻断 `%2e%2e` 穿越、非 HTTPS 与外部域名）及 `UpdateConfig` 7 天节流与版本忽略持久化；在 `sling-engine::update` 实现 GitHub Releases JSON 解析与首位 HTTP 状态码精准分类；在 `sling-win/src/http/{mod,url}.rs` 复用零依赖原生 WinHTTP 实现 `get_json`（禁重定向失败即拒、错误响应体 4 KiB 截断防误判）。
  - 在 `sling-ui`（`launcher/update_ops.rs`、`settings_modal/about_updates.rs`）落地无侵入更新体验：有未忽略新版本时在「关于」标签显示轻提示圆点与顶部一键跳转下载横幅（附标准/便携包指引与「忽略此版本」）；常态下将紧凑更新卡片置于诊断按钮下方兼顾 16px 首屏诊断可见性与 22px 零溢出，并支持被动检查进行中点击手动检查无缝提升而不重复请求。
- [x] **M6.6 — 一键原子发版脚本（方案 A）与便携自动下载/安全退出安装自更新（方案 B2）**：
  - 新增 [`scripts/prepare-release.ps1`](../scripts/prepare-release.ps1)，严格校验 SemVer 2.0.0 与日历日期，一键原子同步 `Cargo.toml`、`Cargo.lock`（`--offline`）、`packaging/scoop/sling.json`（保留 `autoupdate` 的 `v$version` 模板）、全部 4 个 `packaging/winget/*.yaml` 及中英双语 `CHANGELOG*.md` 归档，支持 `-DryRun`、进程内双语发布说明预览、版本一致测试及 `-Commit` 原子提交打标。
  - 在 `sling-core::update_install`、`sling-win::http::download`、`sling-win::updater::{mod,sha256,zip_extract,apply,cleanup}`、`sling-ui::launcher::update_install_ops` 与 `apps/sling/src/runtime.rs` 贯通零后台常驻的 B2 自更新管线：5A 便携模式自动后台下载校验并在底栏/关于页提示「退出并安装」，标准可写模式支持手动一键下载，Scoop/WinGet 自动识别并改为安全复制升级命令；全链路覆盖 WinHTTP 重定向白名单（原生系统代理 + `HTTPS_PROXY` 传输层回退）、Windows CNG SHA-256 校验、纯 Rust 有界内存 ZIP 解压与宿主 PE 校验、防重解析点/防系统目录/防 PID 复用且支持回滚的 `--apply-update` 自替换（保持 5A 便携日志隔离），以及 `--post-update` 互斥锁重试与启动自动清理。
- [x] **M6.7 — Release 体积瘦身、窗口优先冷启动与运行时内存优化**：
  - **体积瘦身（`-58.7%`）**：将 `[profile.release]` 优化为 `lto = "fat"`、`codegen-units = 1`、`panic = "abort"`、`strip = "symbols"`、`opt-level = "z"`，同时为 `sling-search` 与 `sling-portable` 保持 `opt-level = 3`，零 UPX/Nightly 依赖下将静态单文件 `sling.exe` 由 `32.58 MiB`（`34.16 MB`）无损压降至 **`13.45 MiB`**（`14.11 MB`）。
  - **窗口优先冷启动**：将 `SlingEngine::bootstrap` 与系统区域探测并行重叠到 GPUI/DirectWrite 初始化中（`apps/sling/src/startup.rs`），`WinShellHost` 托盘图标改为异步入队 `shell_wnd_proc`，延后 `DirectoryWatcher`（`WatcherState` 单锁原子移交）与更新清理，引入缓存启动重扫宽限窗口（前台 `900 ms` / 后台 `150 ms`，手动重扫保留即时转圈反馈），SQLite 在 `user_version >= 2` 且 6 张核心表完备时跳过冗余 DDL（`store/schema.rs` 事务化建表），`IconCache::warm_from_disk` 改为无锁单次 `read_dir`，多源发现与卷扫描全面 `std::thread::scope` 并行——缓存冷启动 P50 从 `270 ms`（墙钟 ~`299 ms`）降至 **`219 ms`** 内部耗时（墙钟 **`252.8 ms`**）。
  - **运行时内存与虚拟列表**：主结果区（含计算器与 Provider 卡片）全面迁移至带 `.overflow_hidden()` 的 `v_virtual_list`，图标提取/缓存降为 `64×64`（`v64|` 前缀并自动清理旧 `v96|` 缓存），启动预热限顶 Top-32 并为搜索列表与分类网格（`Ctrl+G`）补齐独立 STA 线程按需懒加载 + `InFlightGuard` 并发去重，`UiItem` 改用零拷贝 `SharedString`，压缩 `SearchDocument` 与 SQLite（`cache_size = -1000`、`shrink_memory()`、`wal_checkpoint(PASSIVE)`），统一全路径对称 `prepare_for_hide` 瞬态清理与可即时取消的 `IdleMemoryCompactor`（`trim_process_working_set`）——活动窗口私有工作集由 `48.33 MB` 降至 **`33.98 MB`**（提交内存 `59.24 → 42.47 MB`），后台托盘常驻私有工作集降至 **`1.24 MB`**（`0%` CPU、`0` 句柄漂移），托盘唤起延迟保持 **`15.9 ms` P50**。

  - **目录监听自触发死循环与噪声过滤硬化**：在 `sling-core::storage` 沉淀共享 Windows 词法/UNC/Unicode 路径规范化；在 `PortableDiscoverer` 与 `DirectoryWatcher`（`watcher/{mod,filter}.rs`）双向实施兼容联接/`subst`/8.3 别名的自身数据目录排除；启用 `ReadDirectoryChangesExW` 内核级文件/目录分类、`1200 ms` 尾沿防抖与单通道即时 `Drop`；严格按启动目标与目录深度过滤事件（彻底拦截 `.db-wal`/`settings.json`/原子保存与日志轮转/深层扩展 `manifest.json`，同时精准响应安装、回收站删除、重命名、根目录移除与 `Flag::Rescan`）。
- [x] **M6.8 — 重启后 `< 1s` 首次唤醒与机械硬盘友好后台常驻**：
  - **零硬缺页常驻唤醒**：从 `IdleMemoryCompactor` 移除 `SetProcessWorkingSetSize(-1, -1)`（`trim_process_working_set`），保持热代码页与 GPUI 堆页常驻物理内存，根除重启或闲置后首次按 `Alt+Space` 触发数千次硬缺页与机械盘唤醒停顿。
  - **增量 PE 缓存、低优先级后台扫描与开机避峰**：在 `sling-portable` 落地纯 Rust `PeScanCache`（`pe_cache.rs`，同步拆分 `scanner/{mod,helpers}.rs`）并持久化至 SQLite `pe_cache`（`user_version = 3`、`store/pe_cache.rs`、`refresh.rs`），按 `(file_size, mtime_ms)` 跳过未变 `.exe` 的文件打开与 `.rsrc` 读取（经 `inspect_pe_file_io` 隔离瞬时文件锁错误绝不污染负缓存，支持孤立/改盘符清理与离线 U 盘保留及容量淘汰）；在 `sling-win` 新增 `!Send` `BackgroundIoGuard`（`THREAD_MODE_BACKGROUND_BEGIN`）与 `BackgroundWindowsPlatform`（严格在 `store.lock()` 前退出避免锁优先级反转）；并将已有缓存时的 `--background` 启动重扫宽限期由 `150 ms` 延后至 `15 s`。
  - **WAL 自动截断、热键前置注册与 Top-32 内存图标**：启用 `PRAGMA journal_size_limit = 524288` 与 `100 ms` 限时 `PRAGMA wal_checkpoint(TRUNCATE)` 覆盖扫描提交、空闲整理及全部后台异步退出路径（`SlingLauncher::quit_cleanly`、`shell_loop.rs`、`update_install_ops.rs`）；通过 `init_early_shell_host` 将 `WinShellHost::start` 前置至 GPUI/SQLite 初始化之前（瞬时读错安全重试不覆写配置，并由 `coalesce_pre_ready_commands` 合并就绪前按键）；在 Win11 原生 DWM 材质路径加入缓存跳过冗余 IPC（`apply_backdrop_forced` + `observe_window_appearance` 守卫显式切换与系统主题变更）；后台预载 Top-32 PNG 图标字节进内存（`IconCache::bytes_mem` → `UiItem.icon_image` `Arc<Image>`）实现首次展开零磁盘寻道。

- [x] **M6.9 — AI 网关工作台重构、可自定义分类组体系与侧栏分类网格**：
  - **动态可自定义分类组（`sling-core::categories/{mod,defaults}.rs`）**：内置 12 个正交双语默认分类组，支持在设置页自由增删与恢复默认（`categories_section.rs`），支持截断后去重与占位词拦截、平滑兼容归一化旧 23 类离线词库并在删除/重置分组时原子清理 SQLite 引用（含旧同义词与移除的自定义分组，`store/overrides.rs`），同时永久锁定用户手动分类覆盖。
  - **AI 引擎模块化重构（`sling-engine::ai/{mod,probe,signals,local_cues,parse,lookup}.rs` / SQLite `user_version = 5`）**：持久化 `discovered_apps.resolved_target` 确保 `excluded_roots` 与 PE/包线索跨 SQLite 快照全链路生效；在不泄露任何路径与用户名/符号链接前提下，于 `BackgroundIoGuard` 内补齐全来源 `.exe` 的 PE `CompanyName`/`ProductName`/`FileDescription`（复用 `PeScanCache`）与同目录受限 `manifest.json`/`package.json`/`appinfo.ini`/有界 `README` 线索并统一过滤占位文案与 `Start Menu` 噪声；新增网关快捷预设（`Magpie`/`Ollama`/`LM Studio`/`DeepSeek`/`OpenAI`）、`GET /models` 探测与模型发现（带代数防乱序与 FIFO DPAPI 密钥队列）、推理强度（`自动/关闭/低/中/高` + HTTP 400/422 自动降级与 `<think>` 剥离）、严格按用户当前分类组输出的封闭 Prompt + 置信度、按分组重排（`ReorganizeAll`）及默认关闭的可选 L3 `GitHub` / `Bing` RSS 未知软件补查。
  - **侧栏分类网格与一键归类体验（`sling-ui`）**：重构 `Ctrl+G`（`grid_view/{mod,model,card}.rs`）为左侧分类导航栏（置顶/全部/自定义分类组/待整理闭环与一键 AI 归类、搜索期间保留当前选中分组、键盘导航自动滚动）+ 含一句话功能副标题的信息卡片，并在右键菜单新增视口自适应的一键「快速归类」胶囊（`actions_popover.rs`）、在可滚动 `Ctrl+E` 新增分类快选胶囊与「恢复 AI/默认分类」（仅改别名不误锁 AI 分类，`editor_modal.rs`）及右侧检视栏手动/待确认徽章。
- [x] **M6.10 — 全屏沉浸启动台（覆盖任务栏）与可配置默认启动形态**：
  - **三形态默认启动与多屏贴边定位（`sling-core` / `sling-win`）**：在 `LauncherLayoutMode` 新增 `Fullscreen`（`全屏启动台`），与 `悬浮详情` / `悬浮极简` 并列可自由设为默认启动态；拆分 `sling-win::window_ctrl::placement` 实现覆盖任务栏的 `rcMonitor` 全屏精准贴边定位（`DWMWCP_DONOTROUND` 去圆角、实时客户区边框补偿、跨 DPI 二次校验、资源管理器/卸载弹窗置顶避让）及隐藏自动回缩（`shrink_hidden_to_floating`），确保后台常驻不占用 2K/4K 全屏 Swapchain 显存。
  - **高定毛玻璃画廊与全屏 Spotlight 扩展（`sling-ui::launchpad_view/{mod,header,card}.rs`、`fullscreen_ops.rs`）**：打造覆盖全屏的 macOS Launchpad × Linear 沉浸画布，配备顶部对称来源/工具胶囊、居中悬浮搜索胶囊、水平毛玻璃分类条、自适应 `164×118` 方圆图标光环卡片（图标 + 名称 + AI 一句话功能简介）、完整 `↑↓←→` 二维方向键导航、`F11` 一键实时切换浮窗/全屏、点击空白处即刻隐藏、`Ctrl+I` 可选悬浮检视抽屉以及居中毛玻璃 Spotlight 面板（全屏下无缝支持计算器/网页搜索/扩展 Provider/Everything 文件秒搜）。
- [x] **M6.11 — 独立可调大小设置窗口（记忆尺寸与位置）、7 分区左侧栏与分类手动排序/原地编辑**：
  - **独立按需原生设置窗口与几何记忆（`sling-core` / `sling-win` / `sling-ui` / `apps/sling`）**：将原有主浮窗内嵌设置弹窗重构为按需创建、自由缩放/拖动/最小化的独立原生 GPUI 窗口（`SlingSettingsWindow`，默认 `860×620`，最小 `680×500`），打开时自动隐藏主浮窗、重复打开单实例聚焦复切标签、主题/缩放/字号/材质跨窗口实时同步、关闭即彻底销毁零常驻显存，并通过 `SettingsWindowBounds` 与 `sling-win::window_ctrl::settings_placement` 持久化物理屏幕位置、大小及最大化状态（多屏拔出自动居中防丢失）。
  - **7 分区工作台与分类排序/编辑体验**：重构设置为 7 个清晰专题页（`常规`、`外观` 含实时预览卡片、`来源`、`分类与排序`、`扩展`、`AI`、`关于`），新增 GPUI 原生拖拽手柄排序（`GripVertical`）、`↑`/`↓` 顺序微调、每分组应用数实时徽章以及原地修改名称与 AI 范围提示（`SlingEngine::reorder_category` / `update_category`、`CategoryDef::validate_update`，保持稳定 `id` 与手动分类零丢失）；同步将 `AiSecretQueue` 升级为无阻塞纯异步协作 `Future` FIFO 队列。
- [x] **M6.12 — 无边框毛玻璃欢迎向导、极简模式去提示词与 MSI/UWP/CLI/架构发现硬化**：
  - **多源发现与双架构去重根治（`sling-win` / `sling-engine` / `sling-portable`）**：结合内存 COM 接口 `IShellLinkDataList::GetFlags()` 与严格锁定 System32（`LOAD_LIBRARY_SEARCH_SYSTEM32`）延迟加载的 `msi.dll` 解析 MSI 广告快捷方式（`sling-win::msi_shortcut`），过滤非启动目标、保留 `.lnk` 原生启动并将真实可执行文件写入 `resolved_target`（`ExactPathOnly` 下亦可与注册表精准合一），为未解析桩打标 `msi-unresolved` 在去重中降权；收紧 `sling-win::uwp::is_uwp_aumid` 拒绝 `shell:AppsFolder` 中含 `!` 的 Base85 MSI Darwin 编码串；新增 `sling-win::detect_native_machine`（`IsWow64Process2`，支持 `ARM64EC`）注入 `SlingEngine::set_host_arch` 使全来源 `.exe` 严格按真实宿主架构过滤并剔除注册表无图标/伴生 CUI 工具（保留 `pwsh.exe`）；补齐 `_x32`/`i386`/`i686`/`ia32`/`x86_32`/`64bit`/`32bit` 后缀使 `cpuz_x32.exe` + `cpuz_x64.exe` 精准收敛。
  - **极简纯净搜索条与 5 步无边框欢迎向导（`sling-core` / `sling-ui` / `apps/sling`）**：通过 `sync_search_placeholder` 在悬浮极简模式（`Compact`）清空搜索提示词并在详情/全屏模式自动保留双语提示词；打造按需创建的无边框圆角毛玻璃欢迎向导（`SlingWelcomeWindow`，`800×540` 基准并按字号缩放且舞台支持纵滚），含胶囊进度条、纯矢量实时明暗/材质与三形态线框预览、热键录制、不抢焦点的拖拽便携目录投放区、老配置升级零打扰迁移（`onboarding_completed`）、任意步骤跳过与无竞态关窗/交接零显存残留，以及系统托盘菜单（`ShellCommand::OpenWelcome`）、设置页（常规与关于）和内置命令 `CMD_WELCOME_ID`（`欢迎向导` / `welcome`）随时重开入口。

- [x] **M6.13 — 全屏检视栏布局修复、带参快捷方式隔离与零噪声 Windows `Uninstall` 兜底发现**：
  - **全屏检视栏布局修复（`sling-ui`）**：拆分 `InspectorPresentation::{DockedPane, FloatingCard}` 并将全屏抽屉宽度（`296px`）与 `36%` 视口上限移至全屏横排直接子容器（同步更新 `compute_launchpad_columns`），彻底修复自适配浮卡内 38% 自挤压问题。
  - **剥引号快捷方式分类、SQLite 持久化（`user_version = 6`）与去重防反杀（`sling-win::shortcut_classify`、`sling-engine::{store,dedup,config_ops}`）**：按 Windows `CommandLineToArgvW` 规则解析带引号与反斜杠的快捷方式参数，将浏览器 Web 应用 / PWA / 多配置独立入口隔离为 `distinct_instance = true`（持久化于 `discovered_apps.distinct_instance`）且不继承宿主浏览器别名、离线分类（重置分类后亦然）与右键卸载回退；同源内无参数直启 `.exe` 优先于带参 `.lnk` 并移除异名别名加分倒挂。
  - **六级零噪声 `Uninstall` 兜底发现（`sling-win::uninstall_discovery`、`sling-engine::refresh`、`sling-win::uninstall::registry`）**：新增 `HKLM`/`HKCU`（64/32 位）卸载注册表兜底（稳定 ID `uninstall::<hash>`），叠加本地绝对盘符 `DisplayIcon` 解析、纯 CPU 禁区/噪声词干前置短路、兼容前置开关与双层引号 `cmd /c` 及本地 8.3 路径的 `DisplayIcon == UninstallString` 自指排除（绝不对 UNC/相对命令调用 `canonicalize`）、安装与临时缓存/系统目录隔离、驱动/服务/运行库词过滤与复用 `pe_cache` 的 fail-closed `WindowsGui && has_icon_resource` 硬门禁，并以全来源最低去重权重保障即使清空桌面图标仍可发现并卸载仅建桌面入口的已安装图形应用。

- [x] **M6.14 — 更新进度实时遥测、代理停滞诊断与一键直连重试恢复**：
  - **纯 Rust 滑动窗口速率与停滞引擎（`sling-core::{update_transfer,update_speed}`、`traits.rs`、`update.rs`）**：新增 `UpdateProxyMode::{Auto, Direct}`、`NetworkRouteInfo`、`UpdateTransferStage`、`TransferHealth::{Healthy, Slow, Stalled}`、结构化 `UpdateTransferError`（含 `InstallLaunchFailed` 与代理网关 `502/503/504` 直连重试支持）、原子 `TransferProgressTracker::begin_downloading` + Release-Acquire `snapshot()` 与可确定性单测的 3 秒滑动窗口 `SpeedMeter`（断流 `2 s` 速率诚实归零、`6 s` 触发琥珀停滞预警、回退重试自动重置窗口、持续 `< 30 KiB/s` 满 `8 s` 温和提示慢速而不误杀慢连接）。
  - **WinHTTP 分层超时、系统代理探测与截断守卫（`sling-win::http::{proxy,download,download_io,typed_get}`、`updater/mod.rs`、`sling-engine::update`）**：通过零依赖 `WinHttpGetIEProxyConfigForCurrentUser`（RAII `GlobalFree` 托管、脱敏 `host:port` 与分协议 HTTPS/SOCKS 精确解析）透明展示当前通道，将单次 `Receive` 超时从 `120 s` 压降至 `20 s`（校验文件 `12 s`），补齐 `Content-Length` 预检与断流提前 EOF 识别（准确归类为 `ConnectionReset` 而非伪报哈希失败），跨校验文件与安装包复用有效 `HTTPS_PROXY` 回退通道，按 `GetLastError()` 与 HTTP `407` 精准分类错误（且不将 Windows 默认 `AutoDetectWpad` 的普通直连失败误判为代理软件未启动），并支持协作式取消与 `UpdateProxyMode::Direct` 直连绕过。
  - **场景自适应双形态进度 UI（`sling-ui`）**：在 `Palette` 新增琥珀告警语义色与低透明度毛玻璃增强，抽离 `settings_window::{update_progress,about_updates,about_updates_card}` 实现关于页横幅内的 `4 px` 极细线性进度条 + 单行大小/百分比/速率/剩余时间遥测 + 琥珀停滞逃生按钮，并在检查更新行、设置侧边栏「关于」Tab 与主窗口/全屏启动台底栏复用 `12–14 px` 迷你 `ProgressCircle` 进度环；UI 侧通过 5 Hz 共享原子心跳驱动（空闲与停滞静止 `0 FPS`），支持被动检查无闪烁提升、0 ms 即时取消与代理异常时一键「直连重试」。

- [x] **M6.15 — 运行中程序卸载与回收站删除安全守卫**：
  - **按精准作用域检测与 Restart Manager 后端硬防线（`sling-core::uninstall`、`sling-win::uninstall::{mod,portable,registry,process_guard,process_win32,restart_manager}`）**：彻底根治 Windows NTFS 同卷 `SHFileOperationW` 回收站重命名把运行中便携单文件 `.exe` 或无独占句柄目录静默拖入 `$Recycle.Bin` 留下幽灵进程的问题。实现 `CreateToolhelp32Snapshot` + `PROCESS_QUERY_LIMITED_INFORMATION` + `QueryFullProcessImageNameW`（可穿透识别管理员权限进程，且仅对命中目标延后探测 `PROCESS_TERMINATE` 避免扫描无关系统/安全进程）叠加 Windows Restart Manager（`RmStartSession`/`RmGetList` 收敛校验与外部占用隔离）、与删除层一致的符号链接/目录联接前置拦截、`sling.exe` 与自身活跃 `data/` 目录双重自保、NTFS Unicode 大小写折叠、规范化 `InstallLocation` 禁区复核、`distinct_instance` 宿主浏览器隔离，以及在 `SHFileOperationW`、Scoop 卸载终端与官方卸载器启动前的 fail-closed TOCTOU 二次复检。
  - **温和关闭引导弹窗与服务类应用逃生口（`sling-ui::{uninstall_modal,launcher::uninstall_ops}`）**：在后台线程执行 fail-closed 前置预检，弹窗期间自动暂挂 `HWND_TOPMOST` 防止保存提示框与系统托盘被悬浮/全屏窗口遮挡，按可执行文件聚合展示活动进程并精准区分「管理员 / 服务」「外部占用 / 受保护」「后台 / 托盘」徽章，默认优先发送温和 `WM_CLOSE`（「关闭应用并继续」）并轮询退出，仅在用户级进程驻留托盘或未退出时显式开放经 PID 创建时间与路径双重校验的「强制结束并继续」，同时仅为承载后台 Windows 服务的已安装应用保留「交给官方卸载器」逃生口。

### Milestone 6 自动化验收汇总
- `pwsh -File scripts/check-guardrails.ps1`：**ALL SLING GUARDRAILS PASSED**（**0 条模块化软告警**、Workspace DAG、全 `unsafe` 隔离于 `sling-win` 且启用 `undocumented_unsafe_blocks = "deny"`、`cargo fmt`、`clippy -D warnings` 全绿）。
- `cargo test --workspace`：**270 项全通过 / 0 失败**（`app` 1、`core` 42、`portable` 22、`search` 14、`win` 84、`engine` 56、`ui` 11 单元 + 40 无头 GPUI 集成测试）。

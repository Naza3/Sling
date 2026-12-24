# 更新日志

> English version: [CHANGELOG.md](./CHANGELOG.md)

本文档记录 **Sling** 的所有重要变更。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本（Semantic Versioning）](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [0.3.6] - 2026-12-24

### 修复与新增
- **运行中程序卸载与回收站删除安全守卫（M6.15）**：
  - **按精准路径作用域检测与 Restart Manager 后端硬防线（`sling-core::uninstall`、`sling-win::uninstall::{process_guard,process_win32,restart_manager,portable}`）**：彻底根治 Windows NTFS 同卷 `SHFileOperationW` 回收站重命名将运行中的便携单文件 `.exe` 或无独占句柄目录静默拖入 `$Recycle.Bin` 造成“内存幽灵进程”与配置丢失的问题，并同步保护 Scoop 与已安装应用卸载链路。通过 `CreateToolhelp32Snapshot` + `PROCESS_QUERY_LIMITED_INFORMATION` + `QueryFullProcessImageNameW`（可穿透识别管理员权限进程，且仅对命中目标延后探测 `PROCESS_TERMINATE`）叠加 Windows Restart Manager（`RmStartSession`/`RmGetList`）按已校验包目录/精确路径作用域匹配（前置拒绝便携符号链接/目录联接、保留 `Program Files` 下独立应用子目录并拦截通用父目录与 OS 核心目录、严格不误伤 `distinct_instance` 独立 Web 应用的宿主浏览器），新增禁止删除运行中 `sling.exe` 与自身活跃 `data/` 目录的双重纵深防御，并在 `SHFileOperationW`、Scoop 终端及官方卸载器启动前执行 fail-closed TOCTOU 复检。
  - **温和关闭引导弹窗与服务类应用逃生口（`sling-ui::{uninstall_modal,launcher::uninstall_ops}`）**：在后台线程执行 fail-closed 前置预检并在弹窗期间自动暂挂 `HWND_TOPMOST`（防止保存提示框与系统托盘被悬浮/全屏窗口遮挡），以应用内浮层聚合展示活动进程（精准区分「管理员 / 服务」「外部占用 / 受保护」与「后台 / 托盘」徽章），默认优先发送温和 `WM_CLOSE`（「关闭应用并继续」）等待软件保存数据后自动续接卸载，绝不静默强杀；仅当用户级进程驻留托盘或未响应关闭时才显式提供经 PID 创建时间与路径双重校验的「强制结束并继续」，并为常驻后台 Windows 服务的已安装应用（`SourceKind::Installed`）保留「交给官方卸载器」逃生口。

## [0.3.5] - 2026-12-23

### 新增
- **更新进度实时遥测、代理停滞诊断与一键直连重试恢复（M6.14）**：
  - **纯 Rust 传输遥测与 3 秒滑动窗口速率引擎（`sling-core::{update_transfer,update_speed}`）**：新增无锁 `TransferProgressTracker`（原子 `begin_downloading` 与 Release-Acquire `snapshot()`）、3 秒滑动窗口 `SpeedMeter`（断流 `2 s` 速率诚实归零、回退重试自动重置窗口、`6 s` 触发琥珀停滞预警、持续 `< 30 KiB/s` 满 `8 s` 温和提示慢速而不误杀慢连接）、结构化 `UpdateTransferError`（支持代理网关 `502..=504` 一键直连重试并隔离本地安装器启动错误 `InstallLaunchFailed`）以及脱敏 `NetworkRouteInfo`。
  - **代理感知 WinHTTP 诊断与分层超时（`sling-win::http::{proxy,typed_get,download,download_io}`、`updater/mod.rs`、`sling-engine::update`）**：新增零依赖 `WinHttpGetIEProxyConfigForCurrentUser` 探测（RAII `GlobalFree` 托管、脱敏 `host:port` 与分协议 HTTPS/SOCKS 精确解析），将单次接收超时从 `120 s` 压降至 `20 s`（校验文件 `12 s`），补齐 `Content-Length` 预检与断流提前 EOF 识别（准确归类为 `ConnectionReset` 而非伪报 SHA-256 校验失败），跨校验文件与安装包复用有效 `HTTPS_PROXY` 回退通道，按 `GetLastError()` 与 HTTP `407` 精准分类错误（且不将 Windows 默认 `AutoDetectWpad` 的普通直连失败误判为代理软件未启动），并接入协作式取消与 `UpdateProxyMode::Direct`（`WINHTTP_ACCESS_TYPE_NO_PROXY`）直连绕过。
  - **场景自适应双形态进度 UI（`sling-ui`）**：在「设置 → 关于」更新横幅中实现 `4 px` 极细线性进度条 + 单行大小/百分比/速率/剩余时间遥测 + 当前代理通道展示 + 琥珀停滞逃生操作（`直连重试` / `取消` / `查看发布页`）以及窄窗防挤压布局（兼容 `680×500 / 22px`），并在检查更新行、设置左侧栏「关于」标签、悬浮主窗底栏与全屏启动台底栏复用 `12–14 px` 纯 GPU 矢量 `ProgressCircle` 迷你进度环；由有界 `5 Hz`（`200 ms`）心跳驱动（空闲与停滞静止 `0 FPS`），支持被动检查无闪烁平滑提升与 `0 ms` 即时取消。

## [0.3.4] - 2026-12-23

### 新增与修复
- **带参/网页应用快捷方式隔离与零噪声 Windows `Uninstall` 兜底发现**：
  - 将 `sling-win::shortcut_classify::is_distinct_shortcut` 升级为遵循 Windows `CommandLineToArgvW` 规则的引号/反斜杠命令行 Token 解析器，统一隔离带引号的浏览器 Web 应用 / PWA / 多配置标志（`--app`、`--app-id`、`-taskbar-tab`、`-profile`、`-P`、`-ssb`、隐私窗口等）与携带 `http(s)://` 网址的浏览器快捷方式为独立 `distinct_instance`（持久化至 SQLite `discovered_apps.distinct_instance`，`user_version = 6`），既不继承宿主浏览器的别名与离线分类（重置分类后亦然），也防止右键卸载误回退到宿主浏览器/运行时卸载器。
  - 修复 `sling-engine::dedup::compare_candidates` 同源权重倒挂：无参数直启 `.exe` 始终优先于带参 `.lnk`，并移除异名 `aliases` 加分偏差，彻底防止副入口反杀主程序。
  - 新增 `sling-win::uninstall_discovery` 六级零噪声 Windows `Uninstall` 注册表兜底发现器（覆盖 `HKLM`/`HKCU` 64/32 位视图，以规范化 `.exe` 哈希生成稳定 `uninstall::<hash>`，过滤系统组件/补丁、`DisplayIcon == UninstallString` 卸载桩含多层 `cmd /c` 包装与本地 8.3 短路径且绝不对 UNC/相对卸载命令做磁盘探测、UNC/相对 `DisplayIcon` 路径、安装与临时缓存目录及驱动/服务/运行库噪声，并在 `sling-engine::refresh` 经增量 `pe_cache` fail-closed 门控宿主架构兼容 + `WindowsGui` + 嵌入式图标，设为全来源最低去重权重），即使清空桌面图标仍能精准发现仅建桌面入口的已安装图形应用，并同步对齐右键卸载对环境变量、含逗号路径与 64 位 `HKLM` 视图的匹配。
- **全屏启动台右侧检视栏被挤压修复**：在 `sling-ui::inspector` 拆分 `InspectorPresentation::{DockedPane, FloatingCard}` 两种容器模式，并将全屏启动台检视抽屉宽度（`296px`）与 `36%` 视口上限移至全屏横排直接子容器（同步更新 `compute_launchpad_columns`），根治原内层 `max_w(relative(0.38))` 在自适配浮卡容器内被二次折算导致右侧内容被挤压成左 38% 窄条、右侧大面积留白的问题，同时消除浮卡内双层边框并加固底部操作按钮的防溢出截断。

## [0.3.3] - 2026-12-23

### 新增与修复
- **全新欢迎引导页（Welcome Studio）、极简模式去提示词与多源发现/架构去重修复（M6.12）**：
  - **无边框圆角毛玻璃欢迎向导（`SlingWelcomeWindow`）**：新增按需创建的 5 步式首次启动偏好设置窗口（`800×540`，顶部原生拖拽栏 + 胶囊进度条、纯 GPUI 矢量实时明暗/材质预览、三形态线框图、全局热键录制、支持直接拖入文件夹的便携目录投放区及快捷键肌肉记忆卡片）；仅在全新首次运行时自动打开（老版本已有 `config.toml` 自动迁移为已完成，零升级打扰），任意步骤可随时跳过（`跳过` / `Esc`），关闭即彻底销毁零常驻显存，后续可随时从系统托盘右键菜单、设置页（常规 / 关于）或主启动器命令 `欢迎向导` / `welcome` 重新打开。
  - **极简模式纯净输入条**：在悬浮极简模式（`Compact`）下移除输入框提示词（placeholder），保持纯粹的极简光标视觉；切换至悬浮详情或按 `F11` 进入全屏启动台时自动恢复双语提示词。
  - **重复软件与架构去重根治**：
    - 识别并动态解析 Windows Installer（MSI）广告快捷方式（`SLDF_HAS_DARWINID` / `\Installer\{GUID}\` 假 `.exe` 图标桩），按需调用系统 `msi.dll`（`MsiGetShortcutTargetW` + `MsiGetComponentPathW`）还原真实安装程序路径写入 `resolved_target`（并保留 `.lnk` 原生启动），使 `ExactPathOnly` 策略下也能与注册表条目精准合一，同时在去重排序中降权未解析的图标桩。
    - 收紧 `sling-win::uwp::is_uwp_aumid` 校验为严格 MSIX `<PackageName>_<13位PublisherId>!<AppId>` 格式，彻底消除 `shell:AppsFolder` 中含 `!` 的 Base85 MSI Darwin 编码串被误判为商店应用的问题。
    - 将宿主架构 PE 兼容校验扩展至全部非便携 `.exe` 来源（`sling-engine::refresh`），过滤注册表 App Paths 中的无图标纯命令行伴生工具（如 `*-cli.exe`、`WindowsApps` 命令行桩等，同时保留 `pwsh.exe` 等带图标交互终端），并补齐 `_x32` / `i386` / `i686` / `ia32` / `x86_32` 架构后缀与目录识别，彻底修复 `cpuz_x32.exe` 与 `cpuz_x64.exe` 同存漏折叠问题。

## [0.3.2] - 2026-12-22

### 新增与变更
- **独立可调大小设置窗口、7 区左侧栏工作台与分类手动排序/原地编辑（M6.11）**：
  - **按需创建的原生独立设置窗口**：将设置从主浮窗内嵌弹窗重构为独立原生可自由缩放/拖动/最小化的 GPUI 窗口（`SlingSettingsWindow`，默认 `860×620`，最小 `680×500`）；打开设置自动隐藏主浮窗（Raycast 交互），重复按 `Ctrl+,` 或托盘点击直接聚焦并切换标签页（绝不双开），主题/缩放/字号/材质跨窗口实时联动，关闭即彻底销毁释放全部显存与内存。
  - **多屏安全的尺寸与位置记忆**：在 `config.toml` 新增 `SettingsWindowBounds`（`x`、`y`、`width`、`height`、`maximized`），通过防抖监听与关窗最终捕获持久化（`sling-win::window_ctrl::settings_placement`），下次打开自动恢复上次大小、位置与最大化状态，外接显示器拔出或分辨率缩小时自动纠偏居中，永不掉出屏幕外。
  - **Linear × Raycast 7 分区左侧导航工作台**：将设置重组为 7 个高清晰专题页（`常规与热键`、`外观与材质` 含实时预览卡片、`目录与索引`、`软件分类与排序`、`扩展与检索`、`AI 与隐私`、`关于与更新`），按需嵌入 50 个界面图标并在 `680×500` 最小尺寸与 `22px` 最大字号下零裁切。
  - **软件分类拖拽排序、上下微调与原地编辑**：为分类管理提供独立一级页面，实时显示每个分组的应用数，支持 GPUI 原生拖拽手柄排序（`GripVertical`）、一键 `↑`/`↓` 顺序调整以及原地重命名与修改 AI 分类提示词（`SlingEngine::reorder_category` / `update_category`），保持稳定 `CategoryDef.id` 与已有软件手动归类零丢失，并即时同步至 `Ctrl+G` 侧栏、全屏启动台顶栏与右键快捷归类。
  - **无阻塞异步 FIFO 密钥队列**：将 `sling-ui` 中的 `AiSecretQueue` 从 `Condvar` 线程阻塞升级为纯异步协作 `Future` FIFO 队列，彻底消除线程池占满与单线程测试执行器死锁风险。

## [0.3.1] - 2026-12-22

### 新增
- **全屏沉浸启动台（macOS Launchpad 风格）与可配置默认启动形态（M6.10）**：
  - **覆盖任务栏的边缘到边缘毛玻璃全屏**：为 `LauncherLayoutMode` 新增 `Fullscreen`（`全屏启动台`），与 `悬浮详情` / `悬浮极简` 并列；支持在 **设置 → 外观与目录** 自由设定默认启动为浮窗或全屏，且任意界面均可按 **`F11`** 或顶栏展开/收起按钮实时切换。
  - **高定毛玻璃画廊与全屏 Spotlight 扩展**：新建 `sling-ui::launchpad_view`（`mod`/`header`/`card`），包含顶栏对称来源胶囊与工具簇、居中悬浮搜索胶囊、水平毛玻璃分类分组条（置顶 / 全部 / 自定义分组 / 待整理）、自适应 `164×118` 高清方圆图标光环卡片（图标 + 名称 + AI 一句话功能简介）、完整二维方向键导航（`↑↓←→`）、点击空白处即刻隐藏、`Ctrl+I` 可选悬浮检视侧栏，以及居中毛玻璃 Spotlight 面板确保计算器、网页搜索、扩展 Provider 与 Everything 文件检索在全屏下零损可用。
  - **后台显存自动释放与多屏高 DPI 精准贴边**：在 `sling-win::window_ctrl::placement` 实现覆盖任务栏的 `rcMonitor` 全屏贴边定位（自动切换 `DWMWCP_DONOTROUND` 去圆角、精确扣除客户区边框偏差、跨 DPI 二次校验，以及原生资源管理器/卸载弹窗置顶避让），并在隐藏窗口后自动缩回浮窗尺寸释放 2K/4K 全屏 Swapchain 显存。

## [0.3.0] - 2026-12-22

### 新增与变更
- **AI 网关工作台、可自定义软件分类组与侧栏分类网格（M6.9）**：
  - **网关预设、`/models` 探测与推理强度控制**：设置页 AI 区新增一键预设（`Magpie`/`Ollama`/`LM Studio`/`DeepSeek`/`OpenAI`）、`GET /models` 连通性检测与模型发现（支持点击模型芯片填入）、可调推理强度（`自动/关闭/低/中/高`，遇到不支持网关自动 HTTP 400/422 无参降级重试）及默认 `60s` 批次超时。
  - **更丰富的脱敏本地线索与可选 GitHub/Bing 补查**：扩展 PE `CompanyName` 解析与跨来源增量 PE 缓存，并按需只读提取目录内 `manifest.json`/`package.json`/`appinfo.ini` 与受限 `README` 线索（剔除占位文案）；Prompt 强制按当前分类组封闭输出并返回置信度，对低置信度未知软件支持用户手动选择开启 L3 联网补查（`GitHub` / `Bing` RSS 及其先后顺序）。
  - **动态自定义分类组与全新 `Ctrl+G` 分类页**：内置 12 个正交双语默认分类组并支持自由增删与恢复默认，支持「补全未分类」与「按分组重排」（手动分类永远锁定）；`Ctrl+G` 升级为左侧分类导航栏 + 含功能副标题的信息卡片 +「待整理」闭环，右键菜单新增一键「快速归类」胶囊，`Ctrl+E` 支持胶囊快选、输入即新建分组与一键恢复 AI 分类。
- **许可证**：将 Sling 切换为唯一的 [MIT + NO CLAUDE License（MITNC-1.0）](./LICENSE)（`LicenseRef-MITNC-1.0`），移除原有 `MIT OR Apache-2.0` 双协议并同步更新根目录许可证文件、Cargo 工作区清单、`deny.toml`、Scoop/WinGet 打包清单、发布流水线、关于页与项目文档。

## [0.2.2] - 2026-12-12

### 性能优化
- **重启电脑后 `< 1s` 首次快捷键唤起与机械盘友好后台常驻**：
  - **消除首次唤起硬缺页与机械盘唤醒风暴**：从 `IdleMemoryCompactor` 移除强制清空工作集的 `SetProcessWorkingSetSize(-1, -1)`（`trim_process_working_set`），保留热代码页与 GPUI 堆页常驻物理内存，空闲维护仅收缩 SQLite 缓存与截断 WAL，根除重启或闲置后首次按 `Alt+Space` 触发数千次硬缺页的问题。
  - **增量 PE 扫描缓存（`pe_cache` / SQLite `user_version = 3`）与后台低 I/O 优先级**：在 `sling-portable` 新增纯 Rust `PeScanCache`，直接复用 `FindNextFileW` 目录枚举元数据 `(file_size, mtime_ms)` 跳过未变更便携 `.exe` 的文件打开、`.rsrc` 读取与杀软重复扫描（严格区分瞬时文件锁 I/O 错误绝不污染负缓存，自动清理已删应用/已移除目录/改盘符 U 盘旧记录并保留离线 U 盘缓存）；新增 `!Send` RAII `BackgroundIoGuard`（`THREAD_MODE_BACKGROUND_BEGIN`）将自动扫描与图标预热降为 Windows `Very Low` 磁盘 I/O 优先级（且严格在获取 `store.lock()` 前退出避免锁优先级反转）；并将已有缓存时的 `--background` 开机自启首轮重扫宽限期由 `150 ms` 延后至 `15 s` 以躲避 Windows 登录磁盘风暴（`DirectoryWatcher` 变更与手动重扫仍即时响应）。
  - **SQLite WAL 封顶与自动截断**：设置 `PRAGMA journal_size_limit = 524288`（512 KiB），将 `wal_checkpoint(PASSIVE)` 升级为带 `100 ms` 忙等待上限的 `PRAGMA wal_checkpoint(TRUNCATE)`，覆盖每次扫描提交、空闲维护及全部后台异步退出路径（`Ctrl+Q`、按需退出、托盘退出、自更新退出），防止数 MB 过期 WAL 拖慢冷启。
  - **热键前置注册、Win11 DWM 材质缓存与 Top-32 图标内存预载**：在 `gpui_kit::application()` 与 SQLite 启动前先轻量读取 `config.toml` 并启动 `WinShellHost`（`init_early_shell_host` + `coalesce_pre_ready_commands`），开机抢按 `Alt+Space` 零丢键且瞬时错误绝不覆盖原配置；为 Win11 原生 DWM 材质增加状态缓存消除重复唤起冗余 IPC（显式切换与系统主题变更 `observe_window_appearance` 强制刷新）；后台预载前 32 个置顶/常用应用的 `64×64` PNG 字节进内存（`Arc<Image>`，典型 ~100 KiB），首次展开列表实现零磁盘寻道 — 全工作区通过 **188 项自动化测试**（**0 模块化告警**）。

## [0.2.1] - 2026-12-09

### 安全修复
- **修复内嵌 SQLite 与 `serde_json` 的 RustSec 安全通告**：将 `rusqlite` 升级至 `0.41.1`（`libsqlite3-sys` `0.38.2 → 0.39.1`，内嵌 SQLite `3.54.1`，修复 `RUSTSEC-2026-0459` / `CVE-2026-119375`）、`serde_json` 升级至 `1.0.157`（修复 `RUSTSEC-2026-0649`、`RUSTSEC-2026-0650` 与 `RUSTSEC-2026-0659`），并将 `serde`/`serde_core`/`serde_derive` 刷新至 `1.0.230`（消除 yanked 警告）；工作区最低 Rust 版本（MSRV）同步调整为 `1.89+`。

## [0.2.0] - 2026-12-09

### 新增
- **网页快捷搜索、网址直达与可执行 Provider 卡片（M6.1）**：为 `ProviderResult` 新增 `ProviderAction::{Copy, OpenUrl, OpenPath}`；内置热更新 `WebSearchProvider`（默认支持 `g` / `bd` / `bi` / `gh` / `b` / `zh` / `cr` 前缀及带严格协议与主机校验的 `http(s)://` 网址直达）；实现 Provider 卡片与下方应用列表统一键盘导航（`↑`/`↓`、`Enter`、`Ctrl+Shift+C`）。
- **零 DLL 纯 Win32 Everything 极速文件搜索（M6.3）**：零第三方 DLL 实现原生 `WM_COPYDATA` Everything IPC（`QUERY2W` 优先并带独立令牌 `QUERYW` 回退，同时兼容 Everything 1.4 与 1.5a），经由 45 ms 防抖后台线程响应 `<前缀> <关键词>`（默认 `f `），支持 `↑`/`↓` 选择、`Enter` 打开、`Ctrl+O` 在资源管理器定位与 `Ctrl+Shift+C` 复制路径。
- **扩展与搜索设置页 & 去重合并透明审计（M6.4）**：设置弹窗新增 `SettingsTab::Extensions` 扩展与搜索页（管理 Everything 开关/前缀及冲突提示，增删改/启停/重置网页快捷搜索），并在 **设置 → 来源与索引 → 去重策略** 下实时展示 `IndexSnapshot.dedup_merges` 合并审计明细。
- **无侵入版本更新提示（M6.5）**：在 **设置 → 关于** 中支持手动检查与 7 天低频自动检查 GitHub Releases（可一键开关，无后台常驻更新服务），复用零依赖原生 WinHTTP `GET`、纯 Rust SemVer 2.0.0 严格比较与仓库 Releases 路径白名单（防 `%2e%2e` 穿越与恶意跳转），支持按标准/便携模式提示对应压缩包一键跳转下载及单版本忽略。
- **一键原子发版版本同步脚本（方案 A）**：新增 [`scripts/prepare-release.ps1`](./scripts/prepare-release.ps1)，严格校验 SemVer 2.0.0 与合法日期，一键同步更新 `Cargo.toml`、`Cargo.lock`（离线刷新）、Scoop（`packaging/scoop/sling.json`，保留 `autoupdate` 的 `v$version` 模板）、全部 4 个 WinGet 清单（`packaging/winget/*.yaml`）及中英双语 `CHANGELOG.md` / `CHANGELOG.zh-CN.md` 的 `[Unreleased]` 归档，内置双语 Release Notes 预览、版本一致测试校验与可选 `-Commit` 原子提交打标签。
- **便携模式自动下载与安全退出安装自更新（M6.6 / 方案 B2）**：零后台常驻更新服务、零新增外部 Lockfile 依赖实现应用内安全自更新——5A 便携模式检测到新版本后自动静默下载并校验暂存，通过主窗口底栏轻提示胶囊与「设置 → 关于」触发「退出并安装」（标准可写模式支持一键手动下载暂存；Scoop / WinGet 托管安装自动切换为安全复制升级命令，绝不覆盖包管理器二进制）；全链路集成 WinHTTP 手动重定向白名单（仅放行 GitHub Releases 与官方 CDN，原生继承系统代理并在传输层失败时自动回退校验过的 `HTTPS_PROXY`/`HTTP_PROXY`）、Windows CNG（`bcrypt.dll`）对照 `SHA256SUMS.txt` 的 SHA-256 强校验、纯 Rust 有界内存 ZIP 解压（`miniz_oxide` + `crc32fast` + 宿主架构 PE 校验）、防重入/防 PID 复用/防重解析点与系统目录越界/支持回滚的 `--apply-update` 自替换流程（含 `--post-update` 互斥锁重试与启动后残留自动清理）。

### 变更与性能优化
- **Release 单文件体积瘦身 58.7%（M6.7）**：启用全程序 `lto = "fat"`、`codegen-units = 1`、`panic = "abort"`、`strip = "symbols"` 与 `opt-level = "z"`，同时为 `sling-search` 与 `sling-portable` 保持 `opt-level = 3`，零 UPX / 零 Nightly 依赖下将静态 `sling.exe` 从 `32.58 MiB`（`34.16 MB`）无损压降至 **`13.45 MiB`**（`14.11 MB`）。
- **窗口优先并行冷启动与多源并行发现（M6.7）**：将 `SlingEngine::bootstrap` 与系统区域探测并行重叠到 GPUI / DirectWrite 初始化线程中；将 `WinShellHost` 托盘图标注册（`Shell_NotifyIconW`）改为消息循环异步入队；延后 `DirectoryWatcher`（`WatcherState` 原子移交）与更新残留清理至首帧展示之后；引入缓存启动重扫宽限窗口（前台 `900 ms` / 后台 `150 ms`）；SQLite 在 `user_version >= 2` 且 6 张核心表完整时跳过冗余 DDL；`IconCache::warm_from_disk` 改为无锁单次 `read_dir` 扫描；并采用 `std::thread::scope` 并行执行 `WindowsPlatform::discover` 与 `SlingEngine::refresh_with_volumes`——缓存冷启动 P50 从 `270 ms`（墙钟 ~`299 ms`）降至 **`219 ms`** 内部耗时（墙钟 **`252.8 ms`**）。
- **虚拟列表、按需 `64×64` 图标与空闲内存回收（M6.7）**：主搜索列表全面切换为 `gpui-kit` `v_virtual_list`（将计算器与扩展 Provider 卡片统一折叠进虚拟滚动区），图标提取与缓存调整为 `64×64`（`v64|` 前缀并自动清理遗留 `v96|` 缓存），启动期图标预热限顶 Top-32 并为搜索列表与分类网格（`Ctrl+G`）补齐独立 STA 线程按需懒加载及并发去重，`UiItem` 迁移至零拷贝 `SharedString`，压缩 `SearchDocument` 与 SQLite 内存（`cache_size = -1000`、`shrink_memory()`、`wal_checkpoint(PASSIVE)`），打通全路径对称的 `prepare_for_hide` 瞬态清理与可即时取消的 `IdleMemoryCompactor`——活动窗口私有工作集由 `48.33 MB` 降至 **`33.98 MB`**（提交内存 `59.24 → 42.47 MB`），后台托盘常驻私有工作集降至 **`1.24 MB`**（`0%` CPU、`0` 句柄漂移），托盘唤起延迟保持 **`15.9 ms` P50**。
- **移除双击修饰键唤醒功能**：移除多余的 Raw Input 双击修饰键唤醒（`sling-core::double_tap`、`sling-win::shell_host::raw_input`、`Win32_UI_Input`）以精简 `WinShellHost`，同时对旧版 `config.toml` 中的 `double_tap_modifier` 保持向后兼容反序列化；全工作区通过 **180 项自动化测试**（含 25 项无头 GPUI 交互集成测试，**0 模块化告警**）。

### 修复
- **根治便携目录监听器自触发死循环与运行噪声误扫**：在 `DirectoryWatcher` 与 `PortableDiscoverer` 双向排除 Sling 自身数据目录（`StoragePaths::root_dir`，经由共享词法路径规范化与规范路径投影全面兼容目录联接/`subst`/8.3 短路径/UNC）；将 `DirectoryWatcher`（拆分 `watcher/{mod,filter}.rs`）升级为 Windows `ReadDirectoryChangesExW`（`with_windows_extended_information(true)`）、`1200 ms` 尾沿防抖、即时非阻塞 `Drop` 与启动目标级事件过滤（彻底屏蔽 `sling.db-wal`、运行日志、`settings.json`、原子保存/日志轮转重命名及深层浏览器扩展 `manifest.json`，同时完整保留应用安装/卸载/移入回收站/重命名、根目录被删与缓冲区溢出 `Flag::Rescan` 响应），并在设置页重新启用便携根目录时补齐监听注册。
- **消除搜索框双回车重复启动**：移除 `SlingLauncher` 中与 `ConfirmItem` 重复的 `InputEvent::PressEnter` 监听，确保回车仅触发一次启动或执行动作。
- **空动作列表与视图切换守卫**：在网页搜索、文件搜索或计算器结果无可用动作时阻止 `Ctrl+K` 与页脚按钮进入不可见状态，并将 Everything 文件搜索激活作用域严格限定于 `ViewMode::SearchList`。

## [0.1.0] - 2026-12-08

### 新增
- **6 Crate 纯核心 + Win32 隔离架构**：搭建 `sling-core`、`sling-portable`、`sling-search`、`sling-win`、`sling-engine`、`sling-ui` 与 `apps/sling` 单向依赖工作区，强制零 `unsafe` 外泄、`undocumented_unsafe_blocks = "deny"` 与 **0 模块化超行告警**（所有生产文件 `<= 450` 行）。
- **便携软件 PE 头启发式与多来源发现引擎**：纯 Rust 只读 PE 头评分器（`x64`/`ARM64`/`x86` COFF 多架构过滤与同级收敛、图标/版本信息/目录层级启发式），兼容 `appinfo.ini` / Scoop `manifest.json` / `.sling.toml`、USB 卷序列号盘符自动重绑定，并覆盖开始菜单 `.lnk`、UWP/MSIX、Scoop（`apps/` 与 `shims/`）及注册表 `App Paths`。
- **跨来源规范去重与无损用户资产迁移**：策略驱动三级去重管线（默认 `便携优先` / `安装优先` / `仅同路径`，设置页实时切换），统一物理路径（Scoop 目录联接、`.shim` 目标、Squirrel `Update.exe --processStart` 最新 `app-*` 目标）与跨来源逻辑重复项；精准保护 PWA、浏览器多配置、脚本包装器、带参 shim、多通道（`Insiders`/`Canary`/`Beta`/`Dev`）及多版本并存（如 `Python 3.11` 与 `3.12`）；双向融合中英文别名并支持中文别名拼音检索，原子无损迁移置顶、常用热度、查询记忆、自定义覆盖与 LLM 富化且不传递 `hidden` 标记。
- **内存模糊检索、中文拼音与隐私优先 AI 功能搜索**：无锁不可变 `Arc<IndexSnapshot>` 只读检索（`nucleo-matcher` + 全拼/首字母/多音字 + Frecency + 查询记忆 + 即时计算器 + 内置系统命令），内置离线软件功能词典，支持可选 OpenAI 兼容 HTTP 富化（本地 Ollama / LM Studio 或云端），提供仅限本机回环隐私锁、路径/个人敏感信息脱敏与 Windows DPAPI 密钥加密。
- **双形态布局、便携分类网格与安全卸载**：支持 **详情模式**（`最近常用 · RECENT` 置顶排序 + 可滚动右侧详情栏）、**Raycast 风格简洁单栏**（屏幕中上锚定且严格向下展开）、`Ctrl+G` 便携分类网格抽屉（支持拖放收录）、跟随指针右键菜单，以及按来源区分的安全卸载 / 回收站保护（`FOF_ALLOWUNDO` 严格限定于便携根目录顶层子文件夹）。
- **Win10/Win11 原生毛玻璃、悬浮交互与单一焦点权威**：纯 `gpui-fast` GPU 渲染与内嵌 `PerMonitorV2`/`SegmentHeap` 清单，原生 Acrylic / Mica / MicaAlt / Blur / Solid 材质（`10%–100%` 透明度、`75%–150%` 矢量缩放、`12–22 px` 独立字号），`WS_EX_TOOLWINDOW` 悬浮不占任务栏与 `Alt+Tab`，点击即录全局热键（`WM_SUSPEND_HOTKEY` + `cx.intercept_keystrokes`），统一 `FocusDomain` 状态机与专属拖拽手柄，以及无闪烁 Win11 DWM 材质与焦点切换管线。
- **热切换中英双语、滚动诊断日志与 5A 自身便携模式**：支持 `自动 / 简体中文 / English` 零重启切换并同步系统托盘菜单；支持有界滚动日志（`logs/sling.log`，`512 KiB` + `.1` 备份）、一次性启动耗时埋点（`startup_ready` / `first_scan_done` / `icon_warmup_done`）、Panic Hook、零依赖 Windows 运行时基准测试脚本（[`scripts/bench-runtime.ps1`](./scripts/bench-runtime.ps1)）、设置页 **关于与诊断** 脱敏信息一键复制，以及 `portable` 标记文件 / `data/` 目录自动启用 5A 自身便携模式。
- **可插拔 `ResultProvider` 注册表与扩展指南**：零堆分配写时复制 `SlingEngine::register_provider` / `unregister_provider` / `provider_names` 全链路接入 UI 交互卡片，并配套中英双语 [`docs/EXTENDING.zh-CN.md`](./docs/EXTENDING.zh-CN.md) 与 [`docs/EXTENDING.md`](./docs/EXTENDING.md)。
- **开源供应链安全与自动化发版**：双协议 `MIT OR Apache-2.0`、`deny.toml` + `.github/workflows/security.yml`（针对 Windows `x64`/`ARM64` 的 `cargo-deny` + `cargo-audit`）、Windows CI（`ci.yml`）、自动化 Release 打包（`release.yml`：标准版 ZIP、自便携版 ZIP、`SHA256SUMS.txt`、Scoop `packaging/scoop/sling.json` 与 WinGet v1.10 `packaging/winget/`），初始版本通过 **138 项自动化测试**（含 15 项无头 `gpui-fast` UI 集成测试）。

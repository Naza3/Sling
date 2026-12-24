# Sling 全局架构设计方案

> English version: [ARCHITECTURE.md](./ARCHITECTURE.md)

## 1. Cargo Workspace 拓扑（严格单向依赖 DAG）

```text
                    +-------------------------------+
                    |       apps/sling (bin)        |  薄入口装配：单实例锁、托盘/热键桥接、
                    |                               |  窗口预热与生命周期管理
                    +-------+---------------+-------+
                            |               │
            +---------------v---+       +---v-------------------+
            |  crates/sling-ui  |       |   crates/sling-win    |  Win32/COM/WinRT：.lnk/UWP、
            |   (gpui-kit UI)   |       |   (Windows 集成层)     |  原生图标、热键、托盘、CWD/runas
            +--------+----------+       +-----------+-----------+
                     |                              |
            +--------v------------------------------v-----------+
            |               crates/sling-engine                 |  单一事实来源与异步编排层：
            |   SQLite(WAL)、Arc<IndexSnapshot>、异步图标管线、   |  多源并发扫描、notify 热监听、
            |   ResultProvider 注册表、Frecency 持久化           |  增量快照推送至 UI
            +--------+------------------------------+-----------+
                     |                              |
      +--------------v----------+       +-----------v-----------+
      |  crates/sling-search    |       | crates/sling-portable |  纯 Rust 无 OS 依赖：PE 头解析、
      |  nucleo + 拼音 +        |       | 便携包启发式评分引擎   |  黑名单裁剪、appinfo.ini /
      |  Frecency + 计算器      |       | 卷标与相对路径重定位   |  .sling.toml 元数据解析
      +--------------+----------+       +-----------+-----------+
                     |                              |
                     +--------------+---------------+
                                    v
                    +-------------------------------+
                    |       crates/sling-core       |  纯领域模型、AppId、Trait 契约、
                    |      (零重依赖，秒级编译)       |  配置 Schema、StoragePaths (标准/便携)
                    +-------------------------------+
```

### 各 Crate 职责边界
- **`sling-core`**：领域核心类型（`AppId`、`AppEntry`、`UserOverride`、`SourceKind`、`Category`、`LaunchSpec`、`IconKey`、`SlingConfig`）、平台抽象 Trait（`AppDiscoverer`、`IconExtractor`、`AppExecutor`）、`ResultProvider` 扩展 Trait，以及 `StoragePaths::detect()`（5A 自身便携模式）。
- **`sling-portable`**：纯 Rust 便携包智能识别引擎。零拷贝解析 PE 文件头（`pelite` 或轻量解析器）、带黑名单剪枝的目录遍历器、可解释评分 `ScoreBreakdown`、PortableApps `appinfo.ini` / Scoop `manifest.json` / `.sling.toml` 解析器，以及相对路径与磁盘卷标绑定。
- **`sling-search`**：纯 Rust 内存检索与排序引擎。预计算条目拼音/首字母、`nucleo-matcher` 模糊匹配与高亮区间、Frecency 时间衰减 + `(query -> app_id)` 记忆加权、范围/前缀过滤与即时计算器。
- **`sling-win`**：严格隔离的 Windows 10/11 集成层（`windows-rs`）。负责开始菜单 `.lnk`（`IShellLinkW`）、注册表 `App Paths`、UWP/MSIX（`shell:AppsFolder`）、原生图标提取（`.lnk` → PE 最大图标 → `IShellItemImageFactory`）、强制绑定 `CWD` 与 `runas` 提权的进程启动、全局热键（`RegisterHotKey` + 可选双击 `Ctrl`）、鼠标所在屏窗口居中定位、失焦隐藏、系统托盘及命名 Mutex 单实例保护。
- **`sling-engine`**：异步调度核心与单一事实来源。
  - **无锁读路径（UI 侧）**：将“发现数据 + 用户覆盖 + 预构建搜索索引”合并为不可变 `Arc<IndexSnapshot>` 原子发布，UI 线程绝不触碰 SQLite 与文件系统。
  - **后台写路径**：SQLite WAL 持久化、防抖 `notify`（`ReadDirectoryChangesW`，300ms 合并）增量重扫、有界工作池异步图标提取与落盘缓存。
- **`sling-ui`**：`gpui-kit` 纯表现与交互层。实现三形态状态机（`SearchList` ⇄ `CategoryGrid` ⇄ `Fullscreen` 全屏启动台）、Obsidian 暗色 / Linear 浅色双主题、统一虚拟滚动列表（`v_virtual_list`）、可折叠右侧检视面板、`Ctrl+K` 悬浮操作菜单、独立按需原生可调大小设置窗口（`SlingSettingsWindow` 7 分区左侧栏工作台）与拖拽收录。界面图标采用 `gpui_kit::assets::icon_assets!` 按需嵌入（50 个），UI 线程仅查纯内存图标缓存（磁盘 `64×64` PNG 预热与提取全在后台完成）。
- **`apps/sling`**：薄入口二进制，串联 `StoragePaths`、单实例唤出、`sling-engine`、`sling-win` 热键/托盘消息循环、零轮询事件驱动 `AsyncSignalQueue`/`AsyncFlag` 调度与预热隐藏的 `sling-ui` 窗口。

---

## 2. 核心数据流与并发模型

```text
[启动 < 40ms]
  StoragePaths::detect() -> 秒读 SQLite 缓存 -> 构建 SearchIndex -> 发布 Arc<IndexSnapshot>
  -> 预热隐藏 GPUI 窗口（随时响应 Alt+Space）
  -> 后台启动静默全量校验扫描 + notify 文件监听

[击键检索 < 2ms]
  InputState::Change -> 在 Arc<IndexSnapshot> 上执行纯内存 sling-search 检索
  -> 零磁盘 / 零 DB I/O -> GPUI GPU 重绘

[图标管线（滚动零掉帧）]
  UI 请求 IconKey -> 命中内存 LRU 直接渲染
  -> 命中磁盘缓存 (data/cache/icons/<hash>.webp) 异步解码后刷新
  -> 未命中 -> 投递有界 IconWorker -> sling-win 提取 -> 写缓存 -> 广播 IconReady
```

---

## 3. 便携包 PE 头启发式评分引擎（`sling-portable`）

每个候选 `.exe` 都会产出透明可解释的 `ScoreBreakdown`（并在右侧 Inspector 展示，便于用户和 AI 持续调优）：
1. **硬过滤剔除**：
   - 路径命中忽略目录：`node_modules`、`locales`、`jre`、`resources`、`__pycache__`、`cache`、`temp`、`redist`、`drivers`。
   - 文件名命中黑名单：`unins*`、`*setup*`、`*update*`、`*updater*`、`*helper*`、`crashpad*`、`vc_redist*`、`elevate*`、`bugreport*`。
2. **元数据直通（`+100`）**：在 `AppInfo/appinfo.ini`、Scoop `manifest.json` 或 `.sling.toml` 中显式声明的入口直接高权收录。
3. **PE 头信号（仅读取文件头几 KB，绝不执行）**：
   - `IMAGE_SUBSYSTEM_WINDOWS_GUI`：**`+40`**（`CUI` 控制台程序默认 `-30`，除非位于 CLI/Scoop 目录或手动声明）。
   - 内嵌高分辨率图标资源（`>= 32px`）：**`+25`**（无图标资源 `-20`）。
   - 具备有效 `VS_VERSION_INFO`（自动取 `ProductName` / `FileDescription` 作为优雅显示名）：**`+10`**。
4. **目录结构信号**：
   - 文件名与父目录名高度相似（如 `PotPlayer/PotPlayerMini64.exe`）：**`+20`**。
   - 目录深度奖励/衰减：第 0/1 层 **`+15`**，每深一层 **`-10`**。
5. **入选策略**：总分 `>= 50` 候选入选；同一应用目录下保留最高分主程序，同时保留得分 `>= 75` 的同级 GUI 工具（兼容 Sysinternals 等多工具套装）。

---

## 4. 存储布局与 SQLite 表结构（5A 自身便携）

### 路径决策（`StoragePaths`）
- **自身便携模式**：当 `<exe_dir>/portable` 标记文件或 `<exe_dir>/data/` 目录存在时自动启用 → 数据根目录为 `<exe_dir>/data/`。
- **标准模式**：默认使用 `%LOCALAPPDATA%\Sling\`。
- 目录内容：
  - `config.toml` — 人类可读配置（热键、主题、便携根目录、黑名单规则）
  - `sling.db` — SQLite WAL 数据库
  - `cache/icons/` — 内容寻址（`hash(path + mtime)`）PNG/WebP 图标缓存

### 核心表设计（发现数据与用户覆盖彻底解耦）
- `portable_roots (root_id, label, path, volume_serial, max_depth, enabled)`
- `discovered_apps (app_id, source_kind, name, display_name, target_path, rel_path, root_id, working_dir, args, version, pe_score, icon_key, last_seen_at)`
- `user_overrides (app_id, custom_name, aliases_json, category, tags_json, custom_args, custom_cwd, pinned, hidden, sort_order)`
- `usage_stats (app_id, launch_count, last_launched_at, frecency_score)`
- `query_memory (normalized_query, app_id, hit_count, last_used_at)`

> **稳定 `AppId` 规则**：
> - 便携软件：`portable::<root_id>::<normalized_rel_path>`（配合 `volume_serial` 卷标号，U 盘换盘符后置顶/别名/热度零丢失）。
> - 开始菜单/已安装：`lnk::<canonical_path_hash>`、`apppath::<exe_name>` 或 `uninstall::<canonical_path_hash>`。
> - UWP：`uwp::<aumid>`。
> - Scoop：`scoop::<app_name>::<bin_name>`。

---

## 5. 双形态 UI 状态机（`2B`）

```text
                 Ctrl+G / 顶栏切换
  +--------------------+  <==========>  +--------------------------+
  |  模式：SearchList   |                |  模式：CategoryGrid       |
  |  - 范围筛选胶囊      |                |  - 按便携目录 / 自定义分类  |
  |  - 分组虚拟滚动列表  |                |    分组的现代图标网格      |
  |  - 即时计算与微命令  |                |  - 快速过滤与点击启动      |
  |  - 右侧详情检视面板  |                |  - 支持拖入 .exe / 目录    |
  +--------------------+                +--------------------------+
              \                                      /
               +--------- 共享浮层与独立窗口 ---------+
               |  - 悬浮操作菜单 (Ctrl+K)             |
               |  - 编辑别名 / 分类对话框             |
               |  - 独立可调大小设置窗口 (Ctrl+,)      |
               +--------------------------------------+
```

---

## 6. 关键架构决策记录（ADR）
- **ADR-01 单进程原生 GPU（`Rust + gpui-kit` `gpui-fast` 后端）**：彻底消除双进程 IPC 延迟与双倍内存开销（吸取 Wox v2.5 放弃 Flutter 迁回内嵌原生 UI 的教训）。通过 `default-features = false, features = ["gpui-fast", "component", "assets"]` 纯净启用 `gpui-fast` 后端（不重复编译 `gpui-pre`），并在宿主单一资源脚本 `apps/sling/sling.rc` 中统一嵌入 `sling.ico`、`VERSIONINFO` 与 `apps/sling/sling.manifest.xml`（`PerMonitorV2`、`SegmentHeap`、`Common-Controls 6.0`），满足 `gpui-fast` 的 `windows-manifest-provided-by-host` 契约。
- **ADR-02 不可变快照 `Arc<IndexSnapshot>`**：保证击键筛选 `< 2ms`，彻底隔离 UI 渲染线程与后台 SQLite/磁盘 I/O。
- **ADR-03 按需图标宏 `icon_assets!`**：只嵌入 50 个界面图标而非全量图标库，保持 UI 资源极简（结合 ADR-18 全程序 Release 瘦身与内存压缩后，静态内嵌 GPUI/DirectX/ICU4X/SQLite3 的单文件降至 `13.45 MiB`，活动窗口私有工作集 `33.98 MB`，后台托盘私有工作集 `1.24 MB`）。
- **ADR-04 Trait 隔离 `sling-win`**：所有 Win32/COM/WinRT `unsafe` 代码收口至单一 crate，确保纯核心 crate 保持 2 秒级编译与 100% 离线单测。
- **ADR-05 独立隐藏顶层 Win32 壳宿主（`WinShellHost`）与任务管理器图标一致化**：在独立 Win32 消息线程上通过 `WNDCLASSEXW`（携带大小应用图标）创建隐藏顶层 `WS_OVERLAPPED | WS_EX_TOOLWINDOW` 窗口（而非 `HWND_MESSAGE`，确保能接收 `HWND_BROADCAST` 单实例唤醒消息），统一承载全局热键（支持热更新）、系统托盘菜单与单实例唤醒，并通过 `LauncherCallbacks` 注入 `sling-ui` 维持单向依赖 DAG。启动期注册进程级 `SetCurrentProcessExplicitAppUserModelID("Sling.Launcher")`；主 GPUI 窗口始终先隐藏创建，再通过 `NativeWindowHandle::apply_tool_window_style` 在首次显示前清除 `WS_EX_APPWINDOW` 并启用 `WS_EX_TOOLWINDOW`（彻底隐藏任务栏图标且不污染 `Alt+Tab`，与 PowerToys Run / Flow Launcher / Listary / uTools 浮窗形态一致），同时保留透明标题栏 `"Sling"` 窗口标题及在显隐与 Win10 边框切换后自动补刷的类/实例双层图标。
- **ADR-06 可插拔 `ResultProvider` 注册表与 U 盘卷标重定位**：内置即时计算器（`CalculatorProvider`）、系统命令（`SystemCommandProvider`，`sling://cmd/*` 路由至 `sling-win::sys_commands`）及后续社区扩展通过 `SlingEngine::register_provider(Arc<dyn ResultProvider>)` 动态注册（按 `name()` 幂等替换，支持 `provider_names()` 查询与 `query_providers()` 统一调度）；便携根目录路径重定位纯算法实现于 `sling-portable::resolve_root_path`，结合 `sling-win` 的 `GetVolumeInformationW` 卷序列号快照在 U 盘换盘符时自动绑定。
- **ADR-07 多架构 PE 识别与宿主最优收敛**：`sling-portable` 解析 COFF `Machine`（`X86`/`X64`/`Arm64`），硬过滤宿主不可运行架构，并在同应用目录下按规范名称/子目录折叠多架构兄弟程序（64 位优先，保留纯 32 位独苗与 Sysinternals 等多工具套装）。
- **ADR-08 用户会话三档常驻形态（不采用 Session 0 系统服务）**：由于 Windows 服务受 Session 0 隔离限制无法直接渲染 GPUI、注册用户热键或创建托盘且破坏 5A U 盘便携性，Sling 保持零轮询单进程并提供 `系统托盘常驻 / 极简无托盘常驻 / 按需退出` 三档实时切换。
- **ADR-09 隐私优先“本地富化 + AI 封闭分类 + 可自定义分类组”架构**：AI 结果独立存表 `ai_enrichment`（合并优先级 `user_overrides > ai_enrichment > discovered_apps`，SQLite `user_version = 5` 新增 `discovered_apps.resolved_target`、`ai_enrichment.confidence` 与 `pe_cache.company_name`）。`sling-core::categories`（`mod`/`defaults`）默认内置 12 个正交双语标准分类组（支持在设置页「软件分类与排序」自由增删、排序、原地编辑与恢复默认，旧 23 类平滑归一化且手动分类永久锁定）。`sling-engine::ai`（拆分 `mod`/`probe`/`signals`/`local_cues`/`parse`/`lookup`）在零路径泄漏前提下补齐本地 PE `ProductName`/`CompanyName`/`FileDescription` 及同目录受限（防符号链接逃逸）`manifest.json`/`package.json`/`appinfo.ini`/有界 `README` 线索，并对 `target_path`、持久化 `resolved_target` 与 `working_dir` 统一执行 `excluded_roots` 隔离；提供 `GET /models` 连接探测与模型能力识别、`reasoning_effort` 推理强度控制（含 HTTP 400/422 自动降级与 `<think>` 剥离）、严格按用户当前分类组整理的封闭 Prompt + 置信度标注，以及默认关闭、仅对低置信度未知软件生效的 L3 联网补查（可选 `GitHub` / `Bing` RSS 及先后顺序）。`sling-ui::grid_view`（`mod`/`model`/`card`）将 `Ctrl+G` 升级为左侧分类导航 + 含功能副标题卡片画布 + 「待整理」闭环，并在右键菜单与 `Ctrl+E` 提供一键归类。
- **ADR-10 原生 Win10/Win11 客户区毛玻璃、主题同步字号与分来源安全移除**：无边框 GPUI 窗口使用 `gpui_kit::base::Root::new(...).bg(transparent_black())` 清除 `gpui-component` 默认实色根节点背景，并将所有半透明材质映射至 `MicaBackdrop` 使 DirectX 以 `[0.0; 4]` 透明预乘清屏而不触发 `gpui-fast-windows` 的 `accent_flags = 0` 路径。`NativeWindowHandle::apply_backdrop` 先探测 Win11 `DWMWA_SYSTEMBACKDROP_TYPE`，仅在 Win11 成功时扩展 `DwmExtendFrameIntoClientArea(-1)`；在 Windows 10（1809–22H2）及 `Blur` 模式下保持零边框边距（彻底杜绝 Win10 实色标题栏填充与幽灵关闭按钮 `×`），剥离 `WS_CAPTION | WS_THICKFRAME` 与 `WS_EX_WINDOWEDGE | WS_EX_DLGMODALFRAME` 同时精确保持客户区屏幕位置与尺寸（彻底消除 GPUI `WM_NCCALCSIZE` 遗留的左/右/下 8px 非客户区边框外溢毛玻璃层，切回 `Solid` 或 Win11 DWM 材质时无漂移还原），并直接调用 `SetWindowCompositionAttribute(WCA_ACCENT_POLICY)`（`accent_flags = 2`，且在 `ShowWindow` 后自动补刷）。独立字号（`12–22px`）与缩放比例（`75%–150%`）统一写入 `Theme::global_mut(cx).font_size`。右键菜单跟随指针坐标并自动边缘防溢出翻转（`Ctrl+K` 保持右下角停靠）；分来源卸载/移入回收站完全隔离在 `sling-win::uninstall` 中，便携软件经 `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` 严格限定删除已配置便携根目录下的单层应用子目录。
- **ADR-11 三形态启动器（悬浮详情 / 悬浮极简 / 全屏启动台）、空搜索最近常用置顶与鼠标按下热键录制**：`SlingConfig.layout_mode`（`LauncherLayoutMode`）支持 `Standard`（悬浮详情）、`Compact`（Raycast 极简悬浮单栏）与 `Fullscreen`（macOS Launchpad 风格、覆盖任务栏的全屏毛玻璃分类墙）三档默认启动形态，并可在任意视图通过 **`F11`** 或顶栏展开/收起按钮实时切换（`sling-ui::launcher::fullscreen_ops` + `sling-ui::launchpad_view/{mod,header,card}.rs`），每次重新唤起（`prepare_for_show`）均严格回归用户设定的默认启动形态。全屏态由 `sling-win::window_ctrl::placement` 关闭 Win11 圆角（`DWMWCP_DONOTROUND`）并按实时客户区边框偏差（`compute_fullscreen_outer_rect`）像素级铺满光标所在屏幕 `info.rcMonitor`（以 `HWND_TOPMOST` 稳定覆盖任务栏，同时在打开资源管理器/系统卸载弹窗时自动避让置顶）；UI 采用顶部对称来源/工具胶囊 + 居中悬浮搜索胶囊 + 居中水平毛玻璃分类条 + 自适应 `164×118` 方圆图标光环卡片（完整 `↑↓←→` 二维键盘导航）+ 居中 Spotlight 毛玻璃面板（无缝承接计算器/网页搜索/扩展 Provider/Everything 文件检索）+ 点击空白即刻隐藏；隐藏后自动调用 `shrink_hidden_to_floating` 将隐藏 HWND 缩回浮窗尺寸以释放 2K/4K 全屏 Swapchain 显存。详情模式空搜索由 `sling-search` 按显式阶梯排序（`置顶 +100_000` > `已启动/最近常用 +10_000 + frecency*10` 并按 `last_launched_at` 降序 > 未启动软件），`sling-ui` 在 `置顶常用 · PINNED` 之后展示 `最近常用 · RECENT` 分组。简洁单栏由 `NativeWindowHandle::position_and_size_on_cursor_monitor` 以完整窗口高度 `anchor_full_h` 锚定顶边 Y 坐标、同时以 `compact_bar_logical_height` 设定客户区高度（`compute_physical_outer_size` 下限放宽至 `44px`），输入搜索词或打开设置/网格时经 `resize_client_logical`（`SWP_NOMOVE`）严格向下平滑展开且搜索框零跳动，清空后自动折叠回单栏。全局热键修改在鼠标左键按下 `settings-hotkey-recorder` 时触发：通过 `WM_SUSPEND_HOTKEY` 临时挂起当前 Win32 `RegisterHotKey`，并注册 GPUI `cx.intercept_keystrokes` 前置按键拦截（配合 `sling-ui::hotkey_capture` 与支持 OEM 键的 `sling-win::hotkey`）在按下瞬间完成绑定与持久化；遇到 `Esc`、点击外部、焦点切离、窗口失焦或热键注册冲突时自动取消并恢复原全局热键。
- **ADR-12 有界滚动日志诊断、完整双语国际化、供应链合规与双渠道分发**：鉴于 Windows Release GUI 程序（`#![windows_subsystem = "windows"]`）无控制台 `stderr`，`sling-core::diagnostics` 提供纯标准库有界滚动日志写入器（`<root>/logs/sling.log`，单文件上限 `512 KiB` + 单份 `.1` 轮转备份，含文件锁降级截断与单行/16 KiB 规范化）、一次性启动里程碑打点（`startup_ready` / `first_scan_done` / `icon_warmup_done`，配套零依赖 `scripts/bench-runtime.ps1` 通过跨区域 Win32 `PROCESS_MEMORY_COUNTERS_EX2`、`GetGuiResources` 与 `WM_COMMAND` 测算冷启动/私有内存/空闲漂移/唤醒延迟）、全局 `std::panic::set_hook` 崩溃记录，以及隐私脱敏诊断报告生成函数 `format_diagnostic_summary`（剥离个人目录、用户名、软件名与密钥）。双语 UI 由 `SlingConfig.language`（`Auto`/`ZhCn`/`EnUs`）、`sling-win::detect_system_locale()`（优先 `GetUserPreferredUILanguages`，回退 `GetUserDefaultLocaleName`）、编译期强类型 `sling-ui::i18n`（含 `i18n/commands.rs` 对内置系统命令和结构化 `UninstallKind` 卸载反馈的双语格式化）、跨代码页纯 ASCII Scoop 确认提示以及 `shell_host/{mod,tray}.rs` 原子语言同步组成，支持主界面、设置弹窗与原生系统托盘菜单零重启实时热切换。设置页「关于与诊断」（`SettingsTab::About`）提供版本/后端信息、后台打开数据与日志目录（带置顶临时避让）及一键复制脱敏诊断信息。供应链安全由 `deny.toml` + `.github/workflows/security.yml`（`cargo-deny` + `cargo-audit` 覆盖 Windows `x64`/`ARM64`）持续护航；分发清单严格区分包管理器语义：`packaging/scoop/sling.json` 指向自身便携版 ZIP 并配合 `"persist": "data"`，而 `packaging/winget/*.yaml`（`InstallerType: zip` + `NestedInstallerType: portable`）指向标准版 ZIP 以确保 `winget upgrade` 升级始终保留 `%LOCALAPPDATA%\Sling` 数据。
- **ADR-13 单一焦点权威（Single Focus Authority）与无震荡 Win32 材质/焦点管线**：鉴于 `gpui-fast-windows` 的 `WM_LBUTTONDOWN` 从不调用 Win32 `SetFocus` 且 `gpui-fast` 的 `.track_focus` 会在冒泡阶段拦截全部鼠标按键劫持焦点，Sling 移除了 `sling-root` 的 `.track_focus` 焦点黑洞，并在 `sling-ui::launcher::focus_ops` 建立单一焦点状态机（`FocusDomain::{MainSearch, Settings(SettingsTab), HotkeyRecorder, MetadataEditor}`）。`modal_focus_handle` 严格仅挂于模态弹窗卡片（保障「关于」无输入页与热键录制态的 `Esc`/`Ctrl+,` 永不失灵），顶栏左侧独立拖拽区 `drag-header-handle` 使用 Windows 原生 `WindowControlArea::Drag`（保持主输入框与按钮为标准 `HTCLIENT` 客户区），弹窗/遮罩/搜索包装层统一用 `on_any_mouse_down` 拦截全鼠标按键，并通过三道自愈订阅（`cx.on_focus_lost`、`cx.on_blur(&search_input)`、`cx.observe_window_activation`）实时收敛焦点漂移。Win32 层（`sling-win::window_ctrl::{backdrop,frame,focus}`）在 Win11 22H2+ 上切换 `Acrylic`/`Mica`/`MicaAlt`/`Solid` 时零 `SetWindowLongW` / `SWP_FRAMECHANGED` / `WM_SETICON` 震荡；全部材质、尺寸、置顶与焦点同步均脱离 `&mut App` 借用并经版本号合并（`backdrop_gen`/`resize_gen`/`topmost_gen`/`focus_gen`）；`NativeWindowHandle::ensure_keyboard_focus` 与 `focus_if_visible` 在材质/尺寸变更、显窗唤起（含高权限前台 UIPI 兜底）、原生卸载弹窗取消返回及外部目录拖入后强制校验 `GetFocus() == hwnd`。
- **ADR-14 跨来源规范去重与无损用户资产迁移**：摒弃 `sling-win` 内按原始字符串路径过早丢弃候选的脆弱做法，在 `sling-engine::dedup`（`mod.rs`、`signals.rs`、`synonyms.rs`）统一实现受 `SlingConfig.deduplication_policy`（`PortableFirst` 默认 / `InstalledFirst` / `ExactPathOnly`，零 SQLite Schema 变更）驱动的三级去重管线。发现器在内存中补充 `AppEntry.{resolved_target, distinct_instance}` 信号（`start_menu.rs` 识别 Chrome/Edge PWA、浏览器多配置与脚本解释器快捷方式并保护不合并，同时解析 Squirrel `Update.exe --processStart <App.exe>` 指向最高版本号 `app-*` 真实可执行文件；`scoop.rs` 解析同目录 `.shim` 中的 `path = ...`）。管线顺序执行：(1) 精确 `AppId` 去重；(2) Tier 1 无条件物理路径等价归并（剥离 `\\?\`、经缓存 `fs::canonicalize` 穿透 Scoop `current\` 目录联接与 8.3 短路径）；(3) Tier 2 逻辑应用等价归并（`ExactPathOnly` 跳过），基于携带版本/通道修饰词（`EditionQualifiers`）的并查集，按“严格一应用一行”的中英同义词表、规范 exe stem 与规范显示名聚类，同时守卫 `Insiders`/`Canary`/`Beta`/`Dev` 通道、显式主次版本号差异（如 `Python 3.11` 与 `3.12`，含防桥接传递合并）、通用词黑名单及 `distinct_instance` 快捷方式；(4) 按策略选举唯一胜出者（`便携 > Scoop > 开始菜单 > UWP > 注册表` 或 `开始菜单 > UWP > Scoop > 便携 > 注册表`），双向融合中英文别名与缺失元数据（`sling-search` 同步预计算中文别名拼音，保障融合后按 `wx`/`weixin`/`微信`/`wechat` 均能秒中），并由单事务严格幂等的 `Store::migrate_merged_user_data` 将被合并条目的 `usage_stats`、`query_memory`、`pinned`、自定义别名/分类/工作目录及 LLM 富化无损迁移至胜出者（且刻意不传递 `hidden` 标记）。
- **ADR-15 零臃肿扩展架构：可执行动作 `ResultProvider` 与零 DLL Everything IPC**：Milestone 6 在不增加常驻负载、不引入任何第三方二进制 DLL 的前提下全面扩展 Sling 日常触发能力：(1) `ProviderResult` 引入 `ProviderAction::{Copy, OpenUrl, OpenPath}`，端到端经 `sling_core::is_safe_web_url`（严格 `http(s)://`、合法主机名、零空白与控制字符）与 `is_safe_local_file_path`（绝对路径且阻断 `sling://`/`shell:`）守卫，内置共享 `Arc<RwLock<SlingConfig>>` 的热更新 `WebSearchProvider`，并实现 Provider 卡片与应用列表行统一键盘选中导航；(2) 早期原型的可选 Raw Input 双击修饰键唤醒（`M6.2`）已于 M6.7 精简下线（移除 `sling-core::double_tap`、`sling-win::shell_host::raw_input` 与 `Win32_UI_Input`），保持 `WinShellHost` 极简并对旧 `config.toml` 保持向后兼容反序列化；(3) 极速 NTFS 文件搜索（`sling-win::everything::{mod,protocol}`）零 DLL 直连 Voidtools Everything 原生 `WM_COPYDATA` IPC（`QUERY2W` 优先并带独立令牌 `QUERYW` 回退，兼容 1.4 与 1.5a 双窗口类），通过 `ReplyWindowGuard`（持有 `Box<RefCell<ReplySlot>>` 确保销毁先于释放）、非死锁 `SMTO_ABORTIFHUNG`、UIPI `ChangeWindowMessageFilterEx` 以及 `sling-ui::launcher::file_search_{ops,view}` 内的 45 ms 防抖后台线程保证 UI 线程零阻塞；(4) `DedupMergeRecord` 在 `store.lock()` 内原子写入 `IndexSnapshot.dedup_merges`，与全新 `SettingsTab::Extensions` 扩展配置页共同提供可审计、可微调的使用体验。
- **ADR-16 零后台常驻的无侵入版本更新检查**：拒绝引入常驻更新守护进程、后台轮询定时器或额外 HTTP/SemVer 第三方依赖，Sling 仅在用户主动点击（设置 → 关于）或打开设置/关于且距上次检查满 7 天时（`UpdateConfig.last_checked_epoch_secs`，可通过 `auto_check_enabled` 一键关闭，附 12 小时离线退避与 >1 小时时钟前跳自愈）异步请求一次 `GET https://api.github.com/repos/Naza3/Sling/releases/latest`——冷启动与日常 `Alt+Space` 检索零网络请求。`sling-core::update` 提供严格 SemVer 2.0.0 解析比较（拒收前导零、防 `u64` 溢出的数值预发布比较、校验 `+build`）与规范仓库 Releases 路径白名单（仅放行 `/releases`、`/releases/latest`、`/releases/tag/<安全标签>`，阻断 `%2e%2e` 穿越、`?`/`#` 与 `/download/`）；`sling-engine::update` 解析 GitHub Releases JSON 并直接匹配 `SlingError::Platform` 首位 HTTP 状态码以防 5xx 响应体伪造；`sling-win::http::{mod,url}` 在原生 `WinHttpClient` 上扩展 `get_json`（禁重定向失败即拒、强制校验状态码查询、错误体 4 KiB 截断、2xx 2 MiB 上限与语言中立错误）；`sling-ui`（`update_ops.rs` + `about_updates.rs`）支持将进行中的被动检查无缝提升为手动检查，并仅在默认浏览器打开白名单校验通过的发布页。
- **ADR-17 零后台常驻的便携自更新与原子发版自动化（方案 A + 方案 B2）**：为在便携模式下提供与主流开源项目一致的「自动下载 + 提示退出安装」体验且不引入后台常驻更新服务或任何新 Lockfile 下载，Sling 在 ADR-16 之上抽象纯 Rust `UpdateInstaller` Trait（`sling-core::traits` + `sling-core::update_install`），由 `sling-win::updater::{mod,sha256,zip_extract,apply,cleanup}` 与 `sling-win::http::download` 承接 Win32 实现：
  - **下载与代理**：`download_bytes_with_redirect_allowlist` 强制开启 `WINHTTP_OPTION_REDIRECT_POLICY_NEVER` 并手动执行最多 3 跳白名单校验（严格限定于 `github.com/Naza3/Sling/releases/download/...` 及 GitHub 官方发布 CDN：`objects.githubusercontent.com`、`release-assets.githubusercontent.com`、`github-releases.githubusercontent.com`，同时禁用 Cookie 与自动认证）。优先继承 Windows 系统代理（`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`），仅在传输层失败时回退经合法性校验的 `HTTPS_PROXY`/`HTTP_PROXY` 环境变量并在后续跳转中复用该代理。
  - **完整性与解压**：成对下载发布压缩包与 `SHA256SUMS.txt`，通过原生 Windows CNG（`bcrypt.dll`）计算 SHA-256 并以去 BOM、防冲突解析器核验摘要；随后使用 `Cargo.lock` 既有纯 Rust 依赖 `miniz_oxide` + `crc32fast`（零新增第三方下载）从 ZIP 中央目录精确提取顶层 `sling.exe`，强制执行单盘 EOCD、中央目录严丝合缝、解压缩字节数严封 `entry.uncomp_size <= 64 MiB`、CRC-32 校验与宿主 COFF PE（`MZ`/`PE\0\0`/架构）校验后原子写入 `<root>/updates/v<ver>/`。
  - **可回滚退出安装与包管理器护栏**：5A 便携模式在开启低频自动检查时自动于后台下载校验，就绪后于主窗口底栏轻提示胶囊与「设置 → 关于」提供「退出并安装」（标准可写安装支持手动点击下载；Scoop / WinGet 含自定义 `$SCOOP` 路径绝不自覆盖，仅提供一键复制 `scoop update sling` / `winget upgrade Naza3.Sling`）。点击「退出并安装」前二次核验磁盘 PE 与 SHA-256，拉起暂存的 `sling.exe --apply-update --pid <pid> --target <exe> --sha256 <hex> --parent-created <ft>` 后退出主进程；自更新助手（`apps/sling/src/runtime.rs` + `updater/apply.rs`）先于 `SingleInstanceGuard` 运行，通过 `StoragePaths::detect_for_dir` 保持 5A 便携日志隔离，拒绝重解析点/UNC/设备路径/系统保护目录/`CurDir`/`ParentDir`/重复分隔符，在等待旧进程退出时校验父进程创建时间（`GetProcessTimes`）防 PID 复用，以显式 `backed_up` 状态与多次重试回滚保护执行原子重命名替换，二次校验替换后 SHA-256，剥离 `\\?\` 原始前缀后携带 `--post-update` 重启新版本（新进程获得 2.5 s 单实例互斥锁重试窗口，并在后台线程经由 `updater/cleanup.rs` 自动清理 `sling.exe.old` 与旧暂存目录）。
  - **原子发版版本同步脚本（`scripts/prepare-release.ps1`）**：严格校验 SemVer 2.0.0 与合法日历日期，一键原子更新 `Cargo.toml`、`Cargo.lock`（`--offline`）、`packaging/scoop/sling.json`（保留 `autoupdate` 的 `v$version`）、4 个 `packaging/winget/*.yaml` 与双语 `CHANGELOG*.md` 归档，运行版本一致测试、预览双语发布说明，并支持 `-Commit` 原子提交与创建带注释 Tag。
- **ADR-18 Release 体积瘦身、窗口优先冷启动与低内存虚拟化 UI（M6.7）**：
  - **无损 Release 瘦身（`32.58 → 13.45 MiB`，`-58.7%`）**：`[profile.release]` 启用 `lto = "fat"`、`codegen-units = 1`、`panic = "abort"`、`strip = "symbols"` 与 `opt-level = "z"`，在不依赖 UPX 或 Nightly `build-std` 的前提下对 `gpui-fast`/`gpui-component`/`image`/`sqlite3`/`windows` 执行全程序死代码消除；同时将 `[profile.release.package.sling-search]` 与 `[profile.release.package.sling-portable]` 固定为 `opt-level = 3`，保障模糊检索与 PE 头解析的极限吞吐。
  - **窗口优先并行冷启动（`270 → 219 ms` 内部 / `252.8 ms` 墙钟 P50）**：`apps/sling/src/main.rs` 与 `startup.rs` 将 `SlingEngine::bootstrap` + `detect_system_locale()` 放入并行 `sling-bootstrap` 线程，与 `gpui_kit::application()` + `gpui_kit::init(cx)` 完全重叠（将 ~20 ms 引擎初始化彻底隐藏于 Windows DirectWrite 初始化内）；在 `open_window` 前完成 `Theme::change`；将 `WinShellHost` 的 `Shell_NotifyIconW`（`WM_SET_TRAY_VISIBLE`）异步入队至 `shell_wnd_proc`；延后 `DirectoryWatcher`（单锁 `WatcherState` 原子移交）与更新残留清理至首帧之后；对缓存启动的重扫设置宽限窗口（前台 `900 ms` / 后台 `150 ms`，手动重扫即时跳过并显示进度）。`Store::open`（`store/schema.rs`）在 `user_version >= 2` 且 `sqlite_master` 全部 6 张核心表存在时跳过 DDL 与 WAL 头写（冷启/自愈 DDL 包裹在 `BEGIN IMMEDIATE; ... COMMIT;` 事务内）；`IconCache::warm_from_disk` 无锁单次 `read_dir` 校验 `is_file()`；`WindowsPlatform::discover` 与 `SlingEngine::refresh_with_volumes` 通过 `std::thread::scope` 并行拉取各来源并维持确定性合并序。剩余约 200 ms 几乎全部为 Windows DirectWrite 与 D3D11/DirectComposition 设备及交换链初始化开销。
  - **视口虚拟化、`64×64` 按需图标与空闲维护**：`sling-ui::launcher::list_view` 将计算器卡片、Provider 卡片、分组标题与应用行统一折叠进 `gpui-kit` `v_virtual_list`（`VirtualListScrollHandle`，按 `rem_px` 精确换算行高并加 `.overflow_hidden()`）。图标统一提取为 `64×64` PNG（`v64|` 前缀，解码 RGBA 与 GPU 纹理图集占用下降 55.6%，并在首轮全扫后自动清理旧 `v96|` 残留与非活跃 `.tmp`），启动期预热限顶 Top-32，搜索列表与分类网格（`Ctrl+G`）的屏外图标通过独立作用域 STA 线程按需懒加载并由 `IconCache::in_flight`（`InFlightGuard`）去重。`UiItem` 迁至零拷贝 `SharedString`，`SearchDocument` 调用 `shrink_to_fit()`，SQLite 配置 `cache_size = -1000` + `temp_store = MEMORY` + `PRAGMA shrink_memory`，`SlingLauncher::prepare_for_hide` 在全部隐藏路径对称释放弹窗/浮层/文件搜索态并刷盘脏配置（后续经 ADR-19 移除强制清空进程工作集，避免重启或闲置后首次唤起遭遇硬缺页）。
- **ADR-19 重启后 `< 1s` 首次唤醒与机械硬盘友好后台常驻（M6.8）**：
  - **废除强制清空工作集**：实机 5400 转机械硬盘重启观测表明，`SetProcessWorkingSetSize(-1, -1)` 并未减少 `38.5 MB` 私有提交内存，却把工作集硬压至 `1.49 MB`，导致重启或闲置后首次按 `Alt+Space` 遭遇数千次硬缺页与机械盘起转停顿。`IdleMemoryCompactor` 现仅执行无缺页副作用的空闲维护（`SlingEngine::shrink_memory`：WAL 截断 + SQLite 页缓存释放 + 哈希表收缩），由 Windows 内存管理器按全局压力自行调度冷页。
  - **增量 PE 扫描缓存（`pe_cache` / SQLite `user_version = 3`）与后台低 I/O 优先级**：`sling-portable::pe_cache::PeScanCache`（配合拆分的 `scanner/{mod,helpers}.rs`）以规范化路径与 `FindNextFileW` 目录枚举直接提供的 `(file_size, mtime_ms)` 缓存 `Option<PeMetadata>`，跳过未变更二进制的文件打开、`2 MiB` `.rsrc` 读取与杀软重复扫描；`inspect_pe_file_io` 将瞬时文件锁/I/O 错误（`Err`）与真实非 PE（`Ok(None)`）严格隔离以防污染负缓存；`prune_orphaned` 自动清理已删应用、已移除根目录与改盘符 U 盘旧路径同时保留离线/禁用根目录缓存，满容量（`4_096`）时淘汰未见项。`sling-win::BackgroundIoGuard`（`!Send` RAII 封装 `THREAD_MODE_BACKGROUND_BEGIN`/`END`）与 `BackgroundWindowsPlatform` 将自动发现（经 `refresh.rs::refresh_with_volumes_in_scope` 严格在获取 `store.lock()` 前退出避免锁优先级反转）与图标预热/预载降至 Windows `Very Low` 磁盘 I/O 优先级；已有缓存的 `--background` 开机自启重扫宽限期延长至 `15 s`（`CACHED_RESCAN_GRACE_BG`）避开系统登录磁盘风暴。
  - **WAL 自动截断、热键前置注册与 Top-32 零寻道内存图标**：`store/schema.rs` 配置 `PRAGMA journal_size_limit = 524288`，`Store::checkpoint_truncate` 采用 `100 ms` 限时 `PRAGMA wal_checkpoint(TRUNCATE)` 覆盖扫描提交、空闲维护及全部后台线程异步退出路径（`SlingLauncher::quit_cleanly`、`shell_loop.rs`、`update_install_ops.rs`）。`startup::init_early_shell_host` 在读完 `config.toml` 后先于 GPUI/DirectWrite/SQLite 启动 `WinShellHost`（瞬时读错记录告警并由 `bootstrap` 重试绝不覆写配置），`shell_loop::coalesce_pre_ready_commands` 合并就绪前按键（遇 `Quit` 短路防闪窗）并在 `apply_tool_window_style` 完成后串行进入命令循环。`window_ctrl::backdrop` 仅在 `dark_ok && margins_ok && backdrop_ok` 时缓存 Win11 原生 DWM 状态以跳过重复显窗 IPC，并由 `apply_backdrop_forced` + `cx.observe_window_appearance` 保障显式切换与系统主题变更即时同步；`IconCache::bytes_mem`（上限 `64 × 64 KiB`）在启动关键路径外预载前 32 个置顶/常用 PNG 图标字节（`UiItem.icon_image: Option<Arc<Image>>`），首次展开列表实现零磁盘寻道。
- **ADR-20 独立按需可调大小设置窗口与可排序/可编辑分类工作台（M6.11）**：
  - **零常驻显存的原生独立设置窗口（`sling-ui::settings_window/*`、`sling-win::window_ctrl::{settings_placement,backdrop_state}`）**：摒弃在固定尺寸悬浮框内强塞设置弹窗的做法，改为按需创建独立原生可缩放/可拖动/可最小化的 GPUI 窗口（`WindowKind::Normal`，默认 `860×620`，最小 `680×500`），采用 Linear × Raycast 7 分区左侧栏工作台（`常规`、`外观` 含实时预览卡片、`来源`、`分类与排序`、`扩展`、`AI`、`关于`）。打开设置自动隐藏主浮窗（`hide_for_settings`），构造窗口时注入初始 `SettingsRenderSnapshot` 彻底杜绝 `cx.open_window` 首帧同步绘制重入借用 `SlingLauncher`，采用保边框材质路径（`apply_settings_backdrop` + 按 HWND 隔离的 `BackdropStateTracker`）确保 Win10/Win11 下原生 `WS_CAPTION | WS_THICKFRAME` 标题栏与拖拽缩放/Aero Snap 绝不被剥离，重复打开直接复用并聚焦同一窗口，关闭时同步清空原生句柄槽（消除连开关竞态）并经 `on_window_should_close` + `close_window` 彻底销毁窗口释放全部 Swapchain 显存与视图内存；在无托盘的 `OnDemand` 模式下，关闭设置严格按序完成 `prepare_for_show` + `mark_window_size_synced` 后再唤回主窗口（`on_reveal_launcher`），避免遗留无界面驻留进程或闪现旧查询。
  - **多屏安全的几何持久化**：`SlingConfig.settings_window`（`SettingsWindowBounds`）在拖动/缩放防抖及关窗瞬间捕获 Win32 物理屏幕坐标与 `maximized` 状态（最大化时读取 `GetWindowPlacement().rcNormalPosition` 并补回 `(rcWork - rcMonitor)` 偏移；窗口未显示或最小化 `IsIconic` 时直接跳过且不回退到逻辑坐标覆写好配置）。再次打开时经 `clamp_settings_window_rect` 在在线显示器 `rcWork` 内安全裁剪，若旧显示器已拔出则自动回退当前屏工作区居中。
  - **分类排序、原地编辑与无阻塞异步 FIFO 密钥队列**：`SlingEngine::reorder_category` 与 `update_category`（配合 `CategoryDef::validate_update`）支持拖拽手柄排序、`↑`/`↓` 微调及原地修改名称与 AI 范围提示，始终保持稳定 `CategoryDef.id`、仅改提示词时保留内置双语名称，并完整保留全部已有软件手动分类。`sling-ui::launcher::ai_secret::AiSecretQueue` 升级为基于 `Waker` 的纯异步协作 `Future` FIFO 链，零线程阻塞串行化全部 DPAPI 密钥读写，同时杜绝生产线程池饥饿与单线程确定性测试执行器死锁。
- **ADR-21 按需无边框毛玻璃欢迎向导与多源 MSI/UWP/CLI/架构发现硬化（M6.12）**：
  - **独立按需 Welcome Studio 窗口（`sling-ui::welcome_window/*`、`launcher::welcome_ops`）**：为首次启动提供独立 5 步式偏好设置窗口（`800×540` 基准并按缩放与字号比例自适应放大，内容舞台支持独立纵滚防裁切，`WindowKind::Normal`、非置顶、无边框 DWM 圆角毛玻璃 `apply_backdrop_forced` + `position_and_show_centered`），在后台静默扫描并行推进的同时实时预览并应用语言、主题、毛玻璃材质/不透明度、默认启动形态、全局热键、常驻/自启、不抢焦点的原生拖拽便携目录及去重策略。`SlingConfig.onboarding_completed` 在全新安装（`!config_file.exists()`）时默认为 `false`，读取不含该字段的旧版 `config.toml` 时自动迁移为 `true`（升级零打扰），跳过或完成后落盘为 `true` 并彻底销毁窗口（零常驻显存，具备句柄匹配关窗守卫与 Welcome/Settings 同步交接解绑），后续支持通过托盘菜单（`ShellCommand::OpenWelcome`）、设置页（常规与关于）及主启动器内置命令 `CMD_WELCOME_ID`（`sling://ui/welcome`）随时重开。同步引入 `SlingLauncher::sync_search_placeholder` 在悬浮极简模式（`Compact`）下清空搜索框占位提示词并在详情/全屏模式下自动保持双语提示词。
  - **MSI 广告快捷方式解析、严格 UWP AUMID 校验、注册表 CLI 过滤与真实宿主架构折叠**：`sling-win::start_menu` 直接经内存 COM 接口 `IShellLinkDataList::GetFlags() & SLDF_HAS_DARWINID` 与 `\Installer\{GUID}\` 图标桩识别 MSI 广告快捷方式，`sling-win::msi_shortcut` 严格以 `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)` 延迟加载系统 `msi.dll`（`MsiGetShortcutTargetW` + `MsiGetComponentPathW`），过滤 `.dll`/`.chm`/`.pdf` 等非启动目标，保留 `.lnk` 原生启动并将真实可执行文件写入 `resolved_target` 使 Tier-1 物理去重在 `ExactPathOnly` 下也能与注册表精准合一，同时为未解析桩打标 `msi-unresolved`（绝不以 `\Windows\Installer\{GUID}` 作为工作目录）并在 `dedup::compare_candidates` 中降权于真实可执行文件；`sling-win::uwp::is_uwp_aumid` 严格校验 `<PackageName>_<13位PublisherId>!<AppId>` 防止 `shell:AppsFolder` 中的 Base85 MSI Darwin 串误报 UWP；`sling-win::detect_native_machine` 通过 `System32\kernel32.dll` 的 `IsWow64Process2` 探测真实 OS 架构（支持 `ARM64EC` 与 `x64`/`ARM64`/`x86`）并注入 `SlingEngine::set_host_arch`，确保即便在 WoW64/仿真下 `PortableDiscoverer` 与 `sling-engine::refresh::should_retain_non_portable_exe` 也按真实宿主架构过滤并剔除注册表 App Paths 中的无图标/伴生 CLI 工具（保留 `pwsh.exe` 等带图标终端）；`sling-portable` 与 `sling-engine::dedup::signals` 补齐 `_x32`/`i386`/`i686`/`ia32`/`x86_32`/`64bit`/`32bit` 后缀，彻底收敛双架构兄弟程序。
- **ADR-22 剥引号快捷方式分类与零噪声 `Uninstall` 注册表兜底发现**：
  - **快捷方式参数 Token 拆词、SQLite 持久化（`user_version = 6`）与去重防反杀**：`sling-win::shortcut_classify` 遵循 Windows `CommandLineToArgvW` 引号与反斜杠规则拆解快捷方式参数，将带引号的浏览器 Web 应用 / PWA / 多配置标志（`--app`、`--app-id`、`-taskbar-tab`、`-profile`、`-P`、`-ssb`、隐私模式等）与携带 `http(s)://` 的浏览器网址快捷方式全部隔离为 `distinct_instance = true`（持久化于 `discovered_apps.distinct_instance`，SQLite `user_version = 6`），既不继承宿主浏览器的别名（`start_menu.rs`）与离线词库分类（`config_ops.rs`，重置分类后亦然），也阻断 `uninstall/registry.rs` 右键卸载回退匹配宿主浏览器/运行时卸载器（仅保留同名独立 PWA 卸载项）；`sling-engine::dedup::compare_candidates` 在同源内令无参数直启 `.exe` 始终优先于带参 `.lnk` 并移除异名 `aliases` 加分偏差，根绝副入口吞并主程序。
  - **六级零噪声 `Uninstall` 兜底（`sling-win::uninstall_discovery/{mod,filter}.rs` + `sling-engine::refresh`）**：枚举 `HKLM`/`HKCU`（64 位与 WOW6432Node）卸载注册表，以规范化 `.exe` 哈希生成稳定 `uninstall::<xxh3_64>`，依次通过系统组件/补丁/卸载命令存在性过滤、本地绝对盘符 `DisplayIcon` 解析（兼容 `"path.exe,0"` 与 `%ENV%` 并拒绝 UNC/相对路径）、先于磁盘 I/O 的纯 CPU 禁区/噪声词干短路过滤、兼容前置开关与双层引号 `cmd /c` 及本地 8.3 短路径的 `DisplayIcon != UninstallString` 卸载桩自指排除（严格限制仅对本地盘符路径调用 `canonicalize`，杜绝 UNC 卡顿与相对路径探测 CWD）、安装与临时缓存/系统目录隔离、词干与组件词过滤、`sling-engine::refresh` 复用增量 `pe_cache` 的 fail-closed `WindowsGui && has_icon_resource` 硬门禁及全来源最低 `source_rank` 兜底排序，并同步对齐 `uninstall/registry.rs`（含 `KEY_WOW64_64KEY`）的右键卸载匹配逻辑。
- **ADR-23 流式更新遥测、代理停滞诊断与一键直连重试恢复（M6.14）**：为根除代理无响应时单次 `120 s` WinHTTP 读超时静默干等的问题，Sling 在 `sling-core::update_transfer` 构建纯 Rust 无锁 `TransferProgressTracker`（原子 `begin_downloading` 与严格 Release-Acquire `snapshot`），并在 `sling-core::update_speed` 实现 3 秒滑动窗口 `SpeedMeter`；在 `sling-win::http::{proxy,download,download_io,typed_get}` 落地分层超时（解析 `5 s` / 连接 `8 s` / 发送 `10 s` / 单次接收 `20 s`）、`Content-Length` 预检与断流提前 EOF 截断检测（`ConnectionReset`）、跨校验文件与安装包复用的 `HTTPS_PROXY` 回退缓存、基于 `WinHttpGetIEProxyConfigForCurrentUser`（RAII `GlobalFree` 托管）的零依赖代理通道透明探测以及 `GetLastError()` + HTTP `407` 精准错误分类。UI 侧仅在检查/下载期间挂载 `200 ms`（最高 `5 Hz`）共享原子快照心跳（空闲与停滞静止 `0 FPS`），即便 WinHTTP 阻塞在死代理系统调用内也能于 `2 s` 将速率诚实归零并在 `6 s` 切至琥珀停滞态，提供即时协作式取消（`Arc<AtomicBool>` + 单调 `reconcile_gen`，避免跨线程强关 `WinHttpCloseHandle` 的 UAF 竞态）与一键 `UpdateProxyMode::Direct`（`WINHTTP_ACCESS_TYPE_NO_PROXY`）直连绕过；视觉采用「关于页横幅 `4 px` 极细线性条 + 速率/通道遥测」与「检查行/侧边栏关于/主窗口与全屏底栏 `12–14 px` 迷你 `ProgressCircle` 圆环」双形态协同。
- **ADR-24 运行中程序卸载与回收站删除安全守卫（M6.15）**：在 Windows NTFS 同卷上，`SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` 移入回收站本质是一次向 `$Recycle.Bin` 的重命名移动，对运行中的单文件 `.exe` 及未持非 `FILE_SHARE_DELETE` 独占句柄的便携目录会静默成功，留下内存幽灵进程并造成配置写进回收站丢失。Sling 建立双层纵深防线：（1）`sling-win::uninstall::{process_guard,process_win32,restart_manager}` 通过 `CreateToolhelp32Snapshot` + `PROCESS_QUERY_LIMITED_INFORMATION` + `QueryFullProcessImageNameW`（可穿透检测管理员权限进程，且仅对命中目标延后探测 `PROCESS_TERMINATE`）并叠加 Windows Restart Manager（`RmStartSession`/`RmGetList`，外部/资源管理器/系统关键占用进程以独立 `is_external_lock` 标记为不可强杀），按已校验包目录/规范化 `.exe` 精准作用域匹配（前置拦截便携符号链接/目录联接与目录内文件符号链接越界、保留 `Program Files` 下独立应用子目录并阻断 OS 核心与通用父目录、`distinct_instance` 独立 Web 应用/PWA 绝不误匹配宿主浏览器、`portable.rs` 额外显式阻断删除运行中的 `sling.exe` 与自身活跃 `data/` 目录），并在 `SHFileOperationW`、Scoop 终端及官方卸载器启动前执行 fail-closed TOCTOU 复检（`Portable` 与 `Scoop` 均为不可绕过的硬拦截）；（2）`sling-ui::{uninstall_modal,launcher::uninstall_ops}` 在后台线程执行 fail-closed 前置预检并在弹窗期间暂挂 `HWND_TOPMOST`（保障保存对话框与系统托盘可交互），精准展示「管理员 / 服务」「外部占用 / 受保护」「后台 / 托盘」徽章，默认引导温和 `WM_CLOSE`（「关闭应用并继续」），仅当用户级进程驻留托盘或未退出时升级展示经 PID 创建时间与路径双重校验的 `TerminateProcess`（「强制结束并继续」），同时仅为承载后台 Windows 服务的已安装应用（`SourceKind::Installed`）保留 `UninstallOptions::allow_running_installed_uninstaller`（「交给官方卸载器」）逃生口。

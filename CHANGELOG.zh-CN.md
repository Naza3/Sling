# 更新日志

> English version: [CHANGELOG.md](./CHANGELOG.md)

本文档记录 **Sling** 的所有重要变更。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本（Semantic Versioning）](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### 新增
- **网页快捷搜索、网址直达与可执行 Provider 卡片（M6.1）**：为 `ProviderResult` 新增 `ProviderAction::{Copy, OpenUrl, OpenPath}`；内置热更新 `WebSearchProvider`（默认支持 `g` / `bd` / `bi` / `gh` / `b` / `zh` / `cr` 前缀及带严格协议与主机校验的 `http(s)://` 网址直达）；实现 Provider 卡片与下方应用列表统一键盘导航（`↑`/`↓`、`Enter`、`Ctrl+Shift+C`）。
- **异步 Raw Input 双击修饰键唤醒（M6.2）**：新增可选 `DoubleTapModifier`（`关闭 / Ctrl / Alt / Shift`），基于零卡顿 Win32 异步 Raw Input（仅在开启时注册 `RIDEV_INPUTSINK`，关闭时通过 `RIDEV_REMOVE` 彻底注销，不挂 `WH_KEYBOARD_LL` 同步钩子）与纯 Rust `DoubleTapDetector` 状态机，完整防护长按重复、`Ctrl+C`、`Alt+Shift`、`AltGr`、快速 `Ctrl+Click`、UAC 吞键及休眠唤醒复位（`WM_POWERBROADCAST`）。
- **零 DLL 纯 Win32 Everything 极速文件搜索（M6.3）**：零第三方 DLL 实现原生 `WM_COPYDATA` Everything IPC（`QUERY2W` 优先并带独立令牌 `QUERYW` 回退，同时兼容 Everything 1.4 与 1.5a），经由 45 ms 防抖后台线程响应 `<前缀> <关键词>`（默认 `f `），支持 `↑`/`↓` 选择、`Enter` 打开、`Ctrl+O` 在资源管理器定位与 `Ctrl+Shift+C` 复制路径。
- **扩展与搜索设置页 & 去重合并透明审计（M6.4）**：设置弹窗新增 `SettingsTab::Extensions` 扩展与搜索页（管理 Everything 开关/前缀及冲突提示，增删改/启停/重置网页快捷搜索），并在 **设置 → 来源与索引 → 去重策略** 下实时展示 `IndexSnapshot.dedup_merges` 合并审计明细。
- **无侵入版本更新提示（M6.5）**：在 **设置 → 关于** 中支持手动检查与 7 天低频自动检查 GitHub Releases（可一键开关，无后台常驻更新服务），复用零依赖原生 WinHTTP `GET`、纯 Rust SemVer 2.0.0 严格比较与仓库 Releases 路径白名单（防 `%2e%2e` 穿越与恶意跳转），支持按标准/便携模式提示对应压缩包一键跳转下载及单版本忽略。
- **一键原子发版版本同步脚本（方案 A）**：新增 [`scripts/prepare-release.ps1`](./scripts/prepare-release.ps1)，严格校验 SemVer 2.0.0 与合法日期，一键同步更新 `Cargo.toml`、`Cargo.lock`（离线刷新）、Scoop（`packaging/scoop/sling.json`，保留 `autoupdate` 的 `v$version` 模板）、全部 4 个 WinGet 清单（`packaging/winget/*.yaml`）及中英双语 `CHANGELOG.md` / `CHANGELOG.zh-CN.md` 的 `[Unreleased]` 归档，内置双语 Release Notes 预览、版本一致测试校验与可选 `-Commit` 原子提交打标签。
- **便携模式自动下载与安全退出安装自更新（M6.6 / 方案 B2）**：零后台常驻更新服务、零新增外部 Lockfile 依赖实现应用内安全自更新——5A 便携模式检测到新版本后自动静默下载并校验暂存，通过主窗口底栏轻提示胶囊与「设置 → 关于」触发「退出并安装」（标准可写模式支持一键手动下载暂存；Scoop / WinGet 托管安装自动切换为安全复制升级命令，绝不覆盖包管理器二进制）；全链路集成 WinHTTP 手动重定向白名单（仅放行 GitHub Releases 与官方 CDN，原生继承系统代理并在传输层失败时自动回退校验过的 `HTTPS_PROXY`/`HTTP_PROXY`）、Windows CNG（`bcrypt.dll`）对照 `SHA256SUMS.txt` 的 SHA-256 强校验、纯 Rust 有界内存 ZIP 解压（`miniz_oxide` + `crc32fast` + 宿主架构 PE 校验）、防重入/防 PID 复用/防重解析点与系统目录越界/支持回滚的 `--apply-update` 自替换流程（含 `--post-update` 互斥锁重试与启动后残留自动清理）；全工作区通过 **178 项自动化测试**（含 23 项无头 GPUI 交互集成测试，**0 模块化告警**）。

### 修复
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

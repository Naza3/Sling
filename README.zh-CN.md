<p align="center">
  <img src="assets/icons/sling.png" width="96" height="96" alt="Sling 图标" />
</p>

<h1 align="center">Sling</h1>

<p align="center">
  <strong>基于 Rust + <code>gpui-kit</code>（<code>gpui-fast</code> 后端）打造的轻量、单进程、原生 GPU 渲染 Windows 应用与便携软件启动器。</strong>
</p>

<p align="center">
  <a href="./README.md">English</a> | 简体中文
</p>

<p align="center">
  <a href="./LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="协议：MIT OR Apache-2.0" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6.svg" alt="平台：Windows 10 / 11" />
  <img src="https://img.shields.io/badge/rust-1.88%2B%20(edition%202024)-orange.svg" alt="Rust 1.88+" />
</p>

---

## 为什么做 Sling？

市面上大多数 Windows 启动器把绿色/便携软件目录（`D:\Portable`、U 盘工具箱、Scoop 等）当成二等公民：要么把大量 `uninstall.exe`、`updater.exe`、`helper.exe` 噪声全部扫进列表，要么 U 盘一换盘符，所有置顶、别名和常用热度全部失效。

**Sling** 专为重度使用“已安装应用 + 便携工具箱”的 Windows 用户设计：

- **单进程原生 GPU（`Rust + gpui-fast`）**：无 Electron / WebView 内存负担，UI 线程只读不可变内存快照 `Arc<IndexSnapshot>`（2,000+ 条目击键检索 `< 2 ms`），后台零空转轮询。
- **便携软件 PE 头启发式引擎**：纯只读解析 PE 文件头（GUI/CUI 子系统、COFF 多架构 `x64`/`x86`/`ARM64` 自动收敛、图标资源、版本信息、目录名匹配与层级评分），同时兼容 `AppInfo/appinfo.ini`、Scoop `manifest.json` 与 `.sling.toml`。
- **跨来源智能去重与无损迁移**：同一软件在开始菜单、便携包、Scoop、微软商店或注册表中重复出现时自动合并为唯一条目（支持设置页切换 `便携优先 / 安装优先 / 仅同路径`），精准保护 PWA、多通道（`Insiders`/`Canary`）与多版本并存（如 `Python 3.11`/`3.12`），自动融合中英文别名与拼音检索，并无损迁移置顶与使用记录。
- **U 盘换盘符不丢数据**：基于 Windows 磁盘卷序列号（Volume Serial）+ 规范化相对路径生成稳定 `AppId`，便携盘换盘符后置顶、别名、分类与使用热度自动重绑定。
- **便携安全启动**：默认将工作目录（`CWD`）绑定至目标 `.exe` 所在目录（除非用户或 `.lnk` 显式覆盖），支持 `Ctrl+Shift+Enter` 管理员提权（`runas`）。
- **双形态布局 & 便携分类网格**：支持 **详情模式**（最近常用置顶 + 右侧检视栏）、**Raycast 风格简洁单栏**，以及 **便携分类网格抽屉（`Ctrl+G`）**（支持拖入 `.exe` 或目录一键收录）。
- **中文拼音、网页直达与免 DLL Everything 文件秒搜**：支持全拼、首字母、多音字（如 `wyy` → 网易云音乐、`suoping` → 锁定屏幕）、即时计算器（`128 * 4`）、可自定义网页搜索前缀（`g`/`gh`/`bd`/`bi`/`b`/`zh`/`cr`）与 `https://` 网址直达、零第三方 DLL 原生 Everything IPC 全盘文件检索（`f 关键词`，兼容 1.4 / 1.5a），以及隐私优先的离线词库 + 可选 OpenAI 兼容 AI 功能检索。
- **真 Win10 / Win11 原生毛玻璃与浮窗体验**：支持 Acrylic / Mica / MicaAlt / Blur / Solid 材质与 `10%–100%` 连续透明度调节、`75%–150%` 矢量缩放、`12–22 px` 独立字号、不进任务栏/不污染 `Alt+Tab` 的标准浮窗（`WS_EX_TOOLWINDOW`）、鼠标按下即录制的全局热键，以及可选异步 Raw Input 双击 `Ctrl`/`Alt`/`Shift` 快捷唤起。
- **双语界面与本地诊断**：支持 `跟随系统 / 简体中文 / English` 实时热切换（自动探测 Windows 区域设置并同步系统托盘菜单），内置有界滚动日志与崩溃捕获（`logs/sling.log`），设置页内置「关于与诊断」可一键打开数据/日志目录并复制脱敏诊断报告。
- **5A 自身便携模式**：在 `sling.exe` 同级目录新建空白 `portable` 文件或 `data/` 目录，所有配置、数据库、图标缓存与滚动日志即完全自包含；否则默认存放在 `%LOCALAPPDATA%\Sling`。

---

## 多源发现能力

| 来源 | 实现方式 | 特点 |
| --- | --- | --- |
| **便携软件根目录** | 纯 Rust PE 头与启发式评分引擎 | 自动多架构收敛（`x64`/`ARM64`/`x86`）、黑名单剪枝、U 盘卷标重定位 |
| **开始菜单** | Win32 `IShellLinkW`（`.lnk`） | 保留启动目标、参数、工作目录与自定义图标 |
| **UWP / MSIX** | `shell:AppsFolder`（`IShellItem`） | 完整支持微软商店与现代打包应用 |
| **Scoop** | `apps/` & `shims/` + `manifest.json` | 支持用户级与全局 Scoop 安装 |
| **注册表 `App Paths`** | `HKLM` / `HKCU` App Paths | 覆盖传统 Win32 注册程序 |
| **内置扩展与检索** | `ResultProvider` & Everything IPC | 即时计算器、可配置网页前缀（`g`/`gh`/`bd`…）、`http(s)://` 网址直达、免 DLL Everything 文件检索（`f `）与系统命令 |

---

## 常用快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Alt + Space` *（可自定义）* | 在鼠标所在显示器中上黄金位置呼出 / 隐藏 Sling |
| `Enter` | 启动选中应用 / 复制计算结果 |
| `Ctrl + Shift + Enter` | 以管理员身份启动选中应用（`runas`） |
| `Ctrl + K` / 鼠标右键 | 打开操作菜单（置顶、编辑、打开目录、复制路径、隐藏、卸载/移入回收站） |
| `Ctrl + G` | 切换便携分类网格抽屉 |
| `Ctrl + I` | 展开 / 收起右侧详情检视面板 |
| `Ctrl + E` | 编辑别名、分类、自定义启动参数与工作目录 |
| `Ctrl + P` | 置顶 / 取消置顶 |
| `Ctrl + ,` | 打开设置弹窗 |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | 界面缩放（`75%–150%`）/ 重置为 `100%` |
| `Esc` | 逐级返回（关闭浮层 → 清空搜索 → 隐藏窗口） |

---

## 自身便携模式（5A）

Sling 启动时自动探测存储位置：

- **自身便携模式**：在 `sling.exe` 同级目录放置空白文件 `portable` 或新建 `data/` 文件夹，所有数据自动存入 `<exe_dir>/data/`：
  - `config.toml` — 可读配置
  - `sling.db` — SQLite WAL 索引与用户覆盖表
  - `cache/icons/` — 内容寻址 PNG 图标缓存
  - `logs/sling.log` — 有界滚动运行与崩溃日志（单文件 `512 KiB` + `.1` 备份）
- **标准模式** *（默认）*：使用 `%LOCALAPPDATA%\Sling\`。

使用 `--background` 参数可无窗口静默预热到系统托盘（开启“开机自动启动”时默认使用此参数）。

### 通过 Scoop 或 WinGet 安装

每次 GitHub Release 都会自动生成填充真实版本与 SHA256 校验和的包管理器清单：

- **Scoop（自身便携版 + `persist: "data"`）**：基于 [`packaging/scoop/sling.json`](./packaging/scoop/sling.json) 生成，升级时无损保留 `data/` 目录：
  ```powershell
  scoop install https://github.com/<owner>/Sling/releases/latest/download/sling.json
  ```
- **WinGet（便携 ZIP -> `%LOCALAPPDATA%\Sling`）**：基于 [`packaging/winget/`](./packaging/winget/) 多文件 v1.10 清单生成，指向标准版压缩包以确保 `winget upgrade` 升级时不覆盖配置与 SQLite 索引。

> **SmartScreen 提示**：开源发版二进制暂未购买商业代码签名，首次运行可能弹出 Windows SmartScreen 提示。可先核对 Release 页面附带的 `SHA256SUMS.txt` 哈希值，再点击「更多信息 → 仍要运行」，或按下方步骤从源码本地编译。

---

## 隐私与安全承诺

- **零遥测**：绝不上报任何使用数据，默认零后台联网。
- **隐私优先 AI 富化**：内置离线常见软件功能词库（零联网生效）；可选 OpenAI 兼容 HTTP 富化（兼容本地 Ollama / LM Studio 与云端接口）默认启用本机回环地址强锁，仅发送脱敏四元组 `(idx, name, exe, pe_desc)`（绝不上传本地路径与别名），API 密钥通过 Windows DPAPI（`CryptProtectData`）加密落盘。
- **安全卸载与回收站护栏**：便携软件删除通过 `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` 严格限定在已配置便携根目录下的单层应用子目录，校验符号链接/联接点边界并强制弹出 Windows 原生确认对话框。
- **供应链安全与合规审计**：通过 [`deny.toml`](./deny.toml) 与 [`.github/workflows/security.yml`](./.github/workflows/security.yml) 持续运行 `cargo-deny` 与 `cargo-audit`，覆盖 Windows `x64`/`ARM64` 依赖树的 RustSec 漏洞、SPDX 开源协议白名单、通配符依赖禁令与 crates.io 源校验。

---

## 从源码构建

### 环境要求

- **操作系统**：Windows 10（1809+）或 Windows 11（`x86_64` / `aarch64`）
- **Rust 工具链**：`1.88+`（Edition 2024；已在 `1.100` 验证）
- **Windows 10/11 SDK**：需包含 `rc.exe`（嵌入图标/版本/清单资源）与 `fxc.exe`（Release 构建编译 `gpui-fast` HLSL 着色器）

### 编译与运行

```powershell
# Debug 构建并运行
cargo run --bin sling

# Release 优化单文件构建
cargo build --release --bin sling

# 后台托盘静默模式启动
.\target\release\sling.exe --background
```

### 护栏检查与自动化测试

```powershell
# 架构 DAG、unsafe 隔离、格式与 clippy (-D warnings) 检查
pwsh -File scripts/check-guardrails.ps1

# 全工作区自动化测试（纯核心 + Win32 + gpui-fast 无头 UI 集成测试）
cargo test --workspace

# 可复现 Windows 实机性能基准（冷启动耗时、私有工作集内存、句柄/GDI、空闲 CPU 与唤醒延迟）
pwsh -File scripts/bench-runtime.ps1
```

---

## 项目文档

- [全局架构设计](./docs/ARCHITECTURE.zh-CN.md)（[English](./docs/ARCHITECTURE.md)）
- [需求规格与产品定位](./docs/REQUIREMENTS.zh-CN.md)（[English](./docs/REQUIREMENTS.md)）
- [分阶段研发路线图](./docs/ROADMAP.zh-CN.md)（[English](./docs/ROADMAP.md)）
- [代码审查规范与审计日志](./docs/REVIEW.zh-CN.md)（[English](./docs/REVIEW.md)）
- [扩展指南（自定义 `ResultProvider`）](./docs/EXTENDING.zh-CN.md)（[English](./docs/EXTENDING.md)）
- [更新日志](./CHANGELOG.zh-CN.md)（[English](./CHANGELOG.md)） · [贡献指南](./CONTRIBUTING.md) · [安全政策](./SECURITY.md)

---

## 开源协议

本项目采用双协议授权，你可以任选其一使用：

- [MIT License](./LICENSE-MIT)
- [Apache License, Version 2.0](./LICENSE-APACHE)

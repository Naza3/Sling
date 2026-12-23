<div align="center">
  <img src="./assets/icons/sling.png" width="84" height="84" alt="Sling 图标" />

  <h1>Sling</h1>

  <p>
    <strong>原生 GPU 加速的 Windows 启动器——为已安装应用与便携软件工具箱而生。</strong>
  </p>

  <p>
    <a href="./README.md">English</a> · 简体中文 ·
    <a href="https://github.com/Naza3/Sling/releases/latest"><strong>下载最新版</strong></a> ·
    <a href="./CHANGELOG.zh-CN.md">更新日志</a> ·
    <a href="./docs/ARCHITECTURE.zh-CN.md">架构设计</a>
  </p>

  <p>
    <a href="https://github.com/Naza3/Sling/releases/latest"><img src="https://img.shields.io/github/v/release/Naza3/Sling?style=flat-square&label=release&color=10B981&labelColor=131722" alt="最新版本" /></a>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-5E6AD2?style=flat-square&labelColor=131722" alt="Windows 10 / 11" />
    <img src="https://img.shields.io/badge/Rust%20%2B%20GPUI-1.89%2B-38BDF8?style=flat-square&labelColor=131722" alt="Rust 1.89+ 与 GPUI" />
    <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MITNC--1.0-EF4444?style=flat-square&labelColor=131722" alt="协议：MITNC-1.0" /></a>
  </p>
</div>

<br />

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/branding/hero-zh-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/branding/hero-zh-light.svg" />
    <img src="./assets/branding/hero-zh-dark.svg" alt="Sling 悬浮毛玻璃启动器界面预览" width="100%" />
  </picture>
</p>

<br />

<div align="center">

| **`~13.5 MiB`** | **`< 2 ms`** | **`~16 ms`** | **`0 WebView`** |
| :---: | :---: | :---: | :---: |
| 单文件静态可执行程序 | 2,000+ 项拼音与模糊秒搜 | 全局热键唤醒延迟 (P50) | 纯 Rust + `gpui-fast` GPU |

</div>

<br />

## 多形态界面与独立工作台

在**悬浮详情**、无提示词干扰的**悬浮极简单栏**、覆盖任务栏的**全屏毛玻璃启动台（`F11`）**、**侧栏分类网格（`Ctrl+G`）**与按需创建的**可调大小 7 分区独立设置（`Ctrl+,`）**之间无缝切换。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/branding/modes-zh-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/branding/modes-zh-light.svg" />
    <img src="./assets/branding/modes-zh-dark.svg" alt="Sling 极简单栏、全屏启动台与独立设置预览" width="100%" />
  </picture>
</p>

<br />

## 核心特性

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>便携软件头等公民</strong><br />
      纯 Rust 只读 PE 头评分自动过滤 <code>unins*</code>、<code>helper*</code> 与无图标命令行噪声，按本机真实架构收敛 <code>x64</code>/<code>ARM64</code>/<code>x86</code>，自动绑定主程序工作目录，并基于磁盘卷标实现 U 盘换盘符零丢失。
    </td>
    <td width="50%" valign="top">
      <strong>跨来源精准去重</strong><br />
      自动合并开始菜单（含 MSI 广告快捷方式真目标还原）、便携目录、Scoop、微软商店与注册表重复项，精准保护 PWA、多通道与多版本并存，无损迁移置顶与使用热度。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>拼音检索、网页直达与 Everything</strong><br />
      支持全拼、首字母与多音字（如 <code>wyy</code>、<code>suoping</code>）、即时计算器（<code>128 * 32</code>）、可自定义网页搜索前缀（<code>g</code>/<code>gh</code>/<code>bd</code>…）与网址直达，以及免 DLL 原生 Everything 1.4/1.5a 全盘文件检索（<code>f 关键词</code>）。
    </td>
    <td width="50%" valign="top">
      <strong>原生 Win10 / Win11 毛玻璃体验</strong><br />
      真 Acrylic / Mica / MicaAlt / Blur 材质与 <code>10%–100%</code> 连续透明度、<code>75%–150%</code> 矢量缩放、首次运行 5 步无边框欢迎向导、拖拽重排软件分类、按键即录全局热键，窗口关闭即释放显存。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>离线优先 &amp; 可选本地 AI</strong><br />
      内置零联网常见软件分类词库开箱即用；可选 OpenAI 兼容 AI 分类（支持 Ollama / LM Studio / 云端接口）默认启用回环地址强锁，严格剥离本地路径，API 密钥经 Windows DPAPI 加密存储。
    </td>
    <td width="50%" valign="top">
      <strong>5A 自身便携 &amp; 安全自更新</strong><br />
      在 <code>sling.exe</code> 同级目录放置空白 <code>portable</code> 文件或 <code>data/</code> 目录即完全自包含；内置 SHA-256 校验的退出替换自更新，零后台驻留更新服务、零遥测上报。
    </td>
  </tr>
</table>

<br />

## 快速安装

- **直接下载**：前往 [**GitHub Releases**](https://github.com/Naza3/Sling/releases/latest) 获取 `sling-v*-windows-x64.zip` *（标准版 -> `%LOCALAPPDATA%\Sling`）* 或 `sling-v*-windows-x64-portable.zip` *（5A 自身便携版 -> `<exe_dir>\data\`）*。
- **Scoop** *（自身便携模式，升级自动保留 `data/`）*：
  ```powershell
  scoop install https://github.com/Naza3/Sling/releases/latest/download/sling.json
  ```
- **WinGet**：每次发版自动随附校验完毕的 v1.10 清单（[`packaging/winget/`](./packaging/winget/)），指向标准压缩包以确保升级时无损保留配置与 SQLite 索引。

> [!NOTE]
> 开源发版二进制暂未购买商业代码签名。首次运行前请核对 Release 页面附带的 `SHA256SUMS.txt` 哈希值，再于 SmartScreen 中点击「更多信息 → 仍要运行」（或按下方说明从源码本地编译）。传入 `--background` 可无窗口静默预热至系统托盘。

<br />

## 常用参考

<details>
<summary><strong>快捷键速查</strong></summary>

<br />

| 快捷键 | 功能 |
| --- | --- |
| `Alt + Space` *（可自定义）* | 在鼠标所在显示器中上黄金位置呼出 / 隐藏 Sling |
| `Enter` / `Ctrl + Shift + Enter` | 启动选中应用 / 以管理员身份启动（`runas`） |
| `F11` | 实时切换覆盖任务栏的全屏毛玻璃启动台 |
| `Ctrl + G` | 切换便携分类网格抽屉 |
| `Ctrl + K` / 鼠标右键 | 打开操作菜单（置顶、快捷归类、编辑、打开目录、复制路径、隐藏、卸载） |
| `Ctrl + I` | 展开 / 收起右侧详情检视栏 |
| `Ctrl + E` / `Ctrl + P` | 编辑别名、分类、启动参数与工作目录 / 置顶或取消置顶 |
| `Ctrl + ,` | 打开可调大小独立设置窗口 |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | 矢量缩放（`75%–150%`）/ 重置为 `100%` |
| `Esc` | 逐级返回（关闭浮层 → 清空输入 → 隐藏窗口） |

*提示：随时在搜索栏输入 `欢迎` 或 `welcome` 即可重新打开 5 步欢迎向导。*

</details>

<details>
<summary><strong>多源发现能力与 5A 自身便携目录</strong></summary>

<br />

| 来源 | 实现机制 | 核心能力 |
| --- | --- | --- |
| **便携软件根目录** | 纯 Rust PE 头评分 + 增量 `pe_cache` | 本机架构自动收敛（`x64`/`ARM64`/`x86`）、支持 `appinfo.ini` / `.sling.toml`、U 盘卷标重绑定 |
| **开始菜单** | Win32 `IShellLinkW` + 延迟加载 `msi.dll` | 自动解析 MSI 广告快捷方式真目标，同时保留原生 `.lnk` 启动与图标 |
| **UWP / MSIX** | `shell:AppsFolder`（`IShellItem`） | 严格校验 MSIX AUMID，完整收录微软商店与现代打包应用 |
| **Scoop** | `apps/` &amp; `shims/` + `manifest.json` | 兼容用户级与全局安装，自动穿透联接点去重 |
| **注册表（`App Paths` &amp; `Uninstall`）** | `HKLM` / `HKCU` App Paths + GUI 卸载表兜底 | 覆盖传统 Win32 与仅建桌面入口的图形软件，严滤无图标命令行与系统噪声 |
| **内置扩展与检索** | `ResultProvider` &amp; Everything IPC | 计算器、自定义网页前缀、网址直达、免 DLL Everything 文件搜索（`f `）与系统命令 |

存储目录（在 `sling.exe` 同级存在 `portable` 文件或 `data/` 目录时使用 `<exe_dir>/data/`；否则默认 `%LOCALAPPDATA%\Sling\`）：
`config.toml` · `sling.db` *（SQLite WAL）* · `cache/icons/` *（内容寻址 64×64 PNG）* · `logs/sling.log` *（512 KiB 滚动与崩溃日志）*。

</details>

<details>
<summary><strong>隐私、安全与供应链保障</strong></summary>

<br />

- **零遥测**：绝不上报任何使用数据，零后台联网；版本更新检查可关闭，仅手动或 7 天低频访问 GitHub Releases。
- **隐私优先 AI**：默认强锁本机回环地址，仅发送脱敏四元组 `(idx, name, exe, pe_desc)`（绝不上传本地路径与别名），API 密钥通过 Windows DPAPI（`CryptProtectData`）加密落盘。
- **回收站安全护栏**：便携删除（`FOF_ALLOWUNDO`）严格限定在已配置便携根目录下的单层应用子目录，校验符号链接/联接点边界并强制弹出 Windows 原生确认窗。
- **持续供应链审计**：通过 [`deny.toml`](./deny.toml) 与 [`.github/workflows/security.yml`](./.github/workflows/security.yml) 持续执行 `cargo-audit` + `cargo-deny`，覆盖 Windows `x64` / `ARM64` 漏洞与协议合规校验。

</details>

<details>
<summary><strong>从源码构建与验证</strong></summary>

<br />

**环境要求**：Windows 10（1809+）或 Windows 11（`x86_64` / `aarch64`）、Rust `1.89+`（Edition 2024）、Windows 10/11 SDK（含 `rc.exe` 与 `fxc.exe`）。

```powershell
# Debug 构建并运行
cargo run --bin sling

# Release 单文件静态构建（约 13.5 MiB）
cargo build --release --bin sling

# 架构 DAG、unsafe 隔离、格式与 clippy (-D warnings) 检查
pwsh -File scripts/check-guardrails.ps1

# 全工作区自动化测试（纯核心 + Win32 + gpui-fast 无头 UI 测试）
cargo test --workspace

# 可复现 Windows 实机性能基准
pwsh -File scripts/bench-runtime.ps1
```

</details>

<br />

---

<p align="center">
  <a href="./docs/ARCHITECTURE.zh-CN.md">架构设计</a> ·
  <a href="./docs/REQUIREMENTS.zh-CN.md">需求规格</a> ·
  <a href="./docs/ROADMAP.zh-CN.md">研发路线图</a> ·
  <a href="./docs/REVIEW.zh-CN.md">审查规范</a> ·
  <a href="./docs/EXTENDING.zh-CN.md">扩展指南</a> ·
  <a href="./CONTRIBUTING.md">贡献指南</a> ·
  <a href="./SECURITY.md">安全政策</a>
</p>

<p align="center">
  本项目唯一采用 <a href="./LICENSE"><strong>MIT + NO CLAUDE License（MITNC-1.0）</strong></a>（<code>LicenseRef-MITNC-1.0</code>）授权。
</p>

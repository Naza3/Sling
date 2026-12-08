# 使用自定义 `ResultProvider` 扩展 Sling

> English version: [EXTENDING.md](./EXTENDING.md)

Sling 坚持轻量克制的核心定位，同时通过 [`ResultProvider`](../crates/sling-core/src/traits.rs) 提供清晰的纯 Rust 扩展边界，方便社区在不阻塞 UI 线程、不破坏单向架构 DAG 的前提下扩展微工具（例如网页快捷搜索前缀、书签、剪贴板历史或 Everything 文件搜索）。

---

## 1. 扩展接口契约

接口定义位于 `crates/sling-core/src/traits.rs`：

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProviderAction {
    #[default]
    Copy,
    OpenUrl(String),
    OpenPath(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderResult {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub copy_text: Option<String>,
    pub action: ProviderAction,
}

pub trait ResultProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn query(&self, input: &str) -> Vec<ProviderResult>;
}
```

### 必须遵守的架构护栏
1. **核心层保持纯 Rust**：位于 `crates/sling-engine/src/providers.rs`（或 `providers/` 子模块）的 Provider 严禁引入 `gpui*`、`windows*` 或 `winreg` 依赖。
2. **击键 `< 2 ms` 延迟红线**：`ResultProvider::query(&self, input)` 会在每次击键时同步评估，内部**严禁**执行磁盘 I/O、SQLite 查询或网络请求；若需外部数据，请在后台预加载为不可变 `Arc<...>` 快照供内存只读检索。
3. **Win32 能力严格隔离**：若执行动作涉及系统 API（如打开浏览器链接、查询 Everything IPC、读取系统剪贴板），请通过自定义 URI 协议（参考 `sling://cmd/*`）下沉至 `crates/sling-win` 的 `AppExecutor` 或平台 Trait 实现。
4. **原生支持中英双语**：保持 Provider 的 `id` 稳定（如 `web::github`），并在 `crates/sling-ui/src/i18n/` 中统一提供中英文展示文案，避免底层 crate 向界面泄露单语硬编码文本。

---

## 2. 最小示例：自定义网页快捷搜索前缀 Provider

> 内置常用网页快捷搜索（`g`、`bd`、`bi`、`gh`、`b`、`zh`、`cr`）与 `http(s)://` 网址直达已由 `WebSearchProvider`（`crates/sling-engine/src/web_provider.rs`）内置支持，并可在 **设置 → 扩展与搜索** 中直接管理。

例如让输入 `wiki rust` 时即时返回可直接用默认浏览器打开的维基百科搜索卡片（`ProviderAction::OpenUrl`）：

```rust
use sling_core::{percent_encode_query, ProviderResult, ResultProvider};

#[derive(Clone, Debug, Default)]
pub struct WikiSearchProvider;

impl ResultProvider for WikiSearchProvider {
    fn name(&self) -> &'static str {
        "wiki-search"
    }

    fn query(&self, input: &str) -> Vec<ProviderResult> {
        let trimmed = input.trim();
        let Some(term) = trimmed.strip_prefix("wiki ").map(str::trim) else {
            return Vec::new();
        };
        if term.is_empty() {
            return Vec::new();
        }
        let encoded = percent_encode_query(term);
        let url = format!("https://en.wikipedia.org/wiki/Special:Search?search={encoded}");
        vec![ProviderResult::open_url(
            "wiki::search",
            format!("Search Wikipedia for \"{term}\""),
            url.clone(),
            url,
        )]
    }
}
```

### 三种推荐集成模式

| 模式 | 适用场景 | 仓库内参考实现 |
| :--- | :--- | :--- |
| **动态 `ResultProvider::query`** | 根据实时输入即时计算并可触发动作的卡片（`Copy` / `OpenUrl` / `OpenPath`） | `CalculatorProvider`（`crates/sling-engine/src/providers.rs`）、`WebSearchProvider`（`crates/sling-engine/src/web_provider.rs`） |
| **索引化 `SourceKind::Command` 目录** | 需要享受模糊/拼音搜索、Frecency 排序与右侧详情栏展示的命令 | `SystemCommandProvider::catalog_entries()`（`crates/sling-engine/src/providers.rs`） |
| **异步平台后端 Trait** | 涉及进程间通信或外部检索、必须在后台线程防抖执行的能力 | `FileSearchBackend` / `EverythingClient`（`crates/sling-win/src/everything/`） |

---

## 3. 接入与验收清单

1. **实现并注册 Provider**：
   - 将纯 Rust Provider 实现放在 `crates/sling-engine/src/providers.rs`（或独立模块如 `web_provider.rs`，保持所有生产文件 `<= 450` 行）。
   - 启动时通过 `engine.register_provider(Arc::new(WikiSearchProvider))` 注册（按 `ResultProvider::name()` 幂等替换，支持 `engine.unregister_provider(name)` 动态卸载，读路径采用零堆分配 `Arc<[Arc<dyn ResultProvider>]>` 不可变切片快照）。
   - 注册后的自定义 Provider 会自动经 `engine.query_custom_providers(query)` 渲染为列表顶部交互卡片（`provider-card-<id>`），并与下方应用列表共享统一 `↑`/`↓` 键盘焦点。点击或回车会自动执行 `ProviderAction::Copy`（复制 `copy_text`）、`ProviderAction::OpenUrl`（经 `is_safe_web_url` 校验后浏览器直达）或 `ProviderAction::OpenPath`（经 `is_safe_local_file_path` 校验后打开本地路径）并给出双语状态反馈。
2. **补齐双语词条**：在 `crates/sling-ui/src/i18n/`（`mod.rs`、`zh.rs`、`en.rs` 或 `commands.rs`）中同步补充中文与英文文案。
3. **补充纯核心单测**：在 `crates/sling-engine` 覆盖前缀边界、空输入与异常输入。
4. **补充无头 UI 集成测试**：在 `crates/sling-ui/tests/ui_flows.rs` 验证键盘唤起、`Esc` 返回及中英双语切换表现。
5. **通过完整护栏门禁**：提 PR 前在本地确认以下两条命令均以退出码 `0` 通过：

```powershell
pwsh -File scripts/check-guardrails.ps1
cargo test --workspace
```

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt as _, Window,
    actions,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, Theme, ThemeMode, h_flex,
        input::{Input, InputEvent, InputState},
        scroll::Scrollbar,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use sling_core::{
    AppExecutor, AppId, LaunchSpec, SourceKind, StorageMode, ThemePreference, ViewMode,
};
use sling_engine::{
    CMD_GRID_ID, CMD_RESCAN_ID, CMD_SETTINGS_ID, IndexSnapshot, SlingEngine, eval_quick_calc,
};

use crate::{
    editor_modal::{MetadataEditorState, render_metadata_editor},
    grid_view::{group_grid_items, render_category_grid},
    inspector::{render_actions_popover, render_inspector},
    model::{ActionEntry, AppActionKind, FilterTab, UiItem, actions_for},
    settings_modal::{SettingsModalProps, SettingsModalState, render_settings_modal},
    theme::Palette,
    widgets::{app_icon_view, app_squircle, footer_hint, highlighted_label, kbd_cap, source_badge},
};

const MAX_RENDERED_ITEMS: usize = 80;

actions!(
    sling,
    [
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        ConfirmItem,
        RunAsAdminAction,
        EscapeAction,
        NextFilter,
        PrevFilter,
        ToggleActions,
        ToggleInspector,
        ToggleGrid,
        OpenSettings,
        TogglePin,
        ToggleTheme,
        EditMetadata,
        OpenFolderAction,
        HideAppAction,
        CopyPathAction,
        QuitApp,
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some("SlingLauncher")),
        KeyBinding::new("down", SelectDown, Some("SlingLauncher")),
        KeyBinding::new("left", SelectLeft, Some("SlingLauncher")),
        KeyBinding::new("right", SelectRight, Some("SlingLauncher")),
        KeyBinding::new("ctrl-shift-enter", RunAsAdminAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-p", TogglePin, Some("SlingLauncher")),
        KeyBinding::new("ctrl-e", EditMetadata, Some("SlingLauncher")),
        KeyBinding::new("ctrl-o", OpenFolderAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-h", HideAppAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-shift-c", CopyPathAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-k", ToggleActions, Some("SlingLauncher")),
        KeyBinding::new("ctrl-i", ToggleInspector, Some("SlingLauncher")),
        KeyBinding::new("ctrl-g", ToggleGrid, Some("SlingLauncher")),
        KeyBinding::new("ctrl-,", OpenSettings, Some("SlingLauncher")),
        KeyBinding::new("ctrl-t", ToggleTheme, Some("SlingLauncher")),
        KeyBinding::new("tab", NextFilter, Some("SlingLauncher")),
        KeyBinding::new("shift-tab", PrevFilter, Some("SlingLauncher")),
        KeyBinding::new("enter", ConfirmItem, Some("SlingLauncher")),
        KeyBinding::new("escape", EscapeAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-q", QuitApp, Some("SlingLauncher")),
    ]);
}

/// Volume serial resolver callback injected by `apps/sling`.
pub type VolumeSerialResolver = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

/// Dynamic directory watcher hook injected by `apps/sling`.
pub type WatchDirCallback = Arc<dyn Fn(&Path) + Send + Sync>;

/// Host callbacks injected by `apps/sling` (keeps `sling-ui` decoupled from `sling-win`).
pub struct LauncherCallbacks {
    pub on_rescan: Arc<dyn Fn() + Send + Sync>,
    pub on_hide: Arc<dyn Fn() + Send + Sync>,
    pub on_hotkey_change: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub is_autostart_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set_autostart_enabled: Arc<dyn Fn(bool) -> Result<(), String> + Send + Sync>,
    pub resolve_volume_serial: VolumeSerialResolver,
    pub on_watch_dir: WatchDirCallback,
}

impl Default for LauncherCallbacks {
    fn default() -> Self {
        Self {
            on_rescan: Arc::new(|| {}),
            on_hide: Arc::new(|| {}),
            on_hotkey_change: Arc::new(|_| true),
            is_autostart_enabled: Arc::new(|| false),
            set_autostart_enabled: Arc::new(|_| Ok(())),
            resolve_volume_serial: Arc::new(|_| None),
            on_watch_dir: Arc::new(|_| {}),
        }
    }
}

enum ListRow {
    Heading(&'static str),
    Item {
        item_idx: usize,
        selectable_idx: usize,
        matched_indices: Vec<usize>,
    },
}

pub struct SlingLauncher {
    focus_handle: FocusHandle,
    search_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    grid_scroll_handle: ScrollHandle,
    engine: Arc<SlingEngine>,
    executor: Arc<dyn AppExecutor>,
    snapshot: Arc<IndexSnapshot>,
    callbacks: LauncherCallbacks,
    is_scanning: bool,
    portable_root_label: SharedString,
    items: Vec<UiItem>,
    id_to_idx: HashMap<AppId, usize>,
    view_mode: ViewMode,
    filter: FilterTab,
    selected_idx: usize,
    show_inspector: bool,
    show_actions: bool,
    action_idx: usize,
    metadata_editor: Option<MetadataEditorState>,
    settings_modal: Option<SettingsModalState>,
    dark_mode: bool,
    autostart_enabled: bool,
    status_toast: Option<(SharedString, bool)>,
    _subscriptions: Vec<Subscription>,
}

impl SlingLauncher {
    pub fn new(
        engine: Arc<SlingEngine>,
        executor: Arc<dyn AppExecutor>,
        callbacks: LauncherCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索程序、拼音首字母 (如 wyy / suoping)、别名或算式 (128 * 4)...")
        });
        search_input.update(cx, |input, cx| input.focus(window, cx));

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.selected_idx = 0;
                    this.show_actions = false;
                    this.scroll_handle.scroll_to_item(0);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.confirm_current(window, cx);
                }
                _ => {}
            },
        );

        let blur_sub = cx.observe_window_activation(window, |this, window, _cx| {
            if !window.is_window_active()
                && this.metadata_editor.is_none()
                && this.settings_modal.is_none()
            {
                this.show_actions = false;
                (this.callbacks.on_hide)();
            }
        });

        let snapshot = engine.snapshot();
        let cfg = engine.config();
        let portable_root_label = format_root_summary(&cfg);
        let (items, id_to_idx) = project_items(&snapshot, &engine);

        Self {
            focus_handle: cx.focus_handle(),
            search_input,
            scroll_handle: ScrollHandle::new(),
            grid_scroll_handle: ScrollHandle::new(),
            engine,
            executor,
            snapshot,
            callbacks,
            is_scanning: true,
            portable_root_label,
            items,
            id_to_idx,
            view_mode: cfg.default_view,
            filter: FilterTab::All,
            selected_idx: 0,
            show_inspector: cfg.show_inspector,
            show_actions: false,
            action_idx: 0,
            metadata_editor: None,
            settings_modal: None,
            dark_mode: cfg.theme != ThemePreference::Light,
            autostart_enabled: cfg.launch_at_startup,
            status_toast: None,
            _subscriptions: vec![sub, blur_sub],
        }
    }

    pub fn prepare_for_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_actions = false;
        self.settings_modal = None;
        self.metadata_editor = None;
        self.status_toast = None;
        self.selected_idx = 0;
        self.scroll_handle.scroll_to_item(0);
        self.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub fn report_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.is_scanning = false;
        self.status_toast = Some((msg.into(), false));
        cx.notify();
    }

    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    pub fn toggle_view_mode(&mut self, cx: &mut Context<Self>) {
        self.view_mode = match self.view_mode {
            ViewMode::SearchList => ViewMode::CategoryGrid,
            ViewMode::CategoryGrid => ViewMode::SearchList,
        };
        self.show_actions = false;
        self.selected_idx = 0;
        let next_view = self.view_mode;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.update_config(|cfg| cfg.default_view = next_view);
            })
            .detach();
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.show_inspector = !self.show_inspector;
        let show = self.show_inspector;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.update_config(|cfg| cfg.show_inspector = show);
            })
            .detach();
        cx.notify();
    }

    pub fn select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.selected_idx != idx {
            self.selected_idx = idx;
            cx.notify();
        }
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_actions = false;
        self.metadata_editor = None;
        let current_hotkey = self.engine.config().hotkey;
        let root_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(r"例如: D:\Portable"));
        let root_label_input = cx.new(|cx| InputState::new(window, cx).placeholder("分组名称"));
        let hotkey_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Alt+Space");
            st.set_value(current_hotkey, window, cx);
            st
        });
        root_path_input.update(cx, |i, cx| i.focus(window, cx));
        self.settings_modal = Some(SettingsModalState {
            root_path_input,
            root_label_input,
            hotkey_input,
        });

        let check_autostart = Arc::clone(&self.callbacks.is_autostart_enabled);
        cx.spawn(async move |this, cx| {
            let enabled = cx
                .background_executor()
                .spawn(async move { (check_autostart)() })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.autostart_enabled != enabled {
                    view.autostart_enabled = enabled;
                    cx.notify();
                }
            });
        })
        .detach();

        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_modal = None;
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub fn add_root_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let raw_path = modal.root_path_input.read(cx).value().trim().to_string();
        let label = modal.root_label_input.read(cx).value().trim().to_string();
        if raw_path.is_empty() {
            return;
        }
        modal
            .root_path_input
            .update(cx, |i, cx| i.set_value("", window, cx));
        modal
            .root_label_input
            .update(cx, |i, cx| i.set_value("", window, cx));

        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let path = PathBuf::from(&raw_path);
                    if !path.is_dir() {
                        return Err(format!("目录不存在: {raw_path}"));
                    }
                    let serial = (resolve_serial)(&path);
                    let cfg = engine
                        .add_portable_root(label, path.clone(), serial)
                        .map_err(|e| format!("保存配置失败: {e}"))?;
                    (on_watch_dir)(&path);
                    (on_rescan)();
                    Ok((cfg, raw_path))
                })
                .await;
            let _ = this.update(cx, |view, cx| match outcome {
                Ok((cfg, added_path)) => {
                    view.portable_root_label = format_root_summary(&cfg);
                    view.status_toast =
                        Some((format!("已添加便携根目录: {added_path}").into(), true));
                    cx.notify();
                }
                Err(msg) => {
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn remove_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.remove_portable_root(&id)?;
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.portable_root_label = format_root_summary(&cfg);
                    view.status_toast = Some(("已移除便携根目录并触发重扫".into(), true));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.toggle_portable_root(&id)?;
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.portable_root_label = format_root_summary(&cfg);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn apply_hotkey_from_settings(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let spec = modal.hotkey_input.read(cx).value().trim().to_string();
        if spec.is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let on_hotkey_change = Arc::clone(&self.callbacks.on_hotkey_change);

        cx.spawn(async move |this, cx| {
            let ok = cx
                .background_executor()
                .spawn(async move {
                    if (on_hotkey_change)(&spec) {
                        let _ = engine.update_config(|cfg| cfg.hotkey = spec.clone());
                        Ok(spec)
                    } else {
                        Err(spec)
                    }
                })
                .await;
            let _ = this.update(cx, |view, cx| match ok {
                Ok(spec) => {
                    view.status_toast = Some((format!("全局热键已更新为 {spec}").into(), true));
                    cx.notify();
                }
                Err(spec) => {
                    view.status_toast =
                        Some((format!("热键无效或被其他程序占用: {spec}").into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let next = !self.autostart_enabled;
        let engine = Arc::clone(&self.engine);
        let set_autostart = Arc::clone(&self.callbacks.set_autostart_enabled);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    (set_autostart)(next)?;
                    let _ = engine.update_config(|cfg| cfg.launch_at_startup = next);
                    Ok::<bool, String>(next)
                })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(enabled) => {
                    view.autostart_enabled = enabled;
                    view.status_toast = Some((
                        if enabled {
                            "已开启开机自动启动"
                        } else {
                            "已关闭开机自动启动"
                        }
                        .into(),
                        true,
                    ));
                    cx.notify();
                }
                Err(err) => {
                    view.status_toast = Some((format!("设置开机自启失败: {err}").into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_theme_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_theme(window, cx);
    }

    pub fn unhide_app_by_id(&mut self, app_id: AppId, name: String, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.set_hidden(&app_id, false) })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |view, cx| {
                    view.status_toast = Some((format!("已从黑名单恢复 {name}").into(), true));
                    view.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();
    }

    /// Handles external folders or `.exe` files dropped onto the Sling window (off the UI thread).
    fn handle_external_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let dropped: Vec<PathBuf> = paths.paths().to_vec();
        if dropped.is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let mut added = 0usize;
                    let mut last_cfg = None;
                    for raw in dropped {
                        let dir = if raw.is_dir() {
                            raw
                        } else if raw.is_file()
                            && raw
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                            && let Some(parent) = raw.parent()
                        {
                            parent.to_path_buf()
                        } else {
                            continue;
                        };
                        let label = dir
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Portable")
                            .to_string();
                        let serial = (resolve_serial)(&dir);
                        if let Ok(cfg) = engine.add_portable_root(label, dir.clone(), serial) {
                            (on_watch_dir)(&dir);
                            last_cfg = Some(cfg);
                            added += 1;
                        }
                    }
                    if added > 0 {
                        (on_rescan)();
                    }
                    (added, last_cfg)
                })
                .await;

            if outcome.0 > 0 {
                let _ = this.update(cx, |view, cx| {
                    if let Some(cfg) = outcome.1 {
                        view.portable_root_label = format_root_summary(&cfg);
                    }
                    view.status_toast = Some((
                        format!("已拖入收录 {} 个便携目录，正在后台扫描...", outcome.0).into(),
                        true,
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn apply_snapshot(&mut self, snapshot: Arc<IndexSnapshot>, cx: &mut Context<Self>) {
        let (items, id_to_idx) = project_items(&snapshot, &self.engine);
        self.items = items;
        self.id_to_idx = id_to_idx;
        self.snapshot = snapshot;
        self.portable_root_label = format_root_summary(&self.engine.config());
        self.is_scanning = false;
        cx.notify();
    }

    pub fn refresh_icons(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for indexed in &self.snapshot.entries {
            if let Some(&idx) = self.id_to_idx.get(&indexed.entry.id)
                && self.items[idx].icon_path.is_none()
                && let Some(path) = self.engine.memory_cached_icon_path(&indexed.entry)
            {
                self.items[idx].icon_path = Some(path);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub fn set_scanning(&mut self, scanning: bool, cx: &mut Context<Self>) {
        self.is_scanning = scanning;
        cx.notify();
    }

    pub fn close_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.metadata_editor = None;
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub fn save_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.metadata_editor.take() else {
            return;
        };
        let aliases_raw = editor.aliases_input.read(cx).value().to_string();
        let category_raw = editor.category_input.read(cx).value().to_string();
        let aliases: Vec<String> = aliases_raw
            .split([',', '，'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let category = {
            let trimmed = category_raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };

        let engine = Arc::clone(&self.engine);
        let app_id = editor.app_id;
        let app_name = editor.app_name;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    engine.update_alias_and_category(&app_id, &aliases, category.as_deref())
                })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |view, cx| {
                    view.status_toast =
                        Some((format!("已保存 {app_name} 的别名与分类").into(), true));
                    view.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();

        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.search_input.read(cx).value().to_string()
    }

    fn matched_items(&self, query: &str) -> (Vec<(usize, Vec<usize>)>, usize) {
        let hits = self.engine.search_in_snapshot(&self.snapshot, query);
        let mut results: Vec<(usize, Vec<usize>)> = hits
            .into_iter()
            .filter_map(|hit| {
                let &idx = self.id_to_idx.get(&hit.app_id)?;
                let item = &self.items[idx];
                if item.hidden || !self.filter.matches(item.source) {
                    return None;
                }
                Some((idx, hit.matched_indices))
            })
            .collect();

        let total = results.len();
        results.truncate(MAX_RENDERED_ITEMS);
        (results, total)
    }

    fn build_rows(&self, query: &str) -> (Vec<ListRow>, Vec<usize>, Vec<usize>, usize) {
        let (matched, total_matched) = self.matched_items(query);
        let mut rows = Vec::new();
        let mut selectable_item_indices = Vec::new();
        let mut selectable_row_positions = Vec::new();

        if !query.trim().is_empty() {
            if !matched.is_empty() {
                rows.push(ListRow::Heading("匹配结果"));
                for (item_idx, matched_indices) in matched {
                    let sel_ix = selectable_item_indices.len();
                    selectable_item_indices.push(item_idx);
                    selectable_row_positions.push(rows.len());
                    rows.push(ListRow::Item {
                        item_idx,
                        selectable_idx: sel_ix,
                        matched_indices,
                    });
                }
            }
            return (
                rows,
                selectable_item_indices,
                selectable_row_positions,
                total_matched,
            );
        }

        type GroupRule = (&'static str, fn(&UiItem) -> bool);
        let groups: [GroupRule; 4] = [
            ("置顶常用 · PINNED", |i| i.pinned),
            ("便携包 · PORTABLE", |i| {
                !i.pinned && i.source == SourceKind::Portable
            }),
            ("已安装 · INSTALLED", |i| {
                !i.pinned && matches!(i.source, SourceKind::Installed | SourceKind::Uwp)
            }),
            ("SCOOP 与系统命令", |i| {
                !i.pinned && matches!(i.source, SourceKind::Scoop | SourceKind::Command)
            }),
        ];

        for (title, pred) in groups {
            let group_items: Vec<(usize, Vec<usize>)> = matched
                .iter()
                .filter(|(idx, _)| pred(&self.items[*idx]))
                .cloned()
                .collect();
            if group_items.is_empty() {
                continue;
            }
            rows.push(ListRow::Heading(title));
            for (item_idx, matched_indices) in group_items {
                let sel_ix = selectable_item_indices.len();
                selectable_item_indices.push(item_idx);
                selectable_row_positions.push(rows.len());
                rows.push(ListRow::Item {
                    item_idx,
                    selectable_idx: sel_ix,
                    matched_indices,
                });
            }
        }

        (
            rows,
            selectable_item_indices,
            selectable_row_positions,
            total_matched,
        )
    }

    fn selected_item_index(&self, cx: &App) -> Option<usize> {
        let q = self.query(cx);
        let sel_items: Vec<usize> = match self.view_mode {
            ViewMode::SearchList => self.build_rows(&q).1,
            ViewMode::CategoryGrid => {
                let (matched, _) = self.matched_items(&q);
                group_grid_items(&self.items, &matched).1
            }
        };
        if sel_items.is_empty() {
            None
        } else {
            Some(sel_items[self.selected_idx.min(sel_items.len() - 1)])
        }
    }

    fn current_actions(&self, cx: &App) -> Vec<ActionEntry> {
        self.selected_item_index(cx)
            .map(|idx| actions_for(&self.items[idx]))
            .unwrap_or_default()
    }

    pub fn set_action_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.action_idx = idx;
        cx.notify();
    }

    pub fn run_action_kind(
        &mut self,
        kind: AppActionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item_idx) = self.selected_item_index(cx) else {
            return;
        };
        let item = self.items[item_idx].clone();
        self.show_actions = false;

        match item.id.as_str() {
            CMD_RESCAN_ID => {
                self.is_scanning = true;
                self.status_toast = Some(("正在后台重新扫描全部程序目录...".into(), false));
                (self.callbacks.on_rescan)();
                self.search_input
                    .update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
                return;
            }
            CMD_GRID_ID => {
                self.toggle_view_mode(cx);
                self.search_input
                    .update(cx, |input, cx| input.focus(window, cx));
                return;
            }
            CMD_SETTINGS_ID => {
                self.open_settings(window, cx);
                return;
            }
            _ => {}
        }

        match kind {
            AppActionKind::Open | AppActionKind::RunAsAdmin => {
                let run_as_admin = kind == AppActionKind::RunAsAdmin;
                let spec = LaunchSpec {
                    target_path: item.target_path.clone(),
                    working_dir: (!item.working_dir_path.as_os_str().is_empty())
                        .then(|| item.working_dir_path.clone()),
                    args: Vec::new(),
                    run_as_admin,
                };
                let executor = Arc::clone(&self.executor);
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let q = self.query(cx);
                let name = item.name.clone();
                let wd = item.working_dir.clone();
                let on_hide = Arc::clone(&self.callbacks.on_hide);

                cx.spawn(async move |this, cx| {
                    let outcome = cx
                        .background_executor()
                        .spawn(async move {
                            executor.launch(&spec)?;
                            engine.record_launch(&id, Some(&q))
                        })
                        .await;
                    let _ = this.update(cx, |view, cx| match outcome {
                        Ok(snap) => {
                            let msg = if run_as_admin {
                                format!("已以管理员启动 {name}")
                            } else if wd != "—" {
                                format!("已启动 {name} · CWD: {wd}")
                            } else {
                                format!("已执行 {name}")
                            };
                            view.status_toast = Some((msg.into(), true));
                            view.apply_snapshot(snap, cx);
                            (on_hide)();
                        }
                        Err(err) => {
                            view.status_toast = Some((format!("执行失败: {err}").into(), false));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            AppActionKind::OpenFolder => {
                let executor = Arc::clone(&self.executor);
                let target = item.target_path.clone();
                let wd = item.working_dir.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { executor.open_containing_folder(&target) })
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        view.status_toast = Some(match res {
                            Ok(()) => (format!("已在资源管理器定位 {wd}").into(), true),
                            Err(e) => (format!("无法打开目录: {e}").into(), false),
                        });
                        cx.notify();
                    });
                })
                .detach();
            }
            AppActionKind::CopyPath => {
                let path = item.target_path.display().to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                self.status_toast = Some((format!("已复制路径: {path}").into(), true));
            }
            AppActionKind::TogglePin => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.toggle_pin(&id) })
                        .await;
                    if let Ok((pinned, snap)) = res {
                        let _ = this.update(cx, |view, cx| {
                            view.status_toast = Some((
                                if pinned {
                                    format!("已置顶 {name}")
                                } else {
                                    format!("已取消置顶 {name}")
                                }
                                .into(),
                                true,
                            ));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
            AppActionKind::EditMetadata => {
                let initial_aliases = item.custom_aliases.join(", ");
                let initial_category = item.category.clone();
                let aliases_input = cx.new(|cx| {
                    let mut st =
                        InputState::new(window, cx).placeholder("例如: pot, 播放器, video");
                    if !initial_aliases.is_empty() {
                        st.set_value(initial_aliases, window, cx);
                    }
                    st
                });
                let category_input = cx.new(|cx| {
                    let mut st =
                        InputState::new(window, cx).placeholder("例如: 影音工具 / 系统诊断");
                    if !initial_category.is_empty() {
                        st.set_value(initial_category, window, cx);
                    }
                    st
                });
                aliases_input.update(cx, |input, cx| input.focus(window, cx));
                self.metadata_editor = Some(MetadataEditorState {
                    app_id: item.id,
                    app_name: item.name,
                    aliases_input,
                    category_input,
                });
                cx.notify();
                return;
            }
            AppActionKind::HideFromIndex => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                self.selected_idx = self.selected_idx.saturating_sub(1);
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.set_hidden(&id, true) })
                        .await;
                    if let Ok(snap) = res {
                        let _ = this.update(cx, |view, cx| {
                            view.status_toast = Some((format!("已从索引隐藏 {name}").into(), true));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
        }

        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn confirm_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(modal) = &self.settings_modal {
            if modal.hotkey_input.focus_handle(cx).is_focused(window) {
                self.apply_hotkey_from_settings(cx);
            } else {
                self.add_root_from_settings(window, cx);
            }
            return;
        }
        if self.metadata_editor.is_some() {
            self.save_metadata_editor(window, cx);
            return;
        }
        if self.show_actions {
            let acts = self.current_actions(cx);
            if let Some(act) = acts.get(self.action_idx) {
                self.run_action_kind(act.kind, window, cx);
            }
            return;
        }
        let q = self.query(cx);
        if let Some(ans) = eval_quick_calc(&q) {
            cx.write_to_clipboard(ClipboardItem::new_string(ans.clone()));
            self.status_toast = Some((format!("已复制计算结果: {ans}").into(), true));
            cx.notify();
            return;
        }
        self.run_action_kind(AppActionKind::Open, window, cx);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.metadata_editor.is_some() || self.settings_modal.is_some() {
            return;
        }
        if self.show_actions {
            let len = self.current_actions(cx).len();
            if len > 0 {
                let next = (self.action_idx as isize + delta).rem_euclid(len as isize) as usize;
                self.action_idx = next;
                cx.notify();
            }
            return;
        }
        let q = self.query(cx);
        match self.view_mode {
            ViewMode::SearchList => {
                let (_, sel_items, row_positions, _) = self.build_rows(&q);
                let len = sel_items.len();
                if len == 0 {
                    return;
                }
                let cur = self.selected_idx.min(len - 1);
                let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
                self.selected_idx = next;
                if let Some(&row_ix) = row_positions.get(next) {
                    self.scroll_handle.scroll_to_item(row_ix);
                }
            }
            ViewMode::CategoryGrid => {
                let (matched, _) = self.matched_items(&q);
                let (_, ordered) = group_grid_items(&self.items, &matched);
                let len = ordered.len();
                if len == 0 {
                    return;
                }
                let cur = self.selected_idx.min(len - 1);
                self.selected_idx = (cur as isize + delta).rem_euclid(len as isize) as usize;
            }
        }
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark_mode = !self.dark_mode;
        let mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        let pref = if self.dark_mode {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        };
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.update_config(|cfg| cfg.theme = pref);
            })
            .detach();
        self.status_toast = Some((
            if self.dark_mode {
                "已切换为 Obsidian 暗色主题"
            } else {
                "已切换为 Linear 浅色主题"
            }
            .into(),
            false,
        ));
        cx.notify();
    }

    fn count_for(&self, tab: FilterTab) -> usize {
        self.items
            .iter()
            .filter(|i| !i.hidden && tab.matches(i.source))
            .count()
    }
}

fn format_root_summary(cfg: &sling_core::SlingConfig) -> SharedString {
    let root_count = cfg.portable_roots.iter().filter(|r| r.enabled).count();
    if root_count == 0 {
        "StartMenu · UWP · Scoop (Ctrl+, 或拖入便携目录)".into()
    } else {
        format!("{root_count} 个便携根目录 · StartMenu · UWP · Scoop").into()
    }
}

fn project_items(
    snapshot: &IndexSnapshot,
    engine: &SlingEngine,
) -> (Vec<UiItem>, HashMap<AppId, usize>) {
    let items: Vec<UiItem> = snapshot
        .entries
        .iter()
        .map(|app| UiItem::from_indexed(app, engine))
        .collect();
    let id_to_idx = items
        .iter()
        .enumerate()
        .map(|(idx, item)| (item.id.clone(), idx))
        .collect();
    (items, id_to_idx)
}

impl Focusable for SlingLauncher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search_input.focus_handle(cx)
    }
}

impl Render for SlingLauncher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_mode(self.dark_mode);
        let query = self.query(cx);
        let calc_result = eval_quick_calc(&query);

        let (rows, grid_sections, sel_items, total_matched) = match self.view_mode {
            ViewMode::SearchList => {
                let (rows, sel_items, _, total) = self.build_rows(&query);
                (rows, Vec::new(), sel_items, total)
            }
            ViewMode::CategoryGrid => {
                let (matched, total) = self.matched_items(&query);
                let (sections, ordered) = group_grid_items(&self.items, &matched);
                (Vec::new(), sections, ordered, total)
            }
        };

        let sel_idx = if sel_items.is_empty() {
            0
        } else {
            self.selected_idx.min(sel_items.len() - 1)
        };
        let active_item = sel_items.get(sel_idx).map(|&idx| self.items[idx].clone());
        let active_actions = active_item.as_ref().map(actions_for).unwrap_or_default();
        let mode_tag = match self.engine.paths().mode {
            StorageMode::Portable => "Portable",
            StorageMode::Standard => "Standard",
        };
        let scan_ms = self.snapshot.scan_duration_ms;

        let header = h_flex()
            .id("drag-header")
            .h(px(56.0))
            .w_full()
            .flex_none()
            .px(px(16.0))
            .gap(px(10.0))
            .items_center()
            .bg(p.top_sheen())
            .border_b_1()
            .border_color(p.divider)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.0))
                    .rounded(px(7.0))
                    .bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
                    .child(
                        Icon::new(if query.is_empty() {
                            IconName::Command
                        } else {
                            IconName::Search
                        })
                        .size(px(14.0))
                        .text_color(p.accent_text),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        Input::new(&self.search_input)
                            .id("search-input")
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .cleanable(true)
                            .large()
                            .p_0(),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(self.icon_btn(
                        "btn-grid",
                        if self.view_mode == ViewMode::CategoryGrid {
                            IconName::List
                        } else {
                            IconName::LayoutGrid
                        },
                        self.view_mode == ViewMode::CategoryGrid,
                        &p,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_view_mode(cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-settings",
                        IconName::Settings,
                        self.settings_modal.is_some(),
                        &p,
                        cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-inspector",
                        IconName::PanelRight,
                        self.show_inspector,
                        &p,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_inspector(cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-theme",
                        if self.dark_mode {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        false,
                        &p,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-close",
                        IconName::X,
                        false,
                        &p,
                        cx.listener(|this, _, _, _| {
                            (this.callbacks.on_hide)();
                        }),
                    )),
            );

        let filter_bar =
            h_flex()
                .h(px(38.0))
                .w_full()
                .flex_none()
                .px(px(14.0))
                .items_center()
                .justify_between()
                .bg(p.sub_bar_bg)
                .border_b_1()
                .border_color(p.divider)
                .child(h_flex().items_center().gap(px(4.0)).children(
                    FilterTab::ALL.into_iter().map(|tab| {
                        let active = self.filter == tab;
                        let count = self.count_for(tab);
                        let hover_bg = p.pill_hover_bg;
                        h_flex()
                            .id(("tab", tab as usize))
                            .h(px(24.0))
                            .px(px(9.0))
                            .rounded(px(6.0))
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .when(active, |this| {
                                this.bg(p.pill_active_bg)
                                    .border_1()
                                    .border_color(p.pill_active_border)
                            })
                            .when(!active, |this| this.hover(move |s| s.bg(hover_bg)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.filter = tab;
                                this.selected_idx = 0;
                                this.scroll_handle.scroll_to_item(0);
                                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if active { p.text_primary } else { p.text_muted })
                                    .child(tab.label()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(if active { p.accent_text } else { p.text_faint })
                                    .child(count.to_string()),
                            )
                    }),
                ))
                .child(
                    h_flex()
                        .id("portable-summary-trigger")
                        .items_center()
                        .gap(px(5.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Usb)
                                .size(px(11.5))
                                .text_color(p.success),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.text_muted)
                                .child(self.portable_root_label.clone()),
                        ),
                );

        let main_body = match self.view_mode {
            ViewMode::SearchList => self
                .render_list_body(rows, &query, calc_result, sel_idx, &p, cx)
                .into_any_element(),
            ViewMode::CategoryGrid => render_category_grid(
                &self.items,
                grid_sections,
                sel_idx,
                &self.grid_scroll_handle,
                &p,
                cx,
            )
            .into_any_element(),
        };

        let footer_status = if self.is_scanning {
            format!("Sling · {mode_tag} · 正在同步扫描...")
        } else if scan_ms > 0 {
            format!("Sling · {mode_tag} · {total_matched} 项就绪 ({scan_ms}ms)")
        } else {
            format!("Sling · {mode_tag} · {total_matched} 项就绪")
        };

        let footer = h_flex()
            .h(px(38.0))
            .w_full()
            .flex_none()
            .px(px(14.0))
            .items_center()
            .justify_between()
            .bg(p.footer_bg)
            .border_t_1()
            .border_color(p.divider)
            .child(match &self.status_toast {
                Some((msg, is_ok)) => h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(px(12.0))
                    .px(px(7.0))
                    .py(px(2.5))
                    .rounded(px(6.0))
                    .when(*is_ok, |this| this.bg(p.success_bg))
                    .when(!*is_ok, |this| this.bg(p.accent_soft))
                    .child(
                        Icon::new(if *is_ok {
                            IconName::Check
                        } else {
                            IconName::Sparkles
                        })
                        .size(px(12.5))
                        .text_color(if *is_ok {
                            p.success
                        } else {
                            p.accent_text
                        }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(if *is_ok { p.success } else { p.text_secondary })
                            .child(msg.clone()),
                    ),
                None => h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::new(IconName::Rocket)
                            .size(px(12.5))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.text_muted)
                            .child(footer_status),
                    ),
            })
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_none()
                    .child(footer_hint("↑↓", "选择", &p))
                    .child(footer_hint("Tab", "筛选", &p))
                    .child(footer_hint(
                        "Ctrl+G",
                        if self.view_mode == ViewMode::CategoryGrid {
                            "列表"
                        } else {
                            "网格"
                        },
                        &p,
                    ))
                    .child(footer_hint("↵", "启动", &p))
                    .child(
                        h_flex()
                            .id("footer-actions-btn")
                            .items_center()
                            .gap(px(5.0))
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .when(self.show_actions, |this| this.bg(p.accent_soft))
                            .hover(move |s| s.bg(p.pill_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_actions = !this.show_actions;
                                this.action_idx = 0;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(if self.show_actions {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    })
                                    .child("更多操作"),
                            )
                            .child(kbd_cap("Ctrl+K", &p)),
                    ),
            );

        let _ = window;

        v_flex()
            .id("sling-root")
            .relative()
            .size_full()
            .key_context("SlingLauncher")
            .track_focus(&self.focus_handle)
            .bg(p.shell_bg)
            .text_color(p.text_primary)
            .border_1()
            .border_color(p.shell_border)
            .overflow_hidden()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_external_drop(paths, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.show_actions {
                        this.show_actions = false;
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.move_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.move_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                if this.view_mode == ViewMode::CategoryGrid
                    && this.query(cx).is_empty()
                    && !this.show_actions
                {
                    this.move_selection(-1, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                if this.view_mode == ViewMode::CategoryGrid
                    && this.query(cx).is_empty()
                    && !this.show_actions
                {
                    this.move_selection(1, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                this.confirm_current(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RunAsAdminAction, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.run_action_kind(AppActionKind::RunAsAdmin, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextFilter, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.filter = this.filter.next();
                this.selected_idx = 0;
                this.show_actions = false;
                this.scroll_handle.scroll_to_item(0);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PrevFilter, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.filter = this.filter.prev();
                this.selected_idx = 0;
                this.show_actions = false;
                this.scroll_handle.scroll_to_item(0);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleActions, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.show_actions = !this.show_actions;
                this.action_idx = 0;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| {
                this.toggle_inspector(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleGrid, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.toggle_view_mode(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if this.settings_modal.is_some() {
                    this.close_settings(window, cx);
                } else {
                    this.open_settings(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePin, window, cx| {
                this.run_action_kind(AppActionKind::TogglePin, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditMetadata, window, cx| {
                this.run_action_kind(AppActionKind::EditMetadata, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenFolderAction, window, cx| {
                this.run_action_kind(AppActionKind::OpenFolder, window, cx);
            }))
            .on_action(cx.listener(|this, _: &HideAppAction, window, cx| {
                this.run_action_kind(AppActionKind::HideFromIndex, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyPathAction, window, cx| {
                this.run_action_kind(AppActionKind::CopyPath, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, window, cx| {
                if this.settings_modal.is_some() {
                    this.close_settings(window, cx);
                    return;
                }
                if this.metadata_editor.is_some() {
                    this.close_metadata_editor(window, cx);
                    return;
                }
                if this.show_actions {
                    this.show_actions = false;
                } else if !this.query(cx).is_empty() {
                    this.search_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    this.selected_idx = 0;
                } else if this.filter != FilterTab::All {
                    this.filter = FilterTab::All;
                    this.selected_idx = 0;
                } else {
                    this.status_toast = None;
                    (this.callbacks.on_hide)();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| {
                cx.quit();
            }))
            .child(header)
            .child(filter_bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(main_body)
                    .when(self.show_inspector, |this| {
                        this.child(render_inspector(active_item.as_ref(), &p, cx))
                    }),
            )
            .child(footer)
            .when(self.show_actions && !active_actions.is_empty(), |this| {
                let name: SharedString = active_item
                    .as_ref()
                    .map(|i| i.name.clone())
                    .unwrap_or_else(|| "Sling".to_string())
                    .into();
                this.child(render_actions_popover(
                    name,
                    &active_actions,
                    self.action_idx.min(active_actions.len() - 1),
                    &p,
                    cx,
                ))
            })
            .when_some(self.metadata_editor.as_ref(), |this, editor| {
                this.child(render_metadata_editor(editor, &p, cx))
            })
            .when_some(self.settings_modal.as_ref(), |this, modal| {
                let cfg = self.engine.config();
                let storage_root = self.engine.paths().root_dir.display().to_string();
                let hidden_items: Vec<(AppId, String)> = self
                    .items
                    .iter()
                    .filter(|i| i.hidden)
                    .map(|i| (i.id.clone(), i.name.clone()))
                    .collect();
                let props = SettingsModalProps {
                    config: &cfg,
                    storage_mode: self.engine.paths().mode,
                    storage_root: &storage_root,
                    hidden_items: &hidden_items,
                    autostart_on: self.autostart_enabled,
                    dark_mode: self.dark_mode,
                };
                this.child(render_settings_modal(modal, &props, &p, cx))
            })
    }
}

impl SlingLauncher {
    fn render_list_body(
        &self,
        rows: Vec<ListRow>,
        query: &str,
        calc_result: Option<String>,
        sel_idx: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                v_flex()
                    .id("results-scroll")
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .px(px(8.0))
                    .py(px(8.0))
                    .gap(px(2.0))
                    .when_some(calc_result.clone(), |this, ans| {
                        this.child(self.render_calc_card(query, &ans, p, cx))
                    })
                    .when(rows.is_empty() && calc_result.is_none(), |this| {
                        this.child(
                            v_flex()
                                .py(px(54.0))
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(px(24.0))
                                        .text_color(p.text_faint),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(p.text_secondary)
                                        .child(if self.is_scanning {
                                            "正在后台扫描本机程序与便携目录..."
                                        } else {
                                            "未找到匹配的程序或便携包"
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_muted)
                                        .child("支持模糊匹配与中文拼音首字母，按 Esc 清空"),
                                ),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(row_ix, row)| {
                        match row {
                            ListRow::Heading(title) => div()
                                .id(("heading", row_ix))
                                .px(px(10.0))
                                .pt(px(if row_ix == 0 { 2.0 } else { 10.0 }))
                                .pb(px(4.0))
                                .text_size(px(10.0))
                                .font_semibold()
                                .text_color(p.text_muted)
                                .child(title)
                                .into_any_element(),
                            ListRow::Item {
                                item_idx,
                                selectable_idx,
                                matched_indices,
                            } => {
                                let item = &self.items[item_idx];
                                let selected = selectable_idx == sel_idx && calc_result.is_none();
                                let hover_bg = p.row_hover_bg;
                                let title_color = if selected {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                };

                                h_flex()
                                    .id(SharedString::from(item.id.as_str().to_string()))
                                    .test_support()
                                    .relative()
                                    .w_full()
                                    .h(px(46.0))
                                    .px(px(10.0))
                                    .gap(px(10.0))
                                    .rounded(px(8.0))
                                    .items_center()
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(if selected {
                                        p.row_selected_border
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .when(selected, |this| this.bg(p.row_selected_bg))
                                    .when(!selected, |this| this.hover(move |s| s.bg(hover_bg)))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered && this.selected_idx != selectable_idx {
                                            this.selected_idx = selectable_idx;
                                            cx.notify();
                                        }
                                    }))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected_idx = selectable_idx;
                                        this.run_action_kind(AppActionKind::Open, window, cx);
                                    }))
                                    .when(selected, |this| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .left(px(0.0))
                                                .top(px(10.0))
                                                .bottom(px(10.0))
                                                .w(px(2.5))
                                                .rounded_r(px(3.0))
                                                .bg(p.accent),
                                        )
                                    })
                                    .child(app_icon_view(
                                        item.icon_path.as_ref(),
                                        item.icon,
                                        item.gradient,
                                        px(30.0),
                                        px(15.0),
                                        px(8.0),
                                    ))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(1.5))
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .min_w_0()
                                                    .child(highlighted_label(
                                                        &item.name,
                                                        &matched_indices,
                                                        title_color,
                                                        p.accent_text,
                                                    ))
                                                    .when(item.pinned, |this| {
                                                        this.child(
                                                            Icon::new(IconName::Pin)
                                                                .size(px(10.5))
                                                                .text_color(p.accent_text),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .text_color(p.text_muted)
                                                    .child(item.subtitle.clone()),
                                            ),
                                    )
                                    .child(source_badge(item.source, p))
                                    .when(selected, |this| this.child(kbd_cap("↵", p)))
                                    .into_any_element()
                            }
                        }
                    })),
            )
            .child(Scrollbar::vertical(&self.scroll_handle))
    }

    fn icon_btn(
        &self,
        id: &'static str,
        icon: IconName,
        active: bool,
        p: &Palette,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let hover_bg = p.pill_hover_bg;
        div()
            .id(id)
            .test_support()
            .flex()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(active, |this| {
                this.bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
            })
            .when(!active, |this| this.hover(move |s| s.bg(hover_bg)))
            .on_click(on_click)
            .child(Icon::new(icon).size(px(14.0)).text_color(if active {
                p.accent_text
            } else {
                p.text_muted
            }))
    }

    fn render_calc_card(
        &self,
        expr: &str,
        ans: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ans_owned = ans.to_string();
        h_flex()
            .id("calc-card")
            .test_support()
            .w_full()
            .mb(px(6.0))
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(ans_owned.clone()));
                this.status_toast = Some((format!("已复制计算结果: {ans_owned}").into(), true));
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(app_squircle(
                        IconName::Calculator,
                        (0x6366F1FF, 0x8B5CF6FF),
                        px(32.0),
                        px(16.0),
                        px(8.0),
                    ))
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.accent_text)
                                    .child(format!("即时计算 · {expr}")),
                            )
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(format!("= {ans}")),
                            ),
                    ),
            )
            .child(kbd_cap("↵ 复制结果", p))
    }
}

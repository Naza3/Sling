mod actions;
mod ai_ops;
mod appearance_ops;
mod chrome;
mod list_view;
mod query;
mod render;
mod settings_ops;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, KeyBinding, Pixels, Point,
    ScrollHandle, SharedString, Subscription, Window, actions,
    component::input::{InputEvent, InputState},
    point, px,
};
use sling_core::{
    AppExecutor, AppId, BackdropStyle, JsonHttpClient, LauncherLayoutMode, ResidencyMode,
    SlingConfig, ThemePreference, ViewMode,
};
use sling_engine::{IndexSnapshot, SlingEngine};

use crate::{
    editor_modal::MetadataEditorState,
    model::{FilterTab, UiItem},
    settings_modal::SettingsModalState,
    theme::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, compact_bar_logical_height},
};

pub(super) const MAX_RENDERED_ITEMS: usize = 80;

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
        ZoomIn,
        ZoomOut,
        ZoomReset,
        EditMetadata,
        OpenFolderAction,
        HideAppAction,
        CopyPathAction,
        UninstallAppAction,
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
        KeyBinding::new(
            "ctrl-shift-delete",
            UninstallAppAction,
            Some("SlingLauncher"),
        ),
        KeyBinding::new("ctrl-k", ToggleActions, Some("SlingLauncher")),
        KeyBinding::new("ctrl-i", ToggleInspector, Some("SlingLauncher")),
        KeyBinding::new("ctrl-g", ToggleGrid, Some("SlingLauncher")),
        KeyBinding::new("ctrl-,", OpenSettings, Some("SlingLauncher")),
        KeyBinding::new("ctrl-t", ToggleTheme, Some("SlingLauncher")),
        KeyBinding::new("ctrl-=", ZoomIn, Some("SlingLauncher")),
        KeyBinding::new("ctrl--", ZoomOut, Some("SlingLauncher")),
        KeyBinding::new("ctrl-0", ZoomReset, Some("SlingLauncher")),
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

/// Backdrop material sync callback (`(backdrop_style, dark_mode) -> dwm_supported`) injected by `apps/sling`.
pub type BackdropChangeCallback = Arc<dyn Fn(BackdropStyle, bool) -> bool + Send + Sync>;

/// Always-on-top z-order sync callback injected by `apps/sling`.
pub type AlwaysOnTopChangeCallback = Arc<dyn Fn(bool) + Send + Sync>;

/// Residency mode switch callback injected by `apps/sling`.
pub type ResidencyChangeCallback = Arc<dyn Fn(ResidencyMode) + Send + Sync>;

/// Encrypted secret save callback injected by `apps/sling` (DPAPI on Windows).
pub type SaveSecretCallback = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Encrypted secret loader callback injected by `apps/sling`.
pub type LoadSecretCallback = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// Live logical client-area resize hook injected by `apps/sling` (bypasses stale GPUI frame cache).
pub type ResizeClientCallback = Arc<dyn Fn(f32, f32) + Send + Sync>;

/// Host callbacks injected by `apps/sling` (keeps `sling-ui` decoupled from `sling-win`).
pub struct LauncherCallbacks {
    pub on_rescan: Arc<dyn Fn() + Send + Sync>,
    pub on_hide: Arc<dyn Fn() + Send + Sync>,
    pub on_hotkey_change: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub on_hotkey_suspend: Arc<dyn Fn(bool) + Send + Sync>,
    pub on_backdrop_change: BackdropChangeCallback,
    pub on_always_on_top_change: AlwaysOnTopChangeCallback,
    pub on_resize_client: Option<ResizeClientCallback>,
    pub on_residency_change: ResidencyChangeCallback,
    pub is_autostart_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set_autostart_enabled: Arc<dyn Fn(bool) -> Result<(), String> + Send + Sync>,
    pub resolve_volume_serial: VolumeSerialResolver,
    pub on_watch_dir: WatchDirCallback,
    pub ai_http_client: Option<Arc<dyn JsonHttpClient>>,
    pub has_ai_key: Arc<dyn Fn() -> bool + Send + Sync>,
    pub load_ai_key: LoadSecretCallback,
    pub save_ai_key: SaveSecretCallback,
}

impl Default for LauncherCallbacks {
    fn default() -> Self {
        Self {
            on_rescan: Arc::new(|| {}),
            on_hide: Arc::new(|| {}),
            on_hotkey_change: Arc::new(|_| true),
            on_hotkey_suspend: Arc::new(|_| {}),
            on_backdrop_change: Arc::new(|_, _| true),
            on_always_on_top_change: Arc::new(|_| {}),
            on_resize_client: None,
            on_residency_change: Arc::new(|_| {}),
            is_autostart_enabled: Arc::new(|| false),
            set_autostart_enabled: Arc::new(|_| Ok(())),
            resolve_volume_serial: Arc::new(|_| None),
            on_watch_dir: Arc::new(|_| {}),
            ai_http_client: None,
            has_ai_key: Arc::new(|| false),
            load_ai_key: Arc::new(|| None),
            save_ai_key: Arc::new(|_| Ok(())),
        }
    }
}

pub(super) enum ListRow {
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
    inspector_scroll_handle: ScrollHandle,
    engine: Arc<SlingEngine>,
    executor: Arc<dyn AppExecutor>,
    snapshot: Arc<IndexSnapshot>,
    callbacks: LauncherCallbacks,
    is_scanning: bool,
    native_dialog_count: usize,
    suppress_blur_until: Option<Instant>,
    config_dirty: bool,
    portable_root_label: SharedString,
    items: Vec<UiItem>,
    id_to_idx: HashMap<AppId, usize>,
    view_mode: ViewMode,
    filter: FilterTab,
    selected_idx: usize,
    show_inspector: bool,
    show_actions: bool,
    actions_anchor: Option<Point<Pixels>>,
    action_idx: usize,
    metadata_editor: Option<MetadataEditorState>,
    settings_modal: Option<SettingsModalState>,
    dark_mode: bool,
    ui_scale_percent: u16,
    font_size_px: u8,
    always_on_top: bool,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    residency_mode: ResidencyMode,
    layout_mode: LauncherLayoutMode,
    current_hotkey: String,
    last_window_size: (u32, u32),
    resize_gen: Arc<AtomicU64>,
    autostart_enabled: bool,
    has_ai_key: bool,
    ai_running: bool,
    status_toast: Option<(SharedString, bool)>,
    hotkey_capture_sub: Option<Subscription>,
    settings_subscriptions: Vec<Subscription>,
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
        let snapshot = engine.snapshot();
        let cfg = engine.config();
        let ui_scale_percent = cfg.ui_scale_percent.clamp(
            SlingConfig::MIN_SCALE_PERCENT,
            SlingConfig::MAX_SCALE_PERCENT,
        );
        let font_size_px = cfg
            .font_size_px
            .clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX);
        let always_on_top = cfg.always_on_top;
        appearance_ops::apply_theme_font_size(font_size_px, ui_scale_percent, window, cx);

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
                    this.actions_anchor = None;
                    this.scroll_handle.scroll_to_item(0);
                    this.reset_inspector_scroll();
                    this.sync_window_size(window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.confirm_current(window, cx);
                }
                _ => {}
            },
        );

        let focus_handle = cx.focus_handle();
        let focus_blur_sub = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.cancel_hotkey_recording(cx);
        });

        let blur_sub = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_hotkey_recording(cx);
            }
            let blur_suppressed = this.native_dialog_count > 0
                || this
                    .suppress_blur_until
                    .is_some_and(|until| Instant::now() < until);
            if !window.is_window_active()
                && this.metadata_editor.is_none()
                && this.settings_modal.is_none()
                && !blur_suppressed
            {
                this.show_actions = false;
                this.actions_anchor = None;
                this.dismiss_or_quit(cx);
            }
        });

        let portable_root_label = format_root_summary(&cfg);
        let (items, id_to_idx) = project_items(&snapshot, &engine);
        let initial_view_mode = if cfg.layout_mode == LauncherLayoutMode::Compact {
            ViewMode::SearchList
        } else {
            cfg.default_view
        };
        let init_scale = f32::from(ui_scale_percent) / 100.0;
        let init_w = BASE_WINDOW_WIDTH * init_scale;
        let init_h = match cfg.layout_mode {
            LauncherLayoutMode::Standard => BASE_WINDOW_HEIGHT * init_scale,
            LauncherLayoutMode::Compact => {
                compact_bar_logical_height(font_size_px, ui_scale_percent)
            }
        };

        Self {
            focus_handle,
            search_input,
            scroll_handle: ScrollHandle::new(),
            grid_scroll_handle: ScrollHandle::new(),
            inspector_scroll_handle: ScrollHandle::new(),
            engine,
            executor,
            snapshot,
            callbacks,
            is_scanning: true,
            native_dialog_count: 0,
            suppress_blur_until: None,
            config_dirty: false,
            portable_root_label,
            items,
            id_to_idx,
            view_mode: initial_view_mode,
            filter: FilterTab::All,
            selected_idx: 0,
            show_inspector: cfg.show_inspector,
            show_actions: false,
            actions_anchor: None,
            action_idx: 0,
            metadata_editor: None,
            settings_modal: None,
            dark_mode: cfg.theme != ThemePreference::Light,
            ui_scale_percent,
            font_size_px,
            always_on_top,
            backdrop: cfg.backdrop,
            window_opacity_percent: cfg.window_opacity_percent.clamp(
                SlingConfig::MIN_OPACITY_PERCENT,
                SlingConfig::MAX_OPACITY_PERCENT,
            ),
            residency_mode: cfg.residency_mode,
            layout_mode: cfg.layout_mode,
            current_hotkey: cfg.hotkey.clone(),
            last_window_size: (init_w.round() as u32, init_h.round() as u32),
            resize_gen: Arc::new(AtomicU64::new(0)),
            autostart_enabled: cfg.launch_at_startup,
            has_ai_key: false,
            ai_running: false,
            status_toast: None,
            hotkey_capture_sub: None,
            settings_subscriptions: Vec::new(),
            _subscriptions: vec![sub, focus_blur_sub, blur_sub],
        }
    }

    pub fn prepare_for_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_hotkey_recording(cx);
        self.flush_dirty_config_async(cx);
        self.show_actions = false;
        self.actions_anchor = None;
        self.settings_modal = None;
        self.settings_subscriptions.clear();
        self.metadata_editor = None;
        self.status_toast = None;
        self.filter = FilterTab::All;
        if self.layout_mode == LauncherLayoutMode::Compact {
            self.view_mode = ViewMode::SearchList;
        }
        self.selected_idx = 0;
        self.scroll_handle.scroll_to_item(0);
        self.reset_inspector_scroll();
        self.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Switches directly into Category Grid mode (used when summoned via tray "Grid" menu).
    pub fn enter_grid_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view_mode = ViewMode::CategoryGrid;
        self.show_actions = false;
        self.actions_anchor = None;
        self.selected_idx = 0;
        self.sync_window_size(window, cx);
        cx.notify();
    }

    pub(super) fn reset_inspector_scroll(&self) {
        self.inspector_scroll_handle
            .set_offset(point(px(0.0), px(0.0)));
    }

    pub(super) fn flush_dirty_config_async(&mut self, cx: &mut Context<Self>) {
        if !self.config_dirty {
            return;
        }
        self.config_dirty = false;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.flush_config();
            })
            .detach();
    }

    pub fn close_actions(&mut self, cx: &mut Context<Self>) {
        if self.show_actions {
            self.show_actions = false;
            self.actions_anchor = None;
            cx.notify();
        }
    }

    pub fn report_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.is_scanning = false;
        self.status_toast = Some((msg.into(), false));
        cx.notify();
    }

    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    pub(super) fn persist_config_change(
        &mut self,
        mutate: impl FnOnce(&mut sling_core::SlingConfig),
        cx: &mut Context<Self>,
    ) {
        self.engine.update_config_in_memory(mutate);
        self.config_dirty = false;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.flush_config();
            })
            .detach();
    }

    pub fn toggle_view_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view_mode = match self.view_mode {
            ViewMode::SearchList => ViewMode::CategoryGrid,
            ViewMode::CategoryGrid => ViewMode::SearchList,
        };
        self.show_actions = false;
        self.actions_anchor = None;
        self.selected_idx = 0;
        self.sync_window_size(window, cx);
        if self.layout_mode == LauncherLayoutMode::Standard {
            let next_view = self.view_mode;
            self.persist_config_change(|cfg| cfg.default_view = next_view, cx);
        }
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.show_inspector = !self.show_inspector;
        let show = self.show_inspector;
        self.persist_config_change(|cfg| cfg.show_inspector = show, cx);
        cx.notify();
    }

    pub fn select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.show_actions {
            return;
        }
        if self.selected_idx != idx {
            self.selected_idx = idx;
            self.reset_inspector_scroll();
            cx.notify();
        }
    }

    /// Selects a list item or grid card and opens the context actions menu directly (right-click).
    /// When `anchor` is `Some(pos)`, the menu follows the cursor with automatic viewport edge clamping;
    /// when `None`, it docks at the bottom-right footer trigger (`Ctrl+K`).
    pub fn open_context_menu_for(
        &mut self,
        selectable_idx: usize,
        anchor: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.selected_idx != selectable_idx {
            self.selected_idx = selectable_idx;
            self.reset_inspector_scroll();
        }
        self.show_actions = true;
        self.actions_anchor = anchor;
        self.action_idx = 0;
        cx.notify();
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

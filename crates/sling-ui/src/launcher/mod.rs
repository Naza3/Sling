mod actions;
mod ai_ops;
mod ai_secret;
mod appearance_ops;
mod callbacks;
mod category_ops;
mod chrome;
mod diagnostics_ops;
mod extensions_ops;
mod file_search_ops;
mod file_search_view;
mod focus_ops;
mod footer;
mod fullscreen_ops;
mod hotkey_ops;
mod keybindings;
mod list_view;
mod metadata_ops;
mod provider_cards;
mod query;
mod render;
mod roots_ops;
mod settings_ops;
mod update_install_ops;
mod update_ops;
mod update_state;
mod welcome_ops;
mod window_ops;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable, Pixels, Point,
    ScrollHandle, SharedString, Subscription, WeakEntity, Window,
    base::VirtualListScrollHandle,
    component::input::{InputEvent, InputState},
};
use sling_core::{
    AppExecutor, AppId, BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode,
    ResidencyMode, SlingConfig, ThemePreference, TransferProgressTracker, UiLanguage, ViewMode,
};
use sling_engine::{IndexSnapshot, SlingEngine};

pub use self::ai_ops::AiProbeUiState;
use self::ai_secret::AiSecretQueue;
pub use self::callbacks::LauncherCallbacks;
pub use self::category_ops::GridCategoryFilter;
use self::file_search_ops::FileSearchUiState;
use self::focus_ops::FocusDomain;
pub(crate) use self::footer::render_footer_update_pill;
pub use self::keybindings::*;
use self::query::project_items;
pub(crate) use self::update_state::{
    ActiveUpdateCheck, FooterUpdatePill, SidebarAboutBadge, UpdateCheckStatus, UpdateInstallState,
    UpdateUiState, format_update_error,
};
pub(crate) use self::window_ops::apply_theme_font_size;
use crate::{
    editor_modal::MetadataEditorState,
    i18n::{format_root_summary, strings},
    model::{FilterTab, UiItem},
    settings_window::SlingSettingsWindow,
    theme::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, compact_bar_logical_height},
    welcome_window::SlingWelcomeWindow,
};

pub(super) const MAX_RENDERED_ITEMS: usize = 80;

pub(super) enum ListRow {
    Heading(&'static str),
    Item {
        item_idx: usize,
        selectable_idx: usize,
        matched_indices: Vec<usize>,
    },
}

pub struct SlingLauncher {
    modal_focus_handle: FocusHandle,
    search_input: Entity<InputState>,
    active_search_placeholder: SharedString,
    list_scroll_handle: VirtualListScrollHandle,
    file_scroll_handle: ScrollHandle,
    grid_scroll_handle: ScrollHandle,
    grid_sidebar_scroll_handle: ScrollHandle,
    inspector_scroll_handle: ScrollHandle,
    engine: Arc<SlingEngine>,
    executor: Arc<dyn AppExecutor>,
    snapshot: Arc<IndexSnapshot>,
    callbacks: LauncherCallbacks,
    requested_icons: HashSet<AppId>,
    is_scanning: bool,
    native_dialog_count: usize,
    topmost_suspended_for_external: bool,
    suppress_blur_until: Option<Instant>,
    config_dirty: bool,
    has_portable_roots: bool,
    portable_root_label: SharedString,
    items: Vec<UiItem>,
    id_to_idx: HashMap<AppId, usize>,
    view_mode: ViewMode,
    pre_fullscreen_view_mode: Option<ViewMode>,
    is_fullscreen: bool,
    fullscreen_show_inspector: bool,
    last_grid_cols: usize,
    filter: FilterTab,
    grid_category_filter: GridCategoryFilter,
    selected_idx: usize,
    show_inspector: bool,
    show_actions: bool,
    actions_anchor: Option<Point<Pixels>>,
    action_idx: usize,
    metadata_editor: Option<MetadataEditorState>,
    settings_window: Option<(AnyWindowHandle, WeakEntity<SlingSettingsWindow>)>,
    welcome_window: Option<(AnyWindowHandle, WeakEntity<SlingWelcomeWindow>)>,
    dark_mode: bool,
    ui_scale_percent: u16,
    font_size_px: u8,
    always_on_top: bool,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    residency_mode: ResidencyMode,
    layout_mode: LauncherLayoutMode,
    deduplication_policy: DeduplicationPolicy,
    language_pref: LanguagePreference,
    lang: UiLanguage,
    current_hotkey: String,
    file_search_state: FileSearchUiState,
    file_search_gen: Arc<AtomicU64>,
    last_window_size: (u32, u32),
    resize_gen: Arc<AtomicU64>,
    backdrop_gen: Arc<AtomicU64>,
    settings_backdrop_gen: Arc<AtomicU64>,
    welcome_backdrop_gen: Arc<AtomicU64>,
    topmost_gen: Arc<AtomicU64>,
    focus_gen: Arc<AtomicU64>,
    autostart_enabled: bool,
    has_ai_key: bool,
    ai_running: bool,
    ai_probe_gen: u64,
    ai_secret_queue: AiSecretQueue,
    ai_probe_state: AiProbeUiState,
    update_state: UpdateUiState,
    active_update_check: Option<ActiveUpdateCheck>,
    update_download_tracker: Option<Arc<TransferProgressTracker>>,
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
        let language_pref = cfg.language;
        let lang = language_pref.resolve(&callbacks.system_locale);
        window_ops::apply_theme_font_size(font_size_px, ui_scale_percent, window, cx);

        let initial_placeholder = if cfg.layout_mode == LauncherLayoutMode::Compact {
            ""
        } else {
            strings(lang).search_placeholder
        };
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(initial_placeholder));
        search_input.update(cx, |input, cx| input.focus(window, cx));

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.selected_idx = 0;
                    this.show_actions = false;
                    this.actions_anchor = None;
                    this.reset_list_scroll();
                    this.reset_inspector_scroll();
                    let q = this.query(cx);
                    this.sync_file_search_for_query(&q, cx);
                    this.sync_window_size(window, cx);
                    cx.notify();
                }
            },
        );

        let search_focus_handle = search_input.focus_handle(cx);
        let search_blur_sub = cx.on_blur(&search_focus_handle, window, |this, window, cx| {
            // Self-heal any unexpected focus drift while in MainSearch (e.g. BaseInput's outer
            // frame_focus_handle trap on right/middle click or clear-button drag-cancel).
            // Checking `!is_search_input_focused` avoids false triggers when the OS window blurs.
            if this.focus_domain() == FocusDomain::MainSearch
                && !this.is_search_input_focused(window, cx)
            {
                this.focus_search_input(window, cx);
            }
        });

        let focus_lost_sub = cx.on_focus_lost(window, |this, window, cx| {
            this.reconcile_focus(window, cx);
        });

        let modal_focus_handle = cx.focus_handle();

        let blur_sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                if this.topmost_suspended_for_external {
                    this.topmost_suspended_for_external = false;
                    if (this.always_on_top || this.is_fullscreen) && this.native_dialog_count == 0 {
                        this.schedule_always_on_top_sync(true, cx);
                    }
                }
                this.reconcile_focus(window, cx);
                return;
            }
            let blur_suppressed = this.native_dialog_count > 0
                || this
                    .suppress_blur_until
                    .is_some_and(|until| Instant::now() < until);
            if this.metadata_editor.is_none() && !blur_suppressed {
                this.show_actions = false;
                this.actions_anchor = None;
                if this.is_settings_open() || this.is_welcome_open() {
                    // Auxiliary studio window owns the user session; hide Launcher without quitting OnDemand.
                    this.hide_for_settings(cx);
                } else {
                    this.dismiss_or_quit(cx);
                }
            }
        });

        let appearance_sub = cx.observe_window_appearance(window, |this, _, cx| {
            // Re-assert Sling's configured DWM dark/light backdrop after `gpui-fast-windows`
            // responds to Windows `WM_SETTINGCHANGE` (`ImmersiveColorSet`).
            this.schedule_backdrop_sync(cx);
        });

        let has_portable_roots = !cfg.portable_roots.is_empty();
        let portable_root_label = format_root_summary(&cfg, lang);
        let (items, id_to_idx) = project_items(&snapshot, &engine, &cfg.categories, lang);
        let is_fullscreen = cfg.layout_mode.is_fullscreen();
        let initial_view_mode = if is_fullscreen {
            ViewMode::CategoryGrid
        } else if cfg.layout_mode == LauncherLayoutMode::Compact {
            ViewMode::SearchList
        } else {
            cfg.default_view
        };
        let init_scale = f32::from(ui_scale_percent) / 100.0;
        let init_w = BASE_WINDOW_WIDTH * init_scale;
        let init_h = match cfg.layout_mode {
            LauncherLayoutMode::Standard | LauncherLayoutMode::Fullscreen => {
                BASE_WINDOW_HEIGHT * init_scale
            }
            LauncherLayoutMode::Compact => {
                compact_bar_logical_height(font_size_px, ui_scale_percent)
            }
        };

        let initial_scanning = snapshot.entries.is_empty();
        Self {
            modal_focus_handle,
            search_input,
            active_search_placeholder: SharedString::new_static(initial_placeholder),
            list_scroll_handle: VirtualListScrollHandle::new(),
            file_scroll_handle: ScrollHandle::new(),
            grid_scroll_handle: ScrollHandle::new(),
            grid_sidebar_scroll_handle: ScrollHandle::new(),
            inspector_scroll_handle: ScrollHandle::new(),
            engine,
            executor,
            snapshot,
            callbacks,
            requested_icons: HashSet::new(),
            is_scanning: initial_scanning,
            native_dialog_count: 0,
            topmost_suspended_for_external: false,
            suppress_blur_until: None,
            config_dirty: false,
            has_portable_roots,
            portable_root_label,
            items,
            id_to_idx,
            view_mode: initial_view_mode,
            pre_fullscreen_view_mode: None,
            is_fullscreen,
            fullscreen_show_inspector: false,
            last_grid_cols: 1,
            filter: FilterTab::All,
            grid_category_filter: GridCategoryFilter::All,
            selected_idx: 0,
            show_inspector: cfg.show_inspector,
            show_actions: false,
            actions_anchor: None,
            action_idx: 0,
            metadata_editor: None,
            settings_window: None,
            welcome_window: None,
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
            deduplication_policy: cfg.deduplication_policy,
            language_pref,
            lang,
            current_hotkey: cfg.hotkey.clone(),
            file_search_state: FileSearchUiState::Inactive,
            file_search_gen: Arc::new(AtomicU64::new(0)),
            last_window_size: (init_w.round() as u32, init_h.round() as u32),
            resize_gen: Arc::new(AtomicU64::new(0)),
            backdrop_gen: Arc::new(AtomicU64::new(0)),
            settings_backdrop_gen: Arc::new(AtomicU64::new(0)),
            welcome_backdrop_gen: Arc::new(AtomicU64::new(0)),
            topmost_gen: Arc::new(AtomicU64::new(0)),
            focus_gen: Arc::new(AtomicU64::new(0)),
            autostart_enabled: cfg.launch_at_startup,
            has_ai_key: false,
            ai_running: false,
            ai_probe_gen: 0,
            ai_secret_queue: AiSecretQueue::new(),
            ai_probe_state: AiProbeUiState::Idle,
            update_state: UpdateUiState::default(),
            active_update_check: None,
            update_download_tracker: None,
            status_toast: None,
            _subscriptions: vec![
                sub,
                search_blur_sub,
                focus_lost_sub,
                blur_sub,
                appearance_sub,
            ],
        }
    }

    pub fn prepare_for_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_dirty_config_async(cx);
        self.show_actions = false;
        self.actions_anchor = None;
        self.metadata_editor = None;
        self.status_toast = None;
        self.filter = FilterTab::All;
        self.grid_category_filter = GridCategoryFilter::All;
        self.topmost_suspended_for_external = false;
        self.pre_fullscreen_view_mode = None;
        self.is_fullscreen = self.layout_mode.is_fullscreen();
        self.fullscreen_show_inspector = false;
        if self.is_fullscreen {
            self.view_mode = ViewMode::CategoryGrid;
        } else if self.layout_mode == LauncherLayoutMode::Compact {
            self.view_mode = ViewMode::SearchList;
        } else {
            self.view_mode = self.engine.config().default_view;
        }
        self.selected_idx = 0;
        self.file_search_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.file_search_state = FileSearchUiState::Inactive;
        self.reset_list_scroll();
        self.reset_inspector_scroll();
        self.sync_search_placeholder(window, cx);
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus_search_input(window, cx);
        cx.notify();
    }

    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    pub fn is_fullscreen(&self) -> bool {
        self.is_fullscreen
    }

    pub fn is_settings_open(&self) -> bool {
        self.settings_window.is_some()
    }

    pub fn settings_window_handle(&self) -> Option<AnyWindowHandle> {
        self.settings_window.as_ref().map(|(h, _)| *h)
    }

    pub fn is_welcome_open(&self) -> bool {
        self.welcome_window.is_some()
    }

    pub fn welcome_window_handle(&self) -> Option<AnyWindowHandle> {
        self.welcome_window.as_ref().map(|(h, _)| *h)
    }

    pub(crate) fn engine_config(&self) -> SlingConfig {
        self.engine.config()
    }

    pub(crate) fn dark_mode(&self) -> bool {
        self.dark_mode
    }

    pub(crate) fn has_ai_key(&self) -> bool {
        self.has_ai_key
    }

    pub(crate) fn has_open_overlay(&self) -> bool {
        self.show_actions || self.metadata_editor.is_some()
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
}

impl Focusable for SlingLauncher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search_input.focus_handle(cx)
    }
}

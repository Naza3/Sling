mod chrome;
mod ops;
mod previews;
mod shell;
mod step_appearance;
mod step_layout;
mod step_ready;
mod step_sources;
mod step_welcome;
mod wireframes;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable, ScrollHandle,
    SharedString, Subscription, Window,
    component::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
};
use sling_core::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, PortableRoot,
    ResidencyMode, SlingConfig, StorageMode, UiLanguage,
};

use crate::{i18n::strings, launcher::SlingLauncher};

/// Base logical dimensions for the borderless Welcome Studio dialog at 100% scale.
pub const WELCOME_WINDOW_WIDTH: f32 = 800.0;
pub const WELCOME_WINDOW_HEIGHT: f32 = 540.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WelcomeStep {
    #[default]
    Welcome,
    Appearance,
    LaunchStyle,
    Portable,
    Ready,
}

impl WelcomeStep {
    pub const ALL: [Self; 5] = [
        Self::Welcome,
        Self::Appearance,
        Self::LaunchStyle,
        Self::Portable,
        Self::Ready,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Welcome => 0,
            Self::Appearance => 1,
            Self::LaunchStyle => 2,
            Self::Portable => 3,
            Self::Ready => 4,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            Self::Welcome => None,
            Self::Appearance => Some(Self::Welcome),
            Self::LaunchStyle => Some(Self::Appearance),
            Self::Portable => Some(Self::LaunchStyle),
            Self::Ready => Some(Self::Portable),
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Appearance),
            Self::Appearance => Some(Self::LaunchStyle),
            Self::LaunchStyle => Some(Self::Portable),
            Self::Portable => Some(Self::Ready),
            Self::Ready => None,
        }
    }

    pub(super) fn dom_id(self) -> &'static str {
        match self {
            Self::Welcome => "welcome-step-dot-0",
            Self::Appearance => "welcome-step-dot-1",
            Self::LaunchStyle => "welcome-step-dot-2",
            Self::Portable => "welcome-step-dot-3",
            Self::Ready => "welcome-step-dot-4",
        }
    }

    pub(super) fn label(self, t: &'static crate::i18n::Strings) -> &'static str {
        match self {
            Self::Welcome => t.welcome_step_welcome,
            Self::Appearance => t.welcome_step_appearance,
            Self::LaunchStyle => t.welcome_step_layout,
            Self::Portable => t.welcome_step_sources,
            Self::Ready => t.welcome_step_ready,
        }
    }
}

pub struct SlingWelcomeWindow {
    pub(super) launcher: Entity<SlingLauncher>,
    pub(super) launcher_window: AnyWindowHandle,
    pub(super) focus_handle: FocusHandle,
    pub(super) step: WelcomeStep,
    pub(super) pending_snapshot: Option<WelcomeRenderSnapshot>,
    pub(super) recording_hotkey: bool,
    pub(super) hotkey_hint: Option<SharedString>,
    pub(super) hotkey_capture_sub: Option<Subscription>,
    pub(super) root_path_input: Entity<InputState>,
    pub(super) root_label_input: Entity<InputState>,
    pub(super) opacity_slider: Entity<SliderState>,
    pub(super) stage_scroll: ScrollHandle,
    pub(super) portable_scroll: ScrollHandle,
    pub(super) closing: bool,
    pub(super) open_settings_after_close: bool,
    pub(super) reveal_launcher_after_close: bool,
    _subscriptions: Vec<Subscription>,
}

impl SlingWelcomeWindow {
    pub(crate) fn new(
        launcher: Entity<SlingLauncher>,
        launcher_window: AnyWindowHandle,
        initial_snapshot: WelcomeRenderSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lang = initial_snapshot.lang;
        let opacity_pct = initial_snapshot.window_opacity_percent;
        let font_px = initial_snapshot.font_size_px;
        let ui_scale = initial_snapshot.ui_scale_percent;
        crate::launcher::apply_theme_font_size(font_px, ui_scale, window, cx);
        let t = strings(lang);

        let root_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_path_placeholder));
        let root_label_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.roots_label_placeholder));
        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(SlingConfig::MIN_OPACITY_PERCENT))
                .max(f32::from(SlingConfig::MAX_OPACITY_PERCENT))
                .step(1.0)
                .default_value(f32::from(opacity_pct))
        });

        let opacity_sub = cx.subscribe_in(
            &opacity_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(val) => {
                    this.apply_opacity_live(val.start().round() as u8, cx);
                }
                SliderEvent::Release(val) => {
                    this.apply_opacity(val.start().round() as u8, window, cx);
                }
            },
        );
        let launcher_obs = cx.observe(&launcher, |_, _, cx| {
            cx.notify();
        });
        let appearance_sub = cx.observe_window_appearance(window, |this, _, cx| {
            this.sync_welcome_backdrop_only(cx);
        });
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_hotkey_recording(cx);
            }
        });
        let focus_handle = cx.focus_handle();
        let blur_sub = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.cancel_hotkey_recording(cx);
        });

        let weak_self = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak_self.update(cx, |this, cx| {
                this.finalize_on_close(window, cx);
            });
            true
        });

        window.focus(&focus_handle, cx);

        Self {
            launcher,
            launcher_window,
            focus_handle,
            step: WelcomeStep::Welcome,
            pending_snapshot: Some(initial_snapshot),
            recording_hotkey: false,
            hotkey_hint: None,
            hotkey_capture_sub: None,
            root_path_input,
            root_label_input,
            opacity_slider,
            stage_scroll: ScrollHandle::new(),
            portable_scroll: ScrollHandle::new(),
            closing: false,
            open_settings_after_close: false,
            reveal_launcher_after_close: true,
            _subscriptions: vec![
                opacity_sub,
                launcher_obs,
                appearance_sub,
                activation_sub,
                blur_sub,
            ],
        }
    }

    pub fn current_step(&self) -> WelcomeStep {
        self.step
    }
}

impl Focusable for SlingWelcomeWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Snapshot of live launcher preferences & indexing progress read once per Welcome frame.
pub(crate) struct WelcomeRenderSnapshot {
    pub storage_mode: StorageMode,
    pub portable_roots: Vec<PortableRoot>,
    pub indexed_app_count: usize,
    pub is_scanning: bool,
    pub autostart_on: bool,
    pub dark_mode: bool,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub backdrop: BackdropStyle,
    pub window_opacity_percent: u8,
    pub residency_mode: ResidencyMode,
    pub layout_mode: LauncherLayoutMode,
    pub deduplication_policy: DeduplicationPolicy,
    pub language_pref: LanguagePreference,
    pub lang: UiLanguage,
    pub current_hotkey: String,
    pub status_toast: Option<(SharedString, bool)>,
}

use std::path::Path;
use std::sync::Arc;

use sling_core::{
    AppId, BackdropStyle, FileSearchBackend, JsonHttpClient, ResidencyMode, SettingsWindowBounds,
    UiLanguage, UpdateInstaller,
};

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

/// Language change callback injected by `apps/sling` (keeps native tray menu synced).
pub type LanguageChangeCallback = Arc<dyn Fn(UiLanguage) + Send + Sync>;

/// Encrypted secret save callback injected by `apps/sling` (DPAPI on Windows).
pub type SaveSecretCallback = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Encrypted secret loader callback injected by `apps/sling`.
pub type LoadSecretCallback = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// Live logical client-area resize hook injected by `apps/sling` (bypasses stale GPUI frame cache).
pub type ResizeClientCallback = Arc<dyn Fn(f32, f32) + Send + Sync>;

/// Enters edge-to-edge full-monitor Launchpad mode covering the cursor monitor taskbar.
pub type EnterFullscreenCallback = Arc<dyn Fn() + Send + Sync>;

/// Exits full-monitor Launchpad mode and restores rounded floating palette bounds `(w, h, full_h, always_on_top)`.
pub type ExitFullscreenCallback = Arc<dyn Fn(f32, f32, f32, bool) + Send + Sync>;

/// Win32 keyboard focus guard callback injected by `apps/sling` (`ensure_keyboard_focus` / `focus_if_visible`).
pub type WindowFocusCallback = Arc<dyn Fn() + Send + Sync>;

/// On-demand background icon extraction request hook injected by `apps/sling`.
pub type IconRequestCallback = Arc<dyn Fn(Vec<AppId>) + Send + Sync>;

/// Captures the standalone Settings window's native handle on creation (applies icon & rounded corners).
pub type SettingsWindowCreatedCallback = Arc<dyn Fn(&gpui_kit::Window) + Send + Sync>;

/// Applies DWM backdrop, restores/clamps persisted multi-monitor bounds, and shows the Settings window.
pub type SettingsWindowRevealCallback =
    Arc<dyn Fn(BackdropStyle, bool, Option<SettingsWindowBounds>) + Send + Sync>;

/// Applies DWM/WCA backdrop, centers on the cursor monitor at `(logical_w, logical_h)`, and shows the Welcome Studio window.
pub type WelcomeWindowRevealCallback = Arc<dyn Fn(BackdropStyle, bool, f32, f32) + Send + Sync>;

/// Reads authoritative physical screen-space bounds (`GetWindowPlacement` / `GetWindowRect`) of
/// the standalone Settings window for persistence across restarts.
pub type SettingsWindowBoundsReader = Arc<dyn Fn() -> Option<SettingsWindowBounds> + Send + Sync>;

/// Host callbacks injected by `apps/sling` (keeps `sling-ui` decoupled from `sling-win`).
pub struct LauncherCallbacks {
    pub system_locale: String,
    pub on_rescan: Arc<dyn Fn() + Send + Sync>,
    pub on_hide: Arc<dyn Fn() + Send + Sync>,
    pub on_hotkey_change: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub on_hotkey_suspend: Arc<dyn Fn(bool) + Send + Sync>,
    pub on_backdrop_change: BackdropChangeCallback,
    pub on_always_on_top_change: AlwaysOnTopChangeCallback,
    pub on_resize_client: Option<ResizeClientCallback>,
    pub on_enter_fullscreen: Option<EnterFullscreenCallback>,
    pub on_exit_fullscreen: Option<ExitFullscreenCallback>,
    pub on_ensure_keyboard_focus: WindowFocusCallback,
    pub on_focus_window: WindowFocusCallback,
    pub on_settings_window_created: Option<SettingsWindowCreatedCallback>,
    pub on_settings_window_reveal: Option<SettingsWindowRevealCallback>,
    pub on_settings_window_focus: Option<WindowFocusCallback>,
    pub on_settings_window_backdrop: Option<BackdropChangeCallback>,
    pub on_settings_window_read_bounds: Option<SettingsWindowBoundsReader>,
    pub on_settings_window_closed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_welcome_window_created: Option<SettingsWindowCreatedCallback>,
    pub on_welcome_window_reveal: Option<WelcomeWindowRevealCallback>,
    pub on_welcome_window_focus: Option<WindowFocusCallback>,
    pub on_welcome_window_backdrop: Option<BackdropChangeCallback>,
    pub on_welcome_window_closed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_reveal_launcher: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Whether the host OS supports frame-preserving native glass on standard resizable windows
    /// (Windows 11 22H2+ DWM system backdrops). When `false` (Windows 10), Settings renders opaque.
    pub settings_glass_supported: bool,
    pub on_residency_change: ResidencyChangeCallback,
    pub on_language_change: LanguageChangeCallback,
    pub is_autostart_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set_autostart_enabled: Arc<dyn Fn(bool) -> Result<(), String> + Send + Sync>,
    pub resolve_volume_serial: VolumeSerialResolver,
    pub on_watch_dir: WatchDirCallback,
    pub on_request_icons: IconRequestCallback,
    pub file_search_backend: Option<Arc<dyn FileSearchBackend>>,
    pub ai_http_client: Option<Arc<dyn JsonHttpClient>>,
    pub update_http_client: Option<Arc<dyn JsonHttpClient>>,
    pub update_installer: Option<Arc<dyn UpdateInstaller>>,
    pub on_quit_for_update: Option<Arc<dyn Fn() + Send + Sync>>,
    pub has_ai_key: Arc<dyn Fn() -> bool + Send + Sync>,
    pub load_ai_key: LoadSecretCallback,
    pub save_ai_key: SaveSecretCallback,
}

impl Default for LauncherCallbacks {
    fn default() -> Self {
        Self {
            system_locale: "zh-CN".to_string(),
            on_rescan: Arc::new(|| {}),
            on_hide: Arc::new(|| {}),
            on_hotkey_change: Arc::new(|_| true),
            on_hotkey_suspend: Arc::new(|_| {}),
            on_backdrop_change: Arc::new(|_, _| true),
            on_always_on_top_change: Arc::new(|_| {}),
            on_resize_client: None,
            on_enter_fullscreen: None,
            on_exit_fullscreen: None,
            on_ensure_keyboard_focus: Arc::new(|| {}),
            on_focus_window: Arc::new(|| {}),
            on_settings_window_created: None,
            on_settings_window_reveal: None,
            on_settings_window_focus: None,
            on_settings_window_backdrop: None,
            on_settings_window_read_bounds: None,
            on_settings_window_closed: None,
            on_welcome_window_created: None,
            on_welcome_window_reveal: None,
            on_welcome_window_focus: None,
            on_welcome_window_backdrop: None,
            on_welcome_window_closed: None,
            on_reveal_launcher: None,
            settings_glass_supported: true,
            on_residency_change: Arc::new(|_| {}),
            on_language_change: Arc::new(|_| {}),
            is_autostart_enabled: Arc::new(|| false),
            set_autostart_enabled: Arc::new(|_| Ok(())),
            resolve_volume_serial: Arc::new(|_| None),
            on_watch_dir: Arc::new(|_| {}),
            on_request_icons: Arc::new(|_| {}),
            file_search_backend: None,
            ai_http_client: None,
            update_http_client: None,
            update_installer: None,
            on_quit_for_update: None,
            has_ai_key: Arc::new(|| false),
            load_ai_key: Arc::new(|| None),
            save_ai_key: Arc::new(|_| Ok(())),
        }
    }
}

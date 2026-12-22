use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use sling_core::{AppId, FileSearchBackend, JsonHttpClient, SecretStore as _, UpdateInstaller};
use sling_engine::SlingEngine;
use sling_ui::LauncherCallbacks;
use sling_win::{
    DpapiSecretStore, EverythingClient, NativeWindowHandle, WinHttpClient, WinShellHost,
    WinUpdateInstaller, is_autostart_enabled, set_autostart_enabled, volume_serial_for_path,
};

use crate::runtime::{AsyncFlag, AsyncSignalQueue, IDLE_TRIM_AFTER_HIDE, IdleMemoryCompactor};
use crate::shell_loop::initial_logical_size;
use crate::startup::WatcherState;

const AI_API_KEY_SECRET_NAME: &str = "ai_api_key";

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_launcher_callbacks(
    system_locale: String,
    engine: &Arc<SlingEngine>,
    native_hwnd_slot: &Arc<Mutex<Option<NativeWindowHandle>>>,
    hwnd_is_fullscreen: &Arc<AtomicBool>,
    rescan_signal: &Arc<AsyncFlag>,
    manual_rescan: &Arc<AtomicBool>,
    idle_trim: &IdleMemoryCompactor,
    shell_host: &Option<Arc<WinShellHost>>,
    watcher_state: &Arc<Mutex<WatcherState>>,
    icon_request_queue: &Arc<AsyncSignalQueue<Vec<AppId>>>,
) -> LauncherCallbacks {
    let trigger_signal = Arc::clone(rescan_signal);
    let manual_trigger = Arc::clone(manual_rescan);
    let hide_slot = Arc::clone(native_hwnd_slot);
    let hide_fs = Arc::clone(hwnd_is_fullscreen);
    let hide_engine = Arc::clone(engine);
    let hide_trim = idle_trim.clone();
    let backdrop_slot = Arc::clone(native_hwnd_slot);
    let topmost_slot = Arc::clone(native_hwnd_slot);
    let resize_slot = Arc::clone(native_hwnd_slot);
    let enter_fs_slot = Arc::clone(native_hwnd_slot);
    let enter_fs_flag = Arc::clone(hwnd_is_fullscreen);
    let exit_fs_slot = Arc::clone(native_hwnd_slot);
    let exit_fs_flag = Arc::clone(hwnd_is_fullscreen);
    let ensure_focus_slot = Arc::clone(native_hwnd_slot);
    let focus_window_slot = Arc::clone(native_hwnd_slot);
    let host_for_hk = shell_host.clone();
    let host_for_hk_suspend = shell_host.clone();
    let host_for_residency = shell_host.clone();
    let host_for_lang = shell_host.clone();
    let watcher_for_cb = Arc::clone(watcher_state);
    let icon_req_tx = Arc::clone(icon_request_queue);
    let secret_store = Arc::new(DpapiSecretStore::new(&engine.paths().root_dir));
    let secret_has = Arc::clone(&secret_store);
    let secret_load = Arc::clone(&secret_store);
    let secret_save = Arc::clone(&secret_store);
    let http_client: Arc<dyn JsonHttpClient> = Arc::new(WinHttpClient::new());
    let file_search: Arc<dyn FileSearchBackend> = Arc::new(EverythingClient::new());
    let update_installer: Arc<dyn UpdateInstaller> = Arc::new(WinUpdateInstaller::new());

    LauncherCallbacks {
        system_locale,
        on_rescan: Arc::new(move || {
            manual_trigger.store(true, Ordering::SeqCst);
            trigger_signal.trigger();
        }),
        on_hide: Arc::new(move || {
            if let Ok(guard) = hide_slot.lock()
                && let Some(hwnd) = *guard
            {
                hwnd.hide();
                if hide_fs.swap(false, Ordering::SeqCst) {
                    let (w, h, _) = initial_logical_size(&hide_engine.config());
                    hwnd.shrink_hidden_to_floating(w, h);
                }
                hide_trim.schedule(IDLE_TRIM_AFTER_HIDE);
            }
        }),
        on_hotkey_change: Arc::new(move |spec| {
            host_for_hk
                .as_ref()
                .is_some_and(|host| host.update_hotkey(spec))
        }),
        on_hotkey_suspend: Arc::new(move |suspended| {
            if let Some(host) = host_for_hk_suspend.as_ref() {
                host.set_hotkey_suspended(suspended);
            }
        }),
        on_backdrop_change: Arc::new(move |style, dark| {
            if let Ok(guard) = backdrop_slot.lock()
                && let Some(hwnd) = *guard
            {
                return hwnd.apply_backdrop_forced(style, dark);
            }
            true
        }),
        on_always_on_top_change: Arc::new(move |enabled| {
            if let Ok(guard) = topmost_slot.lock()
                && let Some(hwnd) = *guard
            {
                hwnd.set_always_on_top(enabled);
            }
        }),
        on_resize_client: Some(Arc::new(move |w, h| {
            if let Ok(guard) = resize_slot.lock()
                && let Some(hwnd) = *guard
                && hwnd.is_visible()
            {
                hwnd.resize_client_logical(w, h);
            }
        })),
        on_enter_fullscreen: Some(Arc::new(move || {
            if let Ok(guard) = enter_fs_slot.lock()
                && let Some(hwnd) = *guard
                && hwnd.is_visible()
            {
                enter_fs_flag.store(true, Ordering::SeqCst);
                hwnd.position_fullscreen_on_cursor_monitor();
            }
        })),
        on_exit_fullscreen: Some(Arc::new(move |w, h, full_h, always_on_top| {
            if let Ok(guard) = exit_fs_slot.lock()
                && let Some(hwnd) = *guard
                && hwnd.is_visible()
            {
                exit_fs_flag.store(false, Ordering::SeqCst);
                hwnd.restore_floating_on_cursor_monitor(w, h, full_h, always_on_top);
            }
        })),
        on_ensure_keyboard_focus: Arc::new(move || {
            if let Ok(guard) = ensure_focus_slot.lock()
                && let Some(hwnd) = *guard
            {
                let _ = hwnd.ensure_keyboard_focus();
            }
        }),
        on_focus_window: Arc::new(move || {
            if let Ok(guard) = focus_window_slot.lock()
                && let Some(hwnd) = *guard
            {
                let _ = hwnd.focus_if_visible();
            }
        }),
        on_residency_change: Arc::new(move |mode| {
            if let Some(host) = host_for_residency.as_ref() {
                host.set_tray_visible(mode.shows_tray());
            }
        }),
        on_language_change: Arc::new(move |lang| {
            if let Some(host) = host_for_lang.as_ref() {
                host.set_language(lang);
            }
        }),
        is_autostart_enabled: Arc::new(is_autostart_enabled),
        set_autostart_enabled: Arc::new(|enabled| {
            set_autostart_enabled(enabled).map_err(|e| e.to_string())
        }),
        resolve_volume_serial: Arc::new(volume_serial_for_path),
        on_watch_dir: Arc::new(move |dir| {
            WatcherState::watch_or_queue(&watcher_for_cb, dir);
        }),
        on_request_icons: Arc::new(move |ids| {
            if !ids.is_empty() {
                icon_req_tx.push(ids);
            }
        }),
        file_search_backend: Some(file_search),
        ai_http_client: Some(Arc::clone(&http_client)),
        update_http_client: Some(http_client),
        update_installer: Some(update_installer),
        on_quit_for_update: None,
        has_ai_key: Arc::new(move || secret_has.has_secret(AI_API_KEY_SECRET_NAME)),
        load_ai_key: Arc::new(move || {
            secret_load
                .load_secret(AI_API_KEY_SECRET_NAME)
                .ok()
                .flatten()
        }),
        save_ai_key: Arc::new(move |val| {
            secret_save
                .save_secret(AI_API_KEY_SECRET_NAME, val)
                .map_err(|e| e.to_string())
        }),
    }
}

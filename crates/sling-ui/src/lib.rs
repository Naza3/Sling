//! Linear x Raycast styled GPUI presentation layer for Sling.

mod actions_popover;
mod assets;
mod editor_modal;
mod grid_view;
mod hotkey_capture;
mod i18n;
mod inspector;
mod launcher;
mod launchpad_view;
mod model;
mod settings_window;
mod theme;
mod uninstall_modal;
mod welcome_window;
mod widgets;

pub use assets::SlingAssets;
pub use launcher::{LauncherCallbacks, SlingLauncher, bind_keys};
pub use model::AppActionKind;
pub use settings_window::{SettingsTab, SlingSettingsWindow};
pub use theme::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, compact_bar_logical_height, gpui_backdrop};
pub use welcome_window::{
    SlingWelcomeWindow, WELCOME_WINDOW_HEIGHT, WELCOME_WINDOW_WIDTH, WelcomeStep,
};

#[cfg(test)]
mod tests {
    #[test]
    fn gpui_kit_fast_backend_is_enabled() {
        const {
            assert!(
                gpui_kit::GPUI_FAST,
                "Sling must build with gpui-kit's gpui-fast backend enabled"
            );
        }
    }
}

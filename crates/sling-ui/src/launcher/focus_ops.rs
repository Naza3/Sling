use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{App, Context, Focusable as _, Window};

use super::SlingLauncher;
use crate::settings_modal::SettingsTab;

/// Authoritative focus domain for `SlingLauncher` (Single Focus Authority).
///
/// Every UI state maps deterministically to one domain so GPUI focus and Win32 keyboard focus
/// (`GetFocus() == hwnd`) never drift into a focus black hole or dangling handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FocusDomain {
    /// Main launcher (SearchList or CategoryGrid, Standard or Compact) — `search_input` is the
    /// sole valid keyboard focus owner.
    MainSearch,
    /// Settings modal active tab (`General` / `Extensions` / `Ai` / `About`).
    Settings(SettingsTab),
    /// Settings global-hotkey recorder armed — modal container holds focus so keystrokes never
    /// leak into text boxes.
    HotkeyRecorder,
    /// Metadata (aliases / category) editor modal.
    MetadataEditor,
}

impl SlingLauncher {
    /// Returns the authoritative focus domain for the current UI mode.
    pub(super) fn focus_domain(&self) -> FocusDomain {
        if let Some(modal) = &self.settings_modal {
            if modal.recording_hotkey {
                FocusDomain::HotkeyRecorder
            } else {
                FocusDomain::Settings(modal.active_tab)
            }
        } else if self.metadata_editor.is_some() {
            FocusDomain::MetadataEditor
        } else {
            FocusDomain::MainSearch
        }
    }

    /// Returns `true` when the main search input's inner text-input handle (the one that installs
    /// GPUI's `EntityInputHandler` and Windows IMM32 IME context) currently holds GPUI focus.
    pub fn is_search_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_input.focus_handle(cx).is_focused(window)
    }

    /// Focuses the main search input's inner text handle (skipping redundant cursor-blink
    /// restarts if already focused) and schedules a coalesced Win32 keyboard focus check.
    pub(crate) fn focus_search_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_search_input_focused(window, cx) {
            self.search_input
                .update(cx, |input, cx| input.focus(window, cx));
        }
        self.schedule_ensure_keyboard_focus(cx);
    }

    /// Focuses the active modal container handle (`modal_focus_handle`) so modal shortcuts (`Esc`,
    /// `Ctrl+,`) stay alive even on input-less tabs (`About`) or during hotkey recording.
    pub(crate) fn focus_modal_container(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.modal_focus_handle.is_focused(window) {
            window.focus(&self.modal_focus_handle, cx);
        }
        self.schedule_ensure_keyboard_focus(cx);
    }

    /// Reconciles GPUI focus with the current `FocusDomain` invariant and verifies Win32 keyboard
    /// focus. Preserves an already-valid focus inside modals while healing any drift or dangling
    /// focus (e.g. unmounted tab inputs, disabled sliders, `BaseInput` frame-focus traps, or
    /// window re-activation).
    pub(super) fn reconcile_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focus_domain() {
            FocusDomain::MainSearch => {
                self.focus_search_input(window, cx);
            }
            FocusDomain::HotkeyRecorder | FocusDomain::Settings(SettingsTab::About) => {
                self.focus_modal_container(window, cx);
            }
            FocusDomain::Settings(SettingsTab::General) => {
                let valid = self.modal_focus_handle.is_focused(window)
                    || self.settings_modal.as_ref().is_some_and(|modal| {
                        modal.root_path_input.focus_handle(cx).is_focused(window)
                            || modal.root_label_input.focus_handle(cx).is_focused(window)
                    });
                if !valid {
                    window.focus(&self.modal_focus_handle, cx);
                }
                self.schedule_ensure_keyboard_focus(cx);
            }
            FocusDomain::Settings(SettingsTab::Extensions) => {
                let valid = self.modal_focus_handle.is_focused(window)
                    || self.settings_modal.as_ref().is_some_and(|modal| {
                        modal
                            .everything_prefix_input
                            .focus_handle(cx)
                            .is_focused(window)
                            || modal.web_keyword_input.focus_handle(cx).is_focused(window)
                            || modal.web_name_input.focus_handle(cx).is_focused(window)
                            || modal.web_url_input.focus_handle(cx).is_focused(window)
                    });
                if !valid {
                    window.focus(&self.modal_focus_handle, cx);
                }
                self.schedule_ensure_keyboard_focus(cx);
            }
            FocusDomain::Settings(SettingsTab::Ai) => {
                let valid = self.modal_focus_handle.is_focused(window)
                    || self.settings_modal.as_ref().is_some_and(|modal| {
                        modal.ai_base_url_input.focus_handle(cx).is_focused(window)
                            || modal.ai_model_input.focus_handle(cx).is_focused(window)
                            || modal.ai_api_key_input.focus_handle(cx).is_focused(window)
                            || modal.ai_cat_name_input.focus_handle(cx).is_focused(window)
                            || modal.ai_cat_hint_input.focus_handle(cx).is_focused(window)
                    });
                if !valid {
                    if let Some(modal) = &self.settings_modal {
                        modal
                            .ai_base_url_input
                            .update(cx, |input, cx| input.focus(window, cx));
                    } else {
                        window.focus(&self.modal_focus_handle, cx);
                    }
                }
                self.schedule_ensure_keyboard_focus(cx);
            }
            FocusDomain::MetadataEditor => {
                let valid = self.modal_focus_handle.is_focused(window)
                    || self.metadata_editor.as_ref().is_some_and(|editor| {
                        editor.aliases_input.focus_handle(cx).is_focused(window)
                            || editor.category_input.focus_handle(cx).is_focused(window)
                    });
                if !valid {
                    if let Some(editor) = &self.metadata_editor {
                        editor
                            .aliases_input
                            .update(cx, |input, cx| input.focus(window, cx));
                    } else {
                        window.focus(&self.modal_focus_handle, cx);
                    }
                }
                self.schedule_ensure_keyboard_focus(cx);
            }
        }
    }

    /// Defers a coalesced Win32 `ensure_keyboard_focus` check onto the foreground executor so
    /// native `SetFocus` never runs synchronously while GPUI holds `&mut App`.
    pub(super) fn schedule_ensure_keyboard_focus(&self, cx: &Context<Self>) {
        let cb = Arc::clone(&self.callbacks.on_ensure_keyboard_focus);
        let gen_counter = Arc::clone(&self.focus_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        cx.foreground_executor()
            .spawn(async move {
                if gen_counter.load(Ordering::SeqCst) == my_gen {
                    (cb)();
                }
            })
            .detach();
    }

    /// Schedules an explicit Win32 foreground + keyboard focus takeover for a visible window
    /// (e.g. after external folder drop or returning from a cancelled native Windows dialog).
    pub(super) fn schedule_focus_window(&self, cx: &Context<Self>) {
        let cb = Arc::clone(&self.callbacks.on_focus_window);
        cx.foreground_executor()
            .spawn(async move {
                (cb)();
            })
            .detach();
    }

    /// Layered `Esc` step-back handler: modal -> popover -> query -> grid sub-category -> source filter -> hide.
    pub(super) fn handle_escape_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_modal.is_some() {
            self.close_settings(window, cx);
            return;
        }
        if self.metadata_editor.is_some() {
            self.close_metadata_editor(window, cx);
            return;
        }
        if self.show_actions {
            self.show_actions = false;
            self.actions_anchor = None;
            self.reconcile_focus(window, cx);
        } else if !self.query(cx).trim().is_empty() {
            self.search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.sync_file_search_for_query("", cx);
            self.selected_idx = 0;
            self.sync_window_size(window, cx);
        } else if self.view_mode == sling_core::ViewMode::CategoryGrid
            && self.grid_category_filter != super::GridCategoryFilter::All
        {
            self.grid_category_filter = super::GridCategoryFilter::All;
            self.selected_idx = 0;
            self.grid_scroll_handle.scroll_to_item(0);
        } else if self.filter != crate::model::FilterTab::All {
            self.filter = crate::model::FilterTab::All;
            self.selected_idx = 0;
            self.sync_window_size(window, cx);
        } else if !self.is_fullscreen
            && self.layout_mode == sling_core::LauncherLayoutMode::Compact
            && self.view_mode == sling_core::ViewMode::CategoryGrid
        {
            self.view_mode = sling_core::ViewMode::SearchList;
            self.selected_idx = 0;
            self.sync_window_size(window, cx);
        } else {
            if !self.query(cx).is_empty() {
                self.search_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.sync_file_search_for_query("", cx);
            }
            self.status_toast = None;
            self.dismiss_or_quit(cx);
        }
        cx.notify();
    }
}

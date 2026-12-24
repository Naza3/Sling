use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{App, Context, Focusable as _, Window};

use super::SlingLauncher;

/// Authoritative focus domain for `SlingLauncher` (Single Focus Authority).
///
/// Every UI state in the main Launcher window maps deterministically to one domain so GPUI focus
/// and Win32 keyboard focus (`GetFocus() == hwnd`) never drift into a focus black hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FocusDomain {
    /// Main launcher (SearchList, CategoryGrid, or Fullscreen Launchpad) — `search_input` is the
    /// sole valid keyboard focus owner.
    MainSearch,
    /// Metadata (aliases / category) editor modal.
    MetadataEditor,
    /// Running-process uninstall/trash guard modal.
    UninstallGuard,
}

impl SlingLauncher {
    /// Returns `true` when any modal overlay currently owns user focus and blocks background actions.
    pub(super) fn has_blocking_modal(&self) -> bool {
        self.metadata_editor.is_some() || self.uninstall_guard.is_some()
    }

    pub(crate) fn has_open_overlay(&self) -> bool {
        self.show_actions || self.has_blocking_modal()
    }

    /// Returns the authoritative focus domain for the current Launcher UI state.
    pub(super) fn focus_domain(&self) -> FocusDomain {
        if self.uninstall_guard.is_some() {
            FocusDomain::UninstallGuard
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

    /// Focuses the metadata modal container handle so modal shortcuts (`Esc`) stay alive.
    pub(crate) fn focus_modal_container(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.modal_focus_handle.is_focused(window) {
            window.focus(&self.modal_focus_handle, cx);
        }
        self.schedule_ensure_keyboard_focus(cx);
    }

    /// Reconciles GPUI focus with the current `FocusDomain` invariant and verifies Win32 keyboard
    /// focus. Preserves valid focus inside MetadataEditor while healing any drift.
    pub(super) fn reconcile_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focus_domain() {
            FocusDomain::MainSearch => {
                self.focus_search_input(window, cx);
            }
            FocusDomain::UninstallGuard => {
                self.focus_modal_container(window, cx);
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

    /// Schedules an explicit Win32 foreground + keyboard focus takeover for a visible window.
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
        if self.uninstall_guard.is_some() {
            self.close_uninstall_guard(window, cx);
            return;
        }
        // Cancel any in-flight background uninstall pre-flight check so it never pops up after Esc.
        self.uninstall_guard_gen = self.uninstall_guard_gen.wrapping_add(1);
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

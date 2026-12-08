use gpui_kit::{
    Context, ExternalPaths, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    SharedString, Styled, Window,
    component::{h_flex, v_flex},
    prelude::FluentBuilder as _,
};
use sling_core::{AppId, LauncherLayoutMode, StorageMode, ViewMode};
use sling_engine::eval_quick_calc;

use super::{
    ConfirmItem, CopyPathAction, EditMetadata, EscapeAction, HideAppAction, NextFilter,
    OpenFolderAction, OpenSettings, PrevFilter, QuitApp, RunAsAdminAction, SelectDown, SelectLeft,
    SelectRight, SelectUp, SlingLauncher, ToggleActions, ToggleGrid, ToggleInspector, TogglePin,
    ToggleTheme, UninstallAppAction, ZoomIn, ZoomOut, ZoomReset,
};
use crate::{
    actions_popover::render_actions_popover,
    editor_modal::render_metadata_editor,
    grid_view::{group_grid_items, render_category_grid},
    inspector::render_inspector,
    model::{AppActionKind, FilterTab, actions_for},
    settings_modal::{SettingsModalProps, render_settings_modal},
    theme::Palette,
};

impl Render for SlingLauncher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(
            self.dark_mode,
            self.backdrop,
            f32::from(self.window_opacity_percent) / 100.0,
        );
        let query = self.query(cx);
        let compact_collapsed = self.is_compact_collapsed(cx);
        // Self-healing O(1) window-size reconciliation so any state transition (IME commit,
        // `Input` clear `×` button, Esc, modal close, or scale change) stays synced.
        self.sync_window_size(window, cx);

        let (calc_result, rows, grid_sections, sel_items, total_matched) = if compact_collapsed {
            (None, Vec::new(), Vec::new(), Vec::new(), self.items.len())
        } else {
            let calc = eval_quick_calc(&query);
            match self.view_mode {
                ViewMode::SearchList => {
                    let (rows, sel_items, _, total) = self.build_rows(&query);
                    (calc, rows, Vec::new(), sel_items, total)
                }
                ViewMode::CategoryGrid => {
                    let (matched, total) = self.matched_items(&query);
                    let (sections, ordered) = group_grid_items(&self.items, &matched, self.lang);
                    (calc, Vec::new(), sections, ordered, total)
                }
            }
        };

        let sel_idx = if sel_items.is_empty() {
            0
        } else {
            self.selected_idx.min(sel_items.len() - 1)
        };
        let active_item = if compact_collapsed {
            None
        } else {
            sel_items.get(sel_idx).map(|&idx| self.items[idx].clone())
        };
        let active_actions = active_item
            .as_ref()
            .map(|item| actions_for(item, self.lang))
            .unwrap_or_default();
        let mode_tag = match self.engine.paths().mode {
            StorageMode::Portable => "Portable",
            StorageMode::Standard => "Standard",
        };
        let scan_ms = self.snapshot.scan_duration_ms;

        let header = self.render_header(&query, compact_collapsed, &p, cx);
        let filter_bar = (!compact_collapsed).then(|| self.render_filter_bar(&p, cx));
        let main_body = (!compact_collapsed).then(|| match self.view_mode {
            ViewMode::SearchList => self
                .render_list_body(rows, &query, calc_result, sel_idx, &p, cx)
                .into_any_element(),
            ViewMode::CategoryGrid => render_category_grid(
                &self.items,
                grid_sections,
                sel_idx,
                &self.grid_scroll_handle,
                self.lang,
                &p,
                cx,
            )
            .into_any_element(),
        });
        let footer = (!compact_collapsed)
            .then(|| self.render_footer(mode_tag, scan_ms, total_matched, &p, cx));
        let viewport = window.viewport_size();
        let rem_px = f32::from(window.rem_size());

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
                        this.actions_anchor = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.show_actions {
                        this.show_actions = false;
                        this.actions_anchor = None;
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                if this.is_compact_collapsed(cx) {
                    return;
                }
                this.move_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                if this.is_compact_collapsed(cx) {
                    return;
                }
                this.move_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                if this.view_mode == ViewMode::CategoryGrid
                    && this.query(cx).is_empty()
                    && !this.show_actions
                {
                    this.move_selection(-1, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                if this.view_mode == ViewMode::CategoryGrid
                    && this.query(cx).is_empty()
                    && !this.show_actions
                {
                    this.move_selection(1, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                this.confirm_current(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RunAsAdminAction, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::RunAsAdmin, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextFilter, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                this.filter = this.filter.next();
                this.selected_idx = 0;
                this.show_actions = false;
                this.actions_anchor = None;
                this.scroll_handle.scroll_to_item(0);
                this.reset_inspector_scroll();
                this.sync_window_size(window, cx);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PrevFilter, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    cx.propagate();
                    return;
                }
                this.filter = this.filter.prev();
                this.selected_idx = 0;
                this.show_actions = false;
                this.actions_anchor = None;
                this.scroll_handle.scroll_to_item(0);
                this.reset_inspector_scroll();
                this.sync_window_size(window, cx);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleActions, _, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.show_actions = !this.show_actions;
                this.actions_anchor = None;
                this.action_idx = 0;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.toggle_inspector(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleGrid, window, cx| {
                if this.metadata_editor.is_some() || this.settings_modal.is_some() {
                    return;
                }
                this.toggle_view_mode(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if this.settings_modal.is_some() {
                    this.close_settings(window, cx);
                } else {
                    this.open_settings(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePin, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::TogglePin, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditMetadata, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::EditMetadata, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenFolderAction, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::OpenFolder, window, cx);
            }))
            .on_action(cx.listener(|this, _: &HideAppAction, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::HideFromIndex, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyPathAction, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::CopyPath, window, cx);
            }))
            .on_action(cx.listener(|this, _: &UninstallAppAction, window, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                this.run_action_kind(AppActionKind::UninstallOrTrash, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.zoom_by_step(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.zoom_by_step(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| {
                this.set_ui_scale_percent(100, window, cx);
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
                    this.actions_anchor = None;
                } else if !this.query(cx).trim().is_empty() {
                    this.search_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    this.selected_idx = 0;
                    this.sync_window_size(window, cx);
                } else if this.filter != FilterTab::All {
                    this.filter = FilterTab::All;
                    this.selected_idx = 0;
                    this.sync_window_size(window, cx);
                } else if this.layout_mode == LauncherLayoutMode::Compact
                    && this.view_mode == ViewMode::CategoryGrid
                {
                    this.view_mode = ViewMode::SearchList;
                    this.selected_idx = 0;
                    this.sync_window_size(window, cx);
                } else {
                    if !this.query(cx).is_empty() {
                        this.search_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    this.status_toast = None;
                    this.dismiss_or_quit(cx);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.config_dirty = false;
                let _ = this.engine.flush_config();
                cx.quit();
            }))
            .child(header)
            .when_some(filter_bar, |this, bar| this.child(bar))
            .when_some(main_body, |this, body| {
                this.child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(body)
                        .when(self.show_inspector, |this| {
                            this.child(render_inspector(
                                active_item.as_ref(),
                                &self.inspector_scroll_handle,
                                self.lang,
                                &p,
                                cx,
                            ))
                        }),
                )
            })
            .when_some(footer, |this, bar| this.child(bar))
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
                    self.actions_anchor,
                    viewport,
                    rem_px,
                    self.lang,
                    &p,
                    cx,
                ))
            })
            .when_some(self.metadata_editor.as_ref(), |this, editor| {
                this.child(render_metadata_editor(editor, self.lang, &p, cx))
            })
            .when_some(self.settings_modal.as_ref(), |this, modal| {
                let cfg = self.engine.config();
                let paths = self.engine.paths();
                let storage_root = paths.root_dir.display().to_string();
                let log_file_path = paths.log_file().display().to_string();
                let hidden_items: Vec<(AppId, String)> = self
                    .items
                    .iter()
                    .filter(|i| i.hidden)
                    .map(|i| (i.id.clone(), i.name.clone()))
                    .collect();
                let props = SettingsModalProps {
                    config: &cfg,
                    storage_mode: paths.mode,
                    storage_root: &storage_root,
                    log_file_path: &log_file_path,
                    indexed_count: self.items.len(),
                    hidden_items: &hidden_items,
                    autostart_on: self.autostart_enabled,
                    dark_mode: self.dark_mode,
                    ui_scale_percent: self.ui_scale_percent,
                    font_size_px: self.font_size_px,
                    always_on_top: self.always_on_top,
                    backdrop: self.backdrop,
                    window_opacity_percent: self.window_opacity_percent,
                    residency_mode: self.residency_mode,
                    layout_mode: self.layout_mode,
                    language_pref: self.language_pref,
                    lang: self.lang,
                    current_hotkey: &self.current_hotkey,
                    has_ai_key: self.has_ai_key,
                    ai_running: self.ai_running,
                };
                this.child(render_settings_modal(modal, &props, &p, cx))
            })
    }
}

use gpui_kit::{
    Context, ExternalPaths, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window,
    component::{h_flex, v_flex},
    prelude::FluentBuilder as _,
};
use sling_core::{AppId, SourceKind, StorageMode, ViewMode};
use sling_engine::eval_quick_calc;

use super::{
    ConfirmItem, CopyPathAction, EditMetadata, EscapeAction, HideAppAction, NextFilter,
    OpenFolderAction, OpenSettings, PrevFilter, QuitApp, RunAsAdminAction, SelectDown, SelectLeft,
    SelectRight, SelectUp, SlingLauncher, ToggleActions, ToggleGrid, ToggleInspector, TogglePin,
    ToggleTheme, UninstallAppAction, ZoomIn, ZoomOut, ZoomReset,
};
use crate::{
    grid_view::{build_grid_model, render_category_grid},
    inspector::render_inspector,
    model::{AppActionKind, actions_for},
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

        let cfg_snap = self.engine.config();
        let active_categories = cfg_snap.categories;
        let ai_enabled = cfg_snap.ai.enabled;
        let (
            calc_result,
            rows,
            grid_sidebar,
            grid_sections,
            grid_review_count,
            sel_items,
            total_matched,
        ) = if compact_collapsed {
            (
                None,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                0,
                Vec::new(),
                self.items.len(),
            )
        } else {
            let calc = eval_quick_calc(&query);
            match self.view_mode {
                ViewMode::SearchList => {
                    let (rows, sel_items, _, total) = self.build_rows(&query);
                    (calc, rows, Vec::new(), Vec::new(), 0, sel_items, total)
                }
                ViewMode::CategoryGrid => {
                    let (matched, total) = self.matched_items_uncapped(&query);
                    let (sidebar, sections, ordered, review_cnt) = build_grid_model(
                        &self.items,
                        &matched,
                        &active_categories,
                        &self.grid_category_filter,
                        !query.trim().is_empty(),
                        self.lang,
                    );
                    let missing_grid_icons: Vec<AppId> = ordered
                        .iter()
                        .filter_map(|&idx| self.items.get(idx))
                        .filter(|i| i.icon_path.is_none() && i.source != SourceKind::Command)
                        .map(|i| i.id.clone())
                        .collect();
                    if !missing_grid_icons.is_empty() {
                        self.request_missing_icons(missing_grid_icons);
                    }
                    (
                        calc,
                        Vec::new(),
                        sidebar,
                        sections,
                        review_cnt,
                        ordered,
                        total,
                    )
                }
            }
        };

        let file_mode = self.is_file_search_active();
        let provider_results = if compact_collapsed
            || file_mode
            || calc_result.is_some()
            || self.view_mode != ViewMode::SearchList
        {
            Vec::new()
        } else {
            self.engine.query_custom_providers(&query)
        };
        let p_len = provider_results.len();
        let total_selectable = if file_mode {
            self.file_search_items().len()
        } else {
            p_len + sel_items.len()
        };
        let sel_idx = self.selected_idx.min(total_selectable.saturating_sub(1));
        let active_item =
            if compact_collapsed || file_mode || calc_result.is_some() || sel_idx < p_len {
                None
            } else {
                sel_items
                    .get(sel_idx - p_len)
                    .map(|&idx| self.items[idx].clone())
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

        let viewport = window.viewport_size();
        let rem_px = f32::from(window.rem_size());
        let header = self.render_header(&query, compact_collapsed, &p, cx);
        let filter_bar = (!compact_collapsed).then(|| self.render_filter_bar(&p, cx));
        let main_body = (!compact_collapsed).then(|| match self.view_mode {
            ViewMode::SearchList if !file_mode => self
                .render_list_body(
                    rows,
                    &query,
                    calc_result,
                    provider_results,
                    sel_idx,
                    rem_px,
                    &p,
                    cx,
                )
                .into_any_element(),
            ViewMode::SearchList => self
                .render_file_search_body(sel_idx, &p, cx)
                .into_any_element(),
            ViewMode::CategoryGrid => render_category_grid(
                &self.items,
                grid_sidebar,
                grid_sections,
                &self.grid_category_filter,
                grid_review_count,
                ai_enabled,
                self.ai_running,
                sel_idx,
                &self.grid_sidebar_scroll_handle,
                &self.grid_scroll_handle,
                self.lang,
                &p,
                cx,
            )
            .into_any_element(),
        });
        let footer = (!compact_collapsed)
            .then(|| self.render_footer(mode_tag, scan_ms, total_matched, &p, cx));

        v_flex()
            .id("sling-root")
            .relative()
            .size_full()
            .key_context("SlingLauncher")
            .bg(p.shell_bg)
            .text_color(p.text_primary)
            .border_1()
            .border_color(p.shell_border)
            .overflow_hidden()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_drop(paths, window, cx);
            }))
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                if this.show_actions {
                    this.close_actions(window, cx);
                } else if this.focus_domain() == super::focus_ops::FocusDomain::MainSearch {
                    this.focus_search_input(window, cx);
                }
            }))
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
                this.reset_list_scroll();
                this.reset_inspector_scroll();
                this.sync_window_size(window, cx);
                this.focus_search_input(window, cx);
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
                this.reset_list_scroll();
                this.reset_inspector_scroll();
                this.sync_window_size(window, cx);
                this.focus_search_input(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleActions, _, cx| {
                if this.metadata_editor.is_some()
                    || this.settings_modal.is_some()
                    || this.is_compact_collapsed(cx)
                {
                    return;
                }
                if this.current_actions(cx).is_empty() {
                    this.show_actions = false;
                    this.actions_anchor = None;
                    cx.notify();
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
                this.handle_escape_action(window, cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.quit_cleanly(cx);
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
                this.child(self.render_actions_overlay(
                    active_item.as_ref(),
                    &active_categories,
                    &active_actions,
                    viewport,
                    rem_px,
                    &p,
                    cx,
                ))
            })
            .when_some(self.metadata_editor.as_ref(), |this, editor| {
                this.child(self.render_metadata_overlay(editor, &active_categories, &p, cx))
            })
            .when_some(self.settings_modal.as_ref(), |this, modal| {
                this.child(self.render_settings_overlay(modal, &p, cx))
            })
    }
}

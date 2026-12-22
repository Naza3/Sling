use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Context, Image, ImageFormat, ScrollStrategy};
use sling_core::{AppId, CategoryDef, SourceKind, UiLanguage, ViewMode};
use sling_engine::{IndexSnapshot, SlingEngine, eval_quick_calc};

use super::{ListRow, MAX_RENDERED_ITEMS, SlingLauncher};
use crate::{
    grid_view::build_grid_model,
    i18n::{format_root_summary, strings},
    launchpad_view::step_section_grid_vertical,
    model::{ActionEntry, FilterTab, UiItem, actions_for},
};

impl SlingLauncher {
    pub fn query(&self, cx: &App) -> String {
        self.search_input.read(cx).value().to_string()
    }

    pub(super) fn matched_items(&self, query: &str) -> (Vec<(usize, Vec<usize>)>, usize) {
        let (mut results, total) = self.matched_items_uncapped(query);
        results.truncate(MAX_RENDERED_ITEMS);
        (results, total)
    }

    /// Full matched app list without the SearchList 80-row cap, so Category Grid (`Ctrl+G`)
    /// shows accurate sidebar counts and every app across all categories.
    pub(super) fn matched_items_uncapped(&self, query: &str) -> (Vec<(usize, Vec<usize>)>, usize) {
        let hits = self.engine.search_in_snapshot(&self.snapshot, query);
        let results: Vec<(usize, Vec<usize>)> = hits
            .into_iter()
            .filter_map(|hit| {
                let &idx = self.id_to_idx.get(&hit.app_id)?;
                let item = &self.items[idx];
                if item.hidden || !self.filter.matches(item.source) {
                    return None;
                }
                Some((idx, hit.matched_indices))
            })
            .collect();
        let total = results.len();
        (results, total)
    }

    pub(super) fn build_rows(&self, query: &str) -> (Vec<ListRow>, Vec<usize>, Vec<usize>, usize) {
        let t = strings(self.lang);
        let (matched, total_matched) = self.matched_items(query);
        let mut rows = Vec::new();
        let mut selectable_item_indices = Vec::new();
        let mut selectable_row_positions = Vec::new();

        if !query.trim().is_empty() {
            if !matched.is_empty() {
                rows.push(ListRow::Heading(t.group_results));
                for (item_idx, matched_indices) in matched {
                    let sel_ix = selectable_item_indices.len();
                    selectable_item_indices.push(item_idx);
                    selectable_row_positions.push(rows.len());
                    rows.push(ListRow::Item {
                        item_idx,
                        selectable_idx: sel_ix,
                        matched_indices,
                    });
                }
            }
            return (
                rows,
                selectable_item_indices,
                selectable_row_positions,
                total_matched,
            );
        }

        type GroupRule = (&'static str, fn(&UiItem) -> bool);
        let groups: [GroupRule; 5] = [
            (t.group_pinned, |i| i.pinned),
            (t.group_recent, |i| {
                !i.pinned && (i.launches > 0 || i.last_launched_at.is_some())
            }),
            (t.group_portable, |i| {
                !i.pinned
                    && i.launches == 0
                    && i.last_launched_at.is_none()
                    && i.source == SourceKind::Portable
            }),
            (t.group_installed, |i| {
                !i.pinned
                    && i.launches == 0
                    && i.last_launched_at.is_none()
                    && matches!(i.source, SourceKind::Installed | SourceKind::Uwp)
            }),
            (t.group_scoop_cmd, |i| {
                !i.pinned
                    && i.launches == 0
                    && i.last_launched_at.is_none()
                    && matches!(i.source, SourceKind::Scoop | SourceKind::Command)
            }),
        ];

        for (title, pred) in groups {
            let group_items: Vec<(usize, Vec<usize>)> = matched
                .iter()
                .filter(|(idx, _)| pred(&self.items[*idx]))
                .cloned()
                .collect();
            if group_items.is_empty() {
                continue;
            }
            rows.push(ListRow::Heading(title));
            for (item_idx, matched_indices) in group_items {
                let sel_ix = selectable_item_indices.len();
                selectable_item_indices.push(item_idx);
                selectable_row_positions.push(rows.len());
                rows.push(ListRow::Item {
                    item_idx,
                    selectable_idx: sel_ix,
                    matched_indices,
                });
            }
        }

        (
            rows,
            selectable_item_indices,
            selectable_row_positions,
            total_matched,
        )
    }

    pub(super) fn active_provider_count(&self, query: &str) -> usize {
        if (self.view_mode != ViewMode::SearchList && !self.is_fullscreen)
            || self.is_file_search_active()
            || eval_quick_calc(query).is_some()
        {
            return 0;
        }
        self.engine.query_custom_providers(query).len()
    }

    pub(super) fn selected_item_index(&self, cx: &App) -> Option<usize> {
        if self.is_file_search_active() {
            return None;
        }
        let q = self.query(cx);
        if eval_quick_calc(&q).is_some() {
            return None;
        }
        let p_len = self.active_provider_count(&q);
        if self.is_fullscreen && p_len > 0 {
            return None;
        }
        if self.view_mode == ViewMode::SearchList && self.selected_idx < p_len {
            return None;
        }
        let sel_items: Vec<usize> = match self.view_mode {
            ViewMode::SearchList => self.build_rows(&q).1,
            ViewMode::CategoryGrid => {
                let (matched, _) = self.matched_items_uncapped(&q);
                let cats = self.engine.config().categories;
                build_grid_model(
                    &self.items,
                    &matched,
                    &cats,
                    &self.grid_category_filter,
                    !q.trim().is_empty(),
                    self.lang,
                )
                .2
            }
        };
        if sel_items.is_empty() {
            None
        } else {
            let app_idx = if self.view_mode == ViewMode::SearchList {
                self.selected_idx.saturating_sub(p_len)
            } else {
                self.selected_idx
            };
            Some(sel_items[app_idx.min(sel_items.len() - 1)])
        }
    }

    pub(super) fn current_actions(&self, cx: &App) -> Vec<ActionEntry> {
        self.selected_item_index(cx)
            .map(|idx| actions_for(&self.items[idx], self.lang))
            .unwrap_or_default()
    }

    pub(super) fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.metadata_editor.is_some() || self.settings_modal.is_some() {
            return;
        }
        if self.show_actions {
            let len = self.current_actions(cx).len();
            if len > 0 {
                let next = (self.action_idx as isize + delta).rem_euclid(len as isize) as usize;
                self.action_idx = next;
                cx.notify();
            }
            return;
        }
        if self.is_file_search_active() {
            let len = self.file_search_items().len();
            if len == 0 {
                return;
            }
            let cur = self.selected_idx.min(len - 1);
            let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
            self.selected_idx = next;
            self.file_scroll_handle.scroll_to_item(next + 1);
            cx.notify();
            return;
        }
        let q = self.query(cx);
        match self.view_mode {
            ViewMode::SearchList => {
                let p_len = self.active_provider_count(&q);
                let (_, sel_items, row_positions, _) = self.build_rows(&q);
                let len = p_len + sel_items.len();
                if len == 0 {
                    return;
                }
                let cur = self.selected_idx.min(len - 1);
                let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
                self.selected_idx = next;
                self.reset_inspector_scroll();
                let calc_offset = usize::from(eval_quick_calc(&q).is_some());
                if next == 0 {
                    self.list_scroll_handle
                        .scroll_to_item(0, ScrollStrategy::Top);
                } else if next < p_len {
                    self.list_scroll_handle
                        .scroll_to_item(calc_offset + next, ScrollStrategy::Nearest);
                } else if let Some(&row_ix) = row_positions.get(next - p_len) {
                    self.list_scroll_handle
                        .scroll_to_item(calc_offset + p_len + row_ix, ScrollStrategy::Nearest);
                }
            }
            ViewMode::CategoryGrid => {
                let p_len = self.active_provider_count(&q);
                if self.is_fullscreen && p_len > 0 {
                    let cur = self.selected_idx.min(p_len - 1);
                    self.selected_idx = (cur as isize + delta).rem_euclid(p_len as isize) as usize;
                    cx.notify();
                    return;
                }
                let (matched, _) = self.matched_items_uncapped(&q);
                let cats = self.engine.config().categories;
                let (_, sections, ordered, review_count) = build_grid_model(
                    &self.items,
                    &matched,
                    &cats,
                    &self.grid_category_filter,
                    !q.trim().is_empty(),
                    self.lang,
                );
                let len = ordered.len();
                if len == 0 {
                    return;
                }
                let cur = self.selected_idx.min(len - 1);
                let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
                self.selected_idx = next;
                self.reset_inspector_scroll();
                if let Some(sec_idx) = sections
                    .iter()
                    .position(|(_, cards)| cards.iter().any(|&(_, sel_ix)| sel_ix == next))
                {
                    let banner_offset = usize::from(
                        self.grid_category_filter == super::GridCategoryFilter::NeedsReview
                            && review_count > 0,
                    );
                    self.grid_scroll_handle
                        .scroll_to_item(banner_offset + sec_idx);
                }
            }
        }
        cx.notify();
    }

    /// Steps vertical selection across multi-section wrapped card rows in Fullscreen Launchpad
    /// without skipping partial category sections.
    pub(super) fn move_grid_vertical(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.metadata_editor.is_some() || self.settings_modal.is_some() {
            return;
        }
        let q = self.query(cx);
        let (matched, _) = self.matched_items_uncapped(&q);
        let cats = self.engine.config().categories;
        let (_, sections, ordered, review_count) = build_grid_model(
            &self.items,
            &matched,
            &cats,
            &self.grid_category_filter,
            !q.trim().is_empty(),
            self.lang,
        );
        if ordered.is_empty() {
            return;
        }
        let cur = self.selected_idx.min(ordered.len() - 1);
        let next = step_section_grid_vertical(&sections, self.last_grid_cols, cur, down);
        self.selected_idx = next;
        self.reset_inspector_scroll();
        if let Some(sec_idx) = sections
            .iter()
            .position(|(_, cards)| cards.iter().any(|&(_, sel_ix)| sel_ix == next))
        {
            let banner_offset = usize::from(
                self.grid_category_filter == super::GridCategoryFilter::NeedsReview
                    && review_count > 0,
            );
            self.grid_scroll_handle
                .scroll_to_item(banner_offset + sec_idx);
        }
        cx.notify();
    }

    pub(super) fn count_for(&self, tab: FilterTab) -> usize {
        self.items
            .iter()
            .filter(|i| !i.hidden && tab.matches(i.source))
            .count()
    }

    /// Read-only inspection helper returning `(name, subtitle, description, category)` for an item.
    pub fn item_display_fields(&self, id: &AppId) -> Option<(&str, &str, &str, &str)> {
        let &idx = self.id_to_idx.get(id)?;
        let item = &self.items[idx];
        Some((
            item.name.as_ref(),
            item.subtitle.as_ref(),
            item.description.as_ref(),
            item.category.as_ref(),
        ))
    }

    /// Read-only inspection helper returning the currently displayed status toast copy.
    pub fn status_toast_text(&self) -> Option<&str> {
        self.status_toast.as_ref().map(|(msg, _)| msg.as_ref())
    }

    pub fn apply_snapshot(&mut self, snapshot: Arc<IndexSnapshot>, cx: &mut Context<Self>) {
        let cfg = self.engine.config();
        let (items, id_to_idx) = project_items(&snapshot, &self.engine, &cfg.categories, self.lang);
        self.items = items;
        self.id_to_idx = id_to_idx;
        self.requested_icons.clear();
        self.snapshot = snapshot;
        self.has_portable_roots = !cfg.portable_roots.is_empty();
        self.portable_root_label = format_root_summary(&cfg, self.lang);
        self.deduplication_policy = cfg.deduplication_policy;
        self.is_scanning = false;
        cx.notify();
    }

    pub fn refresh_icons(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for indexed in &self.snapshot.entries {
            if let Some(&idx) = self.id_to_idx.get(&indexed.entry.id) {
                if self.items[idx].icon_image.is_none()
                    && let Some(bytes) = self.engine.memory_cached_icon_png(&indexed.entry)
                {
                    self.items[idx].icon_image = Some(Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        bytes.to_vec(),
                    )));
                    changed = true;
                }
                if self.items[idx].icon_path.is_none()
                    && let Some(path) = self.engine.memory_cached_icon_path(&indexed.entry)
                {
                    self.items[idx].icon_path = Some(path);
                    changed = true;
                }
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

pub(super) fn project_items(
    snapshot: &IndexSnapshot,
    engine: &SlingEngine,
    categories: &[CategoryDef],
    lang: UiLanguage,
) -> (Vec<UiItem>, HashMap<AppId, usize>) {
    let items: Vec<UiItem> = snapshot
        .entries
        .iter()
        .map(|app| UiItem::from_indexed(app, engine, categories, lang))
        .collect();
    let id_to_idx = items
        .iter()
        .enumerate()
        .map(|(idx, item)| (item.id.clone(), idx))
        .collect();
    (items, id_to_idx)
}

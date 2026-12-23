use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, Styled, Window,
    component::{h_flex, v_flex},
    prelude::FluentBuilder as _,
    px, size,
};
use sling_core::{LauncherLayoutMode, ProviderResult, UiLanguage, ViewMode};

use super::{ListRow, SlingLauncher, UpdateInstallState};
use crate::{
    grid_view::{GridSection, GridSidebarEntry, render_category_grid},
    inspector::{InspectorPresentation, render_inspector},
    launchpad_view::{LaunchpadSpotlight, LaunchpadViewProps, render_launchpad_view},
    model::{FilterTab, UiItem},
    theme::{Palette, s},
};

impl SlingLauncher {
    /// Returns `true` when `↑` / `↓` should step visually across per-section card rows in
    /// Fullscreen Launchpad rather than stepping linearly by 1.
    pub(super) fn uses_2d_grid_vertical_nav(&self, cx: &App) -> bool {
        self.is_fullscreen
            && !self.show_actions
            && !self.is_file_search_active()
            && self.active_provider_count(&self.query(cx)) == 0
    }

    /// Applies a native fullscreen enter or floating-palette restore outside `&mut App` borrow
    /// using `resize_gen` coalescing so rapid `F11` toggles execute only the final mode cleanly.
    pub(super) fn apply_fullscreen_window_mode(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_fullscreen {
            self.last_window_size = (0, 0);
            if let Some(enter_cb) = &self.callbacks.on_enter_fullscreen {
                let cb = Arc::clone(enter_cb);
                let gen_counter = Arc::clone(&self.resize_gen);
                let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
                cx.foreground_executor()
                    .spawn(async move {
                        if gen_counter.load(Ordering::SeqCst) == my_gen {
                            (cb)();
                        }
                    })
                    .detach();
            } else {
                window.resize(size(px(1440.0), px(900.0)));
            }
        } else {
            let (target_w, target_h, full_h) = self.target_window_geometry(cx);
            self.last_window_size = (target_w.round() as u32, target_h.round() as u32);
            let always_on_top = self.always_on_top;
            if let Some(exit_cb) = &self.callbacks.on_exit_fullscreen {
                let cb = Arc::clone(exit_cb);
                let gen_counter = Arc::clone(&self.resize_gen);
                let my_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
                cx.foreground_executor()
                    .spawn(async move {
                        if gen_counter.load(Ordering::SeqCst) == my_gen {
                            (cb)(target_w, target_h, full_h, always_on_top);
                        }
                    })
                    .detach();
            } else {
                window.resize(size(px(target_w), px(target_h)));
            }
        }
    }

    /// Live-toggles between Fullscreen Launchpad (covering the cursor monitor taskbar) and the
    /// floating launcher palette (`F11` or header button) without mutating default startup config.
    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_fullscreen = !self.is_fullscreen;
        self.show_actions = false;
        self.actions_anchor = None;
        self.selected_idx = 0;
        self.grid_scroll_handle.scroll_to_item(0);
        self.reset_inspector_scroll();
        if self.is_fullscreen {
            self.pre_fullscreen_view_mode = Some(self.view_mode);
            self.view_mode = ViewMode::CategoryGrid;
            self.fullscreen_show_inspector = false;
        } else {
            let saved = self.pre_fullscreen_view_mode.take();
            self.view_mode = match self.layout_mode {
                LauncherLayoutMode::Compact => ViewMode::SearchList,
                LauncherLayoutMode::Fullscreen => saved.unwrap_or(ViewMode::SearchList),
                LauncherLayoutMode::Standard => {
                    saved.unwrap_or_else(|| self.engine.config().default_view)
                }
            };
        }
        self.apply_fullscreen_window_mode(window, cx);
        self.sync_search_placeholder(window, cx);
        self.reconcile_focus(window, cx);
        cx.notify();
    }

    /// Switches default startup presentation among Floating Expanded, Compact, and Fullscreen Launchpad.
    pub fn set_layout_mode(
        &mut self,
        mode: LauncherLayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.layout_mode == mode {
            return;
        }
        let was_fullscreen = self.is_fullscreen;
        self.pre_fullscreen_view_mode = None;
        self.layout_mode = mode;
        match mode {
            LauncherLayoutMode::Compact => {
                self.is_fullscreen = false;
                self.view_mode = ViewMode::SearchList;
                self.filter = FilterTab::All;
                self.show_actions = false;
                self.actions_anchor = None;
                self.selected_idx = 0;
            }
            LauncherLayoutMode::Standard => {
                self.is_fullscreen = false;
                if was_fullscreen {
                    self.view_mode = self.engine.config().default_view;
                }
            }
            LauncherLayoutMode::Fullscreen => {
                self.is_fullscreen = true;
                self.view_mode = ViewMode::CategoryGrid;
                self.fullscreen_show_inspector = false;
                self.show_actions = false;
                self.actions_anchor = None;
                self.selected_idx = 0;
            }
        }
        if self.is_fullscreen != was_fullscreen {
            self.apply_fullscreen_window_mode(window, cx);
        } else {
            self.sync_window_size(window, cx);
        }
        self.sync_search_placeholder(window, cx);
        self.persist_config_change(|cfg| cfg.layout_mode = mode, cx);
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("默认启动形态已设为 {}", mode.label(self.lang)),
                UiLanguage::EnUs => format!("Default launch mode set to {}", mode.label(self.lang)),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_fullscreen_launchpad(
        &self,
        query: &str,
        file_mode: bool,
        calc_result: Option<String>,
        provider_results: Vec<ProviderResult>,
        grid_sidebar: Vec<GridSidebarEntry>,
        grid_sections: Vec<GridSection>,
        grid_review_count: usize,
        total_matched: usize,
        ai_enabled: bool,
        sel_idx: usize,
        active_item: Option<&UiItem>,
        mode_tag: &'static str,
        scan_ms: u64,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spotlight_panel =
            if file_mode {
                Some(LaunchpadSpotlight::BoundedList(
                    self.render_file_search_body(sel_idx, p, cx)
                        .into_any_element(),
                ))
            } else if let Some(ans) = calc_result {
                Some(LaunchpadSpotlight::AutoFlow(
                    self.render_calc_card(query, &ans, p, cx).into_any_element(),
                ))
            } else if !provider_results.is_empty() {
                Some(LaunchpadSpotlight::AutoFlow(
                    v_flex()
                        .w_full()
                        .gap(s(6.0))
                        .children(provider_results.into_iter().enumerate().map(|(ix, res)| {
                            self.render_provider_card(res, ix, ix == sel_idx, p, cx)
                        }))
                        .into_any_element(),
                ))
            } else {
                None
            };

        let staged_update_version = match &self.update_state.install_state {
            UpdateInstallState::ReadyToInstall(staged)
                if self
                    .update_state
                    .resolved_available(&self.engine.config().update)
                    .is_some_and(|info| info.version == staged.version) =>
            {
                Some(staged.version.clone())
            }
            _ => None,
        };

        let inspector_panel = self.fullscreen_show_inspector.then(|| {
            render_inspector(
                active_item,
                &self.inspector_scroll_handle,
                InspectorPresentation::FloatingCard,
                self.lang,
                p,
                cx,
            )
            .into_any_element()
        });

        let tab_counts = [
            (FilterTab::All, self.count_for(FilterTab::All)),
            (FilterTab::Portable, self.count_for(FilterTab::Portable)),
            (FilterTab::Installed, self.count_for(FilterTab::Installed)),
            (FilterTab::Scoop, self.count_for(FilterTab::Scoop)),
        ];

        render_launchpad_view(
            LaunchpadViewProps {
                search_input: &self.search_input,
                query,
                items: &self.items,
                sidebar: grid_sidebar,
                sections: grid_sections,
                active_source_filter: self.filter,
                tab_counts,
                active_cat_filter: &self.grid_category_filter,
                review_count: grid_review_count,
                total_matched,
                ai_enabled,
                ai_running: self.ai_running,
                show_inspector: self.fullscreen_show_inspector,
                settings_open: self.is_settings_open(),
                dark_mode: self.dark_mode,
                selected_idx: sel_idx,
                is_scanning: self.is_scanning,
                mode_tag,
                scan_ms,
                status_toast: self.status_toast.clone(),
                staged_update_version,
                scroll_handle: &self.grid_scroll_handle,
                spotlight_panel,
                inspector_panel,
                lang: self.lang,
            },
            p,
            cx,
        )
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_floating_shell(
        &self,
        query: &str,
        compact_collapsed: bool,
        file_mode: bool,
        rows: Vec<ListRow>,
        calc_result: Option<String>,
        provider_results: Vec<ProviderResult>,
        grid_sidebar: Vec<GridSidebarEntry>,
        grid_sections: Vec<GridSection>,
        grid_review_count: usize,
        total_matched: usize,
        ai_enabled: bool,
        sel_idx: usize,
        active_item: Option<&UiItem>,
        rem_px: f32,
        mode_tag: &'static str,
        scan_ms: u64,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = self.render_header(query, compact_collapsed, p, cx);
        let filter_bar = (!compact_collapsed).then(|| self.render_filter_bar(p, cx));
        let main_body = (!compact_collapsed).then(|| match self.view_mode {
            ViewMode::SearchList if !file_mode => self
                .render_list_body(
                    rows,
                    query,
                    calc_result,
                    provider_results,
                    sel_idx,
                    rem_px,
                    p,
                    cx,
                )
                .into_any_element(),
            ViewMode::SearchList => self
                .render_file_search_body(sel_idx, p, cx)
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
                p,
                cx,
            )
            .into_any_element(),
        });
        let footer = (!compact_collapsed)
            .then(|| self.render_footer(mode_tag, scan_ms, total_matched, p, cx));

        v_flex()
            .size_full()
            .child(header)
            .when_some(filter_bar, |el, bar| el.child(bar))
            .when_some(main_body, |el, body| {
                el.child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(body)
                        .when(self.show_inspector, |row| {
                            row.child(render_inspector(
                                active_item,
                                &self.inspector_scroll_handle,
                                InspectorPresentation::DockedPane,
                                self.lang,
                                p,
                                cx,
                            ))
                        }),
                )
            })
            .when_some(footer, |el, bar| el.child(bar))
            .into_any_element()
    }
}

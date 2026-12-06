use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, actions,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, Theme, ThemeMode, h_flex,
        input::{Input, InputEvent, InputState},
        scroll::Scrollbar,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use sling_core::{SourceKind, StorageMode};
use sling_engine::{IndexSnapshot, SlingEngine, eval_quick_calc};

use crate::{
    inspector::{render_actions_popover, render_inspector},
    model::{ActionEntry, AppActionKind, FilterTab, RESCAN_COMMAND_ID, UiItem, actions_for},
    theme::Palette,
    widgets::{app_squircle, footer_hint, kbd_cap, source_badge},
};

const MAX_RENDERED_ITEMS: usize = 80;

actions!(
    sling,
    [
        SelectUp,
        SelectDown,
        ConfirmItem,
        EscapeAction,
        NextFilter,
        PrevFilter,
        ToggleActions,
        ToggleInspector,
        TogglePin,
        ToggleTheme,
        QuitApp,
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some("SlingLauncher")),
        KeyBinding::new("down", SelectDown, Some("SlingLauncher")),
        KeyBinding::new("ctrl-p", TogglePin, Some("SlingLauncher")),
        KeyBinding::new("ctrl-k", ToggleActions, Some("SlingLauncher")),
        KeyBinding::new("ctrl-i", ToggleInspector, Some("SlingLauncher")),
        KeyBinding::new("ctrl-t", ToggleTheme, Some("SlingLauncher")),
        KeyBinding::new("tab", NextFilter, Some("SlingLauncher")),
        KeyBinding::new("shift-tab", PrevFilter, Some("SlingLauncher")),
        KeyBinding::new("enter", ConfirmItem, Some("SlingLauncher")),
        KeyBinding::new("escape", EscapeAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-q", QuitApp, Some("SlingLauncher")),
    ]);
}

enum ListRow {
    Heading(&'static str),
    Item {
        item_idx: usize,
        selectable_idx: usize,
    },
}

pub struct SlingLauncher {
    focus_handle: FocusHandle,
    search_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    engine: Arc<SlingEngine>,
    snapshot: Arc<IndexSnapshot>,
    on_rescan: Arc<dyn Fn() + Send + Sync>,
    is_scanning: bool,
    portable_root_label: SharedString,
    items: Vec<UiItem>,
    filter: FilterTab,
    selected_idx: usize,
    show_inspector: bool,
    show_actions: bool,
    action_idx: usize,
    dark_mode: bool,
    status_toast: Option<(SharedString, bool)>,
    _subscriptions: Vec<Subscription>,
}

impl SlingLauncher {
    pub fn new(
        engine: Arc<SlingEngine>,
        on_rescan: Arc<dyn Fn() + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索已安装 / 便携程序、别名或即时算式 (如 128 * 4)...")
        });
        search_input.update(cx, |input, cx| input.focus(window, cx));

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.selected_idx = 0;
                    this.show_actions = false;
                    this.scroll_handle.scroll_to_item(0);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.confirm_current(window, cx);
                }
                _ => {}
            },
        );

        let snapshot = engine.snapshot();
        let cfg = engine.config();
        let root_count = cfg.portable_roots.iter().filter(|r| r.enabled).count();
        let portable_root_label: SharedString = if root_count == 0 {
            "StartMenu · UWP · Scoop (config.toml 可添便携目录)".into()
        } else {
            format!("{root_count} 个便携根目录 · StartMenu · UWP · Scoop").into()
        };
        let items = project_items(&snapshot, root_count);

        Self {
            focus_handle: cx.focus_handle(),
            search_input,
            scroll_handle: ScrollHandle::new(),
            engine,
            snapshot,
            on_rescan,
            is_scanning: true,
            portable_root_label,
            items,
            filter: FilterTab::All,
            selected_idx: 0,
            show_inspector: cfg.show_inspector,
            show_actions: false,
            action_idx: 0,
            dark_mode: true,
            status_toast: None,
            _subscriptions: vec![sub],
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: Arc<IndexSnapshot>, cx: &mut Context<Self>) {
        let root_count = self
            .engine
            .config()
            .portable_roots
            .iter()
            .filter(|r| r.enabled)
            .count();
        self.items = project_items(&snapshot, root_count);
        self.snapshot = snapshot;
        self.is_scanning = false;
        cx.notify();
    }

    pub fn set_scanning(&mut self, scanning: bool, cx: &mut Context<Self>) {
        self.is_scanning = scanning;
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.search_input.read(cx).value().to_string()
    }

    fn filtered_indices(&self, query: &str) -> (Vec<usize>, usize) {
        let mut scored: Vec<(usize, i32)> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.hidden && self.filter.matches(item.source))
            .filter_map(|(idx, item)| item.match_score(query).map(|s| (idx, s)))
            .collect();
        scored.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| self.items[a.0].name.cmp(&self.items[b.0].name))
        });
        let total = scored.len();
        scored.truncate(MAX_RENDERED_ITEMS);
        (scored.into_iter().map(|(idx, _)| idx).collect(), total)
    }

    fn build_rows(&self, query: &str) -> (Vec<ListRow>, Vec<usize>, Vec<usize>, usize) {
        let (matched, total_matched) = self.filtered_indices(query);
        let mut rows = Vec::new();
        let mut selectable_item_indices = Vec::new();
        let mut selectable_row_positions = Vec::new();

        if !query.trim().is_empty() {
            if !matched.is_empty() {
                rows.push(ListRow::Heading("匹配结果"));
                for item_idx in matched {
                    let sel_ix = selectable_item_indices.len();
                    selectable_item_indices.push(item_idx);
                    selectable_row_positions.push(rows.len());
                    rows.push(ListRow::Item {
                        item_idx,
                        selectable_idx: sel_ix,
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
        let groups: [GroupRule; 4] = [
            ("置顶常用 · PINNED", |i| i.pinned),
            ("便携包 · PORTABLE", |i| {
                !i.pinned && i.source == SourceKind::Portable
            }),
            ("已安装 · INSTALLED", |i| {
                !i.pinned && matches!(i.source, SourceKind::Installed | SourceKind::Uwp)
            }),
            ("SCOOP 与快捷命令", |i| {
                !i.pinned && matches!(i.source, SourceKind::Scoop | SourceKind::Command)
            }),
        ];

        for (title, pred) in groups {
            let group_items: Vec<usize> = matched
                .iter()
                .copied()
                .filter(|&idx| pred(&self.items[idx]))
                .collect();
            if group_items.is_empty() {
                continue;
            }
            rows.push(ListRow::Heading(title));
            for item_idx in group_items {
                let sel_ix = selectable_item_indices.len();
                selectable_item_indices.push(item_idx);
                selectable_row_positions.push(rows.len());
                rows.push(ListRow::Item {
                    item_idx,
                    selectable_idx: sel_ix,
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

    fn selected_item_index(&self, cx: &App) -> Option<usize> {
        let (_, sel_items, _, _) = self.build_rows(&self.query(cx));
        if sel_items.is_empty() {
            None
        } else {
            Some(sel_items[self.selected_idx.min(sel_items.len() - 1)])
        }
    }

    fn current_actions(&self, cx: &App) -> Vec<ActionEntry> {
        self.selected_item_index(cx)
            .map(|idx| actions_for(&self.items[idx]))
            .unwrap_or_default()
    }

    pub fn set_action_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.action_idx = idx;
        cx.notify();
    }

    pub fn run_action_kind(
        &mut self,
        kind: AppActionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item_idx) = self.selected_item_index(cx) else {
            return;
        };
        let item = self.items[item_idx].clone();
        self.show_actions = false;

        if item.id.as_str() == RESCAN_COMMAND_ID {
            self.is_scanning = true;
            self.status_toast = Some(("正在后台重新扫描全部程序目录...".into(), false));
            (self.on_rescan)();
            self.search_input
                .update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }

        match kind {
            AppActionKind::Open => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let q = self.query(cx);
                let name = item.name.clone();
                let wd = item.working_dir.clone();
                let is_portable = item.source == SourceKind::Portable;

                self.status_toast = Some((
                    if is_portable {
                        format!("已记录启动 {name} · CWD: {wd}")
                    } else {
                        format!("已记录启动 {name} ({})", item.executable)
                    }
                    .into(),
                    true,
                ));

                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.record_launch(&id, Some(&q)) })
                        .await;
                    if let Ok(snap) = res {
                        let _ = this.update(cx, |view, cx| view.apply_snapshot(snap, cx));
                    }
                })
                .detach();
            }
            AppActionKind::RunAsAdmin => {
                self.status_toast = Some((
                    format!("管理员运行将在 M2 接入真实进程执行 ({})", item.executable).into(),
                    false,
                ));
            }
            AppActionKind::OpenFolder => {
                self.status_toast = Some((
                    format!("目录定位将在 M2 接入 Explorer ({})", item.working_dir).into(),
                    false,
                ));
            }
            AppActionKind::CopyPath => {
                let path = item.target_path.display().to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                self.status_toast = Some((format!("已复制路径: {path}").into(), true));
            }
            AppActionKind::TogglePin => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.toggle_pin(&id) })
                        .await;
                    if let Ok((pinned, snap)) = res {
                        let _ = this.update(cx, |view, cx| {
                            view.status_toast = Some((
                                if pinned {
                                    format!("已置顶 {name} (已持久化)")
                                } else {
                                    format!("已取消置顶 {name}")
                                }
                                .into(),
                                true,
                            ));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
            AppActionKind::HideFromIndex => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                self.selected_idx = self.selected_idx.saturating_sub(1);
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.set_hidden(&id, true) })
                        .await;
                    if let Ok(snap) = res {
                        let _ = this.update(cx, |view, cx| {
                            view.status_toast =
                                Some((format!("已从索引隐藏 {name} (已持久化)").into(), true));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
        }

        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn confirm_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_actions {
            let acts = self.current_actions(cx);
            if let Some(act) = acts.get(self.action_idx) {
                self.run_action_kind(act.kind, window, cx);
            }
            return;
        }
        let q = self.query(cx);
        if let Some(ans) = eval_quick_calc(&q) {
            cx.write_to_clipboard(ClipboardItem::new_string(ans.clone()));
            self.status_toast = Some((format!("已复制计算结果: {ans}").into(), true));
            cx.notify();
            return;
        }
        self.run_action_kind(AppActionKind::Open, window, cx);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.show_actions {
            let len = self.current_actions(cx).len();
            if len > 0 {
                let next = (self.action_idx as isize + delta).rem_euclid(len as isize) as usize;
                self.action_idx = next;
                cx.notify();
            }
            return;
        }
        let (_, sel_items, row_positions, _) = self.build_rows(&self.query(cx));
        let len = sel_items.len();
        if len == 0 {
            return;
        }
        let cur = self.selected_idx.min(len - 1);
        let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
        self.selected_idx = next;
        if let Some(&row_ix) = row_positions.get(next) {
            self.scroll_handle.scroll_to_item(row_ix);
        }
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark_mode = !self.dark_mode;
        let mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        self.status_toast = Some((
            if self.dark_mode {
                "已切换为 Obsidian 暗色主题"
            } else {
                "已切换为 Linear 浅色主题"
            }
            .into(),
            false,
        ));
        cx.notify();
    }

    fn count_for(&self, tab: FilterTab) -> usize {
        self.items
            .iter()
            .filter(|i| !i.hidden && tab.matches(i.source))
            .count()
    }
}

fn project_items(snapshot: &IndexSnapshot, portable_root_count: usize) -> Vec<UiItem> {
    let mut items: Vec<UiItem> = snapshot.entries.iter().map(UiItem::from_indexed).collect();
    items.push(UiItem::rescan_command(portable_root_count));
    items
}

impl Focusable for SlingLauncher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search_input.focus_handle(cx)
    }
}

impl Render for SlingLauncher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_mode(self.dark_mode);
        let query = self.query(cx);
        let calc_result = eval_quick_calc(&query);
        let (rows, sel_items, _, total_matched) = self.build_rows(&query);
        let sel_idx = if sel_items.is_empty() {
            0
        } else {
            self.selected_idx.min(sel_items.len() - 1)
        };
        let active_item = sel_items.get(sel_idx).map(|&idx| self.items[idx].clone());
        let active_actions = active_item.as_ref().map(actions_for).unwrap_or_default();
        let mode_tag = match self.engine.paths().mode {
            StorageMode::Portable => "Portable",
            StorageMode::Standard => "Standard",
        };
        let scan_ms = self.snapshot.scan_duration_ms;

        let header = h_flex()
            .id("drag-header")
            .h(px(56.0))
            .w_full()
            .flex_none()
            .px(px(16.0))
            .gap(px(10.0))
            .items_center()
            .bg(p.top_sheen())
            .border_b_1()
            .border_color(p.divider)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.0))
                    .rounded(px(7.0))
                    .bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
                    .child(
                        Icon::new(if query.is_empty() {
                            IconName::Command
                        } else {
                            IconName::Search
                        })
                        .size(px(14.0))
                        .text_color(p.accent_text),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        Input::new(&self.search_input)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .cleanable(true)
                            .large()
                            .p_0(),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(self.icon_btn(
                        "btn-inspector",
                        IconName::PanelRight,
                        self.show_inspector,
                        &p,
                        cx.listener(|this, _, _, cx| {
                            this.show_inspector = !this.show_inspector;
                            cx.notify();
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-theme",
                        if self.dark_mode {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        false,
                        &p,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        }),
                    ))
                    .child(self.icon_btn(
                        "btn-close",
                        IconName::X,
                        false,
                        &p,
                        cx.listener(|_, _, _, cx| {
                            cx.quit();
                        }),
                    )),
            );

        let filter_bar =
            h_flex()
                .h(px(38.0))
                .w_full()
                .flex_none()
                .px(px(14.0))
                .items_center()
                .justify_between()
                .bg(p.sub_bar_bg)
                .border_b_1()
                .border_color(p.divider)
                .child(h_flex().items_center().gap(px(4.0)).children(
                    FilterTab::ALL.into_iter().map(|tab| {
                        let active = self.filter == tab;
                        let count = self.count_for(tab);
                        let hover_bg = p.pill_hover_bg;
                        h_flex()
                            .id(("tab", tab as usize))
                            .h(px(24.0))
                            .px(px(9.0))
                            .rounded(px(6.0))
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .when(active, |this| {
                                this.bg(p.pill_active_bg)
                                    .border_1()
                                    .border_color(p.pill_active_border)
                            })
                            .when(!active, |this| this.hover(move |s| s.bg(hover_bg)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.filter = tab;
                                this.selected_idx = 0;
                                this.scroll_handle.scroll_to_item(0);
                                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if active { p.text_primary } else { p.text_muted })
                                    .child(tab.label()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(if active { p.accent_text } else { p.text_faint })
                                    .child(count.to_string()),
                            )
                    }),
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            Icon::new(IconName::Usb)
                                .size(px(11.5))
                                .text_color(p.success),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.text_muted)
                                .child(self.portable_root_label.clone()),
                        ),
                );

        let list_body = div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                v_flex()
                    .id("results-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .px(px(8.0))
                    .py(px(8.0))
                    .gap(px(2.0))
                    .when_some(calc_result.clone(), |this, ans| {
                        this.child(self.render_calc_card(&query, &ans, &p, cx))
                    })
                    .when(rows.is_empty() && calc_result.is_none(), |this| {
                        this.child(
                            v_flex()
                                .py(px(54.0))
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(px(24.0))
                                        .text_color(p.text_faint),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(p.text_secondary)
                                        .child(if self.is_scanning {
                                            "正在后台扫描本机程序与便携目录..."
                                        } else {
                                            "未找到匹配的程序或便携包"
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_muted)
                                        .child("可按 Esc 清空搜索或切换筛选范围"),
                                ),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(row_ix, row)| {
                        match row {
                            ListRow::Heading(title) => div()
                                .id(("heading", row_ix))
                                .px(px(10.0))
                                .pt(px(if row_ix == 0 { 2.0 } else { 10.0 }))
                                .pb(px(4.0))
                                .text_size(px(10.0))
                                .font_semibold()
                                .text_color(p.text_muted)
                                .child(title)
                                .into_any_element(),
                            ListRow::Item {
                                item_idx,
                                selectable_idx,
                            } => {
                                let item = &self.items[item_idx];
                                let selected = selectable_idx == sel_idx && calc_result.is_none();
                                let hover_bg = p.row_hover_bg;

                                h_flex()
                                    .id(SharedString::from(item.id.as_str().to_string()))
                                    .relative()
                                    .w_full()
                                    .h(px(46.0))
                                    .px(px(10.0))
                                    .gap(px(10.0))
                                    .rounded(px(8.0))
                                    .items_center()
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(if selected {
                                        p.row_selected_border
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .when(selected, |this| this.bg(p.row_selected_bg))
                                    .when(!selected, |this| this.hover(move |s| s.bg(hover_bg)))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered && this.selected_idx != selectable_idx {
                                            this.selected_idx = selectable_idx;
                                            cx.notify();
                                        }
                                    }))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected_idx = selectable_idx;
                                        this.run_action_kind(AppActionKind::Open, window, cx);
                                    }))
                                    .when(selected, |this| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .left(px(0.0))
                                                .top(px(10.0))
                                                .bottom(px(10.0))
                                                .w(px(2.5))
                                                .rounded_r(px(3.0))
                                                .bg(p.accent),
                                        )
                                    })
                                    .child(app_squircle(
                                        item.icon,
                                        item.gradient,
                                        px(30.0),
                                        px(15.0),
                                        px(8.0),
                                    ))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(1.5))
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(13.0))
                                                            .font_medium()
                                                            .text_color(if selected {
                                                                p.text_primary
                                                            } else {
                                                                p.text_secondary
                                                            })
                                                            .child(item.name.clone()),
                                                    )
                                                    .when(item.pinned, |this| {
                                                        this.child(
                                                            Icon::new(IconName::Pin)
                                                                .size(px(10.5))
                                                                .text_color(p.accent_text),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .text_color(p.text_muted)
                                                    .child(item.subtitle.clone()),
                                            ),
                                    )
                                    .child(source_badge(item.source, &p))
                                    .when(selected, |this| this.child(kbd_cap("↵", &p)))
                                    .into_any_element()
                            }
                        }
                    })),
            )
            .child(Scrollbar::vertical(&self.scroll_handle));

        let footer_status = if self.is_scanning {
            format!("Sling · {mode_tag} · 正在同步扫描...")
        } else if scan_ms > 0 {
            format!("Sling · {mode_tag} · {total_matched} 项就绪 ({scan_ms}ms)")
        } else {
            format!("Sling · {mode_tag} · {total_matched} 项就绪")
        };

        let footer = h_flex()
            .h(px(38.0))
            .w_full()
            .flex_none()
            .px(px(14.0))
            .items_center()
            .justify_between()
            .bg(p.footer_bg)
            .border_t_1()
            .border_color(p.divider)
            .child(match &self.status_toast {
                Some((msg, is_ok)) => h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(px(12.0))
                    .px(px(7.0))
                    .py(px(2.5))
                    .rounded(px(6.0))
                    .when(*is_ok, |this| this.bg(p.success_bg))
                    .when(!*is_ok, |this| this.bg(p.accent_soft))
                    .child(
                        Icon::new(if *is_ok {
                            IconName::Check
                        } else {
                            IconName::Sparkles
                        })
                        .size(px(12.5))
                        .text_color(if *is_ok {
                            p.success
                        } else {
                            p.accent_text
                        }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(if *is_ok { p.success } else { p.text_secondary })
                            .child(msg.clone()),
                    ),
                None => h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::new(IconName::Rocket)
                            .size(px(12.5))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.text_muted)
                            .child(footer_status),
                    ),
            })
            .child(
                h_flex()
                    .items_center()
                    .gap(px(12.0))
                    .flex_none()
                    .child(footer_hint("↑↓", "选择", &p))
                    .child(footer_hint("Tab", "筛选", &p))
                    .child(footer_hint("↵", "启动", &p))
                    .child(
                        h_flex()
                            .id("footer-actions-btn")
                            .items_center()
                            .gap(px(5.0))
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .when(self.show_actions, |this| this.bg(p.accent_soft))
                            .hover(move |s| s.bg(p.pill_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_actions = !this.show_actions;
                                this.action_idx = 0;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(if self.show_actions {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    })
                                    .child("更多操作"),
                            )
                            .child(kbd_cap("Ctrl+K", &p)),
                    ),
            );

        let _ = window;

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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.show_actions {
                        this.show_actions = false;
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.move_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.move_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                this.confirm_current(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextFilter, window, cx| {
                this.filter = this.filter.next();
                this.selected_idx = 0;
                this.show_actions = false;
                this.scroll_handle.scroll_to_item(0);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PrevFilter, window, cx| {
                this.filter = this.filter.prev();
                this.selected_idx = 0;
                this.show_actions = false;
                this.scroll_handle.scroll_to_item(0);
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleActions, _, cx| {
                this.show_actions = !this.show_actions;
                this.action_idx = 0;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| {
                this.show_inspector = !this.show_inspector;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TogglePin, window, cx| {
                this.run_action_kind(AppActionKind::TogglePin, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, window, cx| {
                if this.show_actions {
                    this.show_actions = false;
                } else if !this.query(cx).is_empty() {
                    this.search_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    this.selected_idx = 0;
                } else if this.filter != FilterTab::All {
                    this.filter = FilterTab::All;
                    this.selected_idx = 0;
                } else {
                    this.status_toast = None;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| {
                cx.quit();
            }))
            .child(header)
            .child(filter_bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(list_body)
                    .when(self.show_inspector, |this| {
                        this.child(render_inspector(active_item.as_ref(), &p, cx))
                    }),
            )
            .child(footer)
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
                    &p,
                    cx,
                ))
            })
    }
}

impl SlingLauncher {
    fn icon_btn(
        &self,
        id: &'static str,
        icon: IconName,
        active: bool,
        p: &Palette,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let hover_bg = p.pill_hover_bg;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(active, |this| {
                this.bg(p.accent_soft)
                    .border_1()
                    .border_color(p.accent_border)
            })
            .when(!active, |this| this.hover(move |s| s.bg(hover_bg)))
            .on_click(on_click)
            .child(Icon::new(icon).size(px(14.0)).text_color(if active {
                p.accent_text
            } else {
                p.text_muted
            }))
    }

    fn render_calc_card(
        &self,
        expr: &str,
        ans: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ans_owned = ans.to_string();
        h_flex()
            .id("calc-card")
            .w_full()
            .mb(px(6.0))
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(ans_owned.clone()));
                this.status_toast = Some((format!("已复制计算结果: {ans_owned}").into(), true));
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(app_squircle(
                        IconName::Calculator,
                        (0x6366F1FF, 0x8B5CF6FF),
                        px(32.0),
                        px(16.0),
                        px(8.0),
                    ))
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.accent_text)
                                    .child(format!("即时计算 · {expr}")),
                            )
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(format!("= {ans}")),
                            ),
                    ),
            )
            .child(kbd_cap("↵ 复制结果", p))
    }
}

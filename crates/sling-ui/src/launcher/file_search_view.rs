use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{FileSearchItem, UiLanguage};

use super::{SlingLauncher, file_search_ops::FileSearchUiState};
use crate::{
    i18n::strings,
    theme::{Palette, s},
    widgets::{app_squircle, kbd_cap},
};

impl SlingLauncher {
    pub(super) fn render_file_search_body(
        &self,
        sel_idx: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let lang = self.lang;
        let state = self.file_search_state.clone();

        let (heading, rows): (SharedString, Vec<FileSearchItem>) = match &state {
            FileSearchUiState::Results {
                total_count, items, ..
            } => (
                match lang {
                    UiLanguage::ZhCn => format!(
                        "{} · 显示 {} / 共 {} 项",
                        t.file_search_heading,
                        items.len(),
                        total_count
                    ),
                    UiLanguage::EnUs => format!(
                        "{} · {} of {}",
                        t.file_search_heading,
                        items.len(),
                        total_count
                    ),
                }
                .into(),
                items.clone(),
            ),
            _ => (t.file_search_heading.into(), Vec::new()),
        };

        let empty_notice: Option<(SharedString, SharedString)> = match &state {
            FileSearchUiState::Prompt { prefix } => Some((
                match lang {
                    UiLanguage::ZhCn => {
                        format!("输入文件名或 Everything 语法，例如 {prefix} *.pdf")
                    }
                    UiLanguage::EnUs => {
                        format!("Type a file name or Everything query, e.g. {prefix} *.pdf")
                    }
                }
                .into(),
                t.ext_everything_hint.into(),
            )),
            FileSearchUiState::Searching { .. } => {
                Some((t.file_search_searching.into(), "".into()))
            }
            FileSearchUiState::Unavailable => Some((
                t.file_search_unavailable_title.into(),
                t.file_search_unavailable_hint.into(),
            )),
            FileSearchUiState::Results { items, .. } if items.is_empty() => {
                Some((t.file_search_no_matches.into(), t.empty_hint.into()))
            }
            _ => None,
        };

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .id("file-results-scroll")
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.file_scroll_handle)
                            .px(s(8.0))
                            .py(s(8.0))
                            .gap(s(2.0))
                            .child(
                                div()
                                    .px(s(10.0))
                                    .pt(s(2.0))
                                    .pb(s(4.0))
                                    .text_size(s(10.0))
                                    .font_semibold()
                                    .text_color(p.text_muted)
                                    .child(heading),
                            )
                            .when_some(empty_notice, |this, (title, hint)| {
                                this.child(
                                    v_flex()
                                        .id("file-search-notice")
                                        .test_support()
                                        .py(s(42.0))
                                        .px(s(18.0))
                                        .items_center()
                                        .gap(s(7.0))
                                        .child(
                                            Icon::new(IconName::FolderOpen)
                                                .size(s(24.0))
                                                .text_color(p.text_faint),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(13.0))
                                                .text_color(p.text_secondary)
                                                .child(title),
                                        )
                                        .when(!hint.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_size(s(10.5))
                                                    .text_color(p.text_muted)
                                                    .child(hint),
                                            )
                                        }),
                                )
                            })
                            .children(rows.into_iter().enumerate().map(|(ix, item)| {
                                render_file_row(
                                    ix,
                                    item,
                                    ix == sel_idx,
                                    t.file_search_folder_badge,
                                    t.file_search_file_badge,
                                    p,
                                    cx,
                                )
                            })),
                    )
                    .child(Scrollbar::vertical(&self.file_scroll_handle)),
            )
    }
}

fn render_file_row(
    ix: usize,
    item: FileSearchItem,
    selected: bool,
    folder_badge: &'static str,
    file_badge: &'static str,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let hover_bg = p.row_hover_bg;
    let parent_dir = item
        .path
        .parent()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    let meta_badge: SharedString = if item.is_folder {
        folder_badge.into()
    } else if let Some(sz) = item.size_bytes {
        format_file_size(sz).into()
    } else {
        file_badge.into()
    };
    let (icon_name, gradient) = if item.is_folder {
        (IconName::FolderOpen, (0xF59E0BFF, 0xD97706FF))
    } else {
        (IconName::FileCode, (0x3B82F6FF, 0x2563EBFF))
    };

    h_flex()
        .id(SharedString::from(format!("file-hit-{ix}")))
        .test_support()
        .relative()
        .w_full()
        .h(s(46.0))
        .px(s(10.0))
        .gap(s(10.0))
        .rounded(s(8.0))
        .items_center()
        .cursor_pointer()
        .border_1()
        .border_color(if selected {
            p.row_selected_border
        } else {
            gpui_kit::transparent_black()
        })
        .when(selected, |el| el.bg(p.row_selected_bg))
        .when(!selected, |el| el.hover(move |st| st.bg(hover_bg)))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.select_index(ix, cx);
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.activate_file_search_item(ix, cx);
        }))
        .when(selected, |el| {
            el.child(
                div()
                    .absolute()
                    .left(s(0.0))
                    .top(s(10.0))
                    .bottom(s(10.0))
                    .w(s(2.5))
                    .rounded_r(s(3.0))
                    .bg(p.accent),
            )
        })
        .child(app_squircle(icon_name, gradient, s(30.0), s(15.0), s(8.0)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(s(1.5))
                .child(
                    div()
                        .truncate()
                        .text_size(s(12.5))
                        .font_medium()
                        .text_color(if selected {
                            p.text_primary
                        } else {
                            p.text_secondary
                        })
                        .child(item.name),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(s(10.5))
                        .text_color(p.text_muted)
                        .child(parent_dir),
                ),
        )
        .child(
            div()
                .flex_none()
                .px(s(6.0))
                .py(s(1.5))
                .rounded(s(5.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .text_size(s(9.5))
                .text_color(p.text_muted)
                .child(meta_badge),
        )
        .when(selected, |el| el.child(kbd_cap("↵", p)))
}

pub(crate) fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

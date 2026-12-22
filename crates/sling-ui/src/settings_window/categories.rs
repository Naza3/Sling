use std::collections::HashMap;

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{CategoryDef, UiLanguage};

use super::{
    SettingsTab, SlingSettingsWindow,
    appearance::{section_card, section_heading},
    categories_row::{render_category_row, render_editing_row},
};
use crate::{
    i18n::strings,
    theme::{Palette, s},
};

/// Drag payload for GPUI native drag-to-reorder category rows.
#[derive(Clone, Debug)]
pub(super) struct DraggedCategory {
    pub from_index: usize,
    pub label: SharedString,
}

pub(super) struct DragCategoryGhost {
    pub label: SharedString,
    pub bg: gpui_kit::Hsla,
    pub border: gpui_kit::Hsla,
    pub text: gpui_kit::Hsla,
}

impl Render for DragCategoryGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(s(12.0))
            .py(s(6.0))
            .gap(s(6.0))
            .items_center()
            .rounded(s(8.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .child(
                Icon::new(IconName::GripVertical)
                    .size(s(12.0))
                    .text_color(self.text),
            )
            .child(
                div()
                    .text_size(s(11.5))
                    .font_medium()
                    .text_color(self.text)
                    .child(self.label.clone()),
            )
    }
}

pub(super) fn render_categories_section(
    view: &SlingSettingsWindow,
    categories: &[CategoryDef],
    category_counts: &HashMap<String, usize>,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let hover_bg = p.pill_hover_bg;
    let total = categories.len();

    v_flex().gap(s(12.0)).child(
        section_card(p)
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(s(8.0))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(s(6.0))
                            .child(
                                div().flex_none().child(
                                    Icon::new(IconName::Tag)
                                        .size(s(13.0))
                                        .text_color(p.accent_text),
                                ),
                            )
                            .child(section_heading(t.cat_heading, p)),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(s(6.0))
                            .child(
                                h_flex()
                                    .id("cat-go-ai-btn")
                                    .test_support()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .px(s(9.0))
                                    .py(s(3.5))
                                    .gap(s(4.0))
                                    .items_center()
                                    .rounded(s(6.0))
                                    .bg(p.accent_soft)
                                    .border_1()
                                    .border_color(p.accent_border)
                                    .cursor_pointer()
                                    .text_size(s(10.0))
                                    .text_color(p.accent_text)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_active_tab(SettingsTab::Ai, window, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Sparkles)
                                            .size(s(11.0))
                                            .text_color(p.accent_text),
                                    )
                                    .child(t.cat_go_ai),
                            )
                            .child(
                                div()
                                    .id("cat-reset-defaults-btn")
                                    .test_support()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .px(s(9.0))
                                    .py(s(3.5))
                                    .rounded(s(6.0))
                                    .bg(p.kbd_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .cursor_pointer()
                                    .text_size(s(10.0))
                                    .text_color(p.text_muted)
                                    .hover(move |st| st.bg(hover_bg))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reset_default_categories(window, cx);
                                    }))
                                    .child(t.cat_reset),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(s(10.0))
                    .line_height(s(14.5))
                    .text_color(p.text_muted)
                    .child(t.cat_hint),
            )
            .when(categories.is_empty(), |this| {
                this.child(
                    div()
                        .px(s(10.0))
                        .py(s(10.0))
                        .rounded(s(7.0))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .text_size(s(10.5))
                        .text_color(p.text_muted)
                        .child(t.cat_empty_hint),
                )
            })
            .child(
                v_flex()
                    .gap(s(5.0))
                    .children(categories.iter().enumerate().map(|(ix, cat)| {
                        let count = category_counts.get(&cat.id).copied().unwrap_or(0);
                        let is_editing = view
                            .editing_category
                            .as_ref()
                            .is_some_and(|ed| ed.id.eq_ignore_ascii_case(&cat.id));
                        if is_editing && let Some(ed) = &view.editing_category {
                            render_editing_row(ix, ed, lang, p, cx).into_any_element()
                        } else {
                            render_category_row(ix, total, cat, count, lang, p, cx)
                                .into_any_element()
                        }
                    })),
            )
            .child(render_add_category_row(view, lang, p, cx)),
    )
}

fn render_add_category_row(
    view: &SlingSettingsWindow,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let t = strings(lang);
    h_flex()
        .pt(s(4.0))
        .flex_wrap()
        .gap(s(6.0))
        .items_center()
        .child(
            div()
                .id("cat-name-box")
                .test_support()
                .flex_1()
                .min_w(s(120.0))
                .px(s(8.0))
                .py(s(4.0))
                .rounded(s(7.0))
                .bg(p.kbd_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    Input::new(&view.ai_cat_name_input)
                        .id("cat-name-input")
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .small()
                        .p_0(),
                ),
        )
        .child(
            div()
                .id("cat-hint-box")
                .test_support()
                .flex_1()
                .min_w(s(140.0))
                .px(s(8.0))
                .py(s(4.0))
                .rounded(s(7.0))
                .bg(p.kbd_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    Input::new(&view.ai_cat_hint_input)
                        .id("cat-hint-input")
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .small()
                        .p_0(),
                ),
        )
        .child(
            div()
                .id("cat-add-btn")
                .test_support()
                .flex_none()
                .whitespace_nowrap()
                .px(s(11.0))
                .py(s(5.0))
                .rounded(s(7.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .cursor_pointer()
                .text_size(s(10.5))
                .font_medium()
                .text_color(p.accent_text)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.add_category_from_settings(window, cx);
                }))
                .child(t.cat_add),
        )
}

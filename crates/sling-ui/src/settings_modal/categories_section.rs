use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
};
use sling_core::{CategoryDef, UiLanguage};

use super::SettingsModalState;
use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, s},
};

pub(super) fn render_categories_section(
    state: &SettingsModalState,
    categories: &[CategoryDef],
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let hover_bg = p.pill_hover_bg;

    v_flex()
        .gap(s(7.0))
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .gap(s(6.0))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(s(5.0))
                        .child(
                            div().flex_none().child(
                                Icon::new(IconName::Tag)
                                    .size(s(12.0))
                                    .text_color(p.accent_text),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(s(11.0))
                                .font_semibold()
                                .text_color(p.text_secondary)
                                .child(t.cat_heading),
                        ),
                )
                .child(
                    div()
                        .id("cat-reset-defaults-btn")
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .px(s(8.0))
                        .py(s(2.5))
                        .rounded(s(5.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .cursor_pointer()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .hover(move |st| st.bg(hover_bg))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reset_default_categories(cx);
                        }))
                        .child(t.cat_reset),
                ),
        )
        .child(
            div()
                .text_size(s(10.0))
                .line_height(s(14.0))
                .text_color(p.text_muted)
                .child(t.cat_hint),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(5.0))
                .children(categories.iter().enumerate().map(|(ix, cat)| {
                    let id = cat.id.clone();
                    let label = cat.display_name(lang).to_string();
                    let hint = cat.hint.trim().to_string();
                    let del_hover = p.pill_hover_bg;

                    h_flex()
                        .id(("cat-chip", ix))
                        .test_support()
                        .items_center()
                        .gap(s(5.0))
                        .px(s(8.0))
                        .py(s(3.5))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            div()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(p.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .max_w(s(120.0))
                                .truncate()
                                .text_size(s(9.5))
                                .text_color(p.text_faint)
                                .child(if hint.is_empty() {
                                    SharedString::new_static("")
                                } else {
                                    SharedString::from(hint)
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("cat-del-{}", cat.id)))
                                .test_support()
                                .px(s(3.0))
                                .rounded(s(4.0))
                                .cursor_pointer()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .hover(move |st| st.bg(del_hover).text_color(p.danger))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.delete_category_by_id(&id, cx);
                                }))
                                .child("×"),
                        )
                })),
        )
        .child(
            h_flex()
                .gap(s(6.0))
                .items_center()
                .child(
                    div()
                        .id("cat-name-box")
                        .test_support()
                        .w(s(155.0))
                        .min_w_0()
                        .px(s(8.0))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&state.ai_cat_name_input)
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
                        .flex_1()
                        .min_w_0()
                        .px(s(8.0))
                        .py(s(3.0))
                        .rounded(s(6.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&state.ai_cat_hint_input)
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
                        .px(s(10.0))
                        .py(s(4.5))
                        .rounded(s(6.0))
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
                ),
        )
}

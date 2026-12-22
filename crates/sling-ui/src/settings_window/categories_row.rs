use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{CategoryDef, UiLanguage};

use super::{
    EditingCategoryState, SlingSettingsWindow,
    categories::{DragCategoryGhost, DraggedCategory},
};
use crate::{
    i18n::strings,
    theme::{Palette, s},
};

pub(super) fn render_category_row(
    ix: usize,
    total: usize,
    cat: &CategoryDef,
    app_count: usize,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let id_edit = cat.id.clone();
    let id_del = cat.id.clone();
    let label = SharedString::from(cat.display_name(lang).to_string());
    let hint = cat.hint.trim().to_string();
    let hover_bg = p.pill_hover_bg;
    let accent = p.accent;
    let ghost_bg = p.popover_bg;
    let ghost_border = p.accent_border;
    let ghost_text = p.accent_text;
    let can_up = ix > 0;
    let can_down = ix + 1 < total;
    let count_label = match lang {
        UiLanguage::ZhCn => format!("{app_count} 项"),
        UiLanguage::EnUs => format!("{app_count}"),
    };

    h_flex()
        .id(("cat-row", ix))
        .test_support()
        .w_full()
        .px(s(9.0))
        .py(s(6.5))
        .gap(s(8.0))
        .items_center()
        .rounded(s(8.0))
        .bg(p.kbd_bg)
        .border_1()
        .border_color(p.card_border)
        .hover(move |st| st.bg(hover_bg))
        .on_drag(
            DraggedCategory {
                from_index: ix,
                label: label.clone(),
            },
            move |drag, _, _, cx| {
                cx.new(|_| DragCategoryGhost {
                    label: drag.label.clone(),
                    bg: ghost_bg,
                    border: ghost_border,
                    text: ghost_text,
                })
            },
        )
        .drag_over::<DraggedCategory>(move |style, _, _, _| style.border_color(accent).border_2())
        .on_drop(
            cx.listener(move |this, dragged: &DraggedCategory, window, cx| {
                this.reorder_category(dragged.from_index, ix, window, cx);
            }),
        )
        .child(
            div()
                .flex_none()
                .cursor_grab()
                .text_color(p.text_faint)
                .child(Icon::new(IconName::GripVertical).size(s(13.0))),
        )
        .child(
            div()
                .flex_none()
                .w(s(20.0))
                .text_center()
                .text_size(s(10.0))
                .font_medium()
                .text_color(p.text_faint)
                .child((ix + 1).to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(s(1.0))
                .child(
                    div()
                        .truncate()
                        .text_size(s(11.5))
                        .font_medium()
                        .text_color(p.text_primary)
                        .child(label),
                )
                .when(!hint.is_empty(), |this| {
                    this.child(
                        div()
                            .truncate()
                            .text_size(s(9.5))
                            .text_color(p.text_muted)
                            .child(hint),
                    )
                }),
        )
        .child(
            div()
                .flex_none()
                .px(s(7.0))
                .py(s(1.5))
                .rounded_full()
                .bg(p.card_bg)
                .border_1()
                .border_color(p.divider)
                .text_size(s(9.5))
                .text_color(if app_count > 0 {
                    p.text_secondary
                } else {
                    p.text_faint
                })
                .child(count_label),
        )
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .gap(s(3.0))
                .child(row_icon_btn(
                    ("cat-up", ix),
                    IconName::ArrowUp,
                    can_up,
                    false,
                    p,
                    cx.listener(move |this, _, window, cx| {
                        if ix > 0 {
                            this.reorder_category(ix, ix - 1, window, cx);
                        }
                    }),
                ))
                .child(row_icon_btn(
                    ("cat-down", ix),
                    IconName::ArrowDown,
                    can_down,
                    false,
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.reorder_category(ix, ix + 1, window, cx);
                    }),
                ))
                .child(row_icon_btn(
                    SharedString::from(format!("cat-edit-{}", cat.id)),
                    IconName::Pencil,
                    true,
                    false,
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.start_edit_category(&id_edit, window, cx);
                    }),
                ))
                .child(row_icon_btn(
                    SharedString::from(format!("cat-del-{}", cat.id)),
                    IconName::X,
                    true,
                    true,
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.delete_category_by_id(&id_del, window, cx);
                    }),
                )),
        )
}

pub(super) fn render_editing_row(
    ix: usize,
    ed: &EditingCategoryState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let t = strings(lang);
    let hover_bg = p.pill_hover_bg;
    h_flex()
        .id(("cat-edit-row", ix))
        .test_support()
        .w_full()
        .flex_wrap()
        .px(s(9.0))
        .py(s(6.5))
        .gap(s(6.0))
        .items_center()
        .rounded(s(8.0))
        .bg(p.accent_soft)
        .border_1()
        .border_color(p.accent_border)
        .child(
            div()
                .id("cat-edit-name-box")
                .test_support()
                .flex_1()
                .min_w(s(120.0))
                .px(s(7.0))
                .py(s(3.0))
                .rounded(s(6.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.accent_border)
                .child(
                    Input::new(&ed.name_input)
                        .id("cat-edit-name-input")
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .small()
                        .p_0(),
                ),
        )
        .child(
            div()
                .id("cat-edit-hint-box")
                .test_support()
                .flex_1()
                .min_w(s(140.0))
                .px(s(7.0))
                .py(s(3.0))
                .rounded(s(6.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    Input::new(&ed.hint_input)
                        .id("cat-edit-hint-input")
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .small()
                        .p_0(),
                ),
        )
        .child(
            div()
                .id("cat-edit-save")
                .test_support()
                .flex_none()
                .whitespace_nowrap()
                .px(s(9.0))
                .py(s(4.0))
                .rounded(s(6.0))
                .bg(p.accent)
                .cursor_pointer()
                .text_size(s(10.0))
                .font_medium()
                .text_color(gpui_kit::white())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.save_edit_category(window, cx);
                }))
                .child(t.cat_edit_save),
        )
        .child(
            div()
                .id("cat-edit-cancel")
                .test_support()
                .flex_none()
                .whitespace_nowrap()
                .px(s(8.0))
                .py(s(4.0))
                .rounded(s(6.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.card_border)
                .cursor_pointer()
                .text_size(s(10.0))
                .text_color(p.text_secondary)
                .hover(move |st| st.bg(hover_bg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.cancel_edit_category(window, cx);
                }))
                .child(t.cat_edit_cancel),
        )
}

fn row_icon_btn(
    id: impl Into<gpui_kit::ElementId>,
    icon: IconName,
    enabled: bool,
    danger: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.card_bg;
    let color = if !enabled {
        p.text_faint
    } else if danger {
        p.danger
    } else {
        p.text_muted
    };
    div()
        .id(id)
        .test_support()
        .flex()
        .items_center()
        .justify_center()
        .size(s(22.0))
        .rounded(s(5.5))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(move |st| st.bg(hover_bg))
                .on_click(on_click)
        })
        .when(!enabled, |this| this.opacity(0.35))
        .child(Icon::new(icon).size(s(11.5)).text_color(color))
}

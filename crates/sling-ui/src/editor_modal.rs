use gpui_kit::{
    BoxShadow, Context, Entity, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputState},
        scroll::Scrollbar,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::{AppId, CategoryDef, UiLanguage};

use crate::{
    i18n::strings,
    launcher::SlingLauncher,
    theme::{Palette, s},
    widgets::kbd_cap,
};

pub struct MetadataEditorState {
    pub app_id: AppId,
    pub app_name: SharedString,
    pub has_manual_category: bool,
    pub current_category_id: SharedString,
    /// Pre-filled category text when the editor opened; used to avoid accidentally locking an
    /// AI category as a manual override when the user only edited aliases.
    pub initial_category_text: String,
    pub aliases_input: Entity<InputState>,
    pub category_input: Entity<InputState>,
    pub body_scroll_handle: ScrollHandle,
}

pub fn render_metadata_editor(
    editor: &MetadataEditorState,
    categories: &[CategoryDef],
    modal_focus_handle: &FocusHandle,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let hover_bg = p.pill_hover_bg;
    let shadow = BoxShadow {
        color: rgba(0x00000090).into(),
        offset: point(px(0.0), px(16.0)),
        blur_radius: px(36.0),
        spread_radius: px(0.0),
        inset: false,
    };

    div()
        .id("metadata-modal-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000068))
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left {
                this.close_metadata_editor(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
        }))
        .child(
            v_flex()
                .id("metadata-modal-card")
                .test_support()
                .track_focus(modal_focus_handle)
                .w(s(420.0))
                .max_w(gpui_kit::relative(0.92))
                .max_h(gpui_kit::relative(0.90))
                .overflow_hidden()
                .rounded(s(12.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(s(14.0))
                .gap(s(10.0))
                .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    if !window.default_prevented() {
                        this.focus_modal_container(window, cx);
                        window.prevent_default();
                    }
                    cx.stop_propagation();
                }))
                .child(
                    h_flex()
                        .flex_none()
                        .gap(s(8.0))
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(s(8.0))
                                .child(
                                    div().flex_none().child(
                                        Icon::new(IconName::Tag)
                                            .size(s(14.0))
                                            .text_color(p.accent_text),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(s(13.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(format!(
                                            "{} · {}",
                                            t.meta_title_prefix, editor.app_name
                                        )),
                                ),
                        )
                        .child(div().flex_none().child(kbd_cap("Esc", p))),
                )
                .child(div().flex_none().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .id("metadata-modal-body")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&editor.body_scroll_handle)
                                .pr(s(6.0))
                                .gap(s(10.0))
                                .child(
                                    v_flex()
                                        .gap(s(5.0))
                                        .child(
                                            div()
                                                .text_size(s(11.0))
                                                .text_color(p.text_secondary)
                                                .child(t.meta_aliases_label),
                                        )
                                        .child(
                                            div()
                                                .px(s(8.0))
                                                .py(s(4.0))
                                                .rounded(s(7.0))
                                                .bg(p.card_bg)
                                                .border_1()
                                                .border_color(p.card_border)
                                                .child(
                                                    Input::new(&editor.aliases_input)
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .focus_bordered(false)
                                                        .small()
                                                        .p_0(),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .gap(s(6.0))
                                        .child(
                                            h_flex()
                                                .justify_between()
                                                .items_center()
                                                .gap(s(6.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(s(11.0))
                                                        .text_color(p.text_secondary)
                                                        .child(t.meta_category_label),
                                                )
                                                .when(editor.has_manual_category, |this| {
                                                    this.child(
                                                        div()
                                                            .id("meta-reset-category-btn")
                                                            .test_support()
                                                            .flex_none()
                                                            .whitespace_nowrap()
                                                            .px(s(7.0))
                                                            .py(s(2.0))
                                                            .rounded(s(5.0))
                                                            .bg(p.card_bg)
                                                            .border_1()
                                                            .border_color(p.card_border)
                                                            .cursor_pointer()
                                                            .text_size(s(9.5))
                                                            .text_color(p.text_muted)
                                                            .hover(move |st| st.bg(hover_bg))
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.reset_metadata_category(
                                                                        window, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(t.meta_category_reset),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("meta-category-box")
                                                .test_support()
                                                .px(s(8.0))
                                                .py(s(4.0))
                                                .rounded(s(7.0))
                                                .bg(p.card_bg)
                                                .border_1()
                                                .border_color(p.card_border)
                                                .child(
                                                    Input::new(&editor.category_input)
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .focus_bordered(false)
                                                        .small()
                                                        .p_0(),
                                                ),
                                        )
                                        .when(!categories.is_empty(), |this| {
                                            let cur_id = editor.current_category_id.clone();
                                            this.child(
                                                v_flex()
                                                    .gap(s(4.0))
                                                    .child(
                                                        div()
                                                            .text_size(s(9.5))
                                                            .text_color(p.text_faint)
                                                            .child(t.meta_category_quick_pick),
                                                    )
                                                    .child(h_flex().flex_wrap().gap(s(4.0)).children(
                                                        categories.iter().enumerate().map(|(ix, cat)| {
                                                            let label =
                                                                cat.display_name(lang).to_string();
                                                            let pick_label = label.clone();
                                                            let active = cur_id
                                                                .eq_ignore_ascii_case(&cat.id);
                                                            div()
                                                                .id(("meta-cat-pill", ix))
                                                                .test_support()
                                                                .px(s(7.0))
                                                                .py(s(2.5))
                                                                .rounded(s(5.0))
                                                                .cursor_pointer()
                                                                .border_1()
                                                                .text_size(s(10.0))
                                                                .bg(if active {
                                                                    p.accent_soft
                                                                } else {
                                                                    p.card_bg
                                                                })
                                                                .border_color(if active {
                                                                    p.accent_border
                                                                } else {
                                                                    p.card_border
                                                                })
                                                                .text_color(if active {
                                                                    p.accent_text
                                                                } else {
                                                                    p.text_secondary
                                                                })
                                                                .hover(move |st| {
                                                                    st.bg(if active {
                                                                        p.accent_soft
                                                                    } else {
                                                                        hover_bg
                                                                    })
                                                                })
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.set_metadata_category_draft(
                                                                            &pick_label,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(label)
                                                        }),
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        .child(Scrollbar::vertical(&editor.body_scroll_handle)),
                )
                .child(div().flex_none().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    h_flex()
                        .flex_none()
                        .justify_end()
                        .gap(s(8.0))
                        .child(
                            div()
                                .id("meta-cancel-btn")
                                .test_support()
                                .flex_none()
                                .whitespace_nowrap()
                                .px(s(12.0))
                                .py(s(5.0))
                                .rounded(s(7.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .cursor_pointer()
                                .text_size(s(11.5))
                                .text_color(p.text_secondary)
                                .hover(|st| st.bg(p.pill_hover_bg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_metadata_editor(window, cx);
                                }))
                                .child(t.meta_cancel),
                        )
                        .child(
                            div()
                                .id("meta-save-btn")
                                .test_support()
                                .flex_none()
                                .whitespace_nowrap()
                                .px(s(14.0))
                                .py(s(5.0))
                                .rounded(s(7.0))
                                .bg(p.accent_soft)
                                .border_1()
                                .border_color(p.accent_border)
                                .cursor_pointer()
                                .text_size(s(11.5))
                                .font_medium()
                                .text_color(p.accent_text)
                                .hover(|st| st.bg(p.accent_border))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_metadata_editor(window, cx);
                                }))
                                .child(t.meta_save),
                        ),
                ),
        )
}

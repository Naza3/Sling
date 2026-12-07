use gpui_kit::{
    BoxShadow, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div, point, px, rgba,
};
use sling_core::AppId;

use crate::{
    launcher::SlingLauncher,
    theme::{Palette, s},
    widgets::kbd_cap,
};

pub struct MetadataEditorState {
    pub app_id: AppId,
    pub app_name: String,
    pub aliases_input: Entity<InputState>,
    pub category_input: Entity<InputState>,
}

pub fn render_metadata_editor(
    editor: &MetadataEditorState,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let shadow = BoxShadow {
        color: rgba(0x00000090).into(),
        offset: point(px(0.0), px(16.0)),
        blur_radius: px(36.0),
        spread_radius: px(0.0),
        inset: false,
    };

    div()
        .id("metadata-modal-backdrop")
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
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_metadata_editor(window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            v_flex()
                .id("metadata-modal-card")
                .w(s(380.0))
                .max_w(gpui_kit::relative(0.92))
                .max_h(gpui_kit::relative(0.90))
                .rounded(s(12.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(s(16.0))
                .gap(s(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .items_center()
                                .gap(s(8.0))
                                .child(
                                    Icon::new(IconName::Tag)
                                        .size(s(14.0))
                                        .text_color(p.accent_text),
                                )
                                .child(
                                    div()
                                        .text_size(s(13.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(format!("编辑元数据 · {}", editor.app_name)),
                                ),
                        )
                        .child(kbd_cap("Esc", p)),
                )
                .child(div().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    v_flex()
                        .gap(s(5.0))
                        .child(
                            div()
                                .text_size(s(11.0))
                                .text_color(p.text_secondary)
                                .child("自定义别名（英文逗号分隔，如 pot, 播放器）"),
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
                        .gap(s(5.0))
                        .child(
                            div()
                                .text_size(s(11.0))
                                .text_color(p.text_secondary)
                                .child("自定义分类（用于 Ctrl+G 便携网格分组）"),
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
                                    Input::new(&editor.category_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .small()
                                        .p_0(),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap(s(8.0))
                        .pt(s(4.0))
                        .child(
                            div()
                                .id("meta-cancel-btn")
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
                                .child("取消"),
                        )
                        .child(
                            div()
                                .id("meta-save-btn")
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
                                .child("保存"),
                        ),
                ),
        )
}

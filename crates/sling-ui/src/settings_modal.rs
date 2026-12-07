use gpui_kit::{
    BoxShadow, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::{AppId, SlingConfig, StorageMode};

use crate::{launcher::SlingLauncher, theme::Palette, widgets::kbd_cap};

pub struct SettingsModalState {
    pub root_path_input: Entity<InputState>,
    pub root_label_input: Entity<InputState>,
    pub hotkey_input: Entity<InputState>,
}

pub struct SettingsModalProps<'a> {
    pub config: &'a SlingConfig,
    pub storage_mode: StorageMode,
    pub storage_root: &'a str,
    pub hidden_items: &'a [(AppId, String)],
    pub autostart_on: bool,
    pub dark_mode: bool,
}

pub fn render_settings_modal(
    state: &SettingsModalState,
    props: &SettingsModalProps<'_>,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let config = props.config;
    let autostart_on = props.autostart_on;
    let dark_mode = props.dark_mode;
    let storage_root = props.storage_root;
    let hidden_items = props.hidden_items;
    let shadow = BoxShadow {
        color: rgba(0x00000095).into(),
        offset: point(px(0.0), px(18.0)),
        blur_radius: px(40.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let mode_label = match props.storage_mode {
        StorageMode::Portable => "自身便携模式 (Portable · data/)",
        StorageMode::Standard => "标准安装模式 (Standard · %LOCALAPPDATA%)",
    };

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000072))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_settings(window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            v_flex()
                .id("settings-modal-card")
                .test_support()
                .w(px(500.0))
                .max_h(px(510.0))
                .rounded(px(12.0))
                .bg(p.popover_bg)
                .border_1()
                .border_color(p.popover_border)
                .shadow(vec![shadow])
                .p(px(16.0))
                .gap(px(12.0))
                .overflow_hidden()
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
                                .gap(px(8.0))
                                .child(
                                    Icon::new(IconName::Settings)
                                        .size(px(15.0))
                                        .text_color(p.accent_text),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child("Sling 偏好设置"),
                                ),
                        )
                        .child(kbd_cap("Esc", p)),
                )
                .child(div().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    v_flex()
                        .gap(px(7.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_semibold()
                                .text_color(p.text_secondary)
                                .child("便携软件根目录（也可直接将文件夹拖入主窗口）"),
                        )
                        .when(config.portable_roots.is_empty(), |this| {
                            this.child(
                                div()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .text_size(px(11.0))
                                    .text_color(p.text_muted)
                                    .child(
                                        "尚未配置便携根目录 — 在下方输入路径或直接拖拽目录即可收录",
                                    ),
                            )
                        })
                        .children(config.portable_roots.iter().map(|root| {
                            let id_toggle = root.root_id.clone();
                            let id_del = root.root_id.clone();
                            let enabled = root.enabled;
                            h_flex()
                                .id(SharedString::from(format!("root-{}", root.root_id)))
                                .px(px(9.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(div().size(px(6.0)).rounded_full().bg(
                                                    if enabled { p.success } else { p.text_faint },
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .font_medium()
                                                        .text_color(p.text_primary)
                                                        .child(root.label.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(10.5))
                                                .text_color(p.text_muted)
                                                .child(root.path.display().to_string()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "tog-{}",
                                                    root.root_id
                                                )))
                                                .px(px(7.0))
                                                .py(px(2.5))
                                                .rounded(px(5.0))
                                                .bg(p.kbd_bg)
                                                .border_1()
                                                .border_color(p.kbd_border)
                                                .cursor_pointer()
                                                .text_size(px(10.0))
                                                .text_color(p.text_secondary)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_portable_root_by_id(&id_toggle, cx);
                                                }))
                                                .child(if enabled { "禁用" } else { "启用" }),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "del-{}",
                                                    root.root_id
                                                )))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .size(px(22.0))
                                                .rounded(px(5.0))
                                                .cursor_pointer()
                                                .hover(|s| s.bg(p.row_hover_bg))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.remove_portable_root_by_id(&id_del, cx);
                                                }))
                                                .child(
                                                    Icon::new(IconName::Trash)
                                                        .size(px(12.0))
                                                        .text_color(p.danger),
                                                ),
                                        ),
                                )
                        }))
                        .child(
                            h_flex()
                                .gap(px(6.0))
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .px(px(8.0))
                                        .py(px(3.5))
                                        .rounded(px(7.0))
                                        .bg(p.card_bg)
                                        .border_1()
                                        .border_color(p.card_border)
                                        .child(
                                            Input::new(&state.root_path_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .focus_bordered(false)
                                                .small()
                                                .p_0(),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(110.0))
                                        .px(px(8.0))
                                        .py(px(3.5))
                                        .rounded(px(7.0))
                                        .bg(p.card_bg)
                                        .border_1()
                                        .border_color(p.card_border)
                                        .child(
                                            Input::new(&state.root_label_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .focus_bordered(false)
                                                .small()
                                                .p_0(),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id("settings-add-root")
                                        .h(px(28.0))
                                        .px(px(10.0))
                                        .gap(px(4.0))
                                        .items_center()
                                        .rounded(px(7.0))
                                        .bg(p.accent_soft)
                                        .border_1()
                                        .border_color(p.accent_border)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_root_from_settings(window, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Plus)
                                                .size(px(12.0))
                                                .text_color(p.accent_text),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.accent_text)
                                                .child("添加"),
                                        ),
                                ),
                        ),
                )
                .child(div().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    v_flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_semibold()
                                .text_color(p.text_secondary)
                                .child(format!("已隐藏黑名单 ({} 项)", hidden_items.len())),
                        )
                        .when(hidden_items.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.text_muted)
                                    .child("暂无隐藏条目 — 在主列表中按 Ctrl+H 可隐藏程序"),
                            )
                        })
                        .when(!hidden_items.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("settings-hidden-list")
                                    .max_h(px(88.0))
                                    .overflow_y_scroll()
                                    .child(h_flex().flex_wrap().gap(px(6.0)).children(
                                        hidden_items.iter().map(|(app_id, name)| {
                                            let id_clone = app_id.clone();
                                            let name_clone = name.clone();
                                            h_flex()
                                                .id(SharedString::from(format!(
                                                    "unhide-{}",
                                                    app_id.as_str()
                                                )))
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .gap(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(p.card_bg)
                                                .border_1()
                                                .border_color(p.card_border)
                                                .items_center()
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.unhide_app_by_id(
                                                        id_clone.clone(),
                                                        name_clone.clone(),
                                                        cx,
                                                    );
                                                }))
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(p.text_secondary)
                                                        .child(name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.accent_text)
                                                        .child("恢复"),
                                                )
                                        }),
                                    )),
                            )
                        }),
                )
                .child(div().h(px(1.0)).w_full().bg(p.divider))
                .child(
                    h_flex()
                        .gap(px(10.0))
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap(px(6.0))
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.text_secondary)
                                        .child("全局热键"),
                                )
                                .child(
                                    div()
                                        .w(px(120.0))
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(6.0))
                                        .bg(p.card_bg)
                                        .border_1()
                                        .border_color(p.card_border)
                                        .child(
                                            Input::new(&state.hotkey_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .focus_bordered(false)
                                                .small()
                                                .p_0(),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("settings-apply-hotkey")
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(p.accent_soft)
                                        .border_1()
                                        .border_color(p.accent_border)
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(p.accent_text)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.apply_hotkey_from_settings(cx);
                                        }))
                                        .child("应用"),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("settings-toggle-theme")
                                        .px(px(9.0))
                                        .py(px(4.5))
                                        .rounded(px(6.0))
                                        .bg(p.card_bg)
                                        .border_1()
                                        .border_color(p.card_border)
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(p.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.toggle_theme_public(window, cx);
                                        }))
                                        .child(if dark_mode {
                                            "暗色主题"
                                        } else {
                                            "浅色主题"
                                        }),
                                )
                                .child(
                                    div()
                                        .id("settings-toggle-autostart")
                                        .test_support()
                                        .px(px(9.0))
                                        .py(px(4.5))
                                        .rounded(px(6.0))
                                        .bg(if autostart_on {
                                            p.success_bg
                                        } else {
                                            p.card_bg
                                        })
                                        .border_1()
                                        .border_color(if autostart_on {
                                            p.success
                                        } else {
                                            p.card_border
                                        })
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(if autostart_on {
                                            p.success
                                        } else {
                                            p.text_secondary
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_autostart(cx);
                                        }))
                                        .child(if autostart_on {
                                            "开机自启: 开"
                                        } else {
                                            "开机自启: 关"
                                        }),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .px(px(9.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .justify_between()
                        .items_center()
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_medium()
                                        .text_color(p.text_secondary)
                                        .child(mode_label),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(10.0))
                                        .text_color(p.text_muted)
                                        .child(storage_root.to_string()),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-close-btn")
                                .test_support()
                                .px(px(11.0))
                                .py(px(4.5))
                                .rounded(px(6.0))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.kbd_border)
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(p.text_primary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_settings(window, cx);
                                }))
                                .child("完成"),
                        ),
                ),
        )
}

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, slider::Slider, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{BackdropStyle, LauncherLayoutMode, ResidencyMode, SlingConfig};

use super::SettingsModalState;
use crate::{
    launcher::SlingLauncher,
    theme::{Palette, UI_SCALE_PRESETS, s},
};

#[allow(clippy::too_many_arguments)]
pub fn render_appearance_section(
    state: &SettingsModalState,
    layout_mode: LauncherLayoutMode,
    ui_scale_percent: u16,
    font_size_px: u8,
    always_on_top: bool,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    residency_mode: ResidencyMode,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let layout_hint = match layout_mode {
        LauncherLayoutMode::Standard => {
            "默认展开完整窗口，空搜索时置顶展示最近常用的软件与详情栏。"
        }
        LauncherLayoutMode::Compact => {
            "Raycast 极简风格：唤起仅显示单行搜索框，输入关键词后自动向下展开结果。"
        }
    };
    let residency_hint = match residency_mode {
        ResidencyMode::Tray => "推荐：隐藏窗口后驻留系统托盘，热键秒开（<15ms）且支持托盘菜单。",
        ResidencyMode::BackgroundSilent => "无托盘图标极简常驻后台，仅通过全局热键瞬时唤起与隐藏。",
        ResidencyMode::OnDemand => "零后台驻留：启动程序或按 Esc 失焦后自动退出进程。",
    };

    v_flex()
        .gap(s(9.0))
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading("启动器形态（详情 / Raycast 简洁单栏）", p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    LauncherLayoutMode::ALL.into_iter().map(|mode| {
                        let active = layout_mode == mode;
                        let id = match mode {
                            LauncherLayoutMode::Standard => "layout-standard",
                            LauncherLayoutMode::Compact => "layout-compact",
                        };
                        option_chip(
                            SharedString::from(id),
                            mode.label_zh(),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_layout_mode(mode, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(layout_hint),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(
                    format!("界面缩放 ({ui_scale_percent}%) · 支持 Ctrl+- / Ctrl+= / Ctrl+0"),
                    p,
                ))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    UI_SCALE_PRESETS.iter().copied().map(|pct| {
                        let active = ui_scale_percent == pct;
                        option_chip(
                            SharedString::from(format!("scale-{pct}")),
                            format!("{pct}%"),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_ui_scale_percent(pct, window, cx);
                            }),
                        )
                    }),
                )),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(section_heading(
                            format!("字体大小 ({font_size_px}px · 12–22px)"),
                            p,
                        ))
                        .when(font_size_px != SlingConfig::DEFAULT_FONT_SIZE_PX, |this| {
                            let hover_bg = p.pill_hover_bg;
                            this.child(
                                div()
                                    .id("font-size-reset")
                                    .test_support()
                                    .px(s(7.0))
                                    .py(s(2.0))
                                    .rounded(s(5.0))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .cursor_pointer()
                                    .text_size(s(10.0))
                                    .text_color(p.text_muted)
                                    .hover(move |st| st.bg(hover_bg))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_font_size_px(
                                            SlingConfig::DEFAULT_FONT_SIZE_PX,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child("恢复 16px"),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("12px"),
                        )
                        .child(div().flex_1().min_w_0().child(
                            Slider::new(&state.font_size_slider).accessibility_label("字体大小"),
                        ))
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_muted)
                                .child("22px"),
                        )
                        .child(
                            div()
                                .w(s(40.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(format!("{font_size_px}px")),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading(
                    "窗口材质与透明度（Win11 原生 Acrylic 毛玻璃，Win10 自动降级 Blur）",
                    p,
                ))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    BackdropStyle::ALL.into_iter().map(|style| {
                        let active = backdrop == style;
                        option_chip(
                            SharedString::from(backdrop_dom_id(style)),
                            style.label_zh(),
                            active,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                this.set_backdrop(style, window, cx);
                            }),
                        )
                    }),
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(s(8.0))
                        .pt(s(2.0))
                        .child(
                            div()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .child("不透明度"),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("10%"),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&state.opacity_slider)
                                    .disabled(backdrop == BackdropStyle::Solid)
                                    .accessibility_label("窗口背景不透明度"),
                            ),
                        )
                        .child(
                            div()
                                .text_size(s(10.0))
                                .text_color(p.text_faint)
                                .child("100%"),
                        )
                        .child(
                            div()
                                .w(s(38.0))
                                .text_right()
                                .text_size(s(10.5))
                                .font_medium()
                                .text_color(if backdrop == BackdropStyle::Solid {
                                    p.text_muted
                                } else {
                                    p.accent_text
                                })
                                .child(if backdrop == BackdropStyle::Solid {
                                    "100%".to_string()
                                } else {
                                    format!("{window_opacity_percent}%")
                                }),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading("窗口行为与后台常驻形态（实时生效）", p))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(s(5.0))
                        .child(option_chip(
                            SharedString::from("settings-toggle-topmost"),
                            if always_on_top {
                                "窗口置顶: 开"
                            } else {
                                "窗口置顶: 关"
                            },
                            always_on_top,
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_always_on_top(cx);
                            }),
                        ))
                        .children(ResidencyMode::ALL.into_iter().map(|mode| {
                            let active = residency_mode == mode;
                            option_chip(
                                SharedString::from(residency_dom_id(mode)),
                                mode.label_zh(),
                                active,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_residency_mode(mode, cx);
                                }),
                            )
                        })),
                )
                .child(
                    div()
                        .text_size(s(10.0))
                        .text_color(p.text_muted)
                        .child(residency_hint),
                ),
        )
}

fn section_heading(title: impl Into<SharedString>, p: &Palette) -> impl IntoElement {
    div()
        .text_size(s(11.0))
        .font_semibold()
        .text_color(p.text_secondary)
        .child(title.into())
}

fn option_chip(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let hover_bg = p.pill_hover_bg;
    div()
        .id(id)
        .test_support()
        .px(s(8.5))
        .py(s(3.5))
        .rounded(s(6.0))
        .cursor_pointer()
        .border_1()
        .text_size(s(10.5))
        .when(active, |this| {
            this.bg(p.accent_soft)
                .border_color(p.accent_border)
                .text_color(p.accent_text)
                .font_medium()
        })
        .when(!active, |this| {
            this.bg(p.card_bg)
                .border_color(p.card_border)
                .text_color(p.text_secondary)
                .hover(move |st| st.bg(hover_bg))
        })
        .on_click(on_click)
        .child(label.into())
}

fn backdrop_dom_id(style: BackdropStyle) -> &'static str {
    match style {
        BackdropStyle::Acrylic => "backdrop-acrylic",
        BackdropStyle::Mica => "backdrop-mica",
        BackdropStyle::MicaAlt => "backdrop-mica-alt",
        BackdropStyle::Blur => "backdrop-blur",
        BackdropStyle::Solid => "backdrop-solid",
    }
}

fn residency_dom_id(mode: ResidencyMode) -> &'static str {
    match mode {
        ResidencyMode::Tray => "residency-tray",
        ResidencyMode::BackgroundSilent => "residency-silent",
        ResidencyMode::OnDemand => "residency-ondemand",
    }
}

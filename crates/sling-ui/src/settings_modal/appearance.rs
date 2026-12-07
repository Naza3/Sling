use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    component::{StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{BackdropStyle, ResidencyMode};

use crate::{
    launcher::SlingLauncher,
    theme::{OPACITY_PRESETS, Palette, UI_SCALE_PRESETS, s},
};

pub fn render_appearance_section(
    ui_scale_percent: u16,
    backdrop: BackdropStyle,
    window_opacity_percent: u8,
    residency_mode: ResidencyMode,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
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
                .child(section_heading(
                    "窗口材质与透明度（Win11 默认 Acrylic 毛玻璃，Win10 自动降级 Blur）",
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
                        .flex_wrap()
                        .gap(s(5.0))
                        .child(
                            div()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .mr(s(2.0))
                                .child("不透明度"),
                        )
                        .children(OPACITY_PRESETS.iter().copied().map(|pct| {
                            let active = window_opacity_percent == pct;
                            option_chip(
                                SharedString::from(format!("opacity-{pct}")),
                                format!("{pct}%"),
                                active,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_window_opacity_percent(pct, cx);
                                }),
                            )
                        })),
                ),
        )
        .child(
            v_flex()
                .gap(s(5.0))
                .child(section_heading("后台常驻形态（实时切换）", p))
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    ResidencyMode::ALL.into_iter().map(|mode| {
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
                    }),
                ))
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

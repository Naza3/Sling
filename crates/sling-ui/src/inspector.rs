use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, ScrollHandle, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};
use sling_core::{SourceKind, UiLanguage};

use crate::{
    i18n::{format_pe_summary, format_usage_line, strings},
    launcher::SlingLauncher,
    model::{AppActionKind, UiItem},
    theme::{Palette, s},
    widgets::{app_icon_view, flag_chip, meta_row, source_badge},
};

/// Visual container mode for the right-hand app Inspector.
///
/// - [`InspectorPresentation::DockedPane`] attaches directly to the right edge of the
///   floating launcher row (`252px` capped at `38%` of the floating window width).
/// - [`InspectorPresentation::FloatingCard`] fills `100%` of a dedicated outer drawer shell
///   (such as Fullscreen Launchpad) so percentage `max_w` constraints live strictly on the
///   screen-wide row rather than resolving recursively against an auto-sized card wrapper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorPresentation {
    DockedPane,
    FloatingCard,
}

fn inspector_shell(presentation: InspectorPresentation, p: &Palette) -> Stateful<gpui_kit::Div> {
    let base = v_flex().id("inspector-panel").overflow_hidden();
    match presentation {
        InspectorPresentation::DockedPane => base
            .w(s(252.0))
            .max_w(gpui_kit::relative(0.38))
            .h_full()
            .flex_none()
            .bg(p.inspector_bg)
            .border_l_1()
            .border_color(p.divider),
        InspectorPresentation::FloatingCard => base.size_full().min_w_0(),
    }
}

pub fn render_inspector(
    item: Option<&UiItem>,
    scroll_handle: &ScrollHandle,
    presentation: InspectorPresentation,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement {
    let t = strings(lang);
    let Some(item) = item else {
        return inspector_shell(presentation, p)
            .test_support()
            .items_center()
            .justify_center()
            .p(s(20.0))
            .gap(s(8.0))
            .child(
                Icon::new(IconName::Sparkles)
                    .size(s(22.0))
                    .text_color(p.text_faint),
            )
            .child(
                div()
                    .text_size(s(12.0))
                    .text_color(p.text_muted)
                    .child(t.insp_empty),
            );
    };

    let usage_ratio = ((item.launches as f32) / 50.0).clamp(0.08, 1.0);
    let pinned = item.pinned;
    let pe_summary = item.score.as_ref().map(|sc| format_pe_summary(sc, lang));

    inspector_shell(presentation, p)
        .test_support()
        .p(s(14.0))
        .gap(s(10.0))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(
                    v_flex()
                        .id("inspector-scroll")
                        .test_support()
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(scroll_handle)
                        .pr(s(4.0))
                        .gap(s(11.0))
                        .child(
                            h_flex()
                                .gap(s(11.0))
                                .items_center()
                                .child(app_icon_view(
                                    item.icon_image.as_ref(),
                                    item.icon_path.as_ref(),
                                    item.icon,
                                    item.gradient,
                                    s(42.0),
                                    s(20.0),
                                    s(11.0),
                                ))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(s(4.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .text_size(s(13.5))
                                                .font_semibold()
                                                .text_color(p.text_primary)
                                                .child(item.name.clone()),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap(s(6.0))
                                                .child(source_badge(item.source, lang, p))
                                                .when(item.version != "—", |this| {
                                                    this.child(
                                                        div()
                                                            .text_size(s(10.5))
                                                            .text_color(p.text_muted)
                                                            .child(format!("v{}", item.version)),
                                                    )
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .text_size(s(11.5))
                                .line_height(s(17.0))
                                .text_color(p.text_secondary)
                                .child(item.description.clone()),
                        )
                        .child(div().h(px(1.0)).w_full().bg(p.divider))
                        .child(
                            v_flex()
                                .gap(s(9.0))
                                .child(meta_row(
                                    t.insp_source_cat,
                                    format!("{} · {}", item.source.label_for(lang), item.category),
                                    false,
                                    p,
                                ))
                                .child(meta_row(
                                    t.insp_executable,
                                    item.executable.clone(),
                                    true,
                                    p,
                                ))
                                .child(meta_row(
                                    t.insp_working_dir,
                                    item.working_dir.clone(),
                                    true,
                                    p,
                                ))
                                .child(meta_row(
                                    t.insp_aliases,
                                    item.aliases_display.clone(),
                                    false,
                                    p,
                                )),
                        )
                        .when_some(pe_summary, |this, summary| {
                            this.child(
                                div()
                                    .p(s(8.0))
                                    .rounded(s(7.0))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.card_border)
                                    .text_size(s(10.5))
                                    .line_height(s(15.0))
                                    .text_color(p.text_secondary)
                                    .child(summary),
                            )
                        })
                        .child(
                            v_flex()
                                .gap(s(5.0))
                                .p(s(9.0))
                                .rounded(s(8.0))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .text_color(p.text_muted)
                                                .child(t.insp_frecency),
                                        )
                                        .child(
                                            div()
                                                .text_size(s(10.5))
                                                .text_color(p.text_secondary)
                                                .child(format_usage_line(
                                                    item.launches,
                                                    &item.last_used,
                                                    lang,
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .h(s(4.0))
                                        .w_full()
                                        .rounded_full()
                                        .bg(p.divider)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui_kit::relative(usage_ratio))
                                                .rounded_full()
                                                .bg(p.accent),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap(s(5.0))
                                .when_some(item.arch_badge, |this, arch| {
                                    this.child(flag_chip(arch, p))
                                })
                                .when(item.has_manual_category, |this| {
                                    this.child(flag_chip(t.ai_badge_manual, p))
                                })
                                .when(item.ai_low_confidence, |this| {
                                    this.child(flag_chip(t.ai_badge_low_conf, p))
                                })
                                .when_some(item.ai_source_label, |this, src| {
                                    this.child(flag_chip(src, p))
                                })
                                .when(item.score.is_some(), |this| {
                                    this.child(flag_chip(t.insp_flag_pe, p))
                                })
                                .when(item.usb_relative, |this| {
                                    this.child(flag_chip(t.insp_flag_usb_rel, p))
                                })
                                .when(item.source == SourceKind::Portable, |this| {
                                    this.child(flag_chip(t.insp_flag_auto_cwd, p))
                                })
                                .children(
                                    item.ai_keywords
                                        .iter()
                                        .take(4)
                                        .map(|kw| flag_chip(format!("#{kw}"), p)),
                                ),
                        ),
                )
                .child(Scrollbar::vertical(scroll_handle)),
        )
        .child(
            h_flex()
                .flex_none()
                .pt(s(8.0))
                .border_t_1()
                .border_color(p.divider)
                .gap(s(6.0))
                .child(inspector_btn(
                    "insp-launch",
                    IconName::Play,
                    if item.source == SourceKind::Command {
                        t.insp_btn_run
                    } else {
                        t.insp_btn_launch
                    },
                    true,
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.run_action_kind(AppActionKind::Open, window, cx);
                    }),
                ))
                .when(item.source != SourceKind::Command, |this| {
                    this.child(inspector_btn(
                        "insp-pin",
                        IconName::Pin,
                        if pinned {
                            t.insp_btn_pinned
                        } else {
                            t.insp_btn_pin
                        },
                        false,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.run_action_kind(AppActionKind::TogglePin, window, cx);
                        }),
                    ))
                    .child(inspector_btn(
                        "insp-folder",
                        IconName::FolderOpen,
                        t.insp_btn_folder,
                        false,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.run_action_kind(AppActionKind::OpenFolder, window, cx);
                        }),
                    ))
                }),
        )
}

fn inspector_btn(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    primary: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let bg = if primary { p.accent_soft } else { p.card_bg };
    let border = if primary {
        p.accent_border
    } else {
        p.card_border
    };
    let text = if primary {
        p.accent_text
    } else {
        p.text_secondary
    };
    let hover = if primary {
        p.accent_border
    } else {
        p.pill_hover_bg
    };

    h_flex()
        .id(id)
        .test_support()
        .flex_1()
        .min_w_0()
        .px(s(6.0))
        .items_center()
        .justify_center()
        .gap(s(4.5))
        .h(s(28.0))
        .rounded(s(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |st| st.bg(hover))
        .on_click(on_click)
        .child(
            div()
                .flex_none()
                .child(Icon::new(icon).size(s(12.0)).text_color(text)),
        )
        .child(
            div()
                .truncate()
                .text_size(s(11.0))
                .text_color(text)
                .child(label),
        )
}

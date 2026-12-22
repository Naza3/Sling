use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _, h_flex, input::Input, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{AppId, DeduplicationPolicy, SlingConfig, UiLanguage};
use sling_engine::DedupMergeRecord;

use super::{
    SlingSettingsWindow,
    appearance::{option_chip, section_card, section_heading},
};
use crate::{
    i18n::strings,
    theme::{Palette, s},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_sources_section(
    view: &SlingSettingsWindow,
    config: &SlingConfig,
    policy: DeduplicationPolicy,
    dedup_merges: &[DedupMergeRecord],
    hidden_items: &[(AppId, String)],
    is_scanning: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement + use<> {
    v_flex()
        .gap(s(12.0))
        .child(render_portable_roots_card(view, config, lang, p, cx))
        .child(render_dedup_card(
            policy,
            dedup_merges,
            is_scanning,
            lang,
            p,
            cx,
        ))
        .child(render_hidden_items_card(hidden_items, lang, p, cx))
}

fn render_portable_roots_card(
    view: &SlingSettingsWindow,
    config: &SlingConfig,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let t = strings(lang);
    section_card(p)
        .child(section_heading(t.roots_heading, p))
        .when(config.portable_roots.is_empty(), |this| {
            this.child(
                div()
                    .px(s(10.0))
                    .py(s(8.0))
                    .rounded(s(7.0))
                    .bg(p.kbd_bg)
                    .border_1()
                    .border_color(p.card_border)
                    .text_size(s(11.0))
                    .text_color(p.text_muted)
                    .child(t.roots_empty),
            )
        })
        .children(config.portable_roots.iter().map(|root| {
            let id_toggle = root.root_id.clone();
            let id_del = root.root_id.clone();
            let enabled = root.enabled;
            h_flex()
                .id(SharedString::from(format!("root-{}", root.root_id)))
                .px(s(10.0))
                .py(s(7.0))
                .rounded(s(7.5))
                .bg(p.kbd_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .justify_between()
                .gap(s(8.0))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .items_center()
                                .gap(s(6.0))
                                .child(div().size(s(6.0)).rounded_full().bg(if enabled {
                                    p.success
                                } else {
                                    p.text_faint
                                }))
                                .child(
                                    div()
                                        .text_size(s(11.5))
                                        .font_medium()
                                        .text_color(p.text_primary)
                                        .child(root.label.clone()),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(s(10.5))
                                .text_color(p.text_muted)
                                .child(root.path.display().to_string()),
                        ),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap(s(5.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("tog-{}", root.root_id)))
                                .px(s(8.0))
                                .py(s(3.0))
                                .rounded(s(5.5))
                                .bg(p.card_bg)
                                .border_1()
                                .border_color(p.kbd_border)
                                .cursor_pointer()
                                .text_size(s(10.0))
                                .text_color(p.text_secondary)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_portable_root_by_id(&id_toggle, cx);
                                }))
                                .child(if enabled {
                                    t.roots_disable
                                } else {
                                    t.roots_enable
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("del-{}", root.root_id)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(s(24.0))
                                .rounded(s(5.5))
                                .cursor_pointer()
                                .hover(|st| st.bg(p.row_hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_portable_root_by_id(&id_del, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Trash)
                                        .size(s(12.5))
                                        .text_color(p.danger),
                                ),
                        ),
                )
        }))
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(6.0))
                .items_center()
                .child(
                    div()
                        .id("sources-root-path-box")
                        .test_support()
                        .flex_1()
                        .min_w(s(150.0))
                        .px(s(8.0))
                        .py(s(4.0))
                        .rounded(s(7.0))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&view.root_path_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .small()
                                .p_0(),
                        ),
                )
                .child(
                    div()
                        .id("sources-root-label-box")
                        .test_support()
                        .flex_1()
                        .min_w(s(96.0))
                        .px(s(8.0))
                        .py(s(4.0))
                        .rounded(s(7.0))
                        .bg(p.kbd_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .child(
                            Input::new(&view.root_label_input)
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
                        .test_support()
                        .flex_none()
                        .whitespace_nowrap()
                        .h(s(30.0))
                        .px(s(11.0))
                        .gap(s(4.0))
                        .items_center()
                        .rounded(s(7.0))
                        .bg(p.accent_soft)
                        .border_1()
                        .border_color(p.accent_border)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.add_root_from_settings(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Plus)
                                .size(s(12.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(11.0))
                                .text_color(p.accent_text)
                                .child(t.roots_add),
                        ),
                ),
        )
}

fn render_dedup_card(
    policy: DeduplicationPolicy,
    dedup_merges: &[DedupMergeRecord],
    is_scanning: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let t = strings(lang);
    let hint = match policy {
        DeduplicationPolicy::PortableFirst => t.app_dedup_portable_hint,
        DeduplicationPolicy::InstalledFirst => t.app_dedup_installed_hint,
        DeduplicationPolicy::ExactPathOnly => t.app_dedup_exact_hint,
    };
    let merge_heading = match lang {
        UiLanguage::ZhCn => format!("本次扫描跨来源合并明细 ({} 项)", dedup_merges.len()),
        UiLanguage::EnUs => format!("Merged Duplicates in Latest Scan ({})", dedup_merges.len()),
    };
    section_card(p)
        .child(section_heading(t.app_dedup_heading, p))
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(6.0))
                .children(DeduplicationPolicy::ALL.into_iter().map(|opt| {
                    let active = policy == opt;
                    option_chip(
                        SharedString::from(dedup_dom_id(opt)),
                        opt.label(lang),
                        active,
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.set_deduplication_policy(opt, cx);
                        }),
                    )
                })),
        )
        .child(
            div()
                .text_size(s(10.0))
                .line_height(s(14.5))
                .text_color(p.text_muted)
                .child(hint),
        )
        .child(
            v_flex()
                .mt(s(2.0))
                .px(s(9.0))
                .py(s(7.0))
                .gap(s(4.0))
                .rounded(s(7.5))
                .bg(p.kbd_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    div()
                        .text_size(s(10.0))
                        .font_semibold()
                        .text_color(p.text_secondary)
                        .child(merge_heading),
                )
                .when(dedup_merges.is_empty(), |this| {
                    this.child(div().text_size(s(10.0)).text_color(p.text_muted).child(
                        if is_scanning {
                            t.dedup_merges_scanning
                        } else {
                            t.dedup_merges_empty
                        },
                    ))
                })
                .when(!dedup_merges.is_empty(), |this| {
                    this.child(
                        v_flex()
                            .id("settings-dedup-merges")
                            .test_support()
                            .max_h(s(110.0))
                            .overflow_y_scroll()
                            .gap(s(3.0))
                            .children(dedup_merges.iter().enumerate().map(|(ix, rec)| {
                                let line = format!(
                                    "{} ({})  ←  {} ({})",
                                    rec.winner_name,
                                    rec.winner_source.label_for(lang),
                                    rec.loser_name,
                                    rec.loser_source.label_for(lang)
                                );
                                div()
                                    .id(("dedup-merge", ix))
                                    .truncate()
                                    .text_size(s(10.0))
                                    .text_color(p.text_muted)
                                    .child(line)
                            })),
                    )
                }),
        )
}

fn render_hidden_items_card(
    hidden_items: &[(AppId, String)],
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingSettingsWindow>,
) -> impl IntoElement {
    let t = strings(lang);
    let heading = match lang {
        UiLanguage::ZhCn => format!("已隐藏黑名单 ({} 项)", hidden_items.len()),
        UiLanguage::EnUs => format!("Hidden Apps ({})", hidden_items.len()),
    };
    section_card(p)
        .child(section_heading(heading, p))
        .when(hidden_items.is_empty(), |this| {
            this.child(
                div()
                    .text_size(s(10.5))
                    .text_color(p.text_muted)
                    .child(t.blacklist_empty),
            )
        })
        .when(!hidden_items.is_empty(), |this| {
            this.child(
                div()
                    .id("settings-hidden-list")
                    .max_h(s(120.0))
                    .overflow_y_scroll()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(s(6.0))
                            .children(hidden_items.iter().map(|(app_id, name)| {
                                let id_clone = app_id.clone();
                                let name_clone = name.clone();
                                h_flex()
                                    .id(SharedString::from(format!("unhide-{}", app_id.as_str())))
                                    .px(s(8.5))
                                    .py(s(3.5))
                                    .gap(s(5.0))
                                    .rounded(s(6.5))
                                    .bg(p.kbd_bg)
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
                                            .text_size(s(10.5))
                                            .text_color(p.text_secondary)
                                            .child(name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(s(10.0))
                                            .text_color(p.accent_text)
                                            .child(t.blacklist_restore),
                                    )
                            })),
                    ),
            )
        })
}

fn dedup_dom_id(policy: DeduplicationPolicy) -> &'static str {
    match policy {
        DeduplicationPolicy::PortableFirst => "dedup-portable-first",
        DeduplicationPolicy::InstalledFirst => "dedup-installed-first",
        DeduplicationPolicy::ExactPathOnly => "dedup-exact-path",
    }
}

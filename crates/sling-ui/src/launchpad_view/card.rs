use gpui_kit::{
    BoxShadow, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, rgba,
};
use sling_core::UiLanguage;
use sling_engine::AiEnrichScope;

use crate::{
    grid_view::GridSection,
    i18n::strings,
    launcher::SlingLauncher,
    model::{AppActionKind, UiItem},
    theme::{Palette, s},
    widgets::app_icon_view,
};

pub const LAUNCHPAD_STAGE_MAX_W: f32 = 1240.0;
pub const LAUNCHPAD_STAGE_PAD_X: f32 = 36.0;
pub const LAUNCHPAD_CARD_W: f32 = 164.0;
pub const LAUNCHPAD_CARD_GAP: f32 = 14.0;
pub const LAUNCHPAD_INSPECTOR_CARD_W: f32 = 296.0;
pub const LAUNCHPAD_INSPECTOR_PL: f32 = 8.0;
pub const LAUNCHPAD_INSPECTOR_PR: f32 = 24.0;
pub const LAUNCHPAD_INSPECTOR_OUTER_W: f32 =
    LAUNCHPAD_INSPECTOR_CARD_W + LAUNCHPAD_INSPECTOR_PL + LAUNCHPAD_INSPECTOR_PR;
pub const LAUNCHPAD_INSPECTOR_MAX_RATIO: f32 = 0.36;

/// Computes how many Launchpad cards fit per row inside the centered gallery stage so
/// `↑` / `↓` 2D keyboard navigation jumps directly to the card above/below.
pub fn compute_launchpad_columns(viewport_w: f32, rem_px: f32, inspector_open: bool) -> usize {
    let scale = (rem_px / 16.0).clamp(0.5, 2.5);
    let inspector_w = if inspector_open {
        (LAUNCHPAD_INSPECTOR_OUTER_W * scale).min(viewport_w * LAUNCHPAD_INSPECTOR_MAX_RATIO)
    } else {
        0.0
    };
    let stage_w = (viewport_w - inspector_w)
        .min(LAUNCHPAD_STAGE_MAX_W * scale)
        .max(0.0);
    let inner_w = (stage_w - 2.0 * LAUNCHPAD_STAGE_PAD_X * scale).max(LAUNCHPAD_CARD_W * scale);
    let card_w = LAUNCHPAD_CARD_W * scale;
    let gap = LAUNCHPAD_CARD_GAP * scale;
    (((inner_w + gap) / (card_w + gap)).floor() as usize).clamp(1, 10)
}

/// Steps selection one visual row up or down across multi-section wrapped card grids,
/// preserving the column index (clamped to the target row's width) and wrapping cleanly
/// between the first and last visual rows without skipping partial sections.
pub(crate) fn step_section_grid_vertical(
    sections: &[GridSection],
    cols: usize,
    cur: usize,
    down: bool,
) -> usize {
    let cols = cols.max(1);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (_, cards) in sections {
        for chunk in cards.chunks(cols) {
            rows.push(chunk.iter().map(|&(_, sel_ix)| sel_ix).collect());
        }
    }
    if rows.is_empty() {
        return cur;
    }
    let Some((row_ix, col_ix)) = rows
        .iter()
        .enumerate()
        .find_map(|(r, row)| row.iter().position(|&sel_ix| sel_ix == cur).map(|c| (r, c)))
    else {
        return rows[0][0];
    };
    let next_row = if down {
        (row_ix + 1) % rows.len()
    } else {
        (row_ix + rows.len() - 1) % rows.len()
    };
    let target = &rows[next_row];
    target[col_ix.min(target.len() - 1)]
}

pub(super) fn render_launchpad_section(
    items: &[UiItem],
    sec_ix: usize,
    title: String,
    cards: Vec<(usize, usize)>,
    selected_idx: usize,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let count = cards.len();
    v_flex()
        .gap(s(12.0))
        .w_full()
        .child(
            h_flex()
                .id(("launchpad-sec-head", sec_ix))
                .test_support()
                .items_center()
                .gap(s(10.0))
                .w_full()
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .text_size(s(12.5))
                        .font_semibold()
                        .text_color(p.text_primary)
                        .child(title),
                )
                .child(
                    div()
                        .px(s(7.0))
                        .py(s(1.5))
                        .rounded_full()
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.divider)
                        .text_size(s(9.5))
                        .text_color(p.text_muted)
                        .child(count.to_string()),
                )
                .child(div().flex_1().h(px(1.0)).bg(p.divider)),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(LAUNCHPAD_CARD_GAP))
                .w_full()
                .children(cards.into_iter().map(|(item_idx, sel_ix)| {
                    render_launchpad_card(&items[item_idx], sel_ix, sel_ix == selected_idx, p, cx)
                })),
        )
}

fn render_launchpad_card(
    item: &UiItem,
    sel_ix: usize,
    selected: bool,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let badge = p.source_badge(item.source);
    let idle_bg = p.lp_card_bg;
    let hover_bg = p.lp_card_hover_bg;
    let selected_bg = p.lp_card_selected_bg;
    let plate_bg = p.lp_icon_plate_bg;
    let selected_shadow = BoxShadow {
        color: if p.is_dark {
            rgba(0x00000050).into()
        } else {
            rgba(0x5E6AD228).into()
        },
        offset: point(px(0.0), px(8.0)),
        blur_radius: px(22.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let plate_shadow = BoxShadow {
        color: if p.is_dark {
            rgba(0x00000038).into()
        } else {
            rgba(0x0F172A14).into()
        },
        offset: point(px(0.0), px(4.0)),
        blur_radius: px(10.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let card_sub = item
        .ai_summary_short
        .clone()
        .unwrap_or_else(|| item.category.clone());

    v_flex()
        .id(SharedString::from(format!("grid-{}", item.id.as_str())))
        .test_support()
        .w(s(LAUNCHPAD_CARD_W))
        .h(s(118.0))
        .overflow_hidden()
        .px(s(11.0))
        .py(s(10.0))
        .rounded(s(14.0))
        .items_center()
        .justify_between()
        .cursor_pointer()
        .border_1()
        .bg(if selected { selected_bg } else { idle_bg })
        .border_color(if selected {
            p.accent_border
        } else {
            p.card_border
        })
        .when(selected, |this| this.shadow(vec![selected_shadow]))
        .when(!selected, |this| this.hover(move |st| st.bg(hover_bg)))
        .on_any_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
            if ev.button == MouseButton::Right {
                this.open_context_menu_for(sel_ix, Some(ev.position), cx);
            }
            cx.stop_propagation();
        }))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.select_index(sel_ix, cx);
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.select_index(sel_ix, cx);
            this.run_action_kind(AppActionKind::Open, window, cx);
        }))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_start()
                .child(div().size(s(6.0)).rounded_full().bg(badge.dot))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(s(48.0))
                        .rounded(s(12.5))
                        .bg(plate_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .shadow(vec![plate_shadow])
                        .child(app_icon_view(
                            item.icon_image.as_ref(),
                            item.icon_path.as_ref(),
                            item.icon,
                            item.gradient,
                            s(36.0),
                            s(18.0),
                            s(9.0),
                        )),
                )
                .child(div().size(s(11.0)).child(if item.pinned {
                    Icon::new(IconName::Pin)
                        .size(s(10.5))
                        .text_color(p.accent_text)
                        .into_any_element()
                } else if item.ai_low_confidence {
                    div()
                        .text_size(s(9.5))
                        .font_semibold()
                        .text_color(p.accent_text)
                        .child("?")
                        .into_any_element()
                } else {
                    div().size(px(0.0)).into_any_element()
                })),
        )
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(s(2.0))
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(s(12.0))
                        .font_medium()
                        .text_color(if selected {
                            p.text_primary
                        } else {
                            p.text_secondary
                        })
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(s(9.5))
                        .text_color(p.text_muted)
                        .child(card_sub),
                ),
        )
}

pub(super) fn render_launchpad_review_banner(
    review_count: usize,
    ai_enabled: bool,
    ai_running: bool,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let summary = match lang {
        UiLanguage::ZhCn => {
            format!(
                "{review_count} 个应用待确认分类 — 右键任意卡片一键归类，或点击右侧让 AI 自动整理"
            )
        }
        UiLanguage::EnUs => {
            format!(
                "{review_count} app(s) awaiting categorization — right-click any card to move or run AI"
            )
        }
    };
    h_flex()
        .w_full()
        .max_w(s(760.0))
        .mx_auto()
        .px(s(14.0))
        .py(s(9.0))
        .rounded(s(12.0))
        .bg(p.popover_bg)
        .border_1()
        .border_color(p.accent_border)
        .items_center()
        .justify_between()
        .gap(s(10.0))
        .on_any_mouse_down(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(s(11.0))
                .text_color(p.text_secondary)
                .child(summary),
        )
        .child(
            h_flex()
                .id("grid-review-ai-btn")
                .test_support()
                .flex_none()
                .px(s(10.0))
                .py(s(5.0))
                .gap(s(5.0))
                .items_center()
                .rounded(s(7.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if ai_enabled {
                        this.trigger_ai_enrichment_scoped(
                            AiEnrichScope::IncludeLowConfidence,
                            window,
                            cx,
                        );
                    } else {
                        this.open_settings_at_ai(window, cx);
                    }
                }))
                .child(
                    Icon::new(IconName::Sparkles)
                        .size(s(11.5))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .text_size(s(10.5))
                        .font_medium()
                        .text_color(p.accent_text)
                        .child(if ai_running {
                            t.ai_running
                        } else {
                            t.grid_review_cta
                        }),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{compute_launchpad_columns, step_section_grid_vertical};

    #[test]
    fn launchpad_columns_adapt_cleanly_across_resolutions_and_inspector() {
        assert_eq!(compute_launchpad_columns(1920.0, 16.0, false), 6);
        assert_eq!(compute_launchpad_columns(1920.0, 16.0, true), 6);
        assert_eq!(compute_launchpad_columns(1440.0, 16.0, true), 5);
        assert_eq!(compute_launchpad_columns(1280.0, 16.0, false), 6);
        assert_eq!(compute_launchpad_columns(1280.0, 16.0, true), 5);
        assert_eq!(compute_launchpad_columns(1218.0, 16.0, true), 4);
        assert_eq!(compute_launchpad_columns(820.0, 16.0, false), 4);
        assert_eq!(compute_launchpad_columns(820.0, 16.0, true), 2);
        assert_eq!(compute_launchpad_columns(360.0, 16.0, false), 1);
    }

    #[test]
    fn vertical_grid_nav_steps_across_partial_sections_and_wraps() {
        // 6 cols: Sec 1 has 2 cards [0,1], Sec 2 has 3 cards [2,3,4], Sec 3 has 7 cards [5..=11].
        let sections = vec![
            ("Pinned".to_string(), vec![(0, 0), (1, 1)]),
            ("Dev".to_string(), vec![(2, 2), (3, 3), (4, 4)]),
            (
                "Tools".to_string(),
                (5..=11).map(|i| (i, i)).collect::<Vec<_>>(),
            ),
        ];
        // Down from Sec 1 col 0 -> Sec 2 col 0 (must NOT skip Sec 2!).
        assert_eq!(step_section_grid_vertical(&sections, 6, 0, true), 2);
        // Down from Sec 2 col 2 -> Sec 3 row 0 col 2 -> Sec 3 row 1 col 0 (clamped) -> Sec 1 col 0.
        assert_eq!(step_section_grid_vertical(&sections, 6, 4, true), 7);
        assert_eq!(step_section_grid_vertical(&sections, 6, 7, true), 11);
        assert_eq!(step_section_grid_vertical(&sections, 6, 11, true), 0);
        // Up from Sec 1 col 0 wraps to last visual row col 0 (11); Up from Sec 2 col 2 clamps to Sec 1 col 1 (1).
        assert_eq!(step_section_grid_vertical(&sections, 6, 0, false), 11);
        assert_eq!(step_section_grid_vertical(&sections, 6, 4, false), 1);
    }
}

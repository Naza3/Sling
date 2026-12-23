use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{Icon, h_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{UiLanguage, ViewMode, format_speed_compact};

use super::{FooterUpdatePill, SlingLauncher};
use crate::{
    i18n::{format_footer_status, strings},
    settings_window::mini_progress_ring,
    theme::{Palette, s},
    widgets::{footer_hint, kbd_cap},
};

/// Renders the shared non-intrusive update pill (Ready or Downloading with mini circular ring)
/// across both the Floating Launcher footer and the Fullscreen Launchpad dock footer.
pub(crate) fn render_footer_update_pill(
    pill: FooterUpdatePill,
    compact_text_px: f32,
    pad_y_px: f32,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> AnyElement {
    match pill {
        FooterUpdatePill::Ready { version } => {
            let ready_label = match lang {
                UiLanguage::ZhCn => format!("新版本 v{version} 已就绪 · 点击退出并安装"),
                UiLanguage::EnUs => format!("v{version} ready · Click to install"),
            };
            h_flex()
                .id("footer-update-ready-pill")
                .test_support()
                .items_center()
                .gap(s(6.0))
                .min_w_0()
                .flex_1()
                .px(s(8.0))
                .py(s(pad_y_px))
                .rounded(s(6.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .cursor_pointer()
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_settings_at_about(window, cx);
                }))
                .child(
                    Icon::new(IconName::Sparkles)
                        .size(s(12.0))
                        .text_color(p.accent_text),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(compact_text_px))
                        .text_color(p.accent_text)
                        .child(ready_label),
                )
                .into_any_element()
        }
        FooterUpdatePill::Downloading {
            version,
            percent,
            speed_bps,
            stalled,
        } => {
            let label = format_footer_download_label(&version, percent, speed_bps, stalled, lang);
            let bg = if stalled { p.warning_bg } else { p.accent_soft };
            let border = if stalled {
                p.warning_border
            } else {
                p.accent_border
            };
            let fg = if stalled { p.warning } else { p.accent_text };
            let ring_color = if stalled { p.warning } else { p.accent };

            h_flex()
                .id("footer-update-downloading-pill")
                .test_support()
                .items_center()
                .gap(s(6.0))
                .min_w_0()
                .flex_1()
                .px(s(8.0))
                .py(s(pad_y_px))
                .rounded(s(6.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .cursor_pointer()
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_settings_at_about(window, cx);
                }))
                .child(mini_progress_ring(
                    "footer-update-progress-ring",
                    percent,
                    stalled,
                    ring_color,
                    12.0,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(s(compact_text_px))
                        .text_color(fg)
                        .child(label),
                )
                .into_any_element()
        }
    }
}

fn format_footer_download_label(
    version: &str,
    percent: Option<f32>,
    speed_bps: u64,
    stalled: bool,
    lang: UiLanguage,
) -> String {
    if stalled {
        return match lang {
            UiLanguage::ZhCn => format!("更新 v{version} 下载停滞 · 点击查看"),
            UiLanguage::EnUs => format!("v{version} download stalled · Click to inspect"),
        };
    }
    match (percent, lang) {
        (Some(pct), UiLanguage::ZhCn) => {
            format!(
                "正在下载 v{version} · {:.0}% · {}",
                pct,
                format_speed_compact(speed_bps)
            )
        }
        (Some(pct), UiLanguage::EnUs) => {
            format!(
                "Downloading v{version} · {:.0}% · {}",
                pct,
                format_speed_compact(speed_bps)
            )
        }
        (None, UiLanguage::ZhCn) => format!("正在准备更新 v{version}…"),
        (None, UiLanguage::EnUs) => format!("Preparing update v{version}..."),
    }
}

impl SlingLauncher {
    pub(super) fn render_footer(
        &self,
        mode_tag: &str,
        scan_ms: u64,
        total_matched: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let footer_status = format_footer_status(
            self.is_scanning,
            mode_tag,
            scan_ms,
            total_matched,
            self.lang,
        );
        let update_pill = self.update_state.footer_pill(&self.engine.config().update);

        h_flex()
            .h(s(38.0))
            .w_full()
            .flex_none()
            .px(s(14.0))
            .items_center()
            .justify_between()
            .bg(p.footer_bg)
            .border_t_1()
            .border_color(p.divider)
            .child(match (&self.status_toast, update_pill) {
                (Some((msg, is_ok)), _) => h_flex()
                    .items_center()
                    .gap(s(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(s(12.0))
                    .px(s(7.0))
                    .py(s(2.5))
                    .rounded(s(6.0))
                    .when(*is_ok, |this| this.bg(p.success_bg))
                    .when(!*is_ok, |this| this.bg(p.accent_soft))
                    .child(
                        Icon::new(if *is_ok {
                            IconName::Check
                        } else {
                            IconName::Sparkles
                        })
                        .size(s(12.5))
                        .text_color(if *is_ok {
                            p.success
                        } else {
                            p.accent_text
                        }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(s(11.0))
                            .text_color(if *is_ok { p.success } else { p.text_secondary })
                            .child(msg.clone()),
                    )
                    .into_any_element(),
                (None, Some(pill)) => div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .mr(s(12.0))
                    .child(render_footer_update_pill(pill, 11.0, 2.5, self.lang, p, cx))
                    .into_any_element(),
                (None, None) => h_flex()
                    .items_center()
                    .gap(s(6.0))
                    .min_w_0()
                    .flex_1()
                    .mr(s(12.0))
                    .child(
                        Icon::new(IconName::Rocket)
                            .size(s(12.5))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(s(11.0))
                            .text_color(p.text_muted)
                            .child(footer_status),
                    )
                    .into_any_element(),
            })
            .child(
                h_flex()
                    .items_center()
                    .gap(s(10.0))
                    .flex_none()
                    .child(footer_hint("↑↓", t.footer_select, p))
                    .child(footer_hint("Tab", t.footer_filter, p))
                    .child(footer_hint(
                        "Ctrl+G",
                        if self.view_mode == ViewMode::CategoryGrid {
                            t.footer_list
                        } else {
                            t.footer_grid
                        },
                        p,
                    ))
                    .child(footer_hint("↵", t.footer_launch, p))
                    .child(
                        h_flex()
                            .id("footer-actions-btn")
                            .test_support()
                            .items_center()
                            .gap(s(5.0))
                            .px(s(7.0))
                            .py(s(3.0))
                            .rounded(s(6.0))
                            .cursor_pointer()
                            .when(self.show_actions, |this| this.bg(p.accent_soft))
                            .hover(move |st| st.bg(p.pill_hover_bg))
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.current_actions(cx).is_empty() {
                                    this.show_actions = false;
                                    this.actions_anchor = None;
                                    cx.notify();
                                    return;
                                }
                                this.show_actions = !this.show_actions;
                                this.actions_anchor = None;
                                this.action_idx = 0;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(s(11.0))
                                    .text_color(if self.show_actions {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    })
                                    .child(t.footer_more_actions),
                            )
                            .child(kbd_cap("Ctrl+K", p)),
                    ),
            )
    }
}

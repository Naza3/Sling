use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, h_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{UiLanguage, ViewMode};

use super::{SlingLauncher, UpdateInstallState};
use crate::{
    i18n::{format_footer_status, strings},
    theme::{Palette, s},
    widgets::{footer_hint, kbd_cap},
};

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
            .child(match &self.status_toast {
                Some((msg, is_ok)) => h_flex()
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
                None => match &self.update_state.install_state {
                    UpdateInstallState::ReadyToInstall(staged)
                        if self
                            .update_state
                            .resolved_available(&self.engine.config().update)
                            .is_some_and(|info| info.version == staged.version) =>
                    {
                        let ready_label = match self.lang {
                            UiLanguage::ZhCn => {
                                format!("新版本 v{} 已就绪 · 点击退出并安装", staged.version)
                            }
                            UiLanguage::EnUs => {
                                format!("v{} ready · Click to install", staged.version)
                            }
                        };
                        h_flex()
                            .id("footer-update-ready-pill")
                            .test_support()
                            .items_center()
                            .gap(s(6.0))
                            .min_w_0()
                            .flex_1()
                            .mr(s(12.0))
                            .px(s(8.0))
                            .py(s(2.5))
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
                                    .truncate()
                                    .text_size(s(11.0))
                                    .text_color(p.accent_text)
                                    .child(ready_label),
                            )
                            .into_any_element()
                    }
                    _ => h_flex()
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
                },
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

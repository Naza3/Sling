use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{
    LaunchSpec, ProviderAction, ProviderResult, UiLanguage, is_safe_local_file_path,
    is_safe_web_url,
};

use super::SlingLauncher;
use crate::{
    i18n::strings,
    theme::{Palette, s},
    widgets::{app_squircle, kbd_cap},
};

impl SlingLauncher {
    pub(super) fn activate_provider_result(&mut self, res: ProviderResult, cx: &mut Context<Self>) {
        match res.action {
            ProviderAction::Copy => {
                let payload = res.copy_text.unwrap_or(res.title);
                cx.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
                self.status_toast = Some((
                    match self.lang {
                        UiLanguage::ZhCn => format!("已复制扩展结果: {payload}"),
                        UiLanguage::EnUs => format!("Copied provider result: {payload}"),
                    }
                    .into(),
                    true,
                ));
                cx.notify();
            }
            ProviderAction::OpenUrl(url) => {
                let trimmed = url.trim().to_string();
                if !is_safe_web_url(&trimmed) {
                    let msg = match self.lang {
                        UiLanguage::ZhCn => "已拦截非安全网址（仅允许 http:// 与 https://）",
                        UiLanguage::EnUs => {
                            "Blocked disallowed URL (only http:// and https:// allowed)"
                        }
                    };
                    self.status_toast = Some((msg.into(), false));
                    cx.notify();
                    return;
                }
                let executor = Arc::clone(&self.executor);
                let title = res.title;
                let spec = LaunchSpec {
                    target_path: PathBuf::from(&trimmed),
                    working_dir: None,
                    args: Vec::new(),
                    run_as_admin: false,
                };
                cx.spawn(async move |this, cx| {
                    let outcome = cx
                        .background_executor()
                        .spawn(async move { executor.launch(&spec) })
                        .await;
                    let _ = this.update(cx, |view, cx| match outcome {
                        Ok(()) => {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("已在浏览器打开: {title}"),
                                UiLanguage::EnUs => format!("Opened in browser: {title}"),
                            };
                            view.status_toast = Some((msg.into(), true));
                            view.dismiss_or_quit(cx);
                        }
                        Err(err) => {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("打开网页失败: {err}"),
                                UiLanguage::EnUs => format!("Failed to open URL: {err}"),
                            };
                            view.status_toast = Some((msg.into(), false));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            ProviderAction::OpenPath(path) => {
                if !is_safe_local_file_path(&path) {
                    let msg = match self.lang {
                        UiLanguage::ZhCn => "已拦截无效的本地文件路径",
                        UiLanguage::EnUs => "Blocked invalid local file path",
                    };
                    self.status_toast = Some((msg.into(), false));
                    cx.notify();
                    return;
                }
                let executor = Arc::clone(&self.executor);
                let title = res.title;
                let spec = LaunchSpec {
                    working_dir: path.parent().map(std::path::Path::to_path_buf),
                    target_path: path,
                    args: Vec::new(),
                    run_as_admin: false,
                };
                cx.spawn(async move |this, cx| {
                    let outcome = cx
                        .background_executor()
                        .spawn(async move { executor.launch(&spec) })
                        .await;
                    let _ = this.update(cx, |view, cx| match outcome {
                        Ok(()) => {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("已打开: {title}"),
                                UiLanguage::EnUs => format!("Opened: {title}"),
                            };
                            view.status_toast = Some((msg.into(), true));
                            view.dismiss_or_quit(cx);
                        }
                        Err(err) => {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("打开失败: {err}"),
                                UiLanguage::EnUs => format!("Failed to open: {err}"),
                            };
                            view.status_toast = Some((msg.into(), false));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
    }

    pub(super) fn copy_provider_result(&mut self, res: &ProviderResult, cx: &mut Context<Self>) {
        let payload = res.copy_text.clone().unwrap_or_else(|| match &res.action {
            ProviderAction::OpenUrl(url) => url.clone(),
            ProviderAction::OpenPath(p) => p.display().to_string(),
            ProviderAction::Copy => res.title.clone(),
        });
        cx.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
        self.status_toast = Some((
            match self.lang {
                UiLanguage::ZhCn => format!("已复制: {payload}"),
                UiLanguage::EnUs => format!("Copied: {payload}"),
            }
            .into(),
            true,
        ));
        cx.notify();
    }

    pub(super) fn render_calc_card(
        &self,
        expr: &str,
        ans: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let ans_owned = ans.to_string();
        h_flex()
            .id("calc-card")
            .test_support()
            .w_full()
            .mb(s(6.0))
            .px(s(12.0))
            .py(s(10.0))
            .rounded(s(10.0))
            .bg(p.accent_soft)
            .border_1()
            .border_color(p.accent_border)
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(ans_owned.clone()));
                this.status_toast = Some((
                    match this.lang {
                        UiLanguage::ZhCn => format!("已复制计算结果: {ans_owned}"),
                        UiLanguage::EnUs => format!("Copied result: {ans_owned}"),
                    }
                    .into(),
                    true,
                ));
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(s(10.0))
                    .child(app_squircle(
                        IconName::Calculator,
                        (0x6366F1FF, 0x8B5CF6FF),
                        s(32.0),
                        s(16.0),
                        s(8.0),
                    ))
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_size(s(10.5))
                                    .text_color(p.accent_text)
                                    .child(format!("{} · {expr}", t.calc_header_prefix)),
                            )
                            .child(
                                div()
                                    .text_size(s(18.0))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(format!("= {ans}")),
                            ),
                    ),
            )
            .child(kbd_cap(t.calc_copy_kbd, p))
    }

    pub(super) fn render_provider_card(
        &self,
        res: ProviderResult,
        card_idx: usize,
        is_selected: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let card_id = SharedString::from(format!("provider-card-{}", res.id));
        let display_title = if res.id == "web::direct" {
            match self.lang {
                UiLanguage::ZhCn => format!("打开 {}", res.title),
                UiLanguage::EnUs => format!("Open {}", res.title),
            }
        } else {
            res.title.clone()
        };
        let (icon_name, gradient, kbd_label) = match &res.action {
            ProviderAction::OpenUrl(_) => (
                IconName::Globe,
                (0x3B82F6FF, 0x06B6D4FF),
                t.provider_open_kbd,
            ),
            ProviderAction::OpenPath(_) => (
                IconName::FolderOpen,
                (0xF59E0BFF, 0xD97706FF),
                t.provider_open_kbd,
            ),
            ProviderAction::Copy => (
                IconName::Sparkles,
                (0x10B981FF, 0x059669FF),
                t.calc_copy_kbd,
            ),
        };
        let res_for_click = res.clone();
        let hover_bg = p.row_hover_bg;
        h_flex()
            .id(card_id)
            .test_support()
            .w_full()
            .mb(s(5.0))
            .px(s(12.0))
            .py(s(9.0))
            .gap(s(10.0))
            .rounded(s(10.0))
            .bg(if is_selected {
                p.accent_soft
            } else {
                p.card_bg
            })
            .border_1()
            .border_color(if is_selected {
                p.accent_border
            } else {
                p.card_border
            })
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(move |st| st.bg(if is_selected { p.accent_soft } else { hover_bg }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.select_index(card_idx, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.activate_provider_result(res_for_click.clone(), cx);
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(s(10.0))
                    .child(app_squircle(icon_name, gradient, s(30.0), s(15.0), s(8.0)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(s(1.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(s(13.0))
                                    .font_semibold()
                                    .text_color(p.text_primary)
                                    .child(display_title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(s(10.5))
                                    .text_color(p.text_muted)
                                    .child(res.subtitle),
                            ),
                    ),
            )
            .when(is_selected, |this| {
                this.child(div().flex_none().child(kbd_cap(kbd_label, p)))
            })
    }
}

use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{ProviderResult, UiLanguage};

use super::SlingLauncher;
use crate::{
    i18n::strings,
    theme::{Palette, s},
    widgets::{app_squircle, kbd_cap},
};

impl SlingLauncher {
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
        is_primary: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = strings(self.lang);
        let card_id = SharedString::from(format!("provider-card-{}", res.id));
        let payload = res.copy_text.unwrap_or_else(|| res.title.clone());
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
            .bg(if is_primary { p.accent_soft } else { p.card_bg })
            .border_1()
            .border_color(if is_primary {
                p.accent_border
            } else {
                p.card_border
            })
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(move |st| st.bg(if is_primary { p.accent_soft } else { hover_bg }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
                this.status_toast = Some((
                    match this.lang {
                        UiLanguage::ZhCn => format!("已复制扩展结果: {payload}"),
                        UiLanguage::EnUs => format!("Copied provider result: {payload}"),
                    }
                    .into(),
                    true,
                ));
                cx.notify();
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(s(10.0))
                    .child(app_squircle(
                        IconName::Sparkles,
                        (0x10B981FF, 0x059669FF),
                        s(30.0),
                        s(15.0),
                        s(8.0),
                    ))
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
                                    .child(res.title),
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
            .when(is_primary, |this| {
                this.child(div().flex_none().child(kbd_cap(t.calc_copy_kbd, p)))
            })
    }
}

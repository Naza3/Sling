use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _,
    assets::IconName,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex, input::Input, scroll::Scrollbar, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{DeduplicationPolicy, UiLanguage};

use super::{SlingWelcomeWindow, WelcomeRenderSnapshot, step_appearance::step_header};
use crate::{
    i18n::Strings,
    theme::{Palette, s},
};

pub(super) fn render_step_sources(
    view: &SlingWelcomeWindow,
    snap: &WelcomeRenderSnapshot,
    t: &'static Strings,
    p: &Palette,
    cx: &mut Context<SlingWelcomeWindow>,
) -> impl IntoElement + use<> {
    let hover_bg = p.pill_hover_bg;
    let accent_hover = p.accent_border;
    let empty_reassurance = match snap.lang {
        UiLanguage::ZhCn => format!(
            "当前尚未添加便携目录 — 已在后台自动收录本机开始菜单、商店应用与 Scoop（{} 项），可直接点击「下一步」跳过。",
            snap.indexed_app_count
        ),
        UiLanguage::EnUs => format!(
            "No portable roots added yet — installed Start Menu, Store & Scoop apps ({} ready) are already indexed. Click Continue to skip.",
            snap.indexed_app_count
        ),
    };

    v_flex()
        .id("welcome-step-sources")
        .test_support()
        .w_full()
        .gap(s(11.0))
        .child(step_header(
            t.welcome_sources_title,
            t.welcome_sources_subtitle,
            p,
        ))
        // Studio Drag & Drop Dropzone
        .child(
            h_flex()
                .id("welcome-dropzone")
                .test_support()
                .flex_none()
                .w_full()
                .px(s(16.0))
                .py(s(13.0))
                .gap(s(13.0))
                .items_center()
                .rounded(s(11.0))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent_border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(s(38.0))
                        .rounded(s(10.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.accent_border)
                        .child(
                            Icon::new(IconName::FolderPlus)
                                .size(s(19.0))
                                .text_color(p.accent_text),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(s(3.0))
                        .child(
                            div()
                                .text_size(s(12.5))
                                .font_semibold()
                                .text_color(p.text_primary)
                                .child(t.welcome_dropzone_title),
                        )
                        .child(
                            div()
                                .text_size(s(10.2))
                                .text_color(p.text_secondary)
                                .child(t.welcome_dropzone_hint),
                        ),
                ),
        )
        // Quick-add input row
        .child(
            h_flex()
                .flex_none()
                .flex_wrap()
                .w_full()
                .gap(s(7.0))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(s(180.0))
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(7.5))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .child(
                            Input::new(&view.root_path_input)
                                .id("welcome-root-path-input")
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .small()
                                .p_0(),
                        ),
                )
                .child(
                    div()
                        .w(s(136.0))
                        .flex_none()
                        .px(s(9.0))
                        .py(s(4.5))
                        .rounded(s(7.5))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .child(
                            Input::new(&view.root_label_input)
                                .id("welcome-root-label-input")
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .small()
                                .p_0(),
                        ),
                )
                .child(
                    h_flex()
                        .id("welcome-add-root-btn")
                        .test_support()
                        .flex_none()
                        .px(s(12.0))
                        .py(s(6.0))
                        .gap(s(4.5))
                        .items_center()
                        .rounded(s(7.5))
                        .bg(p.accent_soft)
                        .border_1()
                        .border_color(p.accent_border)
                        .cursor_pointer()
                        .hover(move |st| st.bg(accent_hover))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.add_root_from_welcome(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Plus)
                                .size(s(12.0))
                                .text_color(p.accent_text),
                        )
                        .child(
                            div()
                                .text_size(s(11.0))
                                .font_medium()
                                .text_color(p.accent_text)
                                .child(t.roots_add),
                        ),
                ),
        )
        // Added portable roots list OR reassuring empty state
        .child(
            div()
                .relative()
                .flex_none()
                .h(s(112.0))
                .w_full()
                .rounded(s(10.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .overflow_hidden()
                .child(
                    v_flex()
                        .id("welcome-roots-list")
                        .test_support()
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&view.portable_scroll)
                        .p(s(9.0))
                        .gap(s(6.0))
                        .when(snap.portable_roots.is_empty(), |box_el| {
                            box_el.justify_center().items_center().child(
                                h_flex()
                                    .px(s(12.0))
                                    .py(s(8.0))
                                    .gap(s(8.0))
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::Check)
                                            .size(s(14.0))
                                            .text_color(p.success),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(s(10.5))
                                            .line_height(s(15.0))
                                            .text_color(p.text_muted)
                                            .child(empty_reassurance),
                                    ),
                            )
                        })
                        .children(snap.portable_roots.iter().enumerate().map(|(ix, root)| {
                            let root_id = root.root_id.clone();
                            h_flex()
                                .id(("welcome-root-row", ix))
                                .test_support()
                                .w_full()
                                .px(s(10.0))
                                .py(s(6.5))
                                .gap(s(8.0))
                                .items_center()
                                .justify_between()
                                .rounded(s(7.5))
                                .bg(p.kbd_bg)
                                .border_1()
                                .border_color(p.card_border)
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap(s(8.0))
                                        .child(
                                            Icon::new(IconName::FolderOpen)
                                                .size(s(13.5))
                                                .text_color(p.success),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(s(11.0))
                                                        .font_medium()
                                                        .text_color(p.text_primary)
                                                        .child(root.label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(s(9.5))
                                                        .text_color(p.text_muted)
                                                        .child(root.path.display().to_string()),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("welcome-root-del", ix))
                                        .test_support()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(s(22.0))
                                        .rounded(s(5.5))
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_root(&root_id, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Trash)
                                                .size(s(11.5))
                                                .text_color(p.danger),
                                        ),
                                )
                        })),
                )
                .child(Scrollbar::vertical(&view.portable_scroll)),
        )
        // Compact cross-source deduplication selector strip
        .child(
            h_flex()
                .flex_none()
                .flex_wrap()
                .w_full()
                .px(s(12.0))
                .py(s(8.5))
                .rounded(s(9.5))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .justify_between()
                .gap(s(10.0))
                .child(
                    div()
                        .text_size(s(10.5))
                        .font_medium()
                        .text_color(p.text_secondary)
                        .child(t.welcome_dedup_label),
                )
                .child(h_flex().flex_wrap().gap(s(5.0)).children(
                    DeduplicationPolicy::ALL.into_iter().map(|pol| {
                        let active = snap.deduplication_policy == pol;
                        let id = match pol {
                            DeduplicationPolicy::PortableFirst => "welcome-dedup-portable",
                            DeduplicationPolicy::InstalledFirst => "welcome-dedup-installed",
                            DeduplicationPolicy::ExactPathOnly => "welcome-dedup-exact",
                        };
                        div()
                            .id(SharedString::from(id))
                            .test_support()
                            .px(s(8.5))
                            .py(s(3.5))
                            .rounded(s(6.0))
                            .cursor_pointer()
                            .border_1()
                            .text_size(s(10.0))
                            .when(active, |this| {
                                this.bg(p.accent_soft)
                                    .border_color(p.accent_border)
                                    .text_color(p.accent_text)
                                    .font_medium()
                            })
                            .when(!active, |this| {
                                this.bg(p.kbd_bg)
                                    .border_color(p.card_border)
                                    .text_color(p.text_secondary)
                                    .hover(move |st| st.bg(hover_bg))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_dedup_policy(pol, cx);
                            }))
                            .child(pol.label(snap.lang))
                    }),
                )),
        )
}

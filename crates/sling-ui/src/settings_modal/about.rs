use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::{StorageMode, UiLanguage, UpdateConfig};

use super::about_updates::{render_update_banner_if_available, render_updates_card};
use crate::{
    i18n::{storage_mode_label, strings},
    launcher::{SlingLauncher, UpdateUiState},
    theme::{Palette, s},
    widgets::{app_squircle, flag_chip},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_about_section(
    storage_mode: StorageMode,
    storage_root: &str,
    log_file_path: &str,
    indexed_count: usize,
    portable_root_count: usize,
    update_cfg: &UpdateConfig,
    update_state: &UpdateUiState,
    lang: UiLanguage,
    p: &Palette,
    cx: &mut Context<SlingLauncher>,
) -> impl IntoElement + use<> {
    let t = strings(lang);
    let version = env!("CARGO_PKG_VERSION");
    let backend = if gpui_kit::GPUI_FAST {
        "gpui-fast"
    } else {
        "gpui"
    };
    let index_summary = match lang {
        UiLanguage::ZhCn => {
            format!("{indexed_count} 个已索引条目 · {portable_root_count} 个便携根目录")
        }
        UiLanguage::EnUs => {
            format!("{indexed_count} indexed entries · {portable_root_count} portable roots")
        }
    };

    let update_banner =
        render_update_banner_if_available(storage_mode, update_cfg, update_state, lang, p, cx);

    v_flex()
        .gap(s(10.0))
        .child(
            h_flex()
                .p(s(12.0))
                .rounded(s(9.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .items_center()
                .gap(s(12.0))
                .child(app_squircle(
                    IconName::Rocket,
                    (0x6366F1FF, 0x3B82F6FF),
                    s(40.0),
                    s(19.0),
                    s(10.0),
                ))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(s(4.0))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(s(6.0))
                                .child(
                                    div()
                                        .text_size(s(14.0))
                                        .font_semibold()
                                        .text_color(p.text_primary)
                                        .child(format!("Sling v{version}")),
                                )
                                .child(flag_chip(backend, p))
                                .child(flag_chip("MIT / Apache-2.0", p)),
                        )
                        .child(
                            div()
                                .text_size(s(11.0))
                                .text_color(p.text_muted)
                                .child(t.about_subtitle),
                        ),
                ),
        )
        .when_some(update_banner, |this, banner| this.child(banner))
        .child(
            v_flex()
                .gap(s(7.0))
                .p(s(10.0))
                .rounded(s(8.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .child(
                    div()
                        .text_size(s(11.0))
                        .font_semibold()
                        .text_color(p.text_secondary)
                        .child(t.about_storage_heading),
                )
                .child(about_kv_row(
                    t.about_mode_label,
                    storage_mode_label(storage_mode, lang),
                    false,
                    p,
                ))
                .child(about_kv_row(t.about_data_dir_label, storage_root, true, p))
                .child(about_kv_row(t.about_log_file_label, log_file_path, true, p))
                .child(about_kv_row(t.about_index_label, &index_summary, false, p)),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(s(6.0))
                .child(diag_action_btn(
                    "settings-open-data-dir",
                    IconName::FolderOpen,
                    t.about_open_data_dir,
                    false,
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.open_data_folder(cx);
                    }),
                ))
                .child(diag_action_btn(
                    "settings-open-logs-dir",
                    IconName::FileCode,
                    t.about_open_logs_dir,
                    false,
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.open_logs_folder(cx);
                    }),
                ))
                .child(diag_action_btn(
                    "settings-copy-diagnostics",
                    IconName::Copy,
                    t.about_copy_diag,
                    true,
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.copy_diagnostics_summary(cx);
                    }),
                )),
        )
        .child(render_updates_card(update_cfg, update_state, lang, p, cx))
        .child(
            div()
                .px(s(9.0))
                .py(s(7.0))
                .rounded(s(7.0))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.card_border)
                .text_size(s(10.0))
                .line_height(s(15.0))
                .text_color(p.text_muted)
                .child(t.about_diag_note),
        )
}

fn about_kv_row(label: &'static str, value: &str, mono: bool, p: &Palette) -> impl IntoElement {
    h_flex()
        .w_full()
        .gap(s(8.0))
        .items_center()
        .child(
            div()
                .w(s(78.0))
                .flex_none()
                .text_size(s(10.5))
                .text_color(p.text_muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(s(10.5))
                .text_color(p.text_secondary)
                .when(mono, |this| this.font_family("Cascadia Mono"))
                .child(value.to_string()),
        )
}

pub(super) fn diag_action_btn(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    primary: bool,
    p: &Palette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let bg = if primary { p.accent_soft } else { p.card_bg };
    let border = if primary {
        p.accent_border
    } else {
        p.card_border
    };
    let fg = if primary {
        p.accent_text
    } else {
        p.text_secondary
    };
    let hover_bg = if primary {
        p.accent_border
    } else {
        p.pill_hover_bg
    };

    h_flex()
        .id(id)
        .test_support()
        .px(s(10.0))
        .py(s(5.5))
        .gap(s(5.0))
        .items_center()
        .rounded(s(6.5))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(Icon::new(icon).size(s(12.0)).text_color(fg))
        .child(div().text_size(s(10.5)).text_color(fg).child(label))
}

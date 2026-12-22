use gpui_kit::{
    Context, ExternalPaths, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Render, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{Icon, StyledExt as _, h_flex, scroll::Scrollbar, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use sling_core::StorageMode;

use super::{
    SettingsTab, SlingSettingsWindow, about::render_about_section, ai_section::render_ai_section,
    appearance::render_appearance_section, categories::render_categories_section,
    extensions::render_extensions_section, general::render_general_section,
    sidebar::render_sidebar, sources::render_sources_section,
};
use crate::{
    i18n::strings,
    launcher::{
        ConfirmItem, EscapeAction, OpenSettings, QuitApp, ToggleTheme, ZoomIn, ZoomOut, ZoomReset,
    },
    theme::{Palette, effective_settings_backdrop, s},
};

impl Render for SlingSettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self
            .pending_snapshot
            .take()
            .unwrap_or_else(|| self.launcher.read(cx).settings_render_snapshot());
        let eff_backdrop =
            effective_settings_backdrop(snap.backdrop, snap.settings_glass_supported);
        let p = Palette::for_appearance(
            snap.dark_mode,
            eff_backdrop,
            f32::from(snap.window_opacity_percent) / 100.0,
        );
        let t = strings(snap.lang);
        let (page_title, page_desc) = self.active_tab.label_and_desc(t);
        let cat_count = snap.config.categories.len();
        let mode_label = match snap.storage_mode {
            StorageMode::Portable => t.storage_portable,
            StorageMode::Standard => t.storage_standard,
        };
        let active_scroll = match self.active_tab {
            SettingsTab::General => &self.general_scroll,
            SettingsTab::Appearance => &self.appearance_scroll,
            SettingsTab::Sources => &self.sources_scroll,
            SettingsTab::Categories => &self.categories_scroll,
            SettingsTab::Extensions => &self.extensions_scroll,
            SettingsTab::Ai => &self.ai_scroll,
            SettingsTab::About => &self.about_scroll,
        };

        let body_element = match self.active_tab {
            SettingsTab::General => v_flex()
                .id("settings-general-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.general_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(div().w_full().max_w(s(760.0)).child(render_general_section(
                    self,
                    snap.layout_mode,
                    snap.always_on_top,
                    snap.residency_mode,
                    snap.autostart_on,
                    snap.language_pref,
                    &snap.current_hotkey,
                    snap.lang,
                    &p,
                    cx,
                )))
                .into_any_element(),
            SettingsTab::Appearance => v_flex()
                .id("settings-appearance-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.appearance_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(
                    div()
                        .w_full()
                        .max_w(s(760.0))
                        .child(render_appearance_section(
                            self,
                            snap.dark_mode,
                            snap.ui_scale_percent,
                            snap.font_size_px,
                            snap.backdrop,
                            snap.window_opacity_percent,
                            snap.lang,
                            &p,
                            cx,
                        )),
                )
                .into_any_element(),
            SettingsTab::Sources => v_flex()
                .id("settings-sources-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.sources_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(div().w_full().max_w(s(760.0)).child(render_sources_section(
                    self,
                    &snap.config,
                    snap.deduplication_policy,
                    &snap.dedup_merges,
                    &snap.hidden_items,
                    snap.is_scanning,
                    snap.lang,
                    &p,
                    cx,
                )))
                .into_any_element(),
            SettingsTab::Categories => v_flex()
                .id("settings-categories-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.categories_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(
                    div()
                        .w_full()
                        .max_w(s(760.0))
                        .child(render_categories_section(
                            self,
                            &snap.config.categories,
                            &snap.category_counts,
                            snap.lang,
                            &p,
                            cx,
                        )),
                )
                .into_any_element(),
            SettingsTab::Extensions => v_flex()
                .id("settings-extensions-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.extensions_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(
                    div()
                        .w_full()
                        .max_w(s(760.0))
                        .child(render_extensions_section(
                            self,
                            &snap.config,
                            snap.lang,
                            &p,
                            cx,
                        )),
                )
                .into_any_element(),
            SettingsTab::Ai => v_flex()
                .id("settings-ai-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.ai_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(div().w_full().max_w(s(760.0)).child(render_ai_section(
                    self,
                    &snap.config.ai,
                    snap.has_ai_key,
                    snap.ai_running,
                    &snap.ai_probe_state,
                    snap.lang,
                    &p,
                    cx,
                )))
                .into_any_element(),
            SettingsTab::About => v_flex()
                .id("settings-about-body")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.about_scroll)
                .px(s(22.0))
                .py(s(16.0))
                .child(div().w_full().max_w(s(760.0)).child(render_about_section(
                    snap.storage_mode,
                    &snap.storage_root,
                    &snap.log_file_path,
                    snap.indexed_count,
                    snap.config.portable_roots.len(),
                    &snap.config.update,
                    &snap.update_state,
                    snap.lang,
                    &p,
                    cx,
                )))
                .into_any_element(),
        };

        h_flex()
            .id("settings-window-root")
            .test_support()
            .track_focus(&self.focus_handle)
            .key_context("SlingLauncher")
            .size_full()
            .overflow_hidden()
            .bg(p.shell_bg)
            .text_color(p.text_primary)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_drop(paths, window, cx);
            }))
            .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    this.cancel_hotkey_recording(cx);
                }
                if !window.default_prevented() && !this.has_focused_input(window, cx) {
                    this.focus_container(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, window, cx| {
                this.handle_escape(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                this.handle_confirm(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.close_window(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.apply_toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.apply_zoom_step(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.apply_zoom_step(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| {
                this.apply_ui_scale(100, window, cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, window, cx| {
                this.quit_app_cleanly(window, cx);
            }))
            .child(render_sidebar(
                self.active_tab,
                cat_count,
                snap.has_update_badge,
                mode_label,
                &snap.storage_root,
                t,
                &p,
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .bg(p.top_sheen())
                    .child(
                        h_flex()
                            .flex_none()
                            .px(s(22.0))
                            .py(s(14.0))
                            .items_center()
                            .justify_between()
                            .gap(s(12.0))
                            .border_b_1()
                            .border_color(p.divider)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(s(2.0))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(s(15.0))
                                            .font_semibold()
                                            .text_color(p.text_primary)
                                            .child(page_title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(s(10.5))
                                            .text_color(p.text_muted)
                                            .child(page_desc),
                                    ),
                            )
                            .when_some(snap.status_toast, |hdr, (msg, ok)| {
                                hdr.child(
                                    h_flex()
                                        .max_w(s(320.0))
                                        .px(s(9.0))
                                        .py(s(4.0))
                                        .gap(s(5.0))
                                        .items_center()
                                        .rounded(s(7.0))
                                        .bg(if ok { p.success_bg } else { p.accent_soft })
                                        .border_1()
                                        .border_color(if ok { p.success } else { p.accent_border })
                                        .child(
                                            Icon::new(if ok {
                                                IconName::Check
                                            } else {
                                                IconName::Sparkles
                                            })
                                            .size(s(11.5))
                                            .text_color(if ok { p.success } else { p.accent_text }),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(s(10.0))
                                                .text_color(if ok {
                                                    p.success
                                                } else {
                                                    p.text_secondary
                                                })
                                                .child(msg),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(body_element)
                            .child(Scrollbar::vertical(active_scroll)),
                    ),
            )
    }
}

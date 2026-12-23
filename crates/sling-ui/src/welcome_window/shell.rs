use gpui_kit::{
    Context, ExternalPaths, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Render, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    component::{scroll::Scrollbar, v_flex},
    div, linear_color_stop, linear_gradient, rgba,
};

use super::{
    SlingWelcomeWindow, WelcomeStep,
    chrome::{render_welcome_footer, render_welcome_top_bar},
    step_appearance::render_step_appearance,
    step_layout::render_step_layout,
    step_ready::render_step_ready,
    step_sources::render_step_sources,
    step_welcome::render_step_welcome,
};
use crate::{
    i18n::strings,
    launcher::{ConfirmItem, EscapeAction, QuitApp, SelectLeft, SelectRight, ToggleTheme},
    theme::{Palette, s},
};

impl Render for SlingWelcomeWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self
            .pending_snapshot
            .take()
            .unwrap_or_else(|| self.launcher.read(cx).welcome_render_snapshot());
        let p = Palette::for_appearance(
            snap.dark_mode,
            snap.backdrop,
            f32::from(snap.window_opacity_percent) / 100.0,
        );
        let t = strings(snap.lang);

        let ambient_aurora = linear_gradient(
            180.0,
            linear_color_stop(
                if p.is_dark {
                    rgba(0x6366F11C)
                } else {
                    rgba(0x6366F112)
                },
                0.0,
            ),
            linear_color_stop(rgba(0x00000000), 0.42),
        );

        let stage_body = match self.step {
            WelcomeStep::Welcome => render_step_welcome(&snap, t, &p, cx).into_any_element(),
            WelcomeStep::Appearance => {
                render_step_appearance(self, &snap, t, &p, cx).into_any_element()
            }
            WelcomeStep::LaunchStyle => {
                render_step_layout(self, &snap, t, &p, cx).into_any_element()
            }
            WelcomeStep::Portable => render_step_sources(self, &snap, t, &p, cx).into_any_element(),
            WelcomeStep::Ready => render_step_ready(&snap, t, &p, cx).into_any_element(),
        };

        v_flex()
            .id("welcome-window-root")
            .test_support()
            .track_focus(&self.focus_handle)
            .key_context("SlingLauncher")
            .size_full()
            .overflow_hidden()
            .bg(p.shell_bg)
            .border_1()
            .border_color(p.shell_border)
            .text_color(p.text_primary)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_drop(paths, window, cx);
            }))
            .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    this.cancel_hotkey_recording(cx);
                }
                // Input wrappers stop propagation, so any mouse down reaching the root blurs
                // Step 4 text inputs and restores Left/Right step keyboard navigation cleanly.
                if !window.default_prevented() {
                    this.focus_container(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, window, cx| {
                this.handle_escape(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                this.handle_confirm(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                this.handle_nav_horizontal(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                this.handle_nav_horizontal(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.apply_toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.quit_app_cleanly(cx);
            }))
            .child(render_welcome_top_bar(self.step, snap.lang, t, &p, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .bg(ambient_aurora)
                    .child(
                        v_flex()
                            .id("welcome-stage-scroll")
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.stage_scroll)
                            .px(s(34.0))
                            .py(s(16.0))
                            .child(stage_body),
                    )
                    .child(Scrollbar::vertical(&self.stage_scroll)),
            )
            .child(render_welcome_footer(self.step, &snap, t, &p, cx))
    }
}

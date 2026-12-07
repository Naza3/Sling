use gpui_kit::{Context, Window, px, size};
use sling_core::{BackdropStyle, ResidencyMode};

use super::SlingLauncher;
use crate::theme::{BASE_WINDOW_HEIGHT, BASE_WINDOW_WIDTH, UI_SCALE_PRESETS, gpui_backdrop};

impl SlingLauncher {
    pub fn ui_scale_percent(&self) -> u16 {
        self.ui_scale_percent
    }

    pub fn backdrop(&self) -> BackdropStyle {
        self.backdrop
    }

    pub fn window_opacity_percent(&self) -> u8 {
        self.window_opacity_percent
    }

    pub fn residency_mode(&self) -> ResidencyMode {
        self.residency_mode
    }

    /// Hides the launcher window in resident modes (`Tray` / `BackgroundSilent`), or exits
    /// cleanly when configured for zero-residency `OnDemand` operation.
    pub(super) fn dismiss_or_quit(&self, cx: &mut Context<Self>) {
        if self.residency_mode == ResidencyMode::OnDemand {
            cx.quit();
        } else {
            (self.callbacks.on_hide)();
        }
    }

    /// Applies proportional `rem` UI scaling and resizes the launcher frame cleanly.
    pub fn set_ui_scale_percent(
        &mut self,
        percent: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = percent.clamp(75, 150);
        if self.ui_scale_percent == clamped {
            return;
        }
        self.ui_scale_percent = clamped;
        let scale = f32::from(clamped) / 100.0;
        window.set_rem_size(px(16.0 * scale));
        window.resize(size(
            px(BASE_WINDOW_WIDTH * scale),
            px(BASE_WINDOW_HEIGHT * scale),
        ));

        self.persist_config_change(|cfg| cfg.ui_scale_percent = clamped, cx);
        self.status_toast = Some((format!("界面缩放已设为 {clamped}%").into(), true));
        cx.notify();
    }

    /// Steps UI scale up (`+1`) or down (`-1`) across `UI_SCALE_PRESETS`.
    pub fn zoom_by_step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let next = if delta > 0 {
            UI_SCALE_PRESETS
                .iter()
                .copied()
                .find(|&p| p > self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.last().unwrap_or(&150))
        } else {
            UI_SCALE_PRESETS
                .iter()
                .rev()
                .copied()
                .find(|&p| p < self.ui_scale_percent)
                .unwrap_or(*UI_SCALE_PRESETS.first().unwrap_or(&80))
        };
        self.set_ui_scale_percent(next, window, cx);
    }

    /// Switches Windows backdrop material live (GPUI + Win32 DWM) and persists to config.
    pub fn set_backdrop(
        &mut self,
        style: BackdropStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backdrop == style {
            return;
        }
        let prev = self.backdrop;
        self.backdrop = style;
        // Clear any prior SetWindowCompositionAttribute Acrylic/Blur accent policy on Windows
        // before applying Win11 DWM Mica/MicaAlt so the two materials never stack.
        if matches!(prev, BackdropStyle::Acrylic | BackdropStyle::Blur)
            && matches!(style, BackdropStyle::Mica | BackdropStyle::MicaAlt)
        {
            window.set_background_appearance(gpui_kit::WindowBackgroundAppearance::Opaque);
        }
        window.set_background_appearance(gpui_backdrop(style));
        (self.callbacks.on_backdrop_change)(style, self.dark_mode);

        self.persist_config_change(|cfg| cfg.backdrop = style, cx);
        self.status_toast = Some((
            format!("窗口材质已切换为 {}", style.label_zh()).into(),
            true,
        ));
        cx.notify();
    }

    /// Updates glass shell tint opacity (`45%–100%`) live and persists to config.
    pub fn set_window_opacity_percent(&mut self, percent: u8, cx: &mut Context<Self>) {
        let clamped = percent.clamp(45, 100);
        if self.window_opacity_percent == clamped {
            return;
        }
        self.window_opacity_percent = clamped;
        self.persist_config_change(|cfg| cfg.window_opacity_percent = clamped, cx);
        self.status_toast = Some((format!("背景不透明度已设为 {clamped}%").into(), true));
        cx.notify();
    }

    /// Switches residency mode live (dynamically adding/removing the system tray icon).
    pub fn set_residency_mode(&mut self, mode: ResidencyMode, cx: &mut Context<Self>) {
        if self.residency_mode == mode {
            return;
        }
        self.residency_mode = mode;
        (self.callbacks.on_residency_change)(mode);

        self.persist_config_change(|cfg| cfg.residency_mode = mode, cx);
        self.status_toast = Some((format!("常驻形态已切换为 {}", mode.label_zh()).into(), true));
        cx.notify();
    }
}

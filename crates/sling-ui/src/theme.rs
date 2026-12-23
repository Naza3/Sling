use gpui_kit::{
    Background, Hsla, Rems, WindowBackgroundAppearance, linear_color_stop, linear_gradient, rems,
    rgba,
};
use sling_core::{BackdropStyle, SlingConfig, SourceKind};

/// Base launcher width at 100% UI scale (logical pixels).
pub const BASE_WINDOW_WIDTH: f32 = 820.0;
/// Base launcher height at 100% UI scale (logical pixels).
pub const BASE_WINDOW_HEIGHT: f32 = 548.0;
/// Design height of the header bar at 100% scale / 16px font (used for Compact single-bar mode).
pub const COMPACT_HEADER_DESIGN_HEIGHT: f32 = 56.0;
/// Preset proportional UI scale steps exposed in Settings and `Ctrl+-` / `Ctrl+=`.
pub const UI_SCALE_PRESETS: &[u16] = &[75, 80, 90, 100, 110, 125, 150];

/// Exact logical client height for Compact mode's single search bar (header + 2px root border),
/// scaling faithfully with both `font_size_px` (`12–22px`) and `ui_scale_percent` (`75–150%`).
pub fn compact_bar_logical_height(font_size_px: u8, ui_scale_percent: u16) -> f32 {
    let scale = f32::from(ui_scale_percent.clamp(
        SlingConfig::MIN_SCALE_PERCENT,
        SlingConfig::MAX_SCALE_PERCENT,
    )) / 100.0;
    let font_ratio =
        f32::from(font_size_px.clamp(SlingConfig::MIN_FONT_SIZE_PX, SlingConfig::MAX_FONT_SIZE_PX))
            / 16.0;
    (COMPACT_HEADER_DESIGN_HEIGHT * font_ratio * scale + 2.0).ceil()
}

/// Converts a 100%-scale design pixel size into proportional `Rems` so
/// `Theme::global_mut(cx).font_size = px(font_size_px * scale)` scales typography,
/// spacing, icons, and radii crisply as pure GPU vectors.
#[inline]
pub fn s(design_px: f32) -> Rems {
    rems(design_px / 16.0)
}

/// Maps Sling's `BackdropStyle` to GPUI's native `WindowBackgroundAppearance`.
///
/// All translucent styles map to `MicaBackdrop` so GPUI's DirectX renderer clears the
/// DirectComposition swapchain to transparent premultiplied alpha (`[0.0; 4]`) without
/// invoking `gpui-fast-windows`'s `accent_flags = 0` Win10 `SetWindowCompositionAttribute`
/// path. `NativeWindowHandle::apply_backdrop` then acts as the single authoritative Win10/Win11
/// backdrop controller (`DWMWA_SYSTEMBACKDROP_TYPE` + extended margins on Win11, or zero-margin
/// `SetWindowCompositionAttribute` with `accent_flags = 2` on Win10).
pub fn gpui_backdrop(style: BackdropStyle) -> WindowBackgroundAppearance {
    match style {
        BackdropStyle::Acrylic
        | BackdropStyle::Mica
        | BackdropStyle::MicaAlt
        | BackdropStyle::Blur => WindowBackgroundAppearance::MicaBackdrop,
        BackdropStyle::Solid => WindowBackgroundAppearance::Opaque,
    }
}

/// Resolves the effective backdrop material for the standalone resizable Settings window
/// (matching `sling-win::window_ctrl::backdrop::effective_frame_preserving_backdrop`): Win11
/// 22H2+ supports native DWM `Acrylic`/`Mica`/`MicaAlt`/`Solid`, while Win10 and classic `Blur`
/// render strictly opaque (`BackdropStyle::Solid`) so the DirectComposition swapchain never
/// composites unblurred translucent pixels over background windows.
pub fn effective_settings_backdrop(style: BackdropStyle, glass_supported: bool) -> BackdropStyle {
    if !glass_supported || style == BackdropStyle::Blur {
        BackdropStyle::Solid
    } else {
        style
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BadgeColors {
    pub bg: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub dot: Hsla,
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_dark: bool,
    pub shell_bg: Hsla,
    pub shell_border: Hsla,
    pub top_sheen_start: Hsla,
    pub top_sheen_end: Hsla,
    pub divider: Hsla,
    pub sub_bar_bg: Hsla,
    pub inspector_bg: Hsla,
    pub footer_bg: Hsla,
    pub popover_bg: Hsla,
    pub popover_border: Hsla,

    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,

    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub accent_text: Hsla,

    pub row_selected_bg: Hsla,
    pub row_selected_border: Hsla,
    pub row_hover_bg: Hsla,

    pub pill_active_bg: Hsla,
    pub pill_active_border: Hsla,
    pub pill_hover_bg: Hsla,

    pub kbd_bg: Hsla,
    pub kbd_border: Hsla,
    pub kbd_text: Hsla,

    pub card_bg: Hsla,
    pub card_border: Hsla,
    pub lp_dock_bg: Hsla,
    pub lp_capsule_bg: Hsla,
    pub lp_card_bg: Hsla,
    pub lp_card_hover_bg: Hsla,
    pub lp_card_selected_bg: Hsla,
    pub lp_icon_plate_bg: Hsla,
    pub success: Hsla,
    pub success_bg: Hsla,
    pub warning: Hsla,
    pub warning_bg: Hsla,
    pub warning_border: Hsla,
    pub danger: Hsla,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            shell_bg: rgba(0x0D0F14EB).into(),
            shell_border: rgba(0xFFFFFF24).into(),
            top_sheen_start: rgba(0xFFFFFF0D).into(),
            top_sheen_end: rgba(0xFFFFFF00).into(),
            divider: rgba(0xFFFFFF12).into(),
            sub_bar_bg: rgba(0xFFFFFF05).into(),
            inspector_bg: rgba(0x090A0E6B).into(),
            footer_bg: rgba(0x090A0E85).into(),
            popover_bg: rgba(0x141720FA).into(),
            popover_border: rgba(0xFFFFFF26).into(),

            text_primary: rgba(0xF3F4F6FF).into(),
            text_secondary: rgba(0xA1A7B5FF).into(),
            text_muted: rgba(0x757D8FFF).into(),
            text_faint: rgba(0x52596AFF).into(),

            accent: rgba(0x6E7BF2FF).into(),
            accent_soft: rgba(0x6E7BF224).into(),
            accent_border: rgba(0x6E7BF252).into(),
            accent_text: rgba(0x9BA6FFFF).into(),

            row_selected_bg: rgba(0xFFFFFF12).into(),
            row_selected_border: rgba(0xFFFFFF1C).into(),
            row_hover_bg: rgba(0xFFFFFF09).into(),

            pill_active_bg: rgba(0xFFFFFF16).into(),
            pill_active_border: rgba(0xFFFFFF22).into(),
            pill_hover_bg: rgba(0xFFFFFF0B).into(),

            kbd_bg: rgba(0xFFFFFF0F).into(),
            kbd_border: rgba(0xFFFFFF20).into(),
            kbd_text: rgba(0xB4BAC8FF).into(),

            card_bg: rgba(0xFFFFFF0A).into(),
            card_border: rgba(0xFFFFFF15).into(),
            lp_dock_bg: rgba(0x141722CC).into(),
            lp_capsule_bg: rgba(0x161924E8).into(),
            lp_card_bg: rgba(0xFFFFFF0C).into(),
            lp_card_hover_bg: rgba(0xFFFFFF16).into(),
            lp_card_selected_bg: rgba(0x6E7BF22C).into(),
            lp_icon_plate_bg: rgba(0xFFFFFF12).into(),
            success: rgba(0x34D399FF).into(),
            success_bg: rgba(0x10B98124).into(),
            warning: rgba(0xFBBF24FF).into(),
            warning_bg: rgba(0xF59E0B1E).into(),
            warning_border: rgba(0xF59E0B4A).into(),
            danger: rgba(0xF87171FF).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            shell_bg: rgba(0xFAFAFCF2).into(),
            shell_border: rgba(0x0F172A1E).into(),
            top_sheen_start: rgba(0xFFFFFFCC).into(),
            top_sheen_end: rgba(0xFFFFFF00).into(),
            divider: rgba(0x0F172A14).into(),
            sub_bar_bg: rgba(0x0F172A07).into(),
            inspector_bg: rgba(0xF1F3F7A8).into(),
            footer_bg: rgba(0xF3F5F9CC).into(),
            popover_bg: rgba(0xFFFFFFFA).into(),
            popover_border: rgba(0x0F172A22).into(),

            text_primary: rgba(0x111827FF).into(),
            text_secondary: rgba(0x4B5563FF).into(),
            text_muted: rgba(0x6B7280FF).into(),
            text_faint: rgba(0x9CA3AFFF).into(),

            accent: rgba(0x5E6AD2FF).into(),
            accent_soft: rgba(0x5E6AD21A).into(),
            accent_border: rgba(0x5E6AD244).into(),
            accent_text: rgba(0x4F46E5FF).into(),

            row_selected_bg: rgba(0x5E6AD216).into(),
            row_selected_border: rgba(0x5E6AD238).into(),
            row_hover_bg: rgba(0x0F172A0A).into(),

            pill_active_bg: rgba(0xFFFFFFFF).into(),
            pill_active_border: rgba(0x0F172A1D).into(),
            pill_hover_bg: rgba(0x0F172A0C).into(),

            kbd_bg: rgba(0xFFFFFFFF).into(),
            kbd_border: rgba(0x0F172A20).into(),
            kbd_text: rgba(0x4B5563FF).into(),

            card_bg: rgba(0x0F172A0D).into(),
            card_border: rgba(0x0F172A24).into(),
            lp_dock_bg: rgba(0xEEF2F8EB).into(),
            lp_capsule_bg: rgba(0xFFFFFFFF).into(),
            lp_card_bg: rgba(0xF1F4FAFF).into(),
            lp_card_hover_bg: rgba(0xE5ECF8FF).into(),
            lp_card_selected_bg: rgba(0x5E6AD224).into(),
            lp_icon_plate_bg: rgba(0xFFFFFFFF).into(),
            success: rgba(0x059669FF).into(),
            success_bg: rgba(0x10B9811C).into(),
            warning: rgba(0xB45309FF).into(),
            warning_bg: rgba(0xF59E0B18).into(),
            warning_border: rgba(0xD9770648).into(),
            danger: rgba(0xDC2626FF).into(),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// Computes a glass-aware palette whose background alpha tracks the selected
    /// Windows backdrop material and continuous user opacity (`10%–100%`) while keeping
    /// borders, sub-surfaces, and typography crisp at low opacity.
    pub fn for_appearance(dark: bool, backdrop: BackdropStyle, opacity: f32) -> Self {
        let mut p = Self::for_mode(dark);
        let clamped = opacity.clamp(0.10, 1.0);
        match backdrop {
            BackdropStyle::Solid => {
                p.shell_bg.a = 1.0;
                p.inspector_bg.a = 1.0;
                p.footer_bg.a = 1.0;
                p.popover_bg.a = 1.0;
            }
            BackdropStyle::Mica | BackdropStyle::MicaAlt => {
                // Mica/MicaAlt already paints a rich desktop tint; keep GPUI tint lighter
                // so the system wallpaper texture remains clearly visible across 10%–100%.
                let mica_alpha = (clamped * 0.78).clamp(0.08, 0.92);
                p.shell_bg.a = mica_alpha;
                p.inspector_bg.a = (clamped * 0.42).clamp(0.05, 0.85);
                p.footer_bg.a = (clamped * 0.58).clamp(0.06, 0.90);
                p.sub_bar_bg.a = (clamped * 0.14).clamp(0.03, 0.22);
                p.card_bg.a = if dark {
                    (clamped * 0.12).clamp(0.08, 0.18)
                } else {
                    (0.06 + clamped * 0.04).clamp(0.06, 0.12)
                };
                p.top_sheen_start.a = if dark {
                    (clamped * 0.08).clamp(0.03, 0.10)
                } else {
                    (clamped * 0.48).clamp(0.12, 0.72)
                };
            }
            BackdropStyle::Acrylic | BackdropStyle::Blur => {
                p.shell_bg.a = clamped;
                p.inspector_bg.a = (clamped * 0.48).clamp(0.06, 0.92);
                p.footer_bg.a = (clamped * 0.62).clamp(0.08, 0.95);
                p.sub_bar_bg.a = (clamped * 0.14).clamp(0.03, 0.22);
                p.card_bg.a = if dark {
                    (clamped * 0.14).clamp(0.08, 0.20)
                } else {
                    (0.06 + clamped * 0.04).clamp(0.06, 0.12)
                };
                p.top_sheen_start.a = if dark {
                    (clamped * 0.08).clamp(0.03, 0.10)
                } else {
                    (clamped * 0.50).clamp(0.14, 0.72)
                };
            }
        }
        if backdrop != BackdropStyle::Solid {
            // Gracefully soften Light kbd/pill/Launchpad surfaces on glass instead of hard bricks.
            if !dark {
                let chip_a = (0.55 + clamped * 0.40).clamp(0.55, 0.95);
                p.kbd_bg.a = chip_a;
                p.pill_active_bg.a = chip_a;
                p.lp_dock_bg.a = (0.58 + clamped * 0.30).clamp(0.58, 0.88);
                p.lp_capsule_bg.a = (0.76 + clamped * 0.20).clamp(0.76, 0.96);
                p.lp_card_bg.a = (0.54 + clamped * 0.34).clamp(0.54, 0.88);
                p.lp_card_hover_bg.a = (0.72 + clamped * 0.24).clamp(0.72, 0.96);
                p.lp_icon_plate_bg.a = (0.74 + clamped * 0.22).clamp(0.74, 0.96);
            } else {
                p.lp_dock_bg.a = (0.48 + clamped * 0.32).clamp(0.48, 0.80);
                p.lp_capsule_bg.a = (0.68 + clamped * 0.24).clamp(0.68, 0.92);
            }
            // Lift border, selection, and secondary text contrast at very low opacity (< 45%).
            if clamped < 0.45 {
                let boost = (0.45 - clamped) / 0.35; // 0.0..=1.0
                p.shell_border.a = (p.shell_border.a + 0.12 * boost).min(0.45);
                p.divider.a = (p.divider.a + 0.08 * boost).min(0.30);
                p.card_border.a = (p.card_border.a + 0.09 * boost).min(0.32);
                p.warning_bg.a = (p.warning_bg.a + 0.08 * boost).min(0.28);
                p.warning_border.a = (p.warning_border.a + 0.12 * boost).min(0.45);
                p.row_selected_bg.a = (p.row_selected_bg.a + 0.08 * boost).min(0.24);
                p.row_selected_border.a = (p.row_selected_border.a + 0.10 * boost).min(0.40);
                p.lp_card_selected_bg.a = (p.lp_card_selected_bg.a + 0.12 * boost).min(0.38);
                if dark {
                    p.lp_dock_bg.a = (p.lp_dock_bg.a + 0.16 * boost).min(0.84);
                    p.lp_card_bg.a = (p.lp_card_bg.a + 0.08 * boost).min(0.18);
                    p.text_muted = rgba(0xA4ACBFFF).into();
                    p.text_faint = rgba(0x7E879CFF).into();
                } else {
                    p.lp_dock_bg.a = (p.lp_dock_bg.a + 0.14 * boost).min(0.88);
                    p.lp_card_bg.a = (p.lp_card_bg.a + 0.14 * boost).min(0.86);
                    p.text_muted = rgba(0x374151FF).into();
                    p.text_faint = rgba(0x4B5563FF).into();
                }
            }
        }
        p
    }

    pub fn source_badge(&self, kind: SourceKind) -> BadgeColors {
        if self.is_dark {
            match kind {
                SourceKind::Portable => BadgeColors {
                    bg: rgba(0x10B9811E).into(),
                    border: rgba(0x10B9813A).into(),
                    text: rgba(0x34D399FF).into(),
                    dot: rgba(0x34D399FF).into(),
                },
                SourceKind::Installed => BadgeColors {
                    bg: rgba(0x6366F122).into(),
                    border: rgba(0x6366F140).into(),
                    text: rgba(0x93A0FFFF).into(),
                    dot: rgba(0x818CF8FF).into(),
                },
                SourceKind::Scoop => BadgeColors {
                    bg: rgba(0xF59E0B1E).into(),
                    border: rgba(0xF59E0B3A).into(),
                    text: rgba(0xFBBF24FF).into(),
                    dot: rgba(0xFBBF24FF).into(),
                },
                SourceKind::Uwp => BadgeColors {
                    bg: rgba(0x0EA5E91E).into(),
                    border: rgba(0x0EA5E93A).into(),
                    text: rgba(0x38BDF8FF).into(),
                    dot: rgba(0x38BDF8FF).into(),
                },
                SourceKind::Command => BadgeColors {
                    bg: rgba(0xA855F720).into(),
                    border: rgba(0xA855F73C).into(),
                    text: rgba(0xC084FCFF).into(),
                    dot: rgba(0xC084FCFF).into(),
                },
            }
        } else {
            match kind {
                SourceKind::Portable => BadgeColors {
                    bg: rgba(0x10B98118).into(),
                    border: rgba(0x10B98138).into(),
                    text: rgba(0x047857FF).into(),
                    dot: rgba(0x10B981FF).into(),
                },
                SourceKind::Installed => BadgeColors {
                    bg: rgba(0x6366F116).into(),
                    border: rgba(0x6366F138).into(),
                    text: rgba(0x4338CAFF).into(),
                    dot: rgba(0x6366F1FF).into(),
                },
                SourceKind::Scoop => BadgeColors {
                    bg: rgba(0xF59E0B1A).into(),
                    border: rgba(0xF59E0B3D).into(),
                    text: rgba(0xB45309FF).into(),
                    dot: rgba(0xF59E0BFF).into(),
                },
                SourceKind::Uwp => BadgeColors {
                    bg: rgba(0x0EA5E918).into(),
                    border: rgba(0x0EA5E938).into(),
                    text: rgba(0x0369A1FF).into(),
                    dot: rgba(0x0EA5E9FF).into(),
                },
                SourceKind::Command => BadgeColors {
                    bg: rgba(0xA855F716).into(),
                    border: rgba(0xA855F736).into(),
                    text: rgba(0x7E22CEFF).into(),
                    dot: rgba(0xA855F7FF).into(),
                },
            }
        }
    }

    pub fn top_sheen(&self) -> Background {
        linear_gradient(
            180.,
            linear_color_stop(self.top_sheen_start, 0.),
            linear_color_stop(self.top_sheen_end, 1.),
        )
    }
}

pub fn icon_gradient(top_hex: u32, bottom_hex: u32) -> Background {
    linear_gradient(
        135.,
        linear_color_stop(rgba(top_hex), 0.),
        linear_color_stop(rgba(bottom_hex), 1.),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_opacity_glass_lifts_contrast_and_separates_light_modal_cards() {
        let low_light = Palette::for_appearance(false, BackdropStyle::Acrylic, 0.15);
        let high_light = Palette::for_appearance(false, BackdropStyle::Acrylic, 0.85);
        assert!(low_light.shell_border.a > high_light.shell_border.a);
        assert!(low_light.row_selected_bg.a > high_light.row_selected_bg.a);
        assert!(low_light.warning_bg.a > high_light.warning_bg.a);
        assert!(low_light.warning_border.a > high_light.warning_border.a);
        assert!(low_light.kbd_bg.a < 0.75);
        // Light cards use subtle cool tint instead of white-on-white over white popovers.
        assert_ne!(low_light.card_bg.l, low_light.popover_bg.l);

        let low_dark = Palette::for_appearance(true, BackdropStyle::Acrylic, 0.15);
        let high_dark = Palette::for_appearance(true, BackdropStyle::Acrylic, 0.85);
        assert!(low_dark.divider.a > high_dark.divider.a);
        assert!(low_dark.warning_bg.a > high_dark.warning_bg.a);
        assert!(low_dark.warning_border.a > high_dark.warning_border.a);
        assert!(low_dark.text_muted.l > high_dark.text_muted.l);
        assert!(low_dark.lp_card_selected_bg.a > high_dark.lp_card_selected_bg.a);
        assert!(low_dark.lp_card_selected_bg.a > low_dark.lp_card_hover_bg.a);

        // Light Solid Launchpad cards & docks stay distinct from the #FAFAFC canvas and hover state.
        let light_solid = Palette::for_appearance(false, BackdropStyle::Solid, 1.0);
        assert_ne!(light_solid.lp_card_bg, light_solid.shell_bg);
        assert_ne!(light_solid.lp_card_hover_bg, light_solid.lp_card_bg);
        assert_ne!(
            light_solid.lp_card_selected_bg,
            light_solid.lp_card_hover_bg
        );
        assert_ne!(light_solid.lp_dock_bg, light_solid.shell_bg);
    }

    #[test]
    fn gpui_backdrop_maps_all_glass_materials_identically_to_avoid_dwm_flashes() {
        for style in [
            BackdropStyle::Acrylic,
            BackdropStyle::Mica,
            BackdropStyle::MicaAlt,
            BackdropStyle::Blur,
        ] {
            assert_eq!(
                gpui_backdrop(style),
                WindowBackgroundAppearance::MicaBackdrop,
                "translucent style {style:?} must share MicaBackdrop so DirectX alpha clear stays stable"
            );
        }
        assert_eq!(
            gpui_backdrop(BackdropStyle::Solid),
            WindowBackgroundAppearance::Opaque
        );
    }

    #[test]
    fn settings_backdrop_falls_back_to_opaque_solid_on_win10_and_blur() {
        for style in BackdropStyle::ALL {
            let eff_win10 = effective_settings_backdrop(style, false);
            assert_eq!(eff_win10, BackdropStyle::Solid);
            assert_eq!(gpui_backdrop(eff_win10), WindowBackgroundAppearance::Opaque);
            for dark in [false, true] {
                let p = Palette::for_appearance(dark, eff_win10, 0.15);
                assert_eq!(
                    p.shell_bg.a, 1.0,
                    "Win10 Settings shell must stay fully opaque (dark={dark}, style={style:?})"
                );
            }
        }

        let eff_blur_win11 = effective_settings_backdrop(BackdropStyle::Blur, true);
        assert_eq!(eff_blur_win11, BackdropStyle::Solid);
        assert_eq!(
            gpui_backdrop(eff_blur_win11),
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            Palette::for_appearance(false, eff_blur_win11, 0.15)
                .shell_bg
                .a,
            1.0
        );
        assert_eq!(
            effective_settings_backdrop(BackdropStyle::Acrylic, true),
            BackdropStyle::Acrylic
        );
        assert_eq!(
            gpui_backdrop(effective_settings_backdrop(BackdropStyle::Mica, true)),
            WindowBackgroundAppearance::MicaBackdrop
        );
    }
}

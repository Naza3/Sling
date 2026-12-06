use gpui_kit::{Background, Hsla, linear_color_stop, linear_gradient, rgba};
use sling_core::SourceKind;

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
    pub success: Hsla,
    pub success_bg: Hsla,
    pub danger: Hsla,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            shell_bg: rgba(0x0D0F14EB).into(),
            shell_border: rgba(0xFFFFFF1C).into(),
            top_sheen_start: rgba(0xFFFFFF0B).into(),
            top_sheen_end: rgba(0xFFFFFF00).into(),
            divider: rgba(0xFFFFFF10).into(),
            sub_bar_bg: rgba(0xFFFFFF04).into(),
            inspector_bg: rgba(0x090A0E6B).into(),
            footer_bg: rgba(0x090A0E85).into(),
            popover_bg: rgba(0x141720FA).into(),
            popover_border: rgba(0xFFFFFF22).into(),

            text_primary: rgba(0xF3F4F6FF).into(),
            text_secondary: rgba(0xA1A7B5FF).into(),
            text_muted: rgba(0x6D7485FF).into(),
            text_faint: rgba(0x4C5262FF).into(),

            accent: rgba(0x6E7BF2FF).into(),
            accent_soft: rgba(0x6E7BF222).into(),
            accent_border: rgba(0x6E7BF24D).into(),
            accent_text: rgba(0x9BA6FFFF).into(),

            row_selected_bg: rgba(0xFFFFFF0F).into(),
            row_selected_border: rgba(0xFFFFFF17).into(),
            row_hover_bg: rgba(0xFFFFFF07).into(),

            pill_active_bg: rgba(0xFFFFFF13).into(),
            pill_active_border: rgba(0xFFFFFF1D).into(),
            pill_hover_bg: rgba(0xFFFFFF09).into(),

            kbd_bg: rgba(0xFFFFFF0D).into(),
            kbd_border: rgba(0xFFFFFF1D).into(),
            kbd_text: rgba(0xB4BAC8FF).into(),

            card_bg: rgba(0xFFFFFF07).into(),
            card_border: rgba(0xFFFFFF12).into(),
            success: rgba(0x34D399FF).into(),
            success_bg: rgba(0x10B98122).into(),
            danger: rgba(0xF87171FF).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            shell_bg: rgba(0xFAFAFCF2).into(),
            shell_border: rgba(0x0F172A1C).into(),
            top_sheen_start: rgba(0xFFFFFFCC).into(),
            top_sheen_end: rgba(0xFFFFFF00).into(),
            divider: rgba(0x0F172A12).into(),
            sub_bar_bg: rgba(0x0F172A06).into(),
            inspector_bg: rgba(0xF1F3F7A8).into(),
            footer_bg: rgba(0xF3F5F9CC).into(),
            popover_bg: rgba(0xFFFFFFFA).into(),
            popover_border: rgba(0x0F172A1F).into(),

            text_primary: rgba(0x111827FF).into(),
            text_secondary: rgba(0x4B5563FF).into(),
            text_muted: rgba(0x6B7280FF).into(),
            text_faint: rgba(0x9CA3AFFF).into(),

            accent: rgba(0x5E6AD2FF).into(),
            accent_soft: rgba(0x5E6AD21A).into(),
            accent_border: rgba(0x5E6AD240).into(),
            accent_text: rgba(0x4F46E5FF).into(),

            row_selected_bg: rgba(0x5E6AD214).into(),
            row_selected_border: rgba(0x5E6AD233).into(),
            row_hover_bg: rgba(0x0F172A08).into(),

            pill_active_bg: rgba(0xFFFFFFFF).into(),
            pill_active_border: rgba(0x0F172A1A).into(),
            pill_hover_bg: rgba(0x0F172A0A).into(),

            kbd_bg: rgba(0xFFFFFFFF).into(),
            kbd_border: rgba(0x0F172A1E).into(),
            kbd_text: rgba(0x4B5563FF).into(),

            card_bg: rgba(0xFFFFFFFF).into(),
            card_border: rgba(0x0F172A12).into(),
            success: rgba(0x059669FF).into(),
            success_bg: rgba(0x10B9811A).into(),
            danger: rgba(0xDC2626FF).into(),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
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

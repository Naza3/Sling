use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedHotkey {
    pub modifiers: u32,
    pub vk: u32,
}

/// Parses human-readable hotkey specs like `"Alt+Space"`, `"Ctrl+Space"`, `"Ctrl+Alt+S"`,
/// `"Ctrl+`"`, or `"Win+Shift+F2"` into Win32 `RegisterHotKey` `(modifiers, vk)`.
pub fn parse_hotkey(spec: &str) -> Option<ParsedHotkey> {
    let mut mods = MOD_NOREPEAT.0;
    let mut vk: Option<u32> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "alt" => mods |= MOD_ALT.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" | "cmd" => mods |= MOD_WIN.0,
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "esc" | "escape" => vk = Some(0x1B),
            "backspace" => vk = Some(0x08),
            "delete" | "del" => vk = Some(0x2E),
            "insert" | "ins" => vk = Some(0x2D),
            "home" => vk = Some(0x24),
            "end" => vk = Some(0x23),
            "pageup" | "pgup" => vk = Some(0x21),
            "pagedown" | "pgdn" => vk = Some(0x22),
            "left" => vk = Some(0x25),
            "up" => vk = Some(0x26),
            "right" => vk = Some(0x27),
            "down" => vk = Some(0x28),
            "`" | "grave" | "backquote" | "tilde" => vk = Some(0xC0), // VK_OEM_3
            "-" | "minus" => vk = Some(0xBD),                         // VK_OEM_MINUS
            "=" | "equal" => vk = Some(0xBB),                         // VK_OEM_PLUS
            "[" | "lbracket" => vk = Some(0xDB),                      // VK_OEM_4
            "]" | "rbracket" => vk = Some(0xDD),                      // VK_OEM_6
            ";" | "semicolon" => vk = Some(0xBA),                     // VK_OEM_1
            "'" | "quote" => vk = Some(0xDE),                         // VK_OEM_7
            "," | "comma" => vk = Some(0xBC),                         // VK_OEM_COMMA
            "." | "period" => vk = Some(0xBE),                        // VK_OEM_PERIOD
            "/" | "slash" => vk = Some(0xBF),                         // VK_OEM_2
            "\\" | "backslash" => vk = Some(0xDC),                    // VK_OEM_5
            other => {
                if other.len() == 1 {
                    let b = other.as_bytes()[0].to_ascii_uppercase();
                    if b.is_ascii_alphanumeric() {
                        vk = Some(u32::from(b));
                    }
                } else if let Some(rest) = other.strip_prefix('f')
                    && let Ok(num) = rest.parse::<u32>()
                    && (1..=24).contains(&num)
                {
                    vk = Some(0x6F + num); // VK_F1 = 0x70
                }
            }
        }
    }

    // Require at least one modifier alongside the key so normal typing is never hijacked.
    let has_mod = (mods & (MOD_ALT.0 | MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_WIN.0)) != 0;
    if !has_mod {
        return None;
    }
    vk.map(|vk| ParsedHotkey {
        modifiers: mods,
        vk,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_oem_windows_hotkey_combinations() {
        let alt_space = parse_hotkey("Alt+Space").expect("valid Alt+Space");
        assert_eq!(alt_space.vk, 0x20);
        assert_ne!(alt_space.modifiers & MOD_ALT.0, 0);

        let ctrl_shift_s = parse_hotkey("Ctrl+Shift+S").expect("valid Ctrl+Shift+S");
        assert_eq!(ctrl_shift_s.vk, u32::from(b'S'));
        assert_ne!(ctrl_shift_s.modifiers & MOD_CONTROL.0, 0);
        assert_ne!(ctrl_shift_s.modifiers & MOD_SHIFT.0, 0);

        let f4 = parse_hotkey("Alt+F4").expect("valid Alt+F4");
        assert_eq!(f4.vk, 0x73);

        let ctrl_grave = parse_hotkey("Ctrl+`").expect("valid Ctrl+`");
        assert_eq!(ctrl_grave.vk, 0xC0);
        assert_ne!(ctrl_grave.modifiers & MOD_CONTROL.0, 0);

        let win_slash = parse_hotkey("Win+/").expect("valid Win+/");
        assert_eq!(win_slash.vk, 0xBF);
        assert_ne!(win_slash.modifiers & MOD_WIN.0, 0);

        // Plain key without modifiers must be rejected.
        assert!(parse_hotkey("Space").is_none());
        assert!(parse_hotkey("").is_none());
    }
}

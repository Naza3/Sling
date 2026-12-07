use gpui_kit::Keystroke;

/// Outcome of interpreting a captured GPUI `Keystroke` during global hotkey recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyCaptureResult {
    /// A valid modifier + main key combination formatted as a canonical Sling hotkey spec
    /// (e.g. `"Ctrl+Space"`, `"Alt+Q"`, `"Ctrl+Alt+S"`, `"Win+Shift+F2"`).
    Bound(String),
    /// User pressed `Esc` / `Backspace` / `Delete` without modifiers to abort recording.
    Cancelled,
    /// User pressed a non-modifier key without holding Ctrl / Alt / Shift / Win.
    NeedsModifier,
    /// User pressed a modifier key alone (ignore and keep waiting for the main key).
    IgnoredModifierOnly,
}

/// Formats a captured GPUI `Keystroke` into a canonical Windows global hotkey spec.
pub fn format_keystroke_as_hotkey(ks: &Keystroke) -> HotkeyCaptureResult {
    let key_raw = ks.key.trim().to_ascii_lowercase();
    if key_raw.is_empty()
        || matches!(
            key_raw.as_str(),
            "control" | "ctrl" | "alt" | "shift" | "platform" | "meta" | "super" | "win" | "cmd"
        )
    {
        return HotkeyCaptureResult::IgnoredModifierOnly;
    }

    let has_mod =
        ks.modifiers.control || ks.modifiers.alt || ks.modifiers.shift || ks.modifiers.platform;

    if !has_mod {
        if matches!(key_raw.as_str(), "escape" | "esc" | "backspace" | "delete") {
            return HotkeyCaptureResult::Cancelled;
        }
        return HotkeyCaptureResult::NeedsModifier;
    }

    let Some(key_label) = normalize_key_label(&key_raw) else {
        return HotkeyCaptureResult::IgnoredModifierOnly;
    };

    let mut parts: Vec<String> = Vec::with_capacity(5);
    if ks.modifiers.control {
        parts.push("Ctrl".to_string());
    }
    if ks.modifiers.alt {
        parts.push("Alt".to_string());
    }
    if ks.modifiers.shift {
        parts.push("Shift".to_string());
    }
    if ks.modifiers.platform {
        parts.push("Win".to_string());
    }
    parts.push(key_label);
    HotkeyCaptureResult::Bound(parts.join("+"))
}

fn normalize_key_label(key_low: &str) -> Option<String> {
    let fixed = match key_low {
        "space" | " " => "Space",
        "tab" => "Tab",
        "enter" | "return" => "Enter",
        "escape" | "esc" => "Esc",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "left" => "Left",
        "up" => "Up",
        "right" => "Right",
        "down" => "Down",
        "`" | "-" | "=" | "[" | "]" | ";" | "'" | "," | "." | "/" | "\\" => {
            return Some(key_low.to_string());
        }
        other => {
            if other.len() == 1 {
                let b = other.as_bytes()[0];
                if b.is_ascii_alphanumeric() {
                    return Some((b.to_ascii_uppercase() as char).to_string());
                }
            }
            if let Some(rest) = other.strip_prefix('f')
                && let Ok(num) = rest.parse::<u32>()
                && (1..=24).contains(&num)
            {
                return Some(format!("F{num}"));
            }
            return None;
        }
    };
    Some(fixed.to_string())
}

#[cfg(test)]
mod tests {
    use gpui_kit::Modifiers;

    use super::*;

    fn ks(key: &str, control: bool, alt: bool, shift: bool, platform: bool) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                control,
                alt,
                shift,
                platform,
                ..Default::default()
            },
            key: key.to_string(),
            key_char: None,
        }
    }

    #[test]
    fn formats_valid_hotkey_combinations_in_canonical_order() {
        assert_eq!(
            format_keystroke_as_hotkey(&ks("space", false, true, false, false)),
            HotkeyCaptureResult::Bound("Alt+Space".into())
        );
        assert_eq!(
            format_keystroke_as_hotkey(&ks("k", true, true, false, false)),
            HotkeyCaptureResult::Bound("Ctrl+Alt+K".into())
        );
        assert_eq!(
            format_keystroke_as_hotkey(&ks("f2", false, false, true, true)),
            HotkeyCaptureResult::Bound("Shift+Win+F2".into())
        );
        assert_eq!(
            format_keystroke_as_hotkey(&ks("`", true, false, false, false)),
            HotkeyCaptureResult::Bound("Ctrl+`".into())
        );
    }

    #[test]
    fn handles_cancel_missing_modifier_and_modifier_only_keys() {
        assert_eq!(
            format_keystroke_as_hotkey(&ks("escape", false, false, false, false)),
            HotkeyCaptureResult::Cancelled
        );
        assert_eq!(
            format_keystroke_as_hotkey(&ks("a", false, false, false, false)),
            HotkeyCaptureResult::NeedsModifier
        );
        assert_eq!(
            format_keystroke_as_hotkey(&ks("control", true, false, false, false)),
            HotkeyCaptureResult::IgnoredModifierOnly
        );
    }
}

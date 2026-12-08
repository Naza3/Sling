use windows::Win32::Globalization::GetUserDefaultLocaleName;

/// Queries the current Windows user's BCP-47 locale tag (e.g. `"zh-CN"`, `"en-US"`).
/// Falls back to `"en-US"` if the Win32 call returns an empty buffer.
pub fn detect_system_locale() -> String {
    // LOCALE_NAME_MAX_LENGTH is 85 UTF-16 code units including the trailing NUL.
    let mut buf = [0u16; 85];
    // SAFETY: `buf` is a valid writable UTF-16 slice passed to `GetUserDefaultLocaleName`.
    let written = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if written <= 1 {
        return "en-US".to_string();
    }
    let len = (written as usize).saturating_sub(1).min(buf.len());
    let tag = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if tag.is_empty() {
        "en-US".to_string()
    } else {
        tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_non_empty_windows_locale_tag() {
        let locale = detect_system_locale();
        assert!(!locale.is_empty(), "locale tag must not be empty");
        assert!(
            locale
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "unexpected locale tag format: {locale}"
        );
    }
}

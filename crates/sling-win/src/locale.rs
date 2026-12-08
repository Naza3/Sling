use windows::Win32::Globalization::{
    GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
};
use windows::core::PWSTR;

/// Queries the current Windows user's preferred UI display language BCP-47 tag (e.g. `"zh-CN"`,
/// `"en-US"`), falling back to the user regional locale (`GetUserDefaultLocaleName`) and finally
/// `"en-US"`.
pub fn detect_system_locale() -> String {
    if let Some(ui_lang) = detect_preferred_ui_language() {
        return ui_lang;
    }
    detect_regional_locale().unwrap_or_else(|| "en-US".to_string())
}

fn detect_preferred_ui_language() -> Option<String> {
    let mut num_langs: u32 = 0;
    let mut buf_len: u32 = 0;
    // SAFETY: Passing `None` queries the required UTF-16 buffer length into `buf_len`.
    let query_ok = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut num_langs, None, &mut buf_len).is_ok()
    };
    if !query_ok || buf_len <= 1 || buf_len > 4096 {
        return None;
    }

    let mut buf = vec![0u16; buf_len as usize];
    // SAFETY: `buf` is allocated with the exact `buf_len` UTF-16 capacity queried above.
    let read_ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut num_langs,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut buf_len,
        )
        .is_ok()
    };
    if !read_ok || num_langs == 0 {
        return None;
    }

    let first_end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let tag = String::from_utf16_lossy(&buf[..first_end])
        .trim()
        .to_string();
    (!tag.is_empty()).then_some(tag)
}

fn detect_regional_locale() -> Option<String> {
    // LOCALE_NAME_MAX_LENGTH is 85 UTF-16 code units including the trailing NUL.
    let mut buf = [0u16; 85];
    // SAFETY: `buf` is a valid writable UTF-16 slice passed to `GetUserDefaultLocaleName`.
    let written = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if written <= 1 {
        return None;
    }
    let len = (written as usize).saturating_sub(1).min(buf.len());
    let tag = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    (!tag.is_empty()).then_some(tag)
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

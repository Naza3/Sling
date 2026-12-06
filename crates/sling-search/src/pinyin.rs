use pinyin::ToPinyinMulti;

const MAX_POLYPHONE_VARIANTS: usize = 8;

/// Precomputed Chinese Pinyin forms for a string, including polyphone (多音字) variants.
///
/// Example: `"网易云音乐"` produces both `"wangyiyunyinle"` / `"wyyyl"` and
/// `"wangyiyunyinyue"` / `"wyyyy"`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinyinForms {
    pub full_variants: Vec<String>,
    pub initial_variants: Vec<String>,
    pub has_hanzi: bool,
}

pub fn compute_pinyin(input: &str) -> PinyinForms {
    let mut fulls = vec![String::with_capacity(input.len() * 2)];
    let mut inits = vec![String::with_capacity(input.len())];
    let mut has_hanzi = false;

    for ch in input.chars() {
        if let Some(multi) = ch.to_pinyin_multi() {
            has_hanzi = true;
            let mut readings: Vec<&'static str> = Vec::new();
            for py in multi {
                let plain = py.plain();
                if !readings.contains(&plain) {
                    readings.push(plain);
                }
            }
            if readings.is_empty() {
                continue;
            }
            fulls = expand_variants(fulls, &readings);

            let mut letters: Vec<&'static str> = Vec::new();
            for r in &readings {
                if let Some(first) = r.get(..1)
                    && !letters.contains(&first)
                {
                    letters.push(first);
                }
            }
            inits = expand_variants(inits, &letters);
        } else if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            for s in &mut fulls {
                s.push(lower);
            }
            for s in &mut inits {
                s.push(lower);
            }
        } else if ch.is_whitespace() {
            for s in &mut fulls {
                s.push(' ');
            }
        }
    }

    if !has_hanzi {
        return PinyinForms::default();
    }

    PinyinForms {
        full_variants: fulls,
        initial_variants: inits,
        has_hanzi: true,
    }
}

fn expand_variants(existing: Vec<String>, additions: &[&str]) -> Vec<String> {
    if additions.len() == 1 {
        let add = additions[0];
        let mut out = existing;
        for s in &mut out {
            s.push_str(add);
        }
        return out;
    }

    let mut next =
        Vec::with_capacity((existing.len() * additions.len()).min(MAX_POLYPHONE_VARIANTS));
    'outer: for base in &existing {
        for &add in additions {
            let mut combined = String::with_capacity(base.len() + add.len());
            combined.push_str(base);
            combined.push_str(add);
            next.push(combined);
            if next.len() >= MAX_POLYPHONE_VARIANTS {
                break 'outer;
            }
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_polyphone_full_and_initial_pinyin() {
        let forms = compute_pinyin("网易云音乐");
        assert!(forms.has_hanzi);
        assert!(
            forms.full_variants.iter().any(|v| v == "wangyiyunyinyue"),
            "variants: {:?}",
            forms.full_variants
        );
        assert!(
            forms.initial_variants.iter().any(|v| v == "wyyyy"),
            "initials: {:?}",
            forms.initial_variants
        );
    }

    #[test]
    fn preserves_ascii_in_mixed_chinese_english_names() {
        let forms = compute_pinyin("微信 WeChat");
        assert!(forms.has_hanzi);
        assert!(forms.full_variants.iter().any(|v| v == "weixin wechat"));
        assert!(forms.initial_variants.iter().any(|v| v == "wxwechat"));
    }

    #[test]
    fn marks_pure_ascii_without_hanzi() {
        let forms = compute_pinyin("Visual Studio Code");
        assert!(!forms.has_hanzi);
        assert!(forms.full_variants.is_empty());
    }
}

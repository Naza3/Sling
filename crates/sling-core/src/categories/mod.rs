mod defaults;

use serde::{Deserialize, Serialize};

use self::defaults::LEGACY_SYNONYMS;
pub use self::defaults::default_categories;
use crate::UiLanguage;

/// Reserved category identifier for apps that are not yet categorized or have low-confidence AI guesses.
pub const UNCATEGORIZED_ID: &str = "uncategorized";

/// User-customizable application category group used by both the Category Grid (`Ctrl+G`)
/// and AI auto-classification prompts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryDef {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    /// Optional short scope description injected into AI prompts to guide classification.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

impl CategoryDef {
    pub fn builtin(id: &str, name_zh: &str, name_en: &str, hint: &str) -> Self {
        Self {
            id: id.to_string(),
            name_zh: name_zh.to_string(),
            name_en: name_en.to_string(),
            hint: hint.to_string(),
        }
    }

    /// Creates a new user-defined category with a unique stable `id`, rejecting empty, reserved,
    /// boilerplate, or duplicate (post-truncation) names.
    pub fn new_custom(name: &str, hint: &str, existing: &[Self]) -> Option<Self> {
        let name_str: String = name.trim().chars().take(24).collect();
        let trimmed = name_str.trim();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.is_empty() || is_boilerplate_category_name(trimmed) {
            return None;
        }
        // Reject duplicate display names after truncation (case-insensitive).
        if existing.iter().any(|c| {
            c.id.eq_ignore_ascii_case(trimmed)
                || c.name_zh.eq_ignore_ascii_case(trimmed)
                || c.name_en.eq_ignore_ascii_case(trimmed)
        }) {
            return None;
        }

        let slug: String = lower
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c
                } else if c.is_whitespace() || matches!(c, '-' | '_') {
                    '-'
                } else {
                    '\0'
                }
            })
            .filter(|&c| c != '\0')
            .collect();
        let slug = slug.trim_matches('-');
        let base_id = if slug.len() >= 2 && slug != UNCATEGORIZED_ID {
            format!("custom-{slug}")
        } else {
            // Deterministic FNV-1a 32-bit hash for non-ASCII custom category names.
            let mut hash: u32 = 0x811c_9dc5;
            for b in trimmed.as_bytes() {
                hash ^= u32::from(*b);
                hash = hash.wrapping_mul(0x0100_0193);
            }
            format!("custom-{hash:08x}")
        };

        let mut id = base_id.clone();
        let mut suffix = 2u32;
        while existing.iter().any(|c| c.id.eq_ignore_ascii_case(&id)) {
            id = format!("{base_id}-{suffix}");
            suffix += 1;
        }

        let hint_str = hint
            .trim()
            .chars()
            .take(80)
            .collect::<String>()
            .trim()
            .to_string();
        Some(Self {
            id,
            name_zh: trimmed.to_string(),
            name_en: trimmed.to_string(),
            hint: hint_str,
        })
    }

    /// Validates an in-place edit (`new_name`, `new_hint`) for category `target_id` while
    /// preserving its stable `id` (rejects empty, boilerplate, or duplicate names against any
    /// other active category after 24-char truncation).
    pub fn validate_update(
        target_id: &str,
        new_name: &str,
        new_hint: &str,
        existing: &[Self],
    ) -> Option<(String, String)> {
        let name_str: String = new_name.trim().chars().take(24).collect();
        let trimmed = name_str.trim();
        if trimmed.is_empty() || is_boilerplate_category_name(trimmed) {
            return None;
        }
        let conflict = existing
            .iter()
            .filter(|c| !c.id.eq_ignore_ascii_case(target_id))
            .any(|c| {
                c.id.eq_ignore_ascii_case(trimmed)
                    || c.name_zh.eq_ignore_ascii_case(trimmed)
                    || c.name_en.eq_ignore_ascii_case(trimmed)
            });
        if conflict {
            return None;
        }
        let hint_str = new_hint
            .trim()
            .chars()
            .take(80)
            .collect::<String>()
            .trim()
            .to_string();
        Some((trimmed.to_string(), hint_str))
    }

    pub fn display_name(&self, lang: UiLanguage) -> &str {
        let (primary, fallback) = match lang {
            UiLanguage::ZhCn => (self.name_zh.as_str(), self.name_en.as_str()),
            UiLanguage::EnUs => (self.name_en.as_str(), self.name_zh.as_str()),
        };
        if !primary.trim().is_empty() {
            primary
        } else if !fallback.trim().is_empty() {
            fallback
        } else {
            self.id.as_str()
        }
    }
}

pub fn uncategorized_label(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::ZhCn => "未分类",
        UiLanguage::EnUs => "Uncategorized",
    }
}

/// Returns `true` if `raw` is a reserved, source-kind, or boilerplate label that should never
/// be persisted as a user-created or manual category override.
pub fn is_boilerplate_category_name(raw: &str) -> bool {
    is_boilerplate_category(&raw.trim().to_ascii_lowercase())
}

/// Returns all legacy catalog / AI synonym labels that map onto a built-in category `slug`
/// so deleting a built-in category clears legacy SQLite references too.
pub fn legacy_synonyms_for_slug(slug: &str) -> &'static [&'static str] {
    LEGACY_SYNONYMS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(slug))
        .map(|(_, labels)| *labels)
        .unwrap_or(&[])
}

fn is_boilerplate_category(lower: &str) -> bool {
    matches!(
        lower,
        "" | "installed"
            | "portable"
            | "scoop"
            | "uwp"
            | "command"
            | "uncategorized"
            | "other"
            | "unknown"
            | "未分类"
            | "待整理"
            | "其他"
            | "其他工具"
            | "其它"
            | "其它工具"
            | "已安装"
            | "便携包"
            | "商店应用"
    )
}

/// Maps legacy 23 offline-catalog labels and common AI synonyms onto canonical default slugs.
fn legacy_category_slug(raw: &str, lower: &str) -> Option<&'static str> {
    LEGACY_SYNONYMS.iter().find_map(|&(slug, labels)| {
        labels
            .iter()
            .any(|&label| label == raw || label == lower)
            .then_some(slug)
    })
}

/// Resolves a raw category string (slug, localized name, or legacy synonym) against the user's
/// active category list. Returns `None` if it is boilerplate, unknown, or refers to a deleted group.
pub fn normalize_category_id(raw: &str, active: &[CategoryDef]) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if is_boilerplate_category(&lower) {
        return None;
    }

    // 1. Exact match against user's active category IDs or localized names.
    if let Some(found) = active.iter().find(|c| {
        c.id.eq_ignore_ascii_case(trimmed)
            || c.name_zh.eq_ignore_ascii_case(trimmed)
            || c.name_en.eq_ignore_ascii_case(trimmed)
    }) {
        return Some(found.id.clone());
    }

    // 2. Legacy synonym match, honored ONLY if that target slug is still present in `active`.
    if let Some(slug) = legacy_category_slug(trimmed, &lower)
        && let Some(found) = active.iter().find(|c| c.id.eq_ignore_ascii_case(slug))
    {
        return Some(found.id.clone());
    }

    None
}

/// Resolves `(category_id, localized_display_label)` for UI presentation.
///
/// If `allow_unlisted_custom` is `true` (e.g. a manual `user_overrides.category` typed prior to
/// category-group management), preserves that label verbatim instead of collapsing to Uncategorized.
pub fn resolve_category(
    raw: Option<&str>,
    active: &[CategoryDef],
    lang: UiLanguage,
    allow_unlisted_custom: bool,
) -> (String, String) {
    if let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(id) = normalize_category_id(text, active)
            && let Some(def) = active.iter().find(|c| c.id == id)
        {
            return (def.id.clone(), def.display_name(lang).to_string());
        }
        if allow_unlisted_custom && !is_boilerplate_category(&text.to_ascii_lowercase()) {
            return (text.to_string(), text.to_string());
        }
    }
    (
        UNCATEGORIZED_ID.to_string(),
        uncategorized_label(lang).to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_categories_have_12_unique_orthogonal_entries() {
        let cats = default_categories();
        assert_eq!(cats.len(), 12);
        let mut ids: Vec<&str> = cats.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 12);
    }

    #[test]
    fn normalize_maps_legacy_and_respects_deleted_categories() {
        let mut cats = default_categories();
        assert_eq!(
            normalize_category_id("磁盘清理", &cats).as_deref(),
            Some("system")
        );
        assert_eq!(
            normalize_category_id("影音播放", &cats).as_deref(),
            Some("media")
        );
        assert_eq!(normalize_category_id("Installed", &cats), None);
        assert_eq!(normalize_category_id("其他工具", &cats), None);

        // Once the user deletes `games`, legacy "游戏娱乐" must NOT resurrect it.
        cats.retain(|c| c.id != "games");
        assert_eq!(normalize_category_id("游戏娱乐", &cats), None);
    }

    #[test]
    fn custom_category_creation_generates_unique_id_and_matches_by_name() {
        let mut cats = default_categories();
        let ai_tools = CategoryDef::new_custom("AI 工具", "LLM clients and gateways", &cats)
            .expect("custom category created");
        assert!(ai_tools.id.starts_with("custom-"));
        cats.push(ai_tools.clone());

        assert!(CategoryDef::new_custom("AI 工具", "", &cats).is_none());
        assert!(CategoryDef::new_custom("未分类", "", &cats).is_none());
        assert_eq!(
            normalize_category_id("AI 工具", &cats).as_deref(),
            Some(ai_tools.id.as_str())
        );
    }

    #[test]
    fn custom_category_truncates_before_dedup_and_rejects_boilerplate() {
        let mut cats = default_categories();
        for bad in ["Other", "Installed", "Portable", "其他", "未分类", "待整理"] {
            assert!(
                CategoryDef::new_custom(bad, "", &cats).is_none(),
                "boilerplate name `{bad}` must be rejected"
            );
        }
        let first = CategoryDef::new_custom("123456789012345678901234-Alpha", "first", &cats)
            .expect("first 24-char prefix category");
        assert_eq!(first.name_en, "123456789012345678901234");
        cats.push(first);
        assert!(
            CategoryDef::new_custom("123456789012345678901234-Beta", "second", &cats).is_none(),
            "two >24-char names sharing truncated display name must deduplicate"
        );
    }

    #[test]
    fn category_validate_update_preserves_id_and_blocks_conflicts() {
        let cats = default_categories();
        // Updating hint while keeping same display name is allowed.
        let (name, hint) =
            CategoryDef::validate_update("dev", "开发编程", "Rust / IDE / Terminal", &cats)
                .expect("self-name edit allowed");
        assert_eq!(name, "开发编程");
        assert_eq!(hint, "Rust / IDE / Terminal");

        // Renaming to another existing category or boilerplate is rejected.
        assert!(CategoryDef::validate_update("dev", "影音媒体", "", &cats).is_none());
        assert!(CategoryDef::validate_update("dev", "未分类", "", &cats).is_none());
        assert!(CategoryDef::validate_update("dev", "   ", "", &cats).is_none());
    }
}

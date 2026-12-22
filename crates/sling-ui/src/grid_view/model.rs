use std::collections::{BTreeMap, HashMap};

use sling_core::{CategoryDef, SourceKind, UNCATEGORIZED_ID, UiLanguage};

use crate::{i18n::strings, launcher::GridCategoryFilter, model::UiItem};

/// Visual grid section: `(category_title, Vec<(item_idx, visual_selection_idx)>)`.
pub type GridSection = (String, Vec<(usize, usize)>);

/// Left-sidebar navigation item inside the Category Grid (`Ctrl+G`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridSidebarEntry {
    pub filter: GridCategoryFilter,
    pub label: String,
    pub count: usize,
    pub accent_dot: bool,
}

pub(super) fn is_needs_review(item: &UiItem) -> bool {
    item.source != SourceKind::Command
        && !item.has_manual_category
        && (item.category_id.as_ref() == UNCATEGORIZED_ID || item.ai_low_confidence)
}

/// Computes sidebar counts, visible grid sections, flat visual selection order, and total
/// needs-review count so keyboard navigation matches rendered cards 1:1.
pub fn build_grid_model(
    items: &[UiItem],
    matched_indices: &[(usize, Vec<usize>)],
    categories: &[CategoryDef],
    active_filter: &GridCategoryFilter,
    has_query: bool,
    lang: UiLanguage,
) -> (Vec<GridSidebarEntry>, Vec<GridSection>, Vec<usize>, usize) {
    let t = strings(lang);
    let mut pinned_count = 0usize;
    let mut review_count = 0usize;
    let mut cat_counts: HashMap<String, usize> = HashMap::new();
    let mut extra_cats: BTreeMap<String, String> = BTreeMap::new();

    for &(idx, _) in matched_indices {
        let item = &items[idx];
        if item.pinned {
            pinned_count += 1;
        }
        if is_needs_review(item) {
            review_count += 1;
        }
        let cid = item.category_id.to_string();
        *cat_counts.entry(cid.clone()).or_insert(0) += 1;
        if cid != UNCATEGORIZED_ID
            && !categories.iter().any(|c| c.id == cid)
            && item.source != SourceKind::Command
        {
            extra_cats
                .entry(cid)
                .or_insert_with(|| item.category.to_string());
        }
    }

    let mut sidebar = Vec::with_capacity(categories.len() + 4);
    if pinned_count > 0 || *active_filter == GridCategoryFilter::Pinned {
        sidebar.push(GridSidebarEntry {
            filter: GridCategoryFilter::Pinned,
            label: t.grid_nav_pinned.to_string(),
            count: pinned_count,
            accent_dot: false,
        });
    }
    sidebar.push(GridSidebarEntry {
        filter: GridCategoryFilter::All,
        label: t.grid_nav_all.to_string(),
        count: matched_indices.len(),
        accent_dot: false,
    });
    for cat in categories {
        let count = cat_counts.get(&cat.id).copied().unwrap_or(0);
        let is_active =
            matches!(active_filter, GridCategoryFilter::Category(cid) if cid == &cat.id);
        if has_query && count == 0 && !is_active {
            continue;
        }
        sidebar.push(GridSidebarEntry {
            filter: GridCategoryFilter::Category(cat.id.clone()),
            label: cat.display_name(lang).to_string(),
            count,
            accent_dot: false,
        });
    }
    for (cid, label) in &extra_cats {
        let count = cat_counts.get(cid).copied().unwrap_or(0);
        let is_active = matches!(active_filter, GridCategoryFilter::Category(cur) if cur == cid);
        if count > 0 || is_active {
            sidebar.push(GridSidebarEntry {
                filter: GridCategoryFilter::Category(cid.clone()),
                label: label.clone(),
                count,
                accent_dot: false,
            });
        }
    }
    if let GridCategoryFilter::Category(active_cid) = active_filter
        && !sidebar
            .iter()
            .any(|e| matches!(&e.filter, GridCategoryFilter::Category(c) if c == active_cid))
    {
        sidebar.push(GridSidebarEntry {
            filter: GridCategoryFilter::Category(active_cid.clone()),
            label: active_cid.clone(),
            count: 0,
            accent_dot: false,
        });
    }
    if review_count > 0 || *active_filter == GridCategoryFilter::NeedsReview {
        sidebar.push(GridSidebarEntry {
            filter: GridCategoryFilter::NeedsReview,
            label: t.grid_nav_review.to_string(),
            count: review_count,
            accent_dot: review_count > 0,
        });
    }

    let mut sections: Vec<GridSection> = Vec::new();
    let mut flat_order: Vec<usize> = Vec::new();

    match active_filter {
        GridCategoryFilter::All => {
            let mut order_map: HashMap<&str, usize> = HashMap::new();
            for (pos, cat) in categories.iter().enumerate() {
                order_map.insert(cat.id.as_str(), pos + 1);
            }
            let mut grouped: BTreeMap<(usize, String), Vec<usize>> = BTreeMap::new();
            for &(idx, _) in matched_indices {
                let item = &items[idx];
                let key = if item.pinned {
                    (0usize, t.group_pinned.to_string())
                } else if item.category_id.as_ref() == UNCATEGORIZED_ID {
                    (usize::MAX, t.grid_nav_review.to_string())
                } else {
                    let rank = order_map
                        .get(item.category_id.as_ref())
                        .copied()
                        .unwrap_or(categories.len() + 10);
                    (rank, item.category.to_string())
                };
                grouped.entry(key).or_default().push(idx);
            }
            for ((_, title), idxs) in grouped {
                let mut cards = Vec::with_capacity(idxs.len());
                for item_idx in idxs {
                    let sel_ix = flat_order.len();
                    flat_order.push(item_idx);
                    cards.push((item_idx, sel_ix));
                }
                sections.push((title, cards));
            }
        }
        GridCategoryFilter::Pinned => {
            let cards = collect_filtered(matched_indices, &mut flat_order, |idx| items[idx].pinned);
            if !cards.is_empty() {
                sections.push((t.group_pinned.to_string(), cards));
            }
        }
        GridCategoryFilter::NeedsReview => {
            let cards = collect_filtered(matched_indices, &mut flat_order, |idx| {
                is_needs_review(&items[idx])
            });
            if !cards.is_empty() {
                sections.push((t.grid_nav_review.to_string(), cards));
            }
        }
        GridCategoryFilter::Category(cid) => {
            let title = categories
                .iter()
                .find(|c| c.id == *cid)
                .map(|c| c.display_name(lang).to_string())
                .or_else(|| extra_cats.get(cid).cloned())
                .unwrap_or_else(|| cid.clone());
            let cards = collect_filtered(matched_indices, &mut flat_order, |idx| {
                items[idx].category_id.as_ref() == cid.as_str()
            });
            if !cards.is_empty() {
                sections.push((title, cards));
            }
        }
    }

    (sidebar, sections, flat_order, review_count)
}

fn collect_filtered(
    matched_indices: &[(usize, Vec<usize>)],
    flat_order: &mut Vec<usize>,
    pred: impl Fn(usize) -> bool,
) -> Vec<(usize, usize)> {
    let mut cards = Vec::new();
    for &(idx, _) in matched_indices {
        if pred(idx) {
            let sel_ix = flat_order.len();
            flat_order.push(idx);
            cards.push((idx, sel_ix));
        }
    }
    cards
}

use std::sync::Arc;

use gpui_kit::{Context, SharedString, Window};
use sling_core::{AppId, UiLanguage, normalize_category_id};

use super::{SlingLauncher, query::project_items};

/// Active left-sidebar selection inside the Category Grid (`Ctrl+G`) / Launchpad ribbon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GridCategoryFilter {
    #[default]
    All,
    Pinned,
    /// Uncategorized apps plus AI `low`-confidence apps awaiting quick confirmation.
    NeedsReview,
    /// Specific category ID from `config.categories` (or unlisted custom category).
    Category(String),
}

impl SlingLauncher {
    pub fn set_grid_category_filter(&mut self, filter: GridCategoryFilter, cx: &mut Context<Self>) {
        if self.grid_category_filter != filter {
            self.grid_category_filter = filter;
            self.selected_idx = 0;
            self.grid_scroll_handle.scroll_to_item(0);
            self.reset_inspector_scroll();
            cx.notify();
        }
    }

    pub(crate) fn add_category_values(
        &mut self,
        name: String,
        hint: String,
        cx: &mut Context<Self>,
    ) {
        if name.trim().is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.add_category(&name, &hint) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok((def, cfg)) => {
                    let label = def.display_name(view.lang).to_string();
                    view.reproject_items_with_categories(&cfg.categories, cx);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已添加分类组「{label}」"),
                        UiLanguage::EnUs => format!("Added category group \"{label}\""),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(_) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => "分类名无效或已存在",
                        UiLanguage::EnUs => "Category name is invalid or already exists",
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn update_category_values(
        &mut self,
        category_id: String,
        new_name: String,
        new_hint: String,
        cx: &mut Context<Self>,
    ) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.update_category(&category_id, &new_name, &new_hint) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok((def, cfg)) => {
                    let label = def.display_name(view.lang).to_string();
                    view.reproject_items_with_categories(&cfg.categories, cx);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已更新分类「{label}」"),
                        UiLanguage::EnUs => format!("Updated category \"{label}\""),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(_) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => "分类名无效或与其他分类重复",
                        UiLanguage::EnUs => "Category name is invalid or duplicates another group",
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn reorder_category_by_index(
        &mut self,
        from_idx: usize,
        to_idx: usize,
        cx: &mut Context<Self>,
    ) {
        if from_idx == to_idx {
            return;
        }
        let mut changed = false;
        let updated_cfg = self.engine.update_config_in_memory(|cfg| {
            let len = cfg.categories.len();
            if from_idx < len && to_idx < len {
                let item = cfg.categories.remove(from_idx);
                cfg.categories.insert(to_idx, item);
                changed = true;
            }
        });
        if !changed {
            return;
        }
        self.reproject_items_with_categories(&updated_cfg.categories, cx);
        let msg = match self.lang {
            UiLanguage::ZhCn => "已调整分类顺序",
            UiLanguage::EnUs => "Updated category order",
        };
        self.status_toast = Some((msg.into(), true));
        self.config_dirty = false;
        let engine = Arc::clone(&self.engine);
        cx.background_executor()
            .spawn(async move {
                let _ = engine.flush_config();
            })
            .detach();
        cx.notify();
    }

    pub fn delete_category_by_id(&mut self, category_id: &str, cx: &mut Context<Self>) {
        let id = category_id.to_string();
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.delete_category(&id) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok((cfg, snap)) => {
                    if let GridCategoryFilter::Category(cur) = &view.grid_category_filter
                        && !cfg.categories.iter().any(|c| c.id == *cur)
                    {
                        view.grid_category_filter = GridCategoryFilter::All;
                    }
                    view.apply_snapshot(snap, cx);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => "已删除分类组（受影响应用已归入待整理）",
                        UiLanguage::EnUs => {
                            "Deleted category group (affected apps moved to review)"
                        }
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("删除分类组失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to delete category group: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn reset_default_categories(&mut self, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.reset_default_categories() })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok((_, snap)) => {
                    view.grid_category_filter = GridCategoryFilter::All;
                    view.apply_snapshot(snap, cx);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => "已恢复默认 12 个软件分类组",
                        UiLanguage::EnUs => "Restored 12 default category groups",
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("恢复默认分类组失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to reset default categories: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 1-click category assignment (from right-click popover, `Ctrl+E` reset, or Inspector).
    /// Passing `None` clears the manual override so the app falls back to AI / offline catalog.
    pub fn quick_set_app_category(
        &mut self,
        app_id: AppId,
        app_name: SharedString,
        category_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_actions = false;
        self.actions_anchor = None;
        let engine = Arc::clone(&self.engine);
        let target_label = category_id.as_deref().map(|cid| {
            let cfg = self.engine.config();
            cfg.categories
                .iter()
                .find(|c| c.id.eq_ignore_ascii_case(cid))
                .map(|c| c.display_name(self.lang).to_string())
                .unwrap_or_else(|| cid.to_string())
        });
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.set_app_category(&app_id, category_id.as_deref()) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(snap) => {
                    let msg = match (view.lang, target_label) {
                        (UiLanguage::ZhCn, Some(lbl)) => format!("已将 {app_name} 归类至「{lbl}」"),
                        (UiLanguage::EnUs, Some(lbl)) => format!("Moved {app_name} to \"{lbl}\""),
                        (UiLanguage::ZhCn, None) => format!("已恢复 {app_name} 的 AI/默认分类"),
                        (UiLanguage::EnUs, None) => {
                            format!("Reset {app_name} to AI/default category")
                        }
                    };
                    view.status_toast = Some((msg.into(), true));
                    view.apply_snapshot(snap, cx);
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("修改分类失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to update category: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
        self.reconcile_focus(window, cx);
        cx.notify();
    }

    pub(super) fn reproject_items_with_categories(
        &mut self,
        categories: &[sling_core::CategoryDef],
        cx: &mut Context<Self>,
    ) {
        let (items, id_to_idx) = project_items(&self.snapshot, &self.engine, categories, self.lang);
        self.items = items;
        self.id_to_idx = id_to_idx;
        cx.notify();
    }

    /// Resolves a raw user-typed category string in `Ctrl+E`: returns existing canonical ID if
    /// matched, or auto-creates a new custom category group in `config.toml` so `Ctrl+G` and AI
    /// immediately include it.
    pub(super) fn resolve_or_create_category_sync(
        engine: &sling_engine::SlingEngine,
        raw: &str,
    ) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || sling_core::is_boilerplate_category_name(trimmed) {
            return None;
        }
        let cfg = engine.config();
        if let Some(existing_id) = normalize_category_id(trimmed, &cfg.categories) {
            return Some(existing_id);
        }
        match engine.add_category(trimmed, "") {
            Ok((def, _)) => Some(def.id),
            Err(_) => {
                let latest = engine.config();
                normalize_category_id(trimmed, &latest.categories)
            }
        }
    }
}

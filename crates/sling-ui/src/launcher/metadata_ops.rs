use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{Context, ExternalPaths, Window};
use sling_core::{AppId, UiLanguage};

use super::SlingLauncher;
use crate::i18n::format_root_summary;

impl SlingLauncher {
    pub fn unhide_app_by_id(&mut self, app_id: AppId, name: String, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { engine.set_hidden(&app_id, false) })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |view, cx| {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已从黑名单恢复 {name}"),
                        UiLanguage::EnUs => format!("Restored from hidden list: {name}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    view.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();
    }

    /// Handles external folders or `.exe` files dropped onto the Sling window (off the UI thread).
    pub(crate) fn handle_external_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_external_drop_with_focus(paths, true, window, cx);
    }

    /// Handles external folders or `.exe` files dropped onto Sling (either the main Launcher or an
    /// auxiliary Settings/Welcome Studio window). Only focuses the main Launcher when
    /// `focus_main_launcher` is `true`, so drops onto auxiliary windows never steal focus away.
    pub(crate) fn handle_external_drop_with_focus(
        &mut self,
        paths: &ExternalPaths,
        focus_main_launcher: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dropped: Vec<PathBuf> = paths.paths().to_vec();
        if dropped.is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let mut added = 0usize;
                    let mut last_cfg = None;
                    for raw in dropped {
                        let dir = if raw.is_dir() {
                            raw
                        } else if raw.is_file()
                            && raw
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                            && let Some(parent) = raw.parent()
                        {
                            parent.to_path_buf()
                        } else {
                            continue;
                        };
                        let label = dir
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Portable")
                            .to_string();
                        let serial = (resolve_serial)(&dir);
                        if let Ok(cfg) = engine.add_portable_root(label, dir.clone(), serial) {
                            (on_watch_dir)(&dir);
                            last_cfg = Some(cfg);
                            added += 1;
                        }
                    }
                    if added > 0 {
                        (on_rescan)();
                    }
                    (added, last_cfg)
                })
                .await;

            if outcome.0 > 0 {
                let _ = this.update_in(cx, |view, window, cx| {
                    if let Some(cfg) = outcome.1 {
                        view.has_portable_roots = !cfg.portable_roots.is_empty();
                        view.portable_root_label = format_root_summary(&cfg, view.lang);
                    }
                    let msg = match view.lang {
                        UiLanguage::ZhCn => {
                            format!("已拖入收录 {} 个便携目录，正在后台扫描...", outcome.0)
                        }
                        UiLanguage::EnUs => {
                            format!("Added {} dropped folder(s); scanning...", outcome.0)
                        }
                    };
                    view.status_toast = Some((msg.into(), true));
                    if focus_main_launcher {
                        view.reconcile_focus(window, cx);
                        view.schedule_focus_window(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_metadata_category_draft(
        &mut self,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = &mut self.metadata_editor {
            let text = label.to_string();
            editor
                .category_input
                .update(cx, |i, cx| i.set_value(text, window, cx));
            // Explicit click on a quick-pick pill confirms user intent to set/lock this category.
            editor.initial_category_text.clear();
            let cfg = self.engine.config();
            if let Some(id) = sling_core::normalize_category_id(label, &cfg.categories) {
                editor.current_category_id = id.into();
            }
            cx.notify();
        }
    }

    pub fn reset_metadata_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.metadata_editor {
            editor
                .category_input
                .update(cx, |i, cx| i.set_value("", window, cx));
            editor.has_manual_category = false;
            editor.initial_category_text.clear();
            editor.current_category_id = sling_core::UNCATEGORIZED_ID.into();
            cx.notify();
        }
    }

    pub fn close_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.metadata_editor = None;
        self.sync_window_size(window, cx);
        self.reconcile_focus(window, cx);
        cx.notify();
    }

    pub fn save_metadata_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.metadata_editor.take() else {
            return;
        };
        let aliases_raw = editor.aliases_input.read(cx).value().to_string();
        let category_raw = editor.category_input.read(cx).value().to_string();
        let aliases: Vec<String> = aliases_raw
            .split([',', '，'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let engine = Arc::clone(&self.engine);
        let app_id = editor.app_id;
        let app_name = editor.app_name;
        let keep_auto_category = !editor.has_manual_category
            && !editor.initial_category_text.is_empty()
            && category_raw.trim() == editor.initial_category_text.trim();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let resolved_cat = if keep_auto_category {
                        None
                    } else {
                        SlingLauncher::resolve_or_create_category_sync(&engine, &category_raw)
                    };
                    engine.update_alias_and_category(&app_id, &aliases, resolved_cat.as_deref())
                })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(snap) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已保存 {app_name} 的别名与分类"),
                        UiLanguage::EnUs => format!("Saved aliases & category for {app_name}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    view.apply_snapshot(snap, cx);
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("保存元数据失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to save metadata: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();

        self.sync_window_size(window, cx);
        self.reconcile_focus(window, cx);
        cx.notify();
    }
}

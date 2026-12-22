use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Focusable as _, SharedString, Window,
    component::{Theme, ThemeMode, input::InputState},
};
use sling_core::{LaunchSpec, ResidencyMode, SourceKind, ThemePreference, UiLanguage};
use sling_engine::{CMD_GRID_ID, CMD_RESCAN_ID, CMD_SETTINGS_ID, eval_quick_calc};

use super::SlingLauncher;
use crate::{
    editor_modal::MetadataEditorState,
    i18n::{format_uninstall_outcome, strings},
    model::AppActionKind,
};

impl SlingLauncher {
    pub fn set_action_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.action_idx = idx;
        cx.notify();
    }

    pub fn run_action_kind(
        &mut self,
        kind: AppActionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_file_search_active() {
            match kind {
                AppActionKind::Open => self.activate_file_search_item(self.selected_idx, cx),
                AppActionKind::OpenFolder => self.open_file_search_folder(self.selected_idx, cx),
                AppActionKind::CopyPath => self.copy_file_search_path(self.selected_idx, cx),
                _ => {}
            }
            return;
        }
        if matches!(kind, AppActionKind::CopyPath) {
            let q = self.query(cx);
            let p_len = self.active_provider_count(&q);
            if p_len > 0 && (self.is_fullscreen || self.selected_idx < p_len) {
                let idx = self.selected_idx.min(p_len - 1);
                if let Some(res) = self.engine.query_custom_providers(&q).into_iter().nth(idx) {
                    self.copy_provider_result(&res, cx);
                }
                return;
            }
        }
        let Some(item_idx) = self.selected_item_index(cx) else {
            return;
        };
        let item = self.items[item_idx].clone();
        self.show_actions = false;
        self.actions_anchor = None;

        if item.source == SourceKind::Command && kind != AppActionKind::Open {
            self.focus_search_input(window, cx);
            cx.notify();
            return;
        }

        match item.id.as_str() {
            CMD_RESCAN_ID => {
                self.is_scanning = true;
                self.status_toast = Some((strings(self.lang).toast_rescanning.into(), false));
                (self.callbacks.on_rescan)();
                self.focus_search_input(window, cx);
                cx.notify();
                return;
            }
            CMD_GRID_ID => {
                self.toggle_view_mode(window, cx);
                self.focus_search_input(window, cx);
                return;
            }
            CMD_SETTINGS_ID => {
                self.open_settings(window, cx);
                return;
            }
            _ => {}
        }

        match kind {
            AppActionKind::Open | AppActionKind::RunAsAdmin => {
                let run_as_admin = kind == AppActionKind::RunAsAdmin;
                let spec = LaunchSpec {
                    target_path: item.target_path.clone(),
                    working_dir: (!item.working_dir_path.as_os_str().is_empty())
                        .then(|| item.working_dir_path.clone()),
                    args: Vec::new(),
                    run_as_admin,
                };
                let executor = Arc::clone(&self.executor);
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let q = self.query(cx);

                cx.spawn(async move |this, cx| {
                    let outcome = cx
                        .background_executor()
                        .spawn(async move {
                            executor.launch(&spec)?;
                            engine.record_launch(&id, Some(&q))
                        })
                        .await;
                    let _ = this.update(cx, |view, cx| match outcome {
                        Ok(snap) => {
                            view.apply_snapshot(snap, cx);
                            view.dismiss_or_quit(cx);
                        }
                        Err(err) => {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("执行失败: {err}"),
                                UiLanguage::EnUs => format!("Launch failed: {err}"),
                            };
                            view.status_toast = Some((msg.into(), false));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            AppActionKind::OpenFolder => {
                let executor = Arc::clone(&self.executor);
                let target = item.target_path.clone();
                let wd = item.working_dir.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { executor.open_containing_folder(&target) })
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        if res.is_ok()
                            && (view.always_on_top || view.is_fullscreen)
                            && view.native_dialog_count == 0
                        {
                            view.topmost_suspended_for_external = true;
                            view.schedule_always_on_top_sync(false, cx);
                        }
                        view.status_toast = Some(match (view.lang, res) {
                            (UiLanguage::ZhCn, Ok(())) => {
                                (format!("已在资源管理器定位 {wd}").into(), true)
                            }
                            (UiLanguage::EnUs, Ok(())) => {
                                (format!("Revealed in Explorer: {wd}").into(), true)
                            }
                            (UiLanguage::ZhCn, Err(e)) => {
                                (format!("无法打开目录: {e}").into(), false)
                            }
                            (UiLanguage::EnUs, Err(e)) => {
                                (format!("Failed to open folder: {e}").into(), false)
                            }
                        });
                        cx.notify();
                    });
                })
                .detach();
            }
            AppActionKind::CopyPath => {
                let path = item.target_path.display().to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                let msg = match self.lang {
                    UiLanguage::ZhCn => format!("已复制路径: {path}"),
                    UiLanguage::EnUs => format!("Copied path: {path}"),
                };
                self.status_toast = Some((msg.into(), true));
            }
            AppActionKind::TogglePin => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.toggle_pin(&id) })
                        .await;
                    if let Ok((pinned, snap)) = res {
                        let _ = this.update(cx, |view, cx| {
                            let msg = match (view.lang, pinned) {
                                (UiLanguage::ZhCn, true) => format!("已置顶 {name}"),
                                (UiLanguage::ZhCn, false) => format!("已取消置顶 {name}"),
                                (UiLanguage::EnUs, true) => format!("Pinned {name}"),
                                (UiLanguage::EnUs, false) => format!("Unpinned {name}"),
                            };
                            view.status_toast = Some((msg.into(), true));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
            AppActionKind::EditMetadata => {
                let t = strings(self.lang);
                let initial_aliases = item.custom_aliases.join(", ");
                let initial_category = if item.category_id.as_ref() == sling_core::UNCATEGORIZED_ID
                {
                    SharedString::new_static("")
                } else {
                    item.category.clone()
                };
                let initial_category_text = initial_category.to_string();
                let aliases_input = cx.new(|cx| {
                    let mut st =
                        InputState::new(window, cx).placeholder(t.meta_aliases_placeholder);
                    if !initial_aliases.is_empty() {
                        st.set_value(initial_aliases, window, cx);
                    }
                    st
                });
                let category_input = cx.new(|cx| {
                    let mut st =
                        InputState::new(window, cx).placeholder(t.meta_category_placeholder);
                    if !initial_category.is_empty() {
                        st.set_value(initial_category, window, cx);
                    }
                    st
                });
                aliases_input.update(cx, |input, cx| input.focus(window, cx));
                self.metadata_editor = Some(MetadataEditorState {
                    app_id: item.id,
                    app_name: item.name,
                    has_manual_category: item.has_manual_category,
                    current_category_id: item.category_id,
                    initial_category_text,
                    aliases_input,
                    category_input,
                    body_scroll_handle: gpui_kit::ScrollHandle::new(),
                });
                self.sync_window_size(window, cx);
                cx.notify();
                return;
            }
            AppActionKind::HideFromIndex => {
                let engine = Arc::clone(&self.engine);
                let id = item.id.clone();
                let name = item.name.clone();
                self.selected_idx = self.selected_idx.saturating_sub(1);
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { engine.set_hidden(&id, true) })
                        .await;
                    if let Ok(snap) = res {
                        let _ = this.update(cx, |view, cx| {
                            let msg = match view.lang {
                                UiLanguage::ZhCn => format!("已从索引隐藏 {name}"),
                                UiLanguage::EnUs => format!("Hidden from index: {name}"),
                            };
                            view.status_toast = Some((msg.into(), true));
                            view.apply_snapshot(snap, cx);
                        });
                    }
                })
                .detach();
            }
            AppActionKind::UninstallOrTrash => {
                if self.native_dialog_count > 0 {
                    return;
                }
                let Some(indexed) = self.snapshot.entries.iter().find(|a| a.entry.id == item.id)
                else {
                    return;
                };
                let entry = indexed.entry.clone();
                let portable_roots = self.engine.config().portable_roots;
                let executor = Arc::clone(&self.executor);
                let on_rescan = Arc::clone(&self.callbacks.on_rescan);
                let on_topmost = Arc::clone(&self.callbacks.on_always_on_top_change);
                let on_focus_window = Arc::clone(&self.callbacks.on_focus_window);
                let suspend_topmost = self.always_on_top || self.is_fullscreen;
                self.native_dialog_count += 1;

                cx.spawn_in(window, async move |this, cx| {
                    // Temporarily suspend HWND_TOPMOST strictly outside `&mut App` borrow BEFORE
                    // spawning the Recycle Bin / uninstaller confirmation dialog so it never
                    // hides behind Sling or re-enters WndProc while GPUI holds a mutable borrow.
                    if suspend_topmost {
                        (on_topmost)(false);
                    }
                    let outcome = cx
                        .background_executor()
                        .spawn(async move { executor.uninstall_or_trash(&entry, &portable_roots) })
                        .await;
                    let mut should_restore_topmost = false;
                    let mut should_reclaim_focus = false;
                    let _ = this.update_in(cx, |view, window, cx| {
                        view.native_dialog_count = view.native_dialog_count.saturating_sub(1);
                        view.suppress_blur_until =
                            Some(Instant::now() + Duration::from_millis(450));
                        let mut launched_external = false;
                        match outcome {
                            Ok(res) => {
                                launched_external = !res.removed && !res.cancelled;
                                let msg = format_uninstall_outcome(&res, view.lang);
                                view.status_toast = Some((msg.into(), !res.cancelled));
                                if res.removed {
                                    (on_rescan)();
                                }
                            }
                            Err(err) => {
                                let msg = match view.lang {
                                    UiLanguage::ZhCn => format!("卸载/删除失败: {err}"),
                                    UiLanguage::EnUs => format!("Uninstall/remove failed: {err}"),
                                };
                                view.status_toast = Some((msg.into(), false));
                            }
                        }
                        if view.native_dialog_count == 0 {
                            if launched_external {
                                if view.residency_mode != ResidencyMode::OnDemand {
                                    view.prepare_for_hide(cx);
                                    let on_hide = Arc::clone(&view.callbacks.on_hide);
                                    cx.foreground_executor()
                                        .spawn(async move {
                                            (on_hide)();
                                        })
                                        .detach();
                                } else if view.always_on_top || view.is_fullscreen {
                                    // Keep HWND_TOPMOST suspended while the external uninstaller is
                                    // active; `observe_window_activation` restores it on return.
                                    view.topmost_suspended_for_external = true;
                                }
                            } else {
                                should_restore_topmost = view.always_on_top || view.is_fullscreen;
                                should_reclaim_focus = true;
                                view.reconcile_focus(window, cx);
                            }
                        }
                        cx.notify();
                    });
                    if should_restore_topmost {
                        (on_topmost)(true);
                    }
                    if should_reclaim_focus {
                        (on_focus_window)();
                    }
                })
                .detach();
            }
        }

        self.focus_search_input(window, cx);
        cx.notify();
    }

    pub(super) fn confirm_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(modal) = &self.settings_modal {
            if modal.recording_hotkey {
                return;
            }
            if modal.active_tab == crate::settings_modal::SettingsTab::Ai {
                if modal.ai_cat_name_input.focus_handle(cx).is_focused(window)
                    || modal.ai_cat_hint_input.focus_handle(cx).is_focused(window)
                {
                    self.add_category_from_settings(window, cx);
                } else {
                    self.save_ai_settings(window, cx);
                }
            } else if modal.active_tab == crate::settings_modal::SettingsTab::Extensions {
                if modal
                    .everything_prefix_input
                    .focus_handle(cx)
                    .is_focused(window)
                {
                    self.save_everything_prefix(window, cx);
                } else {
                    self.add_web_shortcut_from_settings(window, cx);
                }
            } else if modal.active_tab == crate::settings_modal::SettingsTab::General {
                self.add_root_from_settings(window, cx);
            }
            return;
        }
        if self.metadata_editor.is_some() {
            self.save_metadata_editor(window, cx);
            return;
        }
        if self.is_compact_collapsed(cx) {
            return;
        }
        if self.is_file_search_active() {
            self.activate_file_search_item(self.selected_idx, cx);
            return;
        }
        if self.show_actions {
            let acts = self.current_actions(cx);
            if let Some(act) = acts.get(self.action_idx) {
                self.run_action_kind(act.kind, window, cx);
            }
            return;
        }
        let q = self.query(cx);
        if let Some(ans) = eval_quick_calc(&q) {
            cx.write_to_clipboard(ClipboardItem::new_string(ans.clone()));
            let msg = match self.lang {
                UiLanguage::ZhCn => format!("已复制计算结果: {ans}"),
                UiLanguage::EnUs => format!("Copied result: {ans}"),
            };
            self.status_toast = Some((msg.into(), true));
            cx.notify();
            return;
        }
        if self.active_provider_count(&q) > 0 {
            let providers = self.engine.query_custom_providers(&q);
            if !providers.is_empty() && (self.is_fullscreen || self.selected_idx < providers.len())
            {
                let chosen = providers[self.selected_idx.min(providers.len() - 1)].clone();
                self.activate_provider_result(chosen, cx);
                return;
            }
        }
        self.run_action_kind(AppActionKind::Open, window, cx);
    }

    pub(crate) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark_mode = !self.dark_mode;
        let mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        // `Theme::change` resets `Theme::font_size` back to 16px; immediately restore our scale & font size.
        self.sync_rem_and_font_size(window, cx);
        self.schedule_backdrop_sync(cx);
        let pref = if self.dark_mode {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        };
        self.persist_config_change(|cfg| cfg.theme = pref, cx);
        let t = strings(self.lang);
        self.status_toast = Some((
            if self.dark_mode {
                t.toast_theme_dark
            } else {
                t.toast_theme_light
            }
            .into(),
            false,
        ));
        cx.notify();
    }
}

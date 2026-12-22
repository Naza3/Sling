use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::Context;
use sling_core::UiLanguage;

use super::SlingLauncher;
use crate::i18n::{format_root_summary, strings};

impl SlingLauncher {
    pub(crate) fn add_portable_root_values(
        &mut self,
        raw_path: String,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if raw_path.trim().is_empty() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let resolve_serial = Arc::clone(&self.callbacks.resolve_volume_serial);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);

        enum AddRootError {
            NotAbsolute(String),
            NotFound(String),
            SaveFailed(String),
        }

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let path = PathBuf::from(&raw_path);
                    if !path.is_absolute() {
                        return Err(AddRootError::NotAbsolute(raw_path));
                    }
                    if !path.is_dir() {
                        return Err(AddRootError::NotFound(raw_path));
                    }
                    let serial = (resolve_serial)(&path);
                    let cfg = engine
                        .add_portable_root(label, path.clone(), serial)
                        .map_err(|e| AddRootError::SaveFailed(e.to_string()))?;
                    (on_watch_dir)(&path);
                    (on_rescan)();
                    Ok((cfg, raw_path))
                })
                .await;
            let _ = this.update(cx, |view, cx| match outcome {
                Ok((cfg, added_path)) => {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("已添加便携根目录: {added_path}"),
                        UiLanguage::EnUs => format!("Added portable root: {added_path}"),
                    };
                    view.status_toast = Some((msg.into(), true));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match (view.lang, err) {
                        (UiLanguage::ZhCn, AddRootError::NotAbsolute(p)) => {
                            format!("请输入本地盘绝对路径（例如 D:\\Portable）: {p}")
                        }
                        (UiLanguage::EnUs, AddRootError::NotAbsolute(p)) => {
                            format!("Enter an absolute local path (e.g. D:\\Portable): {p}")
                        }
                        (UiLanguage::ZhCn, AddRootError::NotFound(p)) => {
                            format!("目录不存在: {p}")
                        }
                        (UiLanguage::EnUs, AddRootError::NotFound(p)) => {
                            format!("Folder not found: {p}")
                        }
                        (UiLanguage::ZhCn, AddRootError::SaveFailed(e)) => {
                            format!("保存配置失败: {e}")
                        }
                        (UiLanguage::EnUs, AddRootError::SaveFailed(e)) => {
                            format!("Failed to save config: {e}")
                        }
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn remove_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.remove_portable_root(&id)?;
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    view.status_toast = Some((strings(view.lang).toast_root_removed.into(), true));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_portable_root_by_id(&mut self, root_id: &str, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let on_watch_dir = Arc::clone(&self.callbacks.on_watch_dir);
        let on_rescan = Arc::clone(&self.callbacks.on_rescan);
        let id = root_id.to_string();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let cfg = engine.toggle_portable_root(&id)?;
                    if let Some(root) = cfg
                        .portable_roots
                        .iter()
                        .find(|r| r.root_id == id && r.enabled)
                    {
                        (on_watch_dir)(&root.path);
                    }
                    (on_rescan)();
                    Ok::<_, sling_core::SlingError>(cfg)
                })
                .await;
            if let Ok(cfg) = res {
                let _ = this.update(cx, |view, cx| {
                    view.has_portable_roots = !cfg.portable_roots.is_empty();
                    view.portable_root_label = format_root_summary(&cfg, view.lang);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let next = !self.autostart_enabled;
        let engine = Arc::clone(&self.engine);
        let set_autostart = Arc::clone(&self.callbacks.set_autostart_enabled);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    (set_autostart)(next)?;
                    let _ = engine.update_config(|cfg| cfg.launch_at_startup = next);
                    Ok::<bool, String>(next)
                })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(enabled) => {
                    view.autostart_enabled = enabled;
                    let t = strings(view.lang);
                    view.status_toast = Some((
                        if enabled {
                            t.toast_autostart_on
                        } else {
                            t.toast_autostart_off
                        }
                        .into(),
                        true,
                    ));
                    cx.notify();
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("设置开机自启失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to update startup setting: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

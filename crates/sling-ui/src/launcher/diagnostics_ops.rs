use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{ClipboardItem, Context, SharedString};
use sling_core::{DiagnosticSummaryInput, UiLanguage, format_diagnostic_summary};

use super::SlingLauncher;
use crate::i18n::strings;

impl SlingLauncher {
    /// Opens Sling's active data root folder (`data/` or `%LOCALAPPDATA%\Sling`) off the UI thread.
    pub fn open_data_folder(&mut self, cx: &mut Context<Self>) {
        let dir = self.engine.paths().root_dir.clone();
        self.open_storage_dir(dir, true, cx);
    }

    /// Opens Sling's rolling logs directory (`<data>/logs`) off the UI thread.
    pub fn open_logs_folder(&mut self, cx: &mut Context<Self>) {
        let dir = self.engine.paths().logs_dir.clone();
        self.open_storage_dir(dir, false, cx);
    }

    fn open_storage_dir(&mut self, dir: PathBuf, is_data: bool, cx: &mut Context<Self>) {
        let executor = Arc::clone(&self.executor);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _ = std::fs::create_dir_all(&dir);
                    executor.open_containing_folder(&dir)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let lang = view.lang;
                let t = strings(lang);
                view.status_toast = Some(match res {
                    Ok(()) => {
                        if (view.always_on_top || view.is_fullscreen)
                            && view.native_dialog_count == 0
                        {
                            // Let the newly launched Windows Explorer window surface above Sling
                            // instead of hiding underneath our centered always-on-top modal.
                            view.topmost_suspended_for_external = true;
                            view.schedule_always_on_top_sync(false, cx);
                        }
                        (
                            if is_data {
                                t.toast_data_dir_opened
                            } else {
                                t.toast_logs_dir_opened
                            }
                            .into(),
                            true,
                        )
                    }
                    Err(err) => (
                        match lang {
                            UiLanguage::ZhCn => format!("无法打开目录: {err}"),
                            UiLanguage::EnUs => format!("Failed to open folder: {err}"),
                        }
                        .into(),
                        false,
                    ),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn report_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.is_scanning = false;
        self.status_toast = Some((msg.into(), false));
        cx.notify();
    }

    pub fn report_scan_error(&mut self, err: &str, cx: &mut Context<Self>) {
        let msg = match self.lang {
            UiLanguage::ZhCn => format!("后台扫描失败: {err}"),
            UiLanguage::EnUs => format!("Background scan failed: {err}"),
        };
        self.report_error(msg, cx);
    }

    /// Copies a privacy-sanitized diagnostic report (no personal paths, usernames, or keys)
    /// directly to the system clipboard for bug reports.
    pub fn copy_diagnostics_summary(&mut self, cx: &mut Context<Self>) {
        let cfg = self.engine.config();
        let enabled_roots = cfg.portable_roots.iter().filter(|r| r.enabled).count();
        let summary = format_diagnostic_summary(&DiagnosticSummaryInput {
            version: env!("CARGO_PKG_VERSION"),
            gpui_fast: gpui_kit::GPUI_FAST,
            storage_mode: self.engine.paths().mode,
            indexed_entries: self.items.len(),
            portable_roots: cfg.portable_roots.len(),
            enabled_portable_roots: enabled_roots,
            deduplication_policy: self.deduplication_policy,
            backdrop: self.backdrop,
            layout_mode: self.layout_mode,
            residency_mode: self.residency_mode,
            theme: cfg.theme,
            language_pref: self.language_pref,
            resolved_language: self.lang,
            ui_scale_percent: self.ui_scale_percent,
            font_size_px: self.font_size_px,
            always_on_top: self.always_on_top,
            ai_enabled: cfg.ai.enabled,
            ai_local_only: cfg.ai.local_only,
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        });
        cx.write_to_clipboard(ClipboardItem::new_string(summary));
        self.status_toast = Some((strings(self.lang).toast_diag_copied.into(), true));
        cx.notify();
    }
}

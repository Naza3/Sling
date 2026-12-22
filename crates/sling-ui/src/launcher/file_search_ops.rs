use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui_kit::{ClipboardItem, Context};
use sling_core::{
    FileSearchItem, LaunchSpec, UiLanguage, ViewMode, is_safe_local_file_path,
    match_everything_query,
};

use super::SlingLauncher;

const FILE_SEARCH_DEBOUNCE_MS: u64 = 45;

#[derive(Clone, Debug, Default)]
pub(super) enum FileSearchUiState {
    #[default]
    Inactive,
    Prompt {
        prefix: String,
    },
    Searching {
        term: String,
    },
    Unavailable,
    Results {
        term: String,
        total_count: u32,
        items: Vec<FileSearchItem>,
    },
}

impl SlingLauncher {
    pub(super) fn is_file_search_active(&self) -> bool {
        (self.view_mode == ViewMode::SearchList || self.is_fullscreen)
            && !matches!(self.file_search_state, FileSearchUiState::Inactive)
    }

    pub(super) fn file_search_items(&self) -> &[FileSearchItem] {
        match &self.file_search_state {
            FileSearchUiState::Results { items, .. } => items,
            _ => &[],
        }
    }

    /// Synchronizes non-blocking Everything IPC file search with the latest search input.
    /// Never performs IPC or filesystem I/O on the GPUI UI thread (Guardrail #3).
    pub(super) fn sync_file_search_for_query(&mut self, query: &str, cx: &mut Context<Self>) {
        let ev_cfg = self.engine.config().everything;
        let Some(term_ref) = match_everything_query(query, &ev_cfg) else {
            if !matches!(self.file_search_state, FileSearchUiState::Inactive) {
                self.file_search_gen.fetch_add(1, Ordering::SeqCst);
                self.file_search_state = FileSearchUiState::Inactive;
            }
            return;
        };

        if term_ref.is_empty() {
            self.file_search_gen.fetch_add(1, Ordering::SeqCst);
            self.file_search_state = FileSearchUiState::Prompt {
                prefix: ev_cfg.prefix,
            };
            return;
        }

        let term = term_ref.to_string();
        let already_same = match &self.file_search_state {
            FileSearchUiState::Searching { term: cur }
            | FileSearchUiState::Results { term: cur, .. } => cur == &term,
            _ => false,
        };
        if already_same {
            return;
        }

        let my_gen = self.file_search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(backend) = self.callbacks.file_search_backend.clone() else {
            self.file_search_state = FileSearchUiState::Unavailable;
            return;
        };

        self.file_search_state = FileSearchUiState::Searching { term: term.clone() };
        let gen_counter = Arc::clone(&self.file_search_gen);
        let max_results = ev_cfg.effective_max_results();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(FILE_SEARCH_DEBOUNCE_MS))
                .await;
            if gen_counter.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let query_term = term.clone();
            let outcome = cx
                .background_executor()
                .spawn(async move { backend.search_files(&query_term, max_results) })
                .await;
            if gen_counter.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                if view.file_search_gen.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                view.file_search_state = if !outcome.available {
                    FileSearchUiState::Unavailable
                } else {
                    FileSearchUiState::Results {
                        term,
                        total_count: outcome.total_count,
                        items: outcome.items,
                    }
                };
                view.selected_idx = 0;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn activate_file_search_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        let items = self.file_search_items();
        if items.is_empty() {
            return;
        }
        let item = items[idx.min(items.len() - 1)].clone();
        if !is_safe_local_file_path(&item.path) {
            return;
        }
        let executor = Arc::clone(&self.executor);
        let spec = LaunchSpec {
            target_path: item.path.clone(),
            working_dir: item.path.parent().map(std::path::Path::to_path_buf),
            args: Vec::new(),
            run_as_admin: false,
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { executor.launch(&spec) })
                .await;
            let _ = this.update(cx, |view, cx| match res {
                Ok(()) => {
                    view.dismiss_or_quit(cx);
                }
                Err(err) => {
                    let msg = match view.lang {
                        UiLanguage::ZhCn => format!("打开文件失败: {err}"),
                        UiLanguage::EnUs => format!("Failed to open file: {err}"),
                    };
                    view.status_toast = Some((msg.into(), false));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open_file_search_folder(&mut self, idx: usize, cx: &mut Context<Self>) {
        let items = self.file_search_items();
        if items.is_empty() {
            return;
        }
        let item = items[idx.min(items.len() - 1)].clone();
        if !is_safe_local_file_path(&item.path) {
            return;
        }
        let executor = Arc::clone(&self.executor);
        let target = item.path.clone();
        let name = item.name;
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
                        (format!("已在资源管理器定位 {name}").into(), true)
                    }
                    (UiLanguage::EnUs, Ok(())) => {
                        (format!("Revealed in Explorer: {name}").into(), true)
                    }
                    (UiLanguage::ZhCn, Err(e)) => (format!("无法打开目录: {e}").into(), false),
                    (UiLanguage::EnUs, Err(e)) => {
                        (format!("Failed to open folder: {e}").into(), false)
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn copy_file_search_path(&mut self, idx: usize, cx: &mut Context<Self>) {
        let items = self.file_search_items();
        if items.is_empty() {
            return;
        }
        let item = &items[idx.min(items.len() - 1)];
        let path = item.path.display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        let msg = match self.lang {
            UiLanguage::ZhCn => format!("已复制文件路径: {path}"),
            UiLanguage::EnUs => format!("Copied file path: {path}"),
        };
        self.status_toast = Some((msg.into(), true));
        cx.notify();
    }
}

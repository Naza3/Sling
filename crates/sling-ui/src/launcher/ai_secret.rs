use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use gpui_kit::SharedString;
use sling_core::{SlingError, UiLanguage};

use crate::i18n::{format_ai_error_text, strings};

struct SignalState {
    done: bool,
    waker: Option<Waker>,
}

struct SignalSender(Arc<Mutex<SignalState>>);

impl Drop for SignalSender {
    fn drop(&mut self) {
        let waker = {
            let mut st = self.0.lock().unwrap_or_else(|e| e.into_inner());
            st.done = true;
            st.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

struct SignalWaiter(Arc<Mutex<SignalState>>);

impl Future for SignalWaiter {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        let mut st = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if st.done {
            Poll::Ready(())
        } else {
            st.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

/// Non-blocking cooperative FIFO turn token for DPAPI secret operations.
pub(super) struct SecretSlot {
    prev: Option<SignalWaiter>,
    done: SignalSender,
}

impl SecretSlot {
    /// Cooperatively awaits prior secret operations (never blocking an executor thread), runs
    /// `f`, and releases the next queued operation on return or unwind.
    pub(super) async fn run<T>(self, f: impl FnOnce() -> T) -> T {
        let Self { prev, done } = self;
        if let Some(waiter) = prev {
            waiter.await;
        }
        let _guard = done;
        f()
    }
}

/// Strict async FIFO queue serializing DPAPI secret writes/reads/deletes across background
/// tasks so rapid `Save -> Probe / Enrich / Clear` actions always execute in submission order
/// without blocking executor threads.
pub(super) struct AiSecretQueue {
    next_ticket: u64,
    applied_ticket: Option<u64>,
    tail: Option<SignalWaiter>,
}

impl AiSecretQueue {
    pub(super) fn new() -> Self {
        Self {
            next_ticket: 0,
            applied_ticket: None,
            tail: None,
        }
    }

    pub(super) fn issue(&mut self) -> (u64, SecretSlot) {
        let ticket = self.next_ticket;
        self.next_ticket = self.next_ticket.wrapping_add(1);
        let prev = self.tail.take();
        let state = Arc::new(Mutex::new(SignalState {
            done: false,
            waker: None,
        }));
        self.tail = Some(SignalWaiter(Arc::clone(&state)));
        (
            ticket,
            SecretSlot {
                prev,
                done: SignalSender(state),
            },
        )
    }

    pub(super) fn try_apply(&mut self, ticket: u64) -> bool {
        if self.applied_ticket.is_some_and(|prev| ticket < prev) {
            return false;
        }
        self.applied_ticket = Some(ticket);
        true
    }
}

pub(super) fn resolve_effective_key(
    save_key: &dyn Fn(&str) -> Result<(), String>,
    load_key: &dyn Fn() -> Option<String>,
    pending_key: Option<String>,
) -> Result<(bool, Option<String>), SlingError> {
    if let Some(new_key) = pending_key {
        (save_key)(&new_key).map_err(SlingError::Platform)?;
        Ok((true, Some(new_key)))
    } else {
        Ok((false, (load_key)()))
    }
}

pub(super) fn format_enrich_toast(
    report: &sling_engine::AiEnrichReport,
    lang: UiLanguage,
) -> (SharedString, bool) {
    match &report.partial_error {
        Some(raw) => {
            let err = format_ai_error_text(raw, lang);
            let msg = match lang {
                UiLanguage::ZhCn => {
                    format!(
                        "已保存 {} 个软件分类，后续批次中断: {err}",
                        report.enriched_count
                    )
                }
                UiLanguage::EnUs => {
                    format!(
                        "Saved {} apps; later batch interrupted: {err}",
                        report.enriched_count
                    )
                }
            };
            (msg.into(), false)
        }
        None if report.enriched_count > 0 => {
            let lookup_note = if report.web_lookup_hits > 0 {
                match lang {
                    UiLanguage::ZhCn => format!(" · 联网补查 {}", report.web_lookup_hits),
                    UiLanguage::EnUs => format!(" · {} web lookups", report.web_lookup_hits),
                }
            } else {
                String::new()
            };
            let msg = match lang {
                UiLanguage::ZhCn => format!(
                    "AI 整理完成：更新 {} 个应用 ({}{})",
                    report.enriched_count, report.model_used, lookup_note
                ),
                UiLanguage::EnUs => format!(
                    "AI organized {} apps ({}{})",
                    report.enriched_count, report.model_used, lookup_note
                ),
            };
            (msg.into(), true)
        }
        None => (strings(lang).toast_ai_up_to_date.into(), true),
    }
}

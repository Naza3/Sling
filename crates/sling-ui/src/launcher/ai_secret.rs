use std::sync::{Arc, Condvar, Mutex};

use gpui_kit::SharedString;
use sling_core::{SlingError, UiLanguage};

use crate::i18n::{format_ai_error_text, strings};

/// Strict FIFO ticket queue serializing DPAPI secret writes/reads/deletes across background
/// tasks so rapid `Save -> Probe / Enrich / Clear` actions always execute in submission order.
pub(super) struct AiSecretQueue {
    next_ticket: u64,
    applied_ticket: Option<u64>,
    gate: Arc<(Mutex<u64>, Condvar)>,
}

impl AiSecretQueue {
    pub(super) fn new() -> Self {
        Self {
            next_ticket: 0,
            applied_ticket: None,
            gate: Arc::new((Mutex::new(0), Condvar::new())),
        }
    }

    pub(super) fn issue(&mut self) -> (u64, Arc<(Mutex<u64>, Condvar)>) {
        let ticket = self.next_ticket;
        self.next_ticket = self.next_ticket.wrapping_add(1);
        (ticket, Arc::clone(&self.gate))
    }

    pub(super) fn try_apply(&mut self, ticket: u64) -> bool {
        if self.applied_ticket.is_some_and(|prev| ticket < prev) {
            return false;
        }
        self.applied_ticket = Some(ticket);
        true
    }
}

struct SecretTicketGuard<'a>(&'a (Mutex<u64>, Condvar));

impl Drop for SecretTicketGuard<'_> {
    fn drop(&mut self) {
        let mut cur = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        *cur = cur.wrapping_add(1);
        self.0.1.notify_all();
    }
}

pub(super) fn with_secret_ticket<T>(
    gate: &(Mutex<u64>, Condvar),
    ticket: u64,
    f: impl FnOnce() -> T,
) -> T {
    let mut cur = gate.0.lock().unwrap_or_else(|e| e.into_inner());
    while *cur != ticket {
        cur = gate.1.wait(cur).unwrap_or_else(|e| e.into_inner());
    }
    drop(cur);
    let _advance = SecretTicketGuard(gate);
    f()
}

pub(super) fn resolve_effective_key(
    gate: &(Mutex<u64>, Condvar),
    ticket: u64,
    save_key: &dyn Fn(&str) -> Result<(), String>,
    load_key: &dyn Fn() -> Option<String>,
    pending_key: Option<String>,
) -> Result<(bool, Option<String>), SlingError> {
    with_secret_ticket(gate, ticket, || {
        if let Some(new_key) = pending_key {
            (save_key)(&new_key).map_err(SlingError::Platform)?;
            Ok((true, Some(new_key)))
        } else {
            Ok((false, (load_key)()))
        }
    })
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

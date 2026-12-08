use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    BackdropStyle, DeduplicationPolicy, LanguagePreference, LauncherLayoutMode, ResidencyMode,
    StorageMode, ThemePreference, UiLanguage,
};

/// Maximum active log file size before rotating `sling.log` -> `sling.log.1` (512 KiB).
pub const MAX_LOG_BYTES: u64 = 512 * 1024;

/// Maximum UTF-8 byte length of a single formatted log message payload (16 KiB).
pub const MAX_LOG_MESSAGE_BYTES: usize = 16 * 1024;

static GLOBAL_LOGGER: OnceLock<RollingFileLogger> = OnceLock::new();
static PANIC_HOOK_ONCE: Once = Once::new();

/// Size-bounded rolling file logger (active file + single `.1` backup, pure std Rust).
pub struct RollingFileLogger {
    path: PathBuf,
    max_bytes: u64,
    lock: Mutex<()>,
}

impl RollingFileLogger {
    pub fn new(path: PathBuf) -> Self {
        Self::with_max_bytes(path, MAX_LOG_BYTES)
    }

    pub fn with_max_bytes(path: PathBuf, max_bytes: u64) -> Self {
        Self {
            path,
            max_bytes: max_bytes.max(1024),
            lock: Mutex::new(()),
        }
    }

    /// Rotated backup path alongside the primary log (e.g. `sling.log` -> `sling.log.1`).
    pub fn backup_path(&self) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_else(|| "sling.log".into());
        name.push(".1");
        self.path.with_file_name(name)
    }

    /// Formats and appends a timestamped single-line log record, rotating `sling.log` ->
    /// `sling.log.1` when exceeding `max_bytes`. If rotation fails (e.g. `.1` locked by an
    /// external viewer on Windows), truncates the active file so disk usage stays strictly bounded.
    pub fn write_line(&self, level: &str, message: &str) {
        let ts = format_utc_timestamp(SystemTime::now());
        let sanitized = sanitize_log_message(message, MAX_LOG_MESSAGE_BYTES);
        let line = format!("[{ts}] [{level}] {sanitized}\n");

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let current_len = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        let mut truncate_active = false;
        if current_len > 0 && current_len.saturating_add(line.len() as u64) > self.max_bytes {
            let backup = self.backup_path();
            let _ = fs::remove_file(&backup);
            if fs::rename(&self.path, &backup).is_err() {
                truncate_active = true;
            }
        }

        let mut opts = OpenOptions::new();
        opts.create(true);
        if truncate_active {
            opts.write(true).truncate(true);
        } else {
            opts.append(true);
        }
        if let Ok(mut file) = opts.open(&self.path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

fn sanitize_log_message(message: &str, max_bytes: usize) -> String {
    let single_line = message.replace("\r\n", " | ").replace(['\r', '\n'], " | ");
    if single_line.len() <= max_bytes {
        return single_line;
    }
    let mut end = max_bytes.saturating_sub(16);
    while end > 0 && !single_line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...(truncated)", &single_line[..end])
}

/// Initializes the process-wide rolling file logger (safe to call multiple times; first wins).
pub fn init_file_logger(path: PathBuf) {
    let _ = GLOBAL_LOGGER.set(RollingFileLogger::new(path));
}

pub fn log_info(message: &str) {
    if let Some(logger) = GLOBAL_LOGGER.get() {
        logger.write_line("INFO", message);
    }
}

pub fn log_warn(message: &str) {
    if let Some(logger) = GLOBAL_LOGGER.get() {
        logger.write_line("WARN", message);
    }
    #[cfg(debug_assertions)]
    eprintln!("[sling][WARN] {message}");
}

pub fn log_error(message: &str) {
    if let Some(logger) = GLOBAL_LOGGER.get() {
        logger.write_line("ERROR", message);
    }
    #[cfg(debug_assertions)]
    eprintln!("[sling][ERROR] {message}");
}

/// Installs a process-wide panic hook that writes crash thread, location, and message into
/// `sling.log` (especially critical for Windows GUI builds where stderr is detached).
pub fn install_panic_hook() {
    PANIC_HOOK_ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let thread_name = thread.name().unwrap_or("unnamed");
            let location = info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".to_string()
            };
            let msg = format!("thread '{thread_name}' panicked at {location}: {payload}");
            if let Some(logger) = GLOBAL_LOGGER.get() {
                logger.write_line("PANIC", &msg);
            }
            prev(info);
        }));
    });
}

/// Formats a `SystemTime` as a compact UTC ISO-8601 string (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_utc_timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's civil-from-days algorithm (exact proleptic Gregorian calendar).
fn civil_from_days(days_since_unix_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

/// Privacy-safe diagnostic snapshot (deliberately omits personal paths, usernames, and app names).
#[derive(Clone, Debug)]
pub struct DiagnosticSummaryInput<'a> {
    pub version: &'a str,
    pub gpui_fast: bool,
    pub storage_mode: StorageMode,
    pub indexed_entries: usize,
    pub portable_roots: usize,
    pub enabled_portable_roots: usize,
    pub deduplication_policy: DeduplicationPolicy,
    pub backdrop: BackdropStyle,
    pub layout_mode: LauncherLayoutMode,
    pub residency_mode: ResidencyMode,
    pub theme: ThemePreference,
    pub language_pref: LanguagePreference,
    pub resolved_language: UiLanguage,
    pub ui_scale_percent: u16,
    pub font_size_px: u8,
    pub always_on_top: bool,
    pub ai_enabled: bool,
    pub ai_local_only: bool,
    pub os: &'a str,
    pub arch: &'a str,
}

/// Builds a sanitized clipboard-ready diagnostic summary suitable for GitHub bug reports.
pub fn format_diagnostic_summary(info: &DiagnosticSummaryInput<'_>) -> String {
    let backend = if info.gpui_fast {
        "gpui-fast"
    } else {
        "gpui-default"
    };
    format!(
        "Sling Diagnostics\n\
         - Version: {}\n\
         - Renderer: {}\n\
         - Platform: {} ({})\n\
         - Storage Mode: {}\n\
         - Index: {} entries ({}/{} portable roots enabled, dedup={:?})\n\
         - UI: layout={:?}, backdrop={:?}, theme={:?}, scale={}%, font={}px, topmost={}\n\
         - Residency: {:?}\n\
         - Language: {:?} -> {}\n\
         - AI Enrichment: enabled={}, local_only={}",
        info.version,
        backend,
        info.os,
        info.arch,
        info.storage_mode.as_str(),
        info.indexed_entries,
        info.enabled_portable_roots,
        info.portable_roots,
        info.deduplication_policy,
        info.layout_mode,
        info.backdrop,
        info.theme,
        info.ui_scale_percent,
        info.font_size_px,
        info.always_on_top,
        info.residency_mode,
        info.language_pref,
        info.resolved_language.code(),
        info.ai_enabled,
        info.ai_local_only,
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn formats_utc_timestamps_accurately() {
        assert_eq!(format_utc_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        // 2024-02-29T12:34:56Z (leap day)
        let leap = UNIX_EPOCH + Duration::from_secs(1_709_210_096);
        assert_eq!(format_utc_timestamp(leap), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn rolling_logger_rotates_when_exceeding_max_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let log_path = tmp.path().join("logs").join("sling.log");
        let logger = RollingFileLogger::with_max_bytes(log_path.clone(), 1024);

        for i in 0..30 {
            logger.write_line("INFO", &format!("startup-event-{i:02}: {}", "x".repeat(48)));
        }

        let backup = logger.backup_path();
        assert!(log_path.is_file(), "active log file must exist");
        assert!(backup.is_file(), "rotated backup sling.log.1 must exist");
        let active_len = fs::metadata(&log_path).unwrap().len();
        assert!(
            active_len <= 1024,
            "active log size {active_len} exceeded cap"
        );
        let active_text = fs::read_to_string(&log_path).unwrap();
        assert!(active_text.contains("startup-event-29"));
    }

    #[test]
    fn rolling_logger_sanitizes_newlines_and_caps_huge_messages() {
        let tmp = tempfile::tempdir().unwrap();
        let log_path = tmp.path().join("sling.log");
        let logger = RollingFileLogger::new(log_path.clone());

        logger.write_line("WARN", "line1\r\nline2\nline3");
        let huge = "中".repeat(8_000);
        logger.write_line("PANIC", &huge);

        let content = fs::read_to_string(&log_path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(
            lines.len(),
            2,
            "every log record must remain strictly single-line"
        );
        assert!(lines[0].contains("line1 | line2 | line3"));
        assert!(lines[1].ends_with("...(truncated)"));
        assert!(lines[1].len() <= MAX_LOG_MESSAGE_BYTES + 64);
    }

    #[test]
    fn rolling_logger_truncates_active_log_when_backup_rotation_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let log_path = tmp.path().join("logs").join("sling.log");
        let logger = RollingFileLogger::with_max_bytes(log_path.clone(), 1024);

        // Place a non-empty directory at `sling.log.1` so remove_file & rename fail deterministically.
        let blocking_backup = logger.backup_path();
        fs::create_dir_all(blocking_backup.join("nested")).unwrap();

        for i in 0..30 {
            logger.write_line(
                "INFO",
                &format!("locked-backup-event-{i:02}: {}", "y".repeat(48)),
            );
        }

        let active_len = fs::metadata(&log_path).unwrap().len();
        assert!(
            active_len <= 1024,
            "active log must stay bounded ({active_len} > 1024) even when rotation fails"
        );
        let active_text = fs::read_to_string(&log_path).unwrap();
        assert!(active_text.contains("locked-backup-event-29"));
    }

    #[test]
    fn diagnostic_summary_omits_paths_and_includes_core_fields() {
        let summary = format_diagnostic_summary(&DiagnosticSummaryInput {
            version: "0.1.0",
            gpui_fast: true,
            storage_mode: StorageMode::Portable,
            indexed_entries: 142,
            portable_roots: 2,
            enabled_portable_roots: 1,
            deduplication_policy: DeduplicationPolicy::PortableFirst,
            backdrop: BackdropStyle::Acrylic,
            layout_mode: LauncherLayoutMode::Standard,
            residency_mode: ResidencyMode::Tray,
            theme: ThemePreference::Dark,
            language_pref: LanguagePreference::Auto,
            resolved_language: UiLanguage::EnUs,
            ui_scale_percent: 100,
            font_size_px: 16,
            always_on_top: true,
            ai_enabled: false,
            ai_local_only: true,
            os: "windows",
            arch: "x86_64",
        });

        assert!(summary.contains("Version: 0.1.0"));
        assert!(summary.contains("Renderer: gpui-fast"));
        assert!(summary.contains("Storage Mode: portable"));
        assert!(summary.contains("142 entries (1/2 portable roots enabled, dedup=PortableFirst)"));
        assert!(summary.contains("Language: Auto -> en-US"));
        assert!(!summary.contains(":\\"));
    }
}

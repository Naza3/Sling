use sling_core::{
    StorageMode, StoragePaths, init_file_logger, is_safe_apply_update_target, log_error,
};
use sling_win::{parse_apply_update_args, run_apply_update_helper};

/// Dispatches `--apply-update` post-exit self-update swapper mode before acquiring the single-instance lock.
///
/// Returns `true` when this process ran as the update helper (caller should exit immediately);
/// exits with status code `1` on malformed arguments or swap failure so failures are observable.
pub fn maybe_run_apply_update_helper() -> bool {
    match parse_apply_update_args(std::env::args()) {
        Ok(Some(req)) => {
            if let Err(err) = run_apply_update_helper(&req) {
                init_helper_logger(Some(&req.target_exe));
                log_error(&format!("apply-update helper failed: {err}"));
                std::process::exit(1);
            }
            true
        }
        Err(bad_args) => {
            init_helper_logger(None);
            log_error(&format!("invalid apply-update invocation: {bad_args}"));
            std::process::exit(1);
        }
        Ok(None) => false,
    }
}

fn init_helper_logger(target_exe: Option<&std::path::Path>) {
    // Preserve 5A Self-Portable isolation: resolve log dir from the target install folder
    // (where `portable` / `data/` lives) rather than the staged `data/updates/vX.Y.Z/` subfolder.
    if let Some(target) = target_exe.filter(|p| is_safe_apply_update_target(p))
        && let Some(target_dir) = target.parent()
        && let Ok(paths) = StoragePaths::detect_for_dir(target_dir)
    {
        init_file_logger(paths.log_file());
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(ver_dir) = exe.parent()
        && let Some(updates_dir) = ver_dir.parent()
        && updates_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("updates"))
        && let Some(data_dir) = updates_dir.parent()
        && data_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("data"))
    {
        let paths = StoragePaths::from_root(StorageMode::Portable, data_dir.to_path_buf());
        init_file_logger(paths.log_file());
        return;
    }
    if let Ok(paths) = StoragePaths::detect() {
        init_file_logger(paths.log_file());
    }
}

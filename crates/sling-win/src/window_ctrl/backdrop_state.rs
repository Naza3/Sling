use sling_core::BackdropStyle;
use windows::Win32::Foundation::HWND;

const MAX_TRACKED_HWNDS: usize = 8;

/// Per-HWND tracker isolating WCA accent flags and Win11 native DWM backdrop cache across
/// multiple live windows (Launcher + standalone Settings) so clearing or updating one HWND never
/// leaves stale blur active or evicts cached state on another HWND.
#[derive(Default)]
pub(crate) struct BackdropStateTracker {
    wca_active: Vec<isize>,
    win11_cache: Vec<(isize, BackdropStyle, bool)>,
}

impl BackdropStateTracker {
    pub(crate) fn is_wca_active(&self, hwnd_raw: isize) -> bool {
        self.wca_active.contains(&hwnd_raw)
    }

    pub(crate) fn set_wca_active(&mut self, hwnd_raw: isize, active: bool) {
        if active {
            if !self.wca_active.contains(&hwnd_raw) {
                if self.wca_active.len() >= MAX_TRACKED_HWNDS {
                    self.wca_active.remove(0);
                }
                self.wca_active.push(hwnd_raw);
            }
        } else {
            self.wca_active.retain(|&h| h != hwnd_raw);
        }
    }

    pub(crate) fn take_wca_active(&mut self, hwnd_raw: isize) -> bool {
        let had = self.wca_active.contains(&hwnd_raw);
        if had {
            self.wca_active.retain(|&h| h != hwnd_raw);
        }
        had
    }

    pub(crate) fn cached_win11(&self, hwnd_raw: isize) -> Option<(isize, BackdropStyle, bool)> {
        self.win11_cache
            .iter()
            .copied()
            .find(|(h, _, _)| *h == hwnd_raw)
    }

    pub(crate) fn set_win11_cache(
        &mut self,
        hwnd_raw: isize,
        entry: Option<(BackdropStyle, bool)>,
    ) {
        self.win11_cache.retain(|(h, _, _)| *h != hwnd_raw);
        if let Some((style, dark)) = entry {
            if self.win11_cache.len() >= MAX_TRACKED_HWNDS {
                self.win11_cache.remove(0);
            }
            self.win11_cache.push((hwnd_raw, style, dark));
        }
    }

    pub(crate) fn release(&mut self, hwnd_raw: isize) {
        self.wca_active.retain(|&h| h != hwnd_raw);
        self.win11_cache.retain(|(h, _, _)| *h != hwnd_raw);
    }
}

pub(super) static BACKDROP_TRACKER: parking_lot::Mutex<BackdropStateTracker> =
    parking_lot::Mutex::new(BackdropStateTracker {
        wca_active: Vec::new(),
        win11_cache: Vec::new(),
    });

pub(super) fn release_hwnd_backdrop_state(hwnd: HWND) {
    BACKDROP_TRACKER.lock().release(hwnd.0 as isize);
}

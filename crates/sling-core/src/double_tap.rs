use serde::{Deserialize, Serialize};

use crate::UiLanguage;

/// Optional double-tap modifier shortcut that complements the primary global hotkey
/// (implemented via asynchronous Win32 Raw Input with zero global keystroke hook lag).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubleTapModifier {
    #[default]
    Disabled,
    Ctrl,
    Alt,
    Shift,
}

impl DoubleTapModifier {
    pub const ALL: [Self; 4] = [Self::Disabled, Self::Ctrl, Self::Alt, Self::Shift];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Disabled => "关闭",
            Self::Ctrl => "双击 Ctrl",
            Self::Alt => "双击 Alt",
            Self::Shift => "双击 Shift",
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match lang {
            UiLanguage::ZhCn => self.label_zh(),
            UiLanguage::EnUs => match self {
                Self::Disabled => "Off",
                Self::Ctrl => "Double Ctrl",
                Self::Alt => "Double Alt",
                Self::Shift => "Double Shift",
            },
        }
    }
}

/// Specific physical side of a modifier key reported by raw keyboard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierKey {
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    LeftShift,
    RightShift,
}

impl ModifierKey {
    pub fn group(self) -> DoubleTapModifier {
        match self {
            Self::LeftCtrl | Self::RightCtrl => DoubleTapModifier::Ctrl,
            Self::LeftAlt | Self::RightAlt => DoubleTapModifier::Alt,
            Self::LeftShift | Self::RightShift => DoubleTapModifier::Shift,
        }
    }
}

/// Normalized keyboard event fed into [`DoubleTapDetector`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoubleTapKeyEvent {
    ModifierDown {
        key: ModifierKey,
        now_ms: u64,
        /// `true` if any mouse button OR any other non-target modifier (Win/Ctrl/Alt/Shift) is
        /// pressed, immediately invalidating chords such as `Alt+Shift` or `Ctrl+Click`.
        chord_active: bool,
    },
    ModifierUp {
        key: ModifierKey,
        now_ms: u64,
        /// `true` if any mouse button was pressed/held during this tap OR another modifier is held.
        chord_active: bool,
    },
    OtherKeyDown {
        now_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetectorState {
    Idle { last_trigger_ms: Option<u64> },
    FirstDown { key: ModifierKey, down_ms: u64 },
    WaitingSecond { key: ModifierKey, up_ms: u64 },
    SecondDown { key: ModifierKey, down_ms: u64 },
    InvalidatedUntilUp { key: ModifierKey, at_ms: u64 },
}

/// Deterministic, zero-allocation state machine detecting clean double-taps of a modifier key.
///
/// Rejects key auto-repeats (long holds), key chords (`Ctrl+C`, `Alt+Shift`, `AltGr`), mouse
/// chords (`Ctrl+Click`), left/right modifier mixing, slow inter-tap gaps, and triple-tap double
/// fires, while auto-recovering if a `ModifierUp` is lost across UAC/Task Manager/Sleep.
#[derive(Clone, Debug)]
pub struct DoubleTapDetector {
    target: DoubleTapModifier,
    state: DetectorState,
}

impl DoubleTapDetector {
    /// Maximum hold duration for a single tap to be considered crisp (not a modifier hold).
    pub const MAX_TAP_HOLD_MS: u64 = 260;
    /// Maximum gap between first release and second press.
    pub const MAX_INTER_TAP_GAP_MS: u64 = 380;
    /// Cooldown after firing so a triple-tap never triggers twice.
    pub const COOLDOWN_MS: u64 = 350;
    /// Staleness timeout for `InvalidatedUntilUp` (exceeds Windows' max 1000ms repeat delay) so a
    /// `ModifierUp` swallowed by UAC/elevated focus never eats the next legitimate tap.
    pub const INVALIDATION_TIMEOUT_MS: u64 = 1500;

    pub fn new(target: DoubleTapModifier) -> Self {
        Self {
            target,
            state: DetectorState::Idle {
                last_trigger_ms: None,
            },
        }
    }

    pub fn target(&self) -> DoubleTapModifier {
        self.target
    }

    pub fn set_target(&mut self, target: DoubleTapModifier) {
        if self.target != target {
            self.target = target;
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.state = DetectorState::Idle {
            last_trigger_ms: None,
        };
    }

    /// Processes one keyboard event and returns `true` only on the clean second key-up.
    pub fn on_event(&mut self, event: DoubleTapKeyEvent) -> bool {
        if self.target == DoubleTapModifier::Disabled {
            self.reset();
            return false;
        }

        match event {
            DoubleTapKeyEvent::OtherKeyDown { now_ms } => {
                self.invalidate_non_target_down(now_ms);
                false
            }
            DoubleTapKeyEvent::ModifierDown {
                key,
                now_ms,
                chord_active,
            } => {
                if key.group() != self.target {
                    self.invalidate_non_target_down(now_ms);
                    return false;
                }
                if chord_active {
                    self.state = DetectorState::InvalidatedUntilUp { key, at_ms: now_ms };
                    return false;
                }
                match self.state {
                    DetectorState::Idle { last_trigger_ms } => {
                        if last_trigger_ms
                            .is_some_and(|t| now_ms.saturating_sub(t) < Self::COOLDOWN_MS)
                        {
                            self.state = DetectorState::InvalidatedUntilUp { key, at_ms: now_ms };
                        } else {
                            self.state = DetectorState::FirstDown {
                                key,
                                down_ms: now_ms,
                            };
                        }
                    }
                    DetectorState::FirstDown { key: active, .. }
                    | DetectorState::SecondDown { key: active, .. } => {
                        self.state = DetectorState::InvalidatedUntilUp {
                            key: active,
                            at_ms: now_ms,
                        };
                    }
                    DetectorState::WaitingSecond {
                        key: prev_key,
                        up_ms,
                    } => {
                        if key == prev_key
                            && now_ms.saturating_sub(up_ms) <= Self::MAX_INTER_TAP_GAP_MS
                        {
                            self.state = DetectorState::SecondDown {
                                key,
                                down_ms: now_ms,
                            };
                        } else {
                            self.state = DetectorState::FirstDown {
                                key,
                                down_ms: now_ms,
                            };
                        }
                    }
                    DetectorState::InvalidatedUntilUp { at_ms, .. } => {
                        if now_ms.saturating_sub(at_ms) > Self::INVALIDATION_TIMEOUT_MS {
                            // Prior ModifierUp was likely lost across UAC/Sleep; start fresh.
                            self.state = DetectorState::FirstDown {
                                key,
                                down_ms: now_ms,
                            };
                        } else {
                            self.state = DetectorState::InvalidatedUntilUp { key, at_ms: now_ms };
                        }
                    }
                }
                false
            }
            DoubleTapKeyEvent::ModifierUp {
                key,
                now_ms,
                chord_active,
            } => {
                if key.group() != self.target {
                    return false;
                }
                match self.state {
                    DetectorState::FirstDown {
                        key: active,
                        down_ms,
                    } if key == active => {
                        if !chord_active && now_ms.saturating_sub(down_ms) <= Self::MAX_TAP_HOLD_MS
                        {
                            self.state = DetectorState::WaitingSecond { key, up_ms: now_ms };
                        } else {
                            self.state = DetectorState::Idle {
                                last_trigger_ms: None,
                            };
                        }
                        false
                    }
                    DetectorState::SecondDown {
                        key: active,
                        down_ms,
                    } if key == active => {
                        if !chord_active && now_ms.saturating_sub(down_ms) <= Self::MAX_TAP_HOLD_MS
                        {
                            self.state = DetectorState::Idle {
                                last_trigger_ms: Some(now_ms),
                            };
                            true
                        } else {
                            self.state = DetectorState::Idle {
                                last_trigger_ms: None,
                            };
                            false
                        }
                    }
                    DetectorState::InvalidatedUntilUp { key: active, .. } if key == active => {
                        self.state = DetectorState::Idle {
                            last_trigger_ms: None,
                        };
                        false
                    }
                    _ => {
                        self.state = DetectorState::Idle {
                            last_trigger_ms: None,
                        };
                        false
                    }
                }
            }
        }
    }

    fn invalidate_non_target_down(&mut self, now_ms: u64) {
        self.state = match self.state {
            DetectorState::FirstDown { key, .. }
            | DetectorState::SecondDown { key, .. }
            | DetectorState::InvalidatedUntilUp { key, .. } => {
                DetectorState::InvalidatedUntilUp { key, at_ms: now_ms }
            }
            DetectorState::Idle { last_trigger_ms } => DetectorState::Idle { last_trigger_ms },
            DetectorState::WaitingSecond { .. } => DetectorState::Idle {
                last_trigger_ms: None,
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap(det: &mut DoubleTapDetector, key: ModifierKey, down: u64, up: u64) -> bool {
        assert!(!det.on_event(DoubleTapKeyEvent::ModifierDown {
            key,
            now_ms: down,
            chord_active: false,
        }));
        det.on_event(DoubleTapKeyEvent::ModifierUp {
            key,
            now_ms: up,
            chord_active: false,
        })
    }

    #[test]
    fn clean_double_tap_triggers_and_cooldown_blocks_triple_tap() {
        let mut det = DoubleTapDetector::new(DoubleTapModifier::Ctrl);
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 1000, 1060));
        assert!(tap(&mut det, ModifierKey::LeftCtrl, 1200, 1260));
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 1380, 1420));
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 1500, 1540));
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 2000, 2050));
        assert!(tap(&mut det, ModifierKey::LeftCtrl, 2180, 2230));
    }

    #[test]
    fn rejects_chords_auto_repeat_mouse_click_alt_shift_and_recovers_from_lost_up() {
        let mut det = DoubleTapDetector::new(DoubleTapModifier::Ctrl);

        // 1. Ctrl+C twice in a row must NEVER trigger.
        for base in [1000u64, 1200] {
            det.on_event(DoubleTapKeyEvent::ModifierDown {
                key: ModifierKey::LeftCtrl,
                now_ms: base,
                chord_active: false,
            });
            det.on_event(DoubleTapKeyEvent::OtherKeyDown { now_ms: base + 30 });
            assert!(!det.on_event(DoubleTapKeyEvent::ModifierUp {
                key: ModifierKey::LeftCtrl,
                now_ms: base + 80,
                chord_active: false,
            }));
        }

        // 2. OS auto-repeat while holding Ctrl must NOT trigger.
        det.on_event(DoubleTapKeyEvent::ModifierDown {
            key: ModifierKey::LeftCtrl,
            now_ms: 3000,
            chord_active: false,
        });
        det.on_event(DoubleTapKeyEvent::ModifierDown {
            key: ModifierKey::LeftCtrl,
            now_ms: 3050,
            chord_active: false,
        });
        assert!(!det.on_event(DoubleTapKeyEvent::ModifierUp {
            key: ModifierKey::LeftCtrl,
            now_ms: 3100,
            chord_active: false,
        }));
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 3200, 3240));

        // 3. Fast Ctrl+Click (chord_active on up) must NOT trigger.
        det.reset();
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 4000, 4050));
        det.on_event(DoubleTapKeyEvent::ModifierDown {
            key: ModifierKey::LeftCtrl,
            now_ms: 4150,
            chord_active: false,
        });
        assert!(!det.on_event(DoubleTapKeyEvent::ModifierUp {
            key: ModifierKey::LeftCtrl,
            now_ms: 4200,
            chord_active: true,
        }));

        // 4. Holding Alt while tapping Shift twice (Alt+Shift layout switch) must NOT trigger.
        let mut shift = DoubleTapDetector::new(DoubleTapModifier::Shift);
        for base in [1000u64, 1180] {
            shift.on_event(DoubleTapKeyEvent::ModifierDown {
                key: ModifierKey::LeftShift,
                now_ms: base,
                chord_active: true,
            });
            assert!(!shift.on_event(DoubleTapKeyEvent::ModifierUp {
                key: ModifierKey::LeftShift,
                now_ms: base + 50,
                chord_active: true,
            }));
        }

        // 5. Swallowed ModifierUp across UAC recovers cleanly after INVALIDATION_TIMEOUT_MS.
        det.reset();
        det.on_event(DoubleTapKeyEvent::ModifierDown {
            key: ModifierKey::LeftCtrl,
            now_ms: 5000,
            chord_active: false,
        });
        det.on_event(DoubleTapKeyEvent::OtherKeyDown { now_ms: 5010 });
        // ModifierUp swallowed by elevated UAC prompt; 2s later user double-taps Ctrl cleanly.
        assert!(!tap(&mut det, ModifierKey::LeftCtrl, 7000, 7050));
        assert!(tap(&mut det, ModifierKey::LeftCtrl, 7180, 7230));
    }

    #[test]
    fn disabled_mode_never_triggers_and_left_right_mix_restarts_cleanly() {
        let mut disabled = DoubleTapDetector::new(DoubleTapModifier::Disabled);
        assert!(!tap(&mut disabled, ModifierKey::LeftCtrl, 100, 140));
        assert!(!tap(&mut disabled, ModifierKey::LeftCtrl, 200, 240));

        let mut alt = DoubleTapDetector::new(DoubleTapModifier::Alt);
        assert!(!tap(&mut alt, ModifierKey::LeftAlt, 1000, 1050));
        assert!(!tap(&mut alt, ModifierKey::RightAlt, 1150, 1200));
        assert!(tap(&mut alt, ModifierKey::RightAlt, 1300, 1350));
    }
}

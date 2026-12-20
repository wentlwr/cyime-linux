//! Pure hold-to-talk state machine.
//!
//! The state machine consumes key/focus/final/timeout events and produces actions for the
//! IME front-end and the speech worker. It has no clocks or I/O: every deadline is checked
//! against the `ts_ms` carried by the input event.

/// Platform-neutral key identifier (X11 keysym / evdev code chosen by the caller).
pub type KeyCode = u32;

/// X11 keysym for Escape.
pub const KEY_ESCAPE: KeyCode = 0xff1b;
/// X11 keysym for Right Ctrl.
pub const KEY_RIGHT_CTRL: KeyCode = 0xffe4;
/// X11 keysym for Right Alt.
pub const KEY_RIGHT_ALT: KeyCode = 0xffea;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldMode {
    /// Hold the key for at least `threshold_ms`, release to stop.
    PushToTalk,
    /// Press once to start, press again to stop.
    Toggle,
}

/// Timing and key configuration for [`HoldToTalk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldConfig {
    /// How long the trigger key must be held before a session starts (push-to-talk).
    pub threshold_ms: u64,
    /// How long to wait for `FinalReceived` after stopping before cancelling.
    pub final_timeout_ms: u64,
    /// The hold-to-talk trigger key.
    pub trigger_code: KeyCode,
    /// Key that cancels an in-progress hold/session (not passed through).
    pub cancel_code: KeyCode,
    pub mode: HoldMode,
}

impl Default for HoldConfig {
    fn default() -> Self {
        HoldConfig {
            threshold_ms: 320,
            final_timeout_ms: 3000,
            trigger_code: KEY_RIGHT_CTRL,
            cancel_code: KEY_ESCAPE,
            mode: HoldMode::PushToTalk,
        }
    }
}

/// A keyboard event as forwarded to the IME when the key should not be consumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: KeyCode,
    pub pressed: bool,
    pub ts_ms: u64,
}

/// Inputs to the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldInput {
    KeyDown { code: KeyCode, ts_ms: u64 },
    KeyUp { code: KeyCode, ts_ms: u64 },
    /// Explicit cancel (e.g. focus lost through another path, user abort).
    Cancel,
    /// Focus/context changed; `context_id`/`revision` identify the new text field state.
    FocusChanged { context_id: u64, revision: u64 },
    /// Final transcription arrived from the worker.
    FinalReceived {
        session_id: u64,
        context_id: u64,
        revision: u64,
        text: String,
    },
    /// Periodic timer tick carrying the current timestamp.
    Timeout { ts_ms: u64 },
}

/// Actions produced by the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldAction {
    StartSession { context_id: u64, revision: u64 },
    StopSession,
    CancelSession,
    PassthroughKey(KeyEvent),
    Commit { text: String },
    DropStale { session_id: u64 },
}

/// Observable internal state (mostly for tests and diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldState {
    Idle,
    Pending { code: KeyCode, down_ts: u64 },
    Active { context_id: u64, revision: u64 },
    WaitingFinal { context_id: u64, revision: u64, stop_ts: u64 },
}

/// Hold-to-talk / toggle state machine. Deterministic and side-effect free.
#[derive(Debug, Clone)]
pub struct HoldToTalk {
    config: HoldConfig,
    state: HoldState,
    context_id: u64,
    revision: u64,
    trigger_down: bool,
    cancel_swallowed: bool,
}

impl HoldToTalk {
    pub fn new(config: HoldConfig) -> Self {
        HoldToTalk {
            config,
            state: HoldState::Idle,
            context_id: 0,
            revision: 0,
            trigger_down: false,
            cancel_swallowed: false,
        }
    }

    pub fn config(&self) -> &HoldConfig {
        &self.config
    }

    pub fn state(&self) -> HoldState {
        self.state
    }

    pub fn context(&self) -> (u64, u64) {
        (self.context_id, self.revision)
    }

    pub fn handle(&mut self, input: HoldInput) -> Vec<HoldAction> {
        let mut out = Vec::new();
        match input {
            HoldInput::KeyDown { code, ts_ms } => self.on_key_down(code, ts_ms, &mut out),
            HoldInput::KeyUp { code, ts_ms } => self.on_key_up(code, ts_ms, &mut out),
            HoldInput::Cancel => self.on_cancel(&mut out),
            HoldInput::FocusChanged {
                context_id,
                revision,
            } => self.on_focus_changed(context_id, revision, &mut out),
            HoldInput::FinalReceived {
                session_id,
                context_id,
                revision,
                text,
            } => self.on_final_received(session_id, context_id, revision, text, &mut out),
            HoldInput::Timeout { ts_ms } => self.on_timeout(ts_ms, &mut out),
        }
        out
    }

    fn on_key_down(&mut self, code: KeyCode, ts_ms: u64, out: &mut Vec<HoldAction>) {
        match self.state {
            HoldState::Idle => {
                if code == self.config.trigger_code {
                    match self.config.mode {
                        HoldMode::PushToTalk => {
                            self.trigger_down = true;
                            self.state = HoldState::Pending {
                                code,
                                down_ts: ts_ms,
                            };
                        }
                        HoldMode::Toggle => {
                            if !self.trigger_down {
                                self.trigger_down = true;
                                let (context_id, revision) = (self.context_id, self.revision);
                                self.state = HoldState::Active {
                                    context_id,
                                    revision,
                                };
                                out.push(HoldAction::StartSession {
                                    context_id,
                                    revision,
                                });
                            }
                        }
                    }
                } else {
                    if code == self.config.cancel_code {
                        self.cancel_swallowed = false;
                    }
                    out.push(HoldAction::PassthroughKey(KeyEvent {
                        code,
                        pressed: true,
                        ts_ms,
                    }));
                }
            }
            HoldState::Pending {
                code: pending_code, ..
            } => {
                if code == self.config.cancel_code {
                    self.cancel_swallowed = true;
                    self.cancel_current(out);
                } else if code == pending_code {
                    // Auto-repeat while waiting for the threshold: swallow.
                }
                // Other keys while holding the trigger are swallowed.
            }
            HoldState::Active {
                context_id,
                revision,
            } => {
                if code == self.config.cancel_code {
                    self.cancel_swallowed = true;
                    self.cancel_current(out);
                } else if self.config.mode == HoldMode::Toggle && code == self.config.trigger_code {
                    if !self.trigger_down {
                        self.trigger_down = true;
                        out.push(HoldAction::StopSession);
                        self.state = HoldState::WaitingFinal {
                            context_id,
                            revision,
                            stop_ts: ts_ms,
                        };
                    }
                }
                // Trigger repeats in push-to-talk mode and other keys are swallowed.
            }
            HoldState::WaitingFinal { .. } => {
                if code == self.config.cancel_code {
                    self.cancel_swallowed = true;
                    self.cancel_current(out);
                } else if code != self.config.trigger_code {
                    out.push(HoldAction::PassthroughKey(KeyEvent {
                        code,
                        pressed: true,
                        ts_ms,
                    }));
                }
            }
        }
    }

    fn on_key_up(&mut self, code: KeyCode, ts_ms: u64, out: &mut Vec<HoldAction>) {
        match self.state {
            HoldState::Idle => {
                if code == self.config.trigger_code {
                    self.trigger_down = false;
                } else if code == self.config.cancel_code && self.cancel_swallowed {
                    // The escape keydown was consumed as a cancel; swallow its release too.
                    self.cancel_swallowed = false;
                } else {
                    out.push(HoldAction::PassthroughKey(KeyEvent {
                        code,
                        pressed: false,
                        ts_ms,
                    }));
                }
            }
            HoldState::Pending {
                code: pending_code,
                down_ts,
            } => {
                if code == pending_code {
                    self.trigger_down = false;
                    let elapsed = ts_ms.saturating_sub(down_ts);
                    if elapsed >= self.config.threshold_ms {
                        // Threshold crossed before a timer tick arrived: start then stop.
                        let (context_id, revision) = (self.context_id, self.revision);
                        out.push(HoldAction::StartSession {
                            context_id,
                            revision,
                        });
                        out.push(HoldAction::StopSession);
                        self.state = HoldState::WaitingFinal {
                            context_id,
                            revision,
                            stop_ts: ts_ms,
                        };
                    } else {
                        // Short press: forward the key unchanged (down + up).
                        out.push(HoldAction::PassthroughKey(KeyEvent {
                            code: pending_code,
                            pressed: true,
                            ts_ms: down_ts,
                        }));
                        out.push(HoldAction::PassthroughKey(KeyEvent {
                            code: pending_code,
                            pressed: false,
                            ts_ms,
                        }));
                        self.state = HoldState::Idle;
                    }
                }
            }
            HoldState::Active {
                context_id,
                revision,
            } => {
                if code == self.config.trigger_code {
                    self.trigger_down = false;
                    if self.config.mode == HoldMode::PushToTalk {
                        out.push(HoldAction::StopSession);
                        self.state = HoldState::WaitingFinal {
                            context_id,
                            revision,
                            stop_ts: ts_ms,
                        };
                    }
                }
            }
            HoldState::WaitingFinal { .. } => {
                if code == self.config.trigger_code {
                    self.trigger_down = false;
                } else if code != self.config.cancel_code {
                    out.push(HoldAction::PassthroughKey(KeyEvent {
                        code,
                        pressed: false,
                        ts_ms,
                    }));
                }
            }
        }
    }

    fn on_cancel(&mut self, out: &mut Vec<HoldAction>) {
        self.on_explicit_cancel(out);
    }

    fn cancel_current(&mut self, out: &mut Vec<HoldAction>) {
        match self.state {
            HoldState::Active { .. } | HoldState::WaitingFinal { .. } => {
                out.push(HoldAction::CancelSession);
            }
            HoldState::Pending { .. } | HoldState::Idle => {}
        }
        self.state = HoldState::Idle;
        self.trigger_down = false;
    }

    fn on_explicit_cancel(&mut self, out: &mut Vec<HoldAction>) {
        self.cancel_swallowed = false;
        self.cancel_current(out);
    }

    fn on_focus_changed(&mut self, context_id: u64, revision: u64, out: &mut Vec<HoldAction>) {
        self.context_id = context_id;
        self.revision = revision;
        match self.state {
            HoldState::Active { .. } | HoldState::WaitingFinal { .. } => {
                // Never commit audio from the previous focus.
                self.cancel_current(out);
            }
            HoldState::Pending { .. } => {
                self.state = HoldState::Idle;
                self.trigger_down = false;
            }
            HoldState::Idle => {}
        }
    }

    fn on_final_received(
        &mut self,
        session_id: u64,
        context_id: u64,
        revision: u64,
        text: String,
        out: &mut Vec<HoldAction>,
    ) {
        match self.state {
            HoldState::WaitingFinal {
                context_id: started_context,
                revision: started_revision,
                ..
            } if context_id == started_context
                && revision == started_revision
                && context_id == self.context_id
                && revision == self.revision =>
            {
                self.state = HoldState::Idle;
                out.push(HoldAction::Commit { text });
            }
            _ => {
                out.push(HoldAction::DropStale { session_id });
            }
        }
    }

    fn on_timeout(&mut self, ts_ms: u64, out: &mut Vec<HoldAction>) {
        match self.state {
            HoldState::Pending { down_ts, .. } => {
                if ts_ms >= down_ts.saturating_add(self.config.threshold_ms) {
                    let (context_id, revision) = (self.context_id, self.revision);
                    self.state = HoldState::Active {
                        context_id,
                        revision,
                    };
                    out.push(HoldAction::StartSession {
                        context_id,
                        revision,
                    });
                }
            }
            HoldState::WaitingFinal { stop_ts, .. } => {
                if ts_ms >= stop_ts.saturating_add(self.config.final_timeout_ms) {
                    out.push(HoldAction::CancelSession);
                    self.state = HoldState::Idle;
                    self.trigger_down = false;
                }
            }
            HoldState::Idle | HoldState::Active { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIGGER: KeyCode = 100;
    const OTHER: KeyCode = 65;

    fn machine(mode: HoldMode) -> HoldToTalk {
        HoldToTalk::new(HoldConfig {
            trigger_code: TRIGGER,
            mode,
            ..Default::default()
        })
    }

    fn start_session(ctx: u64, rev: u64) -> HoldAction {
        HoldAction::StartSession {
            context_id: ctx,
            revision: rev,
        }
    }

    #[test]
    fn threshold_starts_session_only_when_reached() {
        let mut m = machine(HoldMode::PushToTalk);
        assert!(m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 1000
        })
        .is_empty());
        assert_eq!(
            m.state(),
            HoldState::Pending {
                code: TRIGGER,
                down_ts: 1000
            }
        );
        // One millisecond short of the 320ms threshold.
        assert!(m.handle(HoldInput::Timeout { ts_ms: 1319 }).is_empty());
        assert!(matches!(m.state(), HoldState::Pending { .. }));
        let actions = m.handle(HoldInput::Timeout { ts_ms: 1320 });
        assert_eq!(actions, vec![start_session(0, 0)]);
        assert_eq!(
            m.state(),
            HoldState::Active {
                context_id: 0,
                revision: 0
            }
        );
        // Released -> stop and wait for final.
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 1500,
        });
        assert_eq!(actions, vec![HoldAction::StopSession]);
        assert_eq!(
            m.state(),
            HoldState::WaitingFinal {
                context_id: 0,
                revision: 0,
                stop_ts: 1500
            }
        );
    }

    #[test]
    fn short_press_passes_key_through_unchanged() {
        let mut m = machine(HoldMode::PushToTalk);
        assert!(m
            .handle(HoldInput::KeyDown {
                code: TRIGGER,
                ts_ms: 10
            })
            .is_empty());
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 100,
        });
        assert_eq!(
            actions,
            vec![
                HoldAction::PassthroughKey(KeyEvent {
                    code: TRIGGER,
                    pressed: true,
                    ts_ms: 10
                }),
                HoldAction::PassthroughKey(KeyEvent {
                    code: TRIGGER,
                    pressed: false,
                    ts_ms: 100
                }),
            ]
        );
        assert_eq!(m.state(), HoldState::Idle);
    }

    #[test]
    fn short_press_boundary_is_strictly_below_threshold() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 319,
        });
        assert!(actions
            .iter()
            .all(|a| matches!(a, HoldAction::PassthroughKey(_))));

        // Exactly at the threshold counts as a hold.
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 320,
        });
        assert_eq!(actions, vec![start_session(0, 0), HoldAction::StopSession]);
        assert!(matches!(m.state(), HoldState::WaitingFinal { .. }));
    }

    #[test]
    fn release_after_threshold_without_timeout_starts_and_stops() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 500,
        });
        assert_eq!(actions, vec![start_session(0, 0), HoldAction::StopSession]);
    }

    #[test]
    fn key_repeat_while_active_is_ignored() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        assert!(m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 50
        })
        .is_empty());
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        assert!(matches!(m.state(), HoldState::Active { .. }));
        // Repeats of the trigger (and unrelated keys) produce no actions.
        assert!(m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 400
        })
        .is_empty());
        assert!(m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 480
        })
        .is_empty());
        assert!(m.handle(HoldInput::KeyDown {
            code: OTHER,
            ts_ms: 490
        })
        .is_empty());
        let actions = m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 600,
        });
        assert_eq!(actions, vec![HoldAction::StopSession]);
    }

    #[test]
    fn escape_cancels_without_commit() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        let actions = m.handle(HoldInput::KeyDown {
            code: KEY_ESCAPE,
            ts_ms: 400,
        });
        assert_eq!(actions, vec![HoldAction::CancelSession]);
        assert_eq!(m.state(), HoldState::Idle);
        assert!(m
            .handle(HoldInput::KeyUp {
                code: KEY_ESCAPE,
                ts_ms: 420
            })
            .is_empty());
        // A late final is dropped, never committed.
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 1,
            context_id: 0,
            revision: 0,
            text: "late".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 1 }]);
    }

    #[test]
    fn escape_while_pending_returns_to_idle_without_passthrough() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        assert!(m
            .handle(HoldInput::KeyDown {
                code: KEY_ESCAPE,
                ts_ms: 100
            })
            .is_empty());
        assert_eq!(m.state(), HoldState::Idle);
        assert!(m
            .handle(HoldInput::Timeout { ts_ms: 1000 })
            .is_empty());
    }

    #[test]
    fn explicit_cancel_stops_session() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        assert_eq!(m.handle(HoldInput::Cancel), vec![HoldAction::CancelSession]);
        assert_eq!(m.state(), HoldState::Idle);
        // Cancel in idle does nothing.
        assert!(m.handle(HoldInput::Cancel).is_empty());
    }

    #[test]
    fn focus_change_cancels_active_session() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::FocusChanged {
            context_id: 7,
            revision: 3,
        });
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        assert_eq!(
            m.handle(HoldInput::Timeout { ts_ms: 320 }),
            vec![start_session(7, 3)]
        );
        let actions = m.handle(HoldInput::FocusChanged {
            context_id: 8,
            revision: 1,
        });
        assert_eq!(actions, vec![HoldAction::CancelSession]);
        assert_eq!(m.state(), HoldState::Idle);
        assert_eq!(m.context(), (8, 1));
        // Key release after focus change produces nothing.
        assert!(m
            .handle(HoldInput::KeyUp {
                code: TRIGGER,
                ts_ms: 500
            })
            .is_empty());
        // Final tied to the old focus is dropped.
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 4,
            context_id: 7,
            revision: 3,
            text: "old focus".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 4 }]);
    }

    #[test]
    fn stale_final_after_focus_switch_is_dropped_not_committed() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::FocusChanged {
            context_id: 7,
            revision: 3,
        });
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        assert_eq!(
            m.handle(HoldInput::Timeout { ts_ms: 320 }),
            vec![start_session(7, 3)]
        );
        assert_eq!(
            m.handle(HoldInput::KeyUp {
                code: TRIGGER,
                ts_ms: 600
            }),
            vec![HoldAction::StopSession]
        );
        // Focus moves before the final arrives.
        let actions = m.handle(HoldInput::FocusChanged {
            context_id: 8,
            revision: 4,
        });
        assert_eq!(actions, vec![HoldAction::CancelSession]);
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 9,
            context_id: 7,
            revision: 3,
            text: "stale text".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 9 }]);
        assert_eq!(m.state(), HoldState::Idle);
    }

    #[test]
    fn mismatched_revision_final_is_dropped_and_matching_final_commits() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::FocusChanged {
            context_id: 2,
            revision: 10,
        });
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 500,
        });
        // Wrong revision for the same context.
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 1,
            context_id: 2,
            revision: 9,
            text: "wrong revision".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 1 }]);

        // New attempt succeeds with the matching final.
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 1000,
        });
        m.handle(HoldInput::Timeout { ts_ms: 1320 });
        m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 1500,
        });
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 2,
            context_id: 2,
            revision: 10,
            text: "你好".into(),
        });
        assert_eq!(
            actions,
            vec![HoldAction::Commit {
                text: "你好".into()
            }]
        );
        assert_eq!(m.state(), HoldState::Idle);
    }

    #[test]
    fn final_timeout_discards_and_cancels() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        m.handle(HoldInput::KeyUp {
            code: TRIGGER,
            ts_ms: 1000,
        });
        assert!(m.handle(HoldInput::Timeout { ts_ms: 3999 }).is_empty());
        assert!(matches!(m.state(), HoldState::WaitingFinal { .. }));
        let actions = m.handle(HoldInput::Timeout { ts_ms: 4000 });
        assert_eq!(actions, vec![HoldAction::CancelSession]);
        assert_eq!(m.state(), HoldState::Idle);
        // Final that arrives after the timeout is stale.
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 5,
            context_id: 0,
            revision: 0,
            text: "too late".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 5 }]);
    }

    #[test]
    fn toggle_mode_starts_and_stops_on_presses() {
        let mut m = machine(HoldMode::Toggle);
        m.handle(HoldInput::FocusChanged {
            context_id: 3,
            revision: 1,
        });

        // First press starts immediately (no threshold wait).
        let actions = m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 100,
        });
        assert_eq!(actions, vec![start_session(3, 1)]);
        assert_eq!(
            m.state(),
            HoldState::Active {
                context_id: 3,
                revision: 1
            }
        );
        // Auto-repeat while the key is still held is ignored, and so is the release.
        assert!(m
            .handle(HoldInput::KeyDown {
                code: TRIGGER,
                ts_ms: 120
            })
            .is_empty());
        assert!(m
            .handle(HoldInput::KeyDown {
                code: TRIGGER,
                ts_ms: 160
            })
            .is_empty());
        assert!(m
            .handle(HoldInput::KeyUp {
                code: TRIGGER,
                ts_ms: 180
            })
            .is_empty());
        assert!(matches!(m.state(), HoldState::Active { .. }));

        // Second fresh press stops.
        let actions = m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 500,
        });
        assert_eq!(actions, vec![HoldAction::StopSession]);
        assert!(matches!(m.state(), HoldState::WaitingFinal { .. }));
        assert!(m
            .handle(HoldInput::KeyUp {
                code: TRIGGER,
                ts_ms: 560
            })
            .is_empty());
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 20,
            context_id: 3,
            revision: 1,
            text: "切换模式".into(),
        });
        assert_eq!(
            actions,
            vec![HoldAction::Commit {
                text: "切换模式".into()
            }]
        );
    }

    #[test]
    fn toggle_mode_repeat_before_release_does_not_stop_session() {
        let mut m = machine(HoldMode::Toggle);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        // Holding the key generates repeat KeyDown events; none may toggle again.
        for ts in [40u64, 80, 120, 160] {
            assert!(m
                .handle(HoldInput::KeyDown {
                    code: TRIGGER,
                    ts_ms: ts
                })
                .is_empty());
        }
        assert!(matches!(m.state(), HoldState::Active { .. }));
    }

    #[test]
    fn toggle_mode_timeout_does_not_start() {
        let mut m = machine(HoldMode::Toggle);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        assert!(m
            .handle(HoldInput::Timeout { ts_ms: 10000 })
            .is_empty());
        assert!(matches!(m.state(), HoldState::Active { .. }));
    }

    #[test]
    fn non_trigger_keys_pass_through_when_idle() {
        let mut m = machine(HoldMode::PushToTalk);
        assert_eq!(
            m.handle(HoldInput::KeyDown {
                code: OTHER,
                ts_ms: 5
            }),
            vec![HoldAction::PassthroughKey(KeyEvent {
                code: OTHER,
                pressed: true,
                ts_ms: 5
            })]
        );
        assert_eq!(
            m.handle(HoldInput::KeyUp {
                code: OTHER,
                ts_ms: 15
            }),
            vec![HoldAction::PassthroughKey(KeyEvent {
                code: OTHER,
                pressed: false,
                ts_ms: 15
            })]
        );
    }

    #[test]
    fn final_before_stop_is_dropped_stale() {
        let mut m = machine(HoldMode::PushToTalk);
        m.handle(HoldInput::KeyDown {
            code: TRIGGER,
            ts_ms: 0,
        });
        m.handle(HoldInput::Timeout { ts_ms: 320 });
        let actions = m.handle(HoldInput::FinalReceived {
            session_id: 77,
            context_id: 0,
            revision: 0,
            text: "premature".into(),
        });
        assert_eq!(actions, vec![HoldAction::DropStale { session_id: 77 }]);
        assert!(matches!(m.state(), HoldState::Active { .. }));
    }
}

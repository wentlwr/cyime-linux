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

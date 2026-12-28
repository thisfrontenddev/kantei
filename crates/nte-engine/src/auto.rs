//! Automatic capture: record whenever the game runs, without being asked.
//!
//! [`Auto`] only decides. The engine looks at the machine, asks what to do and
//! does it, which keeps these rules testable without a game or administrator
//! rights.
//!
//! The rules, with the setting on:
//!
//! - the game starts: start a capture;
//! - the game exits: stop the capture this started (one session per game run);
//! - the user stops that capture while the game still runs: leave it stopped
//!   until the game restarts or the setting is switched on again;
//! - that capture ends on its own (the network adapter went away): try again
//!   after a pause;
//! - a capture the user started by hand is never stopped from here.

use serde::Serialize;
use ts_rs::TS;

/// Pause after a start that failed or a capture that ended on its own.
const RETRY_AFTER_US: i64 = 15_000_000;

/// What the engine saw when it last looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    pub now_us: i64,
    /// The setting is on.
    pub enabled: bool,
    /// This process may open a capture (it has administrator rights).
    pub can_capture: bool,
    pub game_running: bool,
    /// Session id of the capture running now, if any.
    pub live_session: Option<i64>,
    /// The last capture ended on its own instead of being stopped.
    pub ended_with_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Nothing,
    Start,
    Stop,
}

/// Where automatic capture stands, for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AutoState {
    /// The setting is off.
    Off,
    /// The setting is on but this process cannot capture.
    NeedsAdmin,
    WaitingForGame,
    /// A capture started from here is running.
    Capturing,
    /// A capture the user started is running; it is left alone.
    ManualCapture,
    /// The user stopped the capture; nothing starts until the game restarts.
    Paused,
    /// The game runs and a start is due or being retried.
    Starting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoCaptureStatus {
    pub enabled: bool,
    pub state: AutoState,
    /// Why the last automatic start failed, while it is being retried.
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Auto {
    /// Session id of the capture started from here, while it should be running.
    started: Option<i64>,
    /// The user stopped that capture during this run of the game.
    held_off: bool,
    /// No start before this time.
    retry_at_us: Option<i64>,
    /// Why the last start failed.
    pub error: Option<String>,
    /// The app is closing: start nothing more.
    pub closing: bool,
}

impl Auto {
    pub fn decide(&mut self, look: Look) -> Action {
        if !look.enabled || self.closing {
            let closing = self.closing;
            *self = Self {
                closing,
                ..Self::default()
            };
            return Action::Nothing;
        }
        if !look.game_running {
            self.held_off = false;
            self.retry_at_us = None;
            self.error = None;
            return match self.started.take() {
                Some(id) if look.live_session == Some(id) => Action::Stop,
                _ => Action::Nothing,
            };
        }
        if let Some(id) = self.started {
            if look.live_session == Some(id) {
                return Action::Nothing;
            }
            // The capture started from here is gone while the game still runs.
            self.started = None;
            if look.ended_with_error {
                self.retry_at_us = Some(look.now_us + RETRY_AFTER_US);
            } else {
                self.held_off = true;
            }
        }
        let waiting = self.retry_at_us.is_some_and(|at| look.now_us < at);
        if look.live_session.is_some() || !look.can_capture || self.held_off || waiting {
            return Action::Nothing;
        }
        Action::Start
    }

    /// The start asked for by [`Auto::decide`] worked.
    pub fn started(&mut self, session: i64) {
        self.started = Some(session);
        self.retry_at_us = None;
        self.error = None;
    }

    /// The capture `from` was ended and goes on as `to`, on another network
    /// connection: it stays automatic if it was.
    pub fn moved(&mut self, from: i64, to: i64) {
        if self.started == Some(from) {
            self.started = Some(to);
        }
    }

    /// The start asked for by [`Auto::decide`] failed.
    pub fn start_failed(&mut self, now_us: i64, error: String) {
        self.retry_at_us = Some(now_us + RETRY_AFTER_US);
        self.error = Some(error);
    }

    /// Describe the situation after [`Auto::decide`] and its action.
    pub fn status(&self, look: Look) -> AutoCaptureStatus {
        let state = if !look.enabled {
            AutoState::Off
        } else if let Some(live) = look.live_session {
            if self.started == Some(live) {
                AutoState::Capturing
            } else {
                AutoState::ManualCapture
            }
        } else if !look.can_capture {
            AutoState::NeedsAdmin
        } else if !look.game_running {
            AutoState::WaitingForGame
        } else if self.held_off {
            AutoState::Paused
        } else {
            AutoState::Starting
        };
        AutoCaptureStatus {
            enabled: look.enabled,
            state,
            error: (state == AutoState::Starting)
                .then(|| self.error.clone())
                .flatten(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Look = Look {
        now_us: 0,
        enabled: true,
        can_capture: true,
        game_running: false,
        live_session: None,
        ended_with_error: false,
    };

    fn state(auto: &Auto, look: Look) -> AutoState {
        auto.status(look).state
    }

    #[test]
    fn follows_the_game_from_start_to_exit() {
        let mut auto = Auto::default();
        assert_eq!(auto.decide(ON), Action::Nothing);
        assert_eq!(state(&auto, ON), AutoState::WaitingForGame);

        let running = Look {
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(running), Action::Start);
        auto.started(7);
        let capturing = Look {
            live_session: Some(7),
            ..running
        };
        assert_eq!(auto.decide(capturing), Action::Nothing);
        assert_eq!(state(&auto, capturing), AutoState::Capturing);

        // The game exits: the capture started here is stopped, once.
        let exited = Look {
            game_running: false,
            ..capturing
        };
        assert_eq!(auto.decide(exited), Action::Stop);
        assert_eq!(auto.decide(ON), Action::Nothing);
        // And the next run of the game is recorded again.
        assert_eq!(auto.decide(running), Action::Start);
    }

    #[test]
    fn a_moved_capture_stays_what_it_was() {
        let running = Look {
            game_running: true,
            ..ON
        };
        let live = |session| Look {
            live_session: Some(session),
            ..running
        };
        let mut auto = Auto::default();
        auto.started(7);
        auto.moved(7, 8);
        assert_eq!(auto.decide(live(8)), Action::Nothing);
        assert_eq!(state(&auto, live(8)), AutoState::Capturing);

        // One the user started is still not ours to stop.
        let mut manual = Auto::default();
        manual.moved(7, 8);
        assert_eq!(state(&manual, live(8)), AutoState::ManualCapture);
    }

    #[test]
    fn does_nothing_while_off_or_without_rights() {
        let mut auto = Auto::default();
        let off = Look {
            enabled: false,
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(off), Action::Nothing);
        assert_eq!(state(&auto, off), AutoState::Off);

        let no_rights = Look {
            can_capture: false,
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(no_rights), Action::Nothing);
        assert_eq!(state(&auto, no_rights), AutoState::NeedsAdmin);
    }

    #[test]
    fn a_capture_the_user_stopped_stays_stopped_until_the_game_restarts() {
        let mut auto = Auto::default();
        let running = Look {
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(running), Action::Start);
        auto.started(3);
        // The user presses Stop: no live session, no error.
        assert_eq!(auto.decide(running), Action::Nothing);
        assert_eq!(state(&auto, running), AutoState::Paused);
        assert_eq!(auto.decide(running), Action::Nothing);

        // Game exits and starts again.
        assert_eq!(auto.decide(ON), Action::Nothing);
        assert_eq!(auto.decide(running), Action::Start);
    }

    #[test]
    fn switching_the_setting_off_and_on_ends_the_pause() {
        let mut auto = Auto::default();
        let running = Look {
            game_running: true,
            ..ON
        };
        auto.decide(running);
        auto.started(3);
        assert_eq!(auto.decide(running), Action::Nothing);
        let off = Look {
            enabled: false,
            ..running
        };
        assert_eq!(auto.decide(off), Action::Nothing);
        assert_eq!(auto.decide(running), Action::Start);
    }

    #[test]
    fn a_capture_that_ended_on_its_own_is_retried_after_a_pause() {
        let mut auto = Auto::default();
        let running = Look {
            game_running: true,
            ..ON
        };
        auto.decide(running);
        auto.started(3);
        let failed = Look {
            ended_with_error: true,
            ..running
        };
        assert_eq!(auto.decide(failed), Action::Nothing);
        assert_eq!(state(&auto, failed), AutoState::Starting);
        let later = Look {
            now_us: RETRY_AFTER_US,
            ..failed
        };
        assert_eq!(auto.decide(later), Action::Start);
    }

    #[test]
    fn a_failed_start_is_retried_after_a_pause_and_reported() {
        let mut auto = Auto::default();
        let running = Look {
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(running), Action::Start);
        auto.start_failed(0, "no network adapter".to_owned());
        assert_eq!(auto.decide(running), Action::Nothing);
        assert_eq!(
            auto.status(running).error.as_deref(),
            Some("no network adapter")
        );
        let later = Look {
            now_us: RETRY_AFTER_US,
            ..running
        };
        assert_eq!(auto.decide(later), Action::Start);
        auto.started(4);
        assert_eq!(auto.status(later).error, None);
    }

    #[test]
    fn a_capture_started_by_hand_is_left_alone() {
        let mut auto = Auto::default();
        let manual = Look {
            game_running: true,
            live_session: Some(9),
            ..ON
        };
        assert_eq!(auto.decide(manual), Action::Nothing);
        assert_eq!(state(&auto, manual), AutoState::ManualCapture);
        // The game exits: the capture is not this one's to stop.
        let exited = Look {
            game_running: false,
            ..manual
        };
        assert_eq!(auto.decide(exited), Action::Nothing);
    }

    #[test]
    fn nothing_starts_once_the_app_is_closing() {
        let mut auto = Auto {
            closing: true,
            ..Auto::default()
        };
        let running = Look {
            game_running: true,
            ..ON
        };
        assert_eq!(auto.decide(running), Action::Nothing);
        assert!(auto.closing);
    }
}

//! The "talking to the cloud" cover's timing and failure text (`cloud_busy.gd`); the UI draws it, this decides how long it stays and what a failure says.

use super::Out;

pub const MIN_COVER_VISIBLE_SEC: f64 = 0.45;
pub const GENERIC_FAILURE: &str = "Couldn't reach the cloud. Check your connection and try again.";

pub struct Busy {
    shown_at: f64,
    cover: bool,
    ended: bool,
}

impl Busy {
    /// A full-screen cover that stays up at least `MIN_COVER_VISIBLE_SEC`, so a fast reply doesn't flash.
    pub fn cover(now: f64) -> Busy {
        Busy { shown_at: now, cover: true, ended: false }
    }

    /// A small inline note that goes away the moment the call ends.
    pub fn ambient(now: f64) -> Busy {
        Busy { shown_at: now, cover: false, ended: false }
    }

    pub fn showing(&self) -> bool {
        !self.ended
    }

    /// Ends the busy state and returns how many more seconds the UI should keep the cover up first.
    pub fn end(&mut self, now: f64) -> f64 {
        if self.ended {
            return 0.0;
        }
        self.ended = true;
        if self.cover { (MIN_COVER_VISIBLE_SEC - (now - self.shown_at)).max(0.0) } else { 0.0 }
    }
}

/// The one place a failed reply becomes player-facing text; empty when it succeeded.
pub fn failure_text(r: &Out) -> String {
    if r.ok {
        return String::new();
    }
    let reported = r.error.trim();
    if reported.is_empty() { GENERIC_FAILURE.into() } else { reported.into() }
}

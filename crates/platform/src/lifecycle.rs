//! App lifecycle as one event: the app flushes saves on the "going away" ones and pauses audio.

use winit::event::WindowEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    FocusLost,
    FocusGained,
    Hidden,
    Shown,
    Paused,
    Resumed,
    Closing,
}

impl Lifecycle {
    /// True when the app may be killed next, so unsaved state must be written now.
    pub fn should_flush(self) -> bool {
        matches!(self, Self::FocusLost | Self::Hidden | Self::Paused | Self::Closing)
    }
}

pub fn translate_window_event(ev: &WindowEvent) -> Option<Lifecycle> {
    Some(match ev {
        WindowEvent::Focused(false) => Lifecycle::FocusLost,
        WindowEvent::Focused(true) => Lifecycle::FocusGained,
        WindowEvent::Occluded(true) => Lifecycle::Hidden,
        WindowEvent::Occluded(false) => Lifecycle::Shown,
        WindowEvent::CloseRequested | WindowEvent::Destroyed => Lifecycle::Closing,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_away_events_flush() {
        assert_eq!(translate_window_event(&WindowEvent::Focused(false)), Some(Lifecycle::FocusLost));
        assert!(Lifecycle::Closing.should_flush());
        assert!(!Lifecycle::Resumed.should_flush());
        assert_eq!(translate_window_event(&WindowEvent::RedrawRequested), None);
    }
}

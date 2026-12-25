//! Tells when a warning's condition starts, so that it sounds once, not on every tick or flicker.

#[derive(Default)]
pub struct Once {
    clear_s: Option<f64>,
}

impl Once {
    pub fn step(&mut self, on: bool, dt_s: f64, rearm_s: f64) -> bool {
        let fires = on && self.clear_s.is_some_and(|clear_s| clear_s > 0.0 && clear_s >= rearm_s);
        self.clear_s = Some(match (on, self.clear_s) {
            (true, _) => 0.0,
            (false, None) => f64::INFINITY,
            (false, Some(clear_s)) => clear_s + dt_s,
        });
        fires
    }
}

#[derive(Default)]
pub struct Alerts {
    pub wrong_way: Once,
    pub low_hp: Once,
    pub overheating: Once,
}

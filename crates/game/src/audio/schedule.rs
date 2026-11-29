//! Pure timing maths for the interactive music loop (`music_schedule.gd`): when each 8-bar segment must start so seams line up.

pub const BEATS_PER_BAR: f64 = 4.0;
pub const LEAD_IN_BARS: f64 = 4.0;
pub const MAIN_LOOP_BARS: f64 = 8.0;
const EPS: f64 = 0.001;

pub fn sec_per_bar(bpm: f64) -> f64 {
    (60.0 / bpm) * BEATS_PER_BAR
}

pub fn lead_in_sec(bpm: f64) -> f64 {
    sec_per_bar(bpm) * LEAD_IN_BARS
}

pub fn loop_body_sec(bpm: f64) -> f64 {
    sec_per_bar(bpm) * MAIN_LOOP_BARS
}

/// When the incoming song's voice must start so its lead-in ends exactly at the handoff.
pub fn fire_start(next_handoff: f64, incoming_bpm: f64) -> f64 {
    next_handoff - lead_in_sec(incoming_bpm)
}

pub fn should_fire(now: f64, start: f64) -> bool {
    now >= start
}

/// How far past `start` we are, clamped into the lead-in so a late start never skips into the loop.
pub fn late_by(now: f64, start: f64, incoming_bpm: f64) -> f64 {
    (now - start).clamp(0.0, lead_in_sec(incoming_bpm) - EPS)
}

pub fn advance_handoff(next_handoff: f64, launched_bpm: f64) -> f64 {
    next_handoff + loop_body_sec(launched_bpm)
}

pub fn seed_handoff(play_now: f64, bpm: f64) -> f64 {
    play_now + lead_in_sec(bpm) + loop_body_sec(bpm)
}

/// After a stall, skips whole loop bodies until the handoff is ahead of `now`, dropping the missed re-triggers.
pub fn catch_up(next_handoff: f64, now: f64, bpm: f64) -> f64 {
    let mut nh = next_handoff;
    while now > nh {
        nh = advance_handoff(nh, bpm);
    }
    nh
}

//! Where each frame's time went, for the debug log and the `--spikes` report.

use super::wheel::SentForce;
use super::Player;
use crate::present;

pub(super) struct FrameTimes {
    pub(super) period_ms: f64,
    pub(super) prev_body_ms: f64,
    pub(super) slept_ms: f64,
    pub(super) pre_ms: f64,
    pub(super) frame_ms: f64,
    pub(super) draw_ms: f64,
    pub(super) present: present::Timing,
}

impl FrameTimes {
    fn outside_ms(&self) -> f64 {
        self.period_ms - self.prev_body_ms - self.slept_ms - self.pre_ms
    }

    pub(super) fn is_spike(&self) -> bool {
        self.frame_ms > 25.0 || self.period_ms > 25.0
    }
}

fn spike_line(tick: i64, t: &FrameTimes, ffb: &SentForce) -> String {
    format!(
        "spike tick {} period {:.1} ms (slept {:.1}, input {:.1}, outside the frame {:.1}, force feedback send {:.1}) frame {:.1} ms (sim and prepare {:.1}, draw+present {:.1} = encode {:.1} + acquire {:.1} + submit {:.1} + present {:.1} + other {:.1})",
        tick,
        t.period_ms,
        t.slept_ms,
        t.pre_ms,
        t.outside_ms(),
        ffb.send_ms,
        t.frame_ms,
        t.frame_ms - t.draw_ms,
        t.draw_ms,
        t.present.draw_ms,
        t.present.wait_ms,
        t.present.submit_ms,
        t.present.present_ms,
        t.draw_ms - t.present.draw_ms - t.present.wait_ms - t.present.submit_ms - t.present.present_ms
    )
}

impl Player {
    pub(super) fn log_frame(&mut self, t: &FrameTimes, ffb: &SentForce) {
        let Some(play) = &self.first.play else { return };
        let look_yaw = play.game.chase.as_ref().map_or(0.0, |c| c.look_yaw());
        let speed_kmh = play.game.car.vehicle.linear_velocity.length() * 3.6;
        self.log.line(format_args!(
            "frame tick={} period_ms={:.1} speed_kmh={:.1} menu={} wheel={} steer={:+.3} thr={:.2} brk={:.2} car_steer_deg={:+.1} rack_nm={:+.2} fade={:.2} smoothed={:+.3} ffb={:+.3} spring={:.2} look_yaw={:+.3} look_stick={:+.2} mouse=({:.0},{:.0}) mouse_dx={:+.1} mouse_moves={} slept_ms={:.1} pre_ms={:.1} ffb_ms={:.1} outside_ms={:.1} alpha={:.2}",
            play.game.tick_no,
            t.period_ms,
            speed_kmh,
            play.game.menu_up,
            self.wheel_drives(),
            self.wheel.steer(),
            self.wheel.throttle(),
            self.wheel.brake(),
            play.game.car.vehicle.params.iter().zip(&play.game.car.vehicle.wheels).find(|(p, _)| p.steers).map_or(0.0, |(_, w)| w.steering.to_degrees()),
            play.game.car.rack.torque,
            self.feel.fade(),
            self.feel.smoothed(),
            ffb.force,
            ffb.spring,
            look_yaw,
            play.game.look_stick,
            self.mouse_pos[0],
            self.mouse_pos[1],
            std::mem::take(&mut self.mouse_dx_sum),
            std::mem::take(&mut self.mouse_moves),
            t.slept_ms,
            t.pre_ms,
            ffb.send_ms,
            t.outside_ms(),
            play.alpha,
        ));
        self.log.flush();
    }

    pub(super) fn print_spike(&self, t: &FrameTimes, ffb: &SentForce) {
        let Some(play) = &self.first.play else { return };
        eprintln!("{}", spike_line(play.game.tick_no, t, ffb));
    }
}

#[cfg(test)]
mod spike_tests {
    use super::*;

    #[test]
    fn a_long_stall_is_reported_at_its_full_length_with_the_time_outside_the_frame() {
        let t = FrameTimes { period_ms: 2000.0, prev_body_ms: 400.0, slept_ms: 5.0, pre_ms: 1.0, frame_ms: 8.0, draw_ms: 3.0, present: Default::default() };
        assert!(t.is_spike());
        let line = spike_line(7, &t, &SentForce { force: 0.0, spring: 0.0, send_ms: 0.0 });
        assert!(line.contains("period 2000.0 ms"), "{line}");
        assert!(line.contains("outside the frame 1594.0"), "{line}");
    }
}

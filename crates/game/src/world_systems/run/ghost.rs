//! Fake physics for the pace ghost: it only dresses the pace's point on the racing line with suspension, body lean and a little drift.

const G: f32 = 9.81;
/// How far a wheel moves in its arch from rest.
const TRAVEL_M: f32 = 0.15;
const MIN_SPEED: f32 = 5.0;
const STEP_S: f32 = 1.0 / 60.0;
/// How quickly the drift angle builds and fades.
const DRIFT_EASE_S: f32 = 0.25;

/// What the pace is doing this moment. `yaw` is about +y from -z (left positive), as are `yaw_rate` and drift.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    pub at: [f32; 2],
    pub yaw: f32,
    pub yaw_rate: f32,
    pub speed: f32,
    pub accel: f32,
    /// The pace car's cornering limit, in g.
    pub grip: f32,
    /// The slip angle of peak grip on the surface under it.
    pub max_drift: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Tune {
    pub spring_hz: f32,
    pub damping: f32,
    pub roll_per_g: f32,
    pub pitch_per_g: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    x: f32,
    v: f32,
    target: f32,
}

impl Spring {
    // Damping against the target's own speed means a steady climb is followed without sagging behind.
    fn step(&mut self, target: f32, dt: f32, t: Tune) {
        let w = std::f32::consts::TAU * t.spring_hz;
        let tv = (target - self.target) / dt;
        self.target = target;
        self.v += (w * w * (target - self.x) + 2.0 * t.damping * w * (tv - self.v)) * dt;
        self.x += self.v * dt;
    }
}

#[derive(Clone, Debug, Default)]
pub struct GhostBody {
    height: Spring,
    pitch: Spring,
    roll: Spring,
    drift: f32,
    spin: f32,
    started: bool,
}

/// The drawn ghost: body `pose` (basis columns then origin, the origin's y being the ground under the model's middle) and each wheel's hub height shift.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub pose: [f32; 12],
    pub lift: Vec<f32>,
    pub steer: f32,
    pub spin: f32,
}

impl GhostBody {
    /// Moves on `dt` seconds (0 holds still). `wheels` are the hubs in car space, forward being -z.
    pub fn step(&mut self, dt: f32, m: Motion, wheels: &[[f32; 3]], radius: f32, ground: impl Fn(f32, f32) -> f32, t: Tune) -> Drawn {
        let moving = m.speed > MIN_SPEED;
        let usage = if moving { (m.speed * m.yaw_rate / (m.grip.max(0.1) * G)).clamp(-1.0, 1.0) } else { 0.0 };
        self.drift += (usage * m.max_drift - self.drift) * (1.0 - (-dt / DRIFT_EASE_S).exp());
        let yaw = m.yaw + self.drift;
        let (s, c) = yaw.sin_cos();
        let under: Vec<f32> = wheels.iter().map(|w| ground(m.at[0] + w[0] * c + w[2] * s, m.at[1] - w[0] * s + w[2] * c)).collect();
        // The plane through the ground under the wheels: mean height, and its slope fore-aft and across.
        let n = wheels.len().max(1) as f32;
        let mean = if wheels.is_empty() { ground(m.at[0], m.at[1]) } else { under.iter().sum::<f32>() / n };
        let slope = |axis: usize| {
            let (num, den) = wheels.iter().zip(&under).fold((0.0, 0.0), |(a, b), (w, h)| (a + w[axis] * (h - mean), b + w[axis] * w[axis]));
            if den > 1e-6 { (num / den).clamp(-0.7, 0.7) } else { 0.0 }
        };
        let pitch = (-slope(2)).atan() + t.pitch_per_g * m.accel / G;
        let roll = slope(0).atan() - t.roll_per_g * m.speed * m.yaw_rate / G;
        if !self.started {
            let at = |x| Spring { x, v: 0.0, target: x };
            (self.height, self.pitch, self.roll, self.started) = (at(mean), at(pitch), at(roll), true);
        }
        let steps = (dt / STEP_S).ceil() as usize;
        let from = (self.height.target, self.pitch.target, self.roll.target);
        for i in 1..=steps {
            let f = i as f32 / steps as f32;
            let h = dt / steps as f32;
            self.height.step(from.0 + (mean - from.0) * f, h, t);
            self.pitch.step(from.1 + (pitch - from.1) * f, h, t);
            self.roll.step(from.2 + (roll - from.2) * f, h, t);
        }
        self.spin -= m.speed * dt / radius.max(0.1);
        self.spin %= std::f32::consts::TAU;
        let (sp, cp) = self.pitch.x.sin_cos();
        let (sr, cr) = self.roll.x.sin_cos();
        // Ry(yaw) · Rx(pitch) · Rz(roll)
        let x = [c * cr + s * sp * sr, cp * sr, -s * cr + c * sp * sr];
        let y = [-c * sr + s * sp * cr, cp * cr, s * sr + c * sp * cr];
        let z = [s * cp, -sp, c * cp];
        let lift = wheels.iter().zip(&under).map(|(w, h)| (h - (self.height.x + w[0] * sr - w[2] * sp)).clamp(-TRAVEL_M, TRAVEL_M)).collect();
        let wheelbase = wheels.iter().fold(0.0f32, |a, w| a.max(w[2].abs())) * 2.0;
        let turn = if moving { (wheelbase * m.yaw_rate / m.speed).atan() } else { 0.0 };
        let pose = [x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2], m.at[0], self.height.x, m.at[1]];
        Drawn { pose, lift, steer: turn - self.drift, spin: self.spin }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Tune = Tune { spring_hz: 2.0, damping: 0.35, roll_per_g: 0.08, pitch_per_g: 0.04 };
    const WHEELS: [[f32; 3]; 4] = [[-0.8, 0.0, -1.3], [0.8, 0.0, -1.3], [-0.8, 0.0, 1.3], [0.8, 0.0, 1.3]];

    fn run(body: &mut GhostBody, m: Motion, ground: impl Fn(f32, f32) -> f32 + Copy) -> Drawn {
        let mut out = body.step(0.0, m, &WHEELS, 0.3, ground, T);
        for _ in 0..180 {
            out = body.step(STEP_S, m, &WHEELS, 0.3, ground, T);
        }
        out
    }

    #[test]
    fn a_left_corner_drifts_nose_in_within_the_limit_leans_out_and_countersteers() {
        let m = Motion { speed: 25.0, yaw_rate: 0.8, grip: 1.0, max_drift: 0.2, ..Default::default() };
        let d = run(&mut GhostBody::default(), m, |_, _| 0.0);
        let nose_yaw = d.pose[6].atan2(d.pose[8]);
        assert!(nose_yaw > 0.1 && nose_yaw <= 0.21, "{nose_yaw}");
        assert!(d.pose[1] < 0.0, "the right side dips");
        assert!(d.steer < (2.6f32 * 0.8 / 25.0).atan());
    }

    #[test]
    fn a_step_in_the_ground_bounces_then_settles() {
        let mut body = GhostBody::default();
        let m = Motion::default();
        body.step(0.0, m, &WHEELS, 0.3, |_, _| 0.0, T);
        let heights: Vec<f32> = (0..300).map(|_| body.step(STEP_S, m, &WHEELS, 0.3, |_, _| 0.1, T).pose[10]).collect();
        assert!(heights.iter().any(|&h| h > 0.101), "overshoots");
        assert!((heights[299] - 0.1).abs() < 0.005);
    }
}

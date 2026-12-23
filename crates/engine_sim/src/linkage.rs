//! Solves a suspension's arms, strut or swinging pivot from its mounting points into how the wheel turns as it travels.

use serde_json::Value;

type V = [f64; 3];
type Rot = [V; 3];

const STEP_M: f64 = 0.02;
const SPAN: usize = 20;
const SUBSTEPS: usize = 2;
const LINK_ARM_M: f64 = 0.12;
const BALL_SPREAD: f64 = 0.45;
const UNSTEERED_INBOARD_M: f64 = 0.05;
const STEERED_LINK_INBOARD_M: f64 = 0.07;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mounts {
    Wishbones { lower: [V; 2], upper: [V; 2], link: V },
    Strut { lower: [V; 2], top: V, link: V },
    Swing { pivots: [V; 2] },
}

#[derive(Clone, Copy, Debug)]
pub struct Upright {
    pub lower: V,
    pub upper: V,
    pub link: V,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    pub toe: f64,
    pub camber: f64,
    pub caster: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelTable {
    rows: [Turn; SPAN * 2 + 1],
    reach: [f64; 2],
}

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V, k: f64) -> V {
    a.map(|v| v * k)
}

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn length(a: V) -> f64 {
    libm::sqrt(dot(a, a))
}

fn unit(a: V) -> V {
    scale(a, 1.0 / length(a).max(1e-12))
}

fn turn(r: &Rot, v: V) -> V {
    [dot(r[0], v), dot(r[1], v), dot(r[2], v)]
}

fn unturn(r: &Rot, v: V) -> V {
    add(add(scale(r[0], v[0]), scale(r[1], v[1])), scale(r[2], v[2]))
}

fn rotation(w: V) -> Rot {
    let angle = length(w);
    let [x, y, z] = unit(w);
    let (s, c) = (libm::sin(angle), libm::cos(angle));
    let k = 1.0 - c;
    [[c + x * x * k, x * y * k - z * s, x * z * k + y * s], [y * x * k + z * s, c + y * y * k, y * z * k - x * s], [z * x * k - y * s, z * y * k + x * s, c + z * z * k]]
}

fn solve6(mut m: [[f64; 7]; 6]) -> Option<[f64; 6]> {
    for i in 0..6 {
        let p = (i..6).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, p);
        if m[i][i].abs() < 1e-9 {
            return None;
        }
        for r in 0..6 {
            if r != i {
                let k = m[r][i] / m[i][i];
                let row = m[i];
                m[r].iter_mut().zip(row).for_each(|(a, b)| *a -= k * b);
            }
        }
    }
    Some(std::array::from_fn(|i| m[i][6] / m[i][i]))
}

fn point(v: &Value) -> Option<V> {
    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
}

fn pair(v: &Value) -> Option<[V; 2]> {
    Some([point(&v[0])?, point(&v[1])?])
}

impl Mounts {
    pub fn from_json(v: &Value) -> Option<Mounts> {
        if let Some(pivots) = pair(&v["pivots"]) {
            return Some(Mounts::Swing { pivots });
        }
        let (lower, link) = (pair(&v["lower"])?, point(&v["link"])?);
        match pair(&v["upper"]) {
            Some(upper) => Some(Mounts::Wishbones { lower, upper, link }),
            None => Some(Mounts::Strut { lower, top: point(&v["strut_top"])?, link }),
        }
    }
}

impl Upright {
    pub fn steered(radius: f64, caster: f64, kingpin: f64, scrub: f64, trail: f64) -> Upright {
        let on_axis = |y: f64| [-scrub - (y + radius) * libm::tan(kingpin), y, -trail + (y + radius) * libm::tan(caster)];
        Upright { lower: on_axis(-BALL_SPREAD * radius), upper: on_axis(BALL_SPREAD * radius), link: [-STEERED_LINK_INBOARD_M, -0.1 * radius, LINK_ARM_M] }
    }

    pub fn unsteered(radius: f64) -> Upright {
        let x = -UNSTEERED_INBOARD_M;
        Upright { lower: [x, -BALL_SPREAD * radius, 0.0], upper: [x, BALL_SPREAD * radius, 0.0], link: [x, -0.1 * radius, LINK_ARM_M] }
    }
}

struct Solver {
    upright: Upright,
    mounts: Mounts,
}

impl Solver {
    fn gaps(&self, pose: &[f64; 6], travel: f64) -> [f64; 6] {
        let (at, r) = ([pose[0], pose[1], pose[2]], rotation([pose[3], pose[4], pose[5]]));
        let u = &self.upright;
        let stretch = |hub: V, body: V| length(sub(add(at, turn(&r, hub)), body)) - length(sub(hub, body));
        let (lower, link, [a, b]) = match &self.mounts {
            Mounts::Wishbones { lower, upper, link } => (lower, link, upper.map(|p| stretch(u.upper, p))),
            Mounts::Strut { lower, top, link } => {
                let axis = unit(sub(*top, u.lower));
                let (e1, off) = (unit(cross(axis, [0.0, 0.0, 1.0])), sub(unturn(&r, sub(*top, at)), u.lower));
                (lower, link, [dot(off, e1), dot(off, cross(axis, e1))])
            }
            Mounts::Swing { .. } => return [0.0; 6],
        };
        [stretch(u.lower, lower[0]), stretch(u.lower, lower[1]), a, b, stretch(u.link, *link), pose[1] - travel]
    }

    fn settle(&self, from: [f64; 6], travel: f64) -> Option<[f64; 6]> {
        const NUDGE: f64 = 1e-6;
        let mut pose = from;
        for _ in 0..30 {
            let f = self.gaps(&pose, travel);
            if f.iter().all(|g| g.abs() < 1e-10) {
                return Some(pose);
            }
            let mut m = [[0.0; 7]; 6];
            for k in 0..6 {
                let (mut hi, mut lo) = (pose, pose);
                hi[k] += NUDGE;
                lo[k] -= NUDGE;
                let (hi, lo) = (self.gaps(&hi, travel), self.gaps(&lo, travel));
                (0..6).for_each(|r| m[r][k] = (hi[r] - lo[r]) / (2.0 * NUDGE));
            }
            (0..6).for_each(|r| m[r][6] = f[r]);
            let step = solve6(m)?;
            let most = step.iter().fold(0.0f64, |a, s| a.max(s.abs()));
            let ease = (0.2 / most.max(1e-12)).min(1.0);
            pose.iter_mut().zip(step).for_each(|(p, s)| *p -= s * ease);
        }
        None
    }

    fn swing(pivots: &[V; 2], travel: f64) -> Option<Rot> {
        let axis = unit(sub(pivots[1], pivots[0]));
        let rise = |angle: f64| pivots[0][1] - turn(&rotation(scale(axis, angle)), pivots[0])[1] - travel;
        let mut angle = 0.0;
        for _ in 0..30 {
            let miss = rise(angle);
            if miss.abs() < 1e-11 {
                return Some(rotation(scale(axis, angle)));
            }
            let slope = (rise(angle + 1e-6) - rise(angle - 1e-6)) / 2e-6;
            if slope.abs() < 1e-3 {
                return None;
            }
            angle -= (miss / slope).clamp(-0.3, 0.3);
        }
        None
    }

    fn read(&self, r: &Rot) -> Turn {
        let (axle, k0) = (turn(r, [1.0, 0.0, 0.0]), sub(self.upright.upper, self.upright.lower));
        let k = turn(r, k0);
        Turn { toe: libm::atan2(-axle[2], axle[0]), camber: -libm::asin(axle[1].clamp(-1.0, 1.0)), caster: libm::atan2(k[2], k[1]) - libm::atan2(k0[2], k0[1]) }
    }

    fn sweep(&self, sign: f64) -> Vec<Turn> {
        let mut pose = [0.0; 6];
        let mut out = Vec::new();
        for i in 1..=SPAN * SUBSTEPS {
            let travel = sign * i as f64 * STEP_M / SUBSTEPS as f64;
            let r = match &self.mounts {
                Mounts::Swing { pivots } => Solver::swing(pivots, travel),
                _ => self.settle(pose, travel).map(|p| {
                    pose = p;
                    rotation([p[3], p[4], p[5]])
                }),
            };
            let Some(r) = r else { break };
            if i % SUBSTEPS == 0 {
                out.push(self.read(&r));
            }
        }
        out
    }
}

impl TravelTable {
    pub fn solve(upright: Upright, mounts: Mounts, half_track: f64, bump_stop: f64) -> TravelTable {
        let from_hub = |p: V| [p[0] - half_track, p[1], p[2]];
        let mounts = match mounts {
            Mounts::Wishbones { lower, upper, link } => Mounts::Wishbones { lower: lower.map(from_hub), upper: upper.map(from_hub), link: from_hub(link) },
            Mounts::Strut { lower, top, link } => Mounts::Strut { lower: lower.map(from_hub), top: from_hub(top), link: from_hub(link) },
            Mounts::Swing { pivots } => Mounts::Swing { pivots: pivots.map(from_hub) },
        };
        let upright = match mounts {
            Mounts::Strut { top, .. } => Upright { upper: top, ..upright },
            _ => upright,
        };
        let solver = Solver { upright, mounts };
        let (up, down) = (solver.sweep(1.0), solver.sweep(-1.0));
        let row = |side: &[Turn], i: usize| if i == 0 { Turn::default() } else { side.get(i - 1).or(side.last()).copied().unwrap_or_default() };
        TravelTable {
            rows: std::array::from_fn(|i| if i >= SPAN { row(&up, i - SPAN) } else { row(&down, SPAN - i) }),
            reach: [down.len() as f64 * -STEP_M, (up.len() as f64 * STEP_M).min(bump_stop.max(0.0))],
        }
    }

    pub fn reach(&self) -> [f64; 2] {
        self.reach
    }

    pub fn at(&self, travel: f64) -> Turn {
        let t = (travel.clamp(self.reach[0], self.reach[1]) / STEP_M + SPAN as f64).clamp(0.0, (SPAN * 2) as f64);
        let i = (t as usize).min(SPAN * 2 - 1);
        let (a, b, k) = (self.rows[i], self.rows[i + 1], t - i as f64);
        let mix = |a: f64, b: f64| a + (b - a) * k;
        Turn { toe: mix(a.toe, b.toe), camber: mix(a.camber, b.camber), caster: mix(a.caster, b.caster) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF_TRACK: f64 = 0.75;
    const RADIUS: f64 = 0.3;

    fn level_arms(lower_y: f64, upper_y: f64, upper_x: f64) -> Mounts {
        Mounts::Wishbones { lower: [[0.3, lower_y, -0.15], [0.3, lower_y, 0.15]], upper: [[upper_x, upper_y, -0.1], [upper_x, upper_y, 0.1]], link: [0.3, -0.03, LINK_ARM_M] }
    }

    fn solve(m: Mounts) -> TravelTable {
        TravelTable::solve(Upright::unsteered(RADIUS), m, HALF_TRACK, f64::MAX)
    }

    fn deg(v: f64) -> f64 {
        v.to_degrees()
    }

    #[test]
    fn equal_parallel_arms_keep_the_wheel_upright_and_straight() {
        let table = solve(level_arms(-0.135, 0.135, 0.3));
        for x in [-0.2, -0.1, 0.0, 0.1, 0.2] {
            let t = table.at(x);
            assert!(deg(t.camber).abs() < 1e-4 && deg(t.toe).abs() < 1e-4, "{x}: {t:?}");
        }
    }

    #[test]
    fn a_shorter_upper_arm_pulls_the_top_of_the_wheel_in_both_ways() {
        let table = solve(level_arms(-0.135, 0.135, 0.45));
        assert!(deg(table.at(0.1).camber) < -0.2 && deg(table.at(-0.1).camber) < -0.2);
    }

    #[test]
    fn arms_that_meet_inboard_of_the_wheel_gain_camber_as_one_over_the_swing_arm() {
        let ball = HALF_TRACK - UNSTEERED_INBOARD_M;
        let meet = [ball - 1.6, 0.0];
        let toward = |y: f64, x: f64| y + (meet[1] - y) * (ball - x) / (ball - meet[0]);
        let table = solve(level_arms(toward(-0.135, 0.3), toward(0.135, 0.3), 0.3));
        let slope = (table.at(0.02).camber - table.at(-0.02).camber) / 0.04;
        assert!((slope + 1.0 / (HALF_TRACK - meet[0])).abs() < 0.01, "{slope}");
    }

    #[test]
    fn a_link_at_the_wrong_height_steers_the_wheel_over_bumps() {
        let mut m = level_arms(-0.135, 0.135, 0.3);
        let Mounts::Wishbones { link, .. } = &mut m else { unreachable!() };
        link[1] += 0.03;
        let table = solve(m);
        assert!(deg(table.at(0.05).toe).abs() > 0.5 && table.at(0.05).toe * table.at(-0.05).toe < 0.0);
    }

    #[test]
    fn a_trailing_arm_across_the_car_only_pitches_and_an_angled_one_gains_camber() {
        let square = solve(Mounts::Swing { pivots: [[0.6, 0.0, -0.45], [0.2, 0.0, -0.45]] });
        assert!(deg(square.at(0.1).camber).abs() < 1e-6 && deg(square.at(0.1).toe).abs() < 1e-6);
        let angled = solve(Mounts::Swing { pivots: [[0.6, 0.0, -0.45], [0.2, 0.0, -0.35]] });
        assert!(deg(angled.at(0.1).camber) < -1.0 && deg(angled.at(-0.1).camber) > 1.0);
    }

    #[test]
    fn a_strut_with_a_level_arm_leans_in_when_it_droops_and_barely_when_it_bumps() {
        let upright = Upright::steered(RADIUS, 0.0, 0.2, 0.0, 0.0);
        let k = libm::tan(0.2);
        let m = Mounts::Strut { lower: [[0.35, -0.135, -0.05], [0.35, -0.135, 0.2]], top: [HALF_TRACK - k * 0.9, 0.6, 0.0], link: [0.35, -0.03, LINK_ARM_M] };
        let table = TravelTable::solve(upright, m, HALF_TRACK, f64::MAX);
        assert!(table.reach()[0] < -0.15 && table.reach()[1] > 0.15, "{:?}", table.reach());
        assert!(table.rows.iter().all(|t| t.camber.is_finite() && deg(t.camber).abs() < 15.0));
        assert!((table.at(0.15).camber - table.at(-0.15).camber).abs() < 10f64.to_radians());
    }

    #[test]
    fn arms_too_short_for_the_travel_report_where_they_bind_and_hold_there() {
        let mut m = level_arms(-0.135, 0.135, 0.6);
        let Mounts::Wishbones { lower, link, .. } = &mut m else { unreachable!() };
        lower.iter_mut().for_each(|p| p[0] = 0.6);
        link[0] = 0.6;
        let table = solve(m);
        let [down, up] = table.reach();
        assert!(up < 0.2 && down > -0.2, "a 10 cm arm cannot travel 20 cm: {down} {up}");
        assert_eq!(table.at(0.39), table.at(up));
    }

    #[test]
    fn rest_is_zero_and_values_between_rows_are_blended() {
        let table = solve(level_arms(-0.1, 0.2, 0.4));
        assert_eq!(table.at(0.0), Turn::default());
        let (a, b, mid) = (table.at(0.04).camber, table.at(0.06).camber, table.at(0.05).camber);
        assert!((mid - (a + b) * 0.5).abs() < 1e-12);
        assert_eq!(table.at(9.0), table.at(SPAN as f64 * STEP_M));
    }

    #[test]
    fn past_the_bump_stop_the_arms_hold_their_angle() {
        let table = TravelTable::solve(Upright::unsteered(RADIUS), level_arms(-0.1, 0.2, 0.4), HALF_TRACK, 0.13);
        assert_eq!(table.at(0.3), table.at(0.13));
        assert_ne!(table.at(0.13), table.at(0.12));
        assert_eq!(table.reach()[1], 0.13);
    }

    #[test]
    fn mounts_are_read_by_which_points_they_list() {
        let p = serde_json::json!([[0.3, 0.0, -0.1], [0.3, 0.0, 0.1]]);
        let link = serde_json::json!([0.3, 0.0, 0.12]);
        assert!(matches!(Mounts::from_json(&serde_json::json!({"lower": p, "upper": p, "link": link})), Some(Mounts::Wishbones { .. })));
        assert!(matches!(Mounts::from_json(&serde_json::json!({"lower": p, "strut_top": [0.6, 0.6, 0.0], "link": link})), Some(Mounts::Strut { .. })));
        assert!(matches!(Mounts::from_json(&serde_json::json!({"pivots": p})), Some(Mounts::Swing { .. })));
        assert_eq!(Mounts::from_json(&Value::Null), None);
        assert_eq!(Mounts::from_json(&serde_json::json!({"lower": p})), None);
    }
}

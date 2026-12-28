//! The target pace of a stage: how fast a reference car could drive the route, from a speed profile (corner grip, engine power, braking, drag, hills).

type V = [f32; 2];

const G: f64 = 9.81;
const BEND_SPAN: usize = 5;
const MIN_SPEED: f64 = 1.0;

#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub margin_m: f32,
    pub iters: usize,
    pub shortness: f32,
}

const SCALES: [usize; 3] = [16, 4, 1];
const RELAX: f32 = 1.5;

pub fn racing_line(line: &[V], half_w: &[f32], cfg: Line) -> Vec<V> {
    let n = line.len();
    if n < 5 {
        return line.to_vec();
    }
    let (kept, along) = forward_samples(line);
    let kept_s: Vec<f32> = kept.iter().map(|&i| along[i]).collect();
    let kept_p: Vec<V> = kept.iter().map(|&i| line[i]).collect();
    let total = *kept_s.last().unwrap();
    let m = ((total / EVEN_STEP_M).round() as usize).max(4) + 1;
    let even_s: Vec<f32> = (0..m).map(|k| total * k as f32 / (m - 1) as f32).collect();
    let even: Vec<V> = even_s.iter().map(|&d| lerp_at(&kept_s, &kept_p, d)).collect();
    let kept_w: Vec<V> = kept.iter().map(|&i| [half_w.get(i).copied().unwrap_or(0.0), 0.0]).collect();
    let even_w: Vec<f32> = even_s.iter().map(|&d| lerp_at(&kept_s, &kept_w, d)[0]).collect();
    let solved = solve(&even, &even_w, cfg);
    let mut out: Vec<V> = along.iter().map(|&d| lerp_at(&even_s, &solved, d)).collect();
    (out[0], out[n - 1]) = (line[0], line[n - 1]);
    out
}

pub const CORRIDOR_M: f32 = 40.0;
const REF_PASSES: usize = 200;
const RAIL_M: f32 = 20.0;
const RAIL_STEP_M: f32 = 0.25;

const EVEN_STEP_M: f32 = 2.0;
const WAY_SPAN: usize = 3;
const MIN_FORWARD_M: f32 = 1.0;

pub fn cleaned(line: &[V]) -> Vec<usize> {
    if line.len() < 3 {
        return (0..line.len()).collect();
    }
    forward_samples(line).0
}

fn forward_samples(line: &[V]) -> (Vec<usize>, Vec<f32>) {
    let n = line.len();
    let mut kept = vec![0];
    for i in 1..n {
        let last = *kept.last().unwrap();
        let (a, b) = (line[i.saturating_sub(WAY_SPAN)], line[(i + WAY_SPAN).min(n - 1)]);
        let (tx, tz) = (b[0] - a[0], b[1] - a[1]);
        let l = tx.hypot(tz).max(1e-6);
        let ahead = ((line[i][0] - line[last][0]) * tx + (line[i][1] - line[last][1]) * tz) / l;
        if ahead >= MIN_FORWARD_M || i == n - 1 {
            kept.push(i);
        }
    }
    let mut along = vec![0.0f32; n];
    let mut next = 1;
    for i in 1..n {
        let last = kept[next - 1];
        if next < kept.len() && kept[next] == i {
            along[i] = along[last] + (line[i][0] - line[last][0]).hypot(line[i][1] - line[last][1]);
            next += 1;
        } else {
            along[i] = along[last];
        }
    }
    (kept, along)
}

fn lerp_at(at: &[f32], pts: &[V], d: f32) -> V {
    let i = at.partition_point(|&x| x <= d).clamp(1, at.len() - 1);
    let span = at[i] - at[i - 1];
    if span <= 1e-6 {
        return pts[i - 1];
    }
    let f = ((d - at[i - 1]) / span).clamp(0.0, 1.0);
    [pts[i - 1][0] + (pts[i][0] - pts[i - 1][0]) * f, pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * f]
}

fn solve(line: &[V], half_w: &[f32], cfg: Line) -> Vec<V> {
    let n = line.len();
    if n < 5 {
        return line.to_vec();
    }
    let reach = (CORRIDOR_M / EVEN_STEP_M) as usize;
    let clearance = |i: usize, x: f32, z: f32| {
        let (lo, hi) = (i.saturating_sub(reach), (i + reach).min(n - 1));
        (lo..hi)
            .map(|j| {
                let (a, b) = (line[j], line[j + 1]);
                let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
                let t = (((x - a[0]) * ux + (z - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
                half_w[j] + (half_w[j + 1] - half_w[j]) * t - (x - a[0] - ux * t).hypot(z - a[1] - uz * t)
            })
            .fold(f32::MIN, f32::max)
    };
    let mut base = line.to_vec();
    for _ in 0..REF_PASSES {
        let prev = base.clone();
        for i in 1..n - 1 {
            base[i] = [(prev[i - 1][0] + prev[i + 1][0]) * 0.5, (prev[i - 1][1] + prev[i + 1][1]) * 0.5];
        }
    }
    let side: Vec<V> = (0..n)
        .map(|i| {
            let (a, b) = (base[i.saturating_sub(1)], base[(i + 1).min(n - 1)]);
            let (tx, tz) = (b[0] - a[0], b[1] - a[1]);
            let l = tx.hypot(tz).max(1e-6);
            [-tz / l, tx / l]
        })
        .collect();
    let at = |i: usize, o: f32| [base[i][0] + side[i][0] * o, base[i][1] + side[i][1] * o];
    let steps = (RAIL_M / RAIL_STEP_M) as i32;
    let bounds: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let o_c = (line[i][0] - base[i][0]) * side[i][0] + (line[i][1] - base[i][1]) * side[i][1];
            let good = |k: i32| clearance(i, at(i, k as f32 * RAIL_STEP_M)[0], at(i, k as f32 * RAIL_STEP_M)[1]) >= cfg.margin_m;
            let k_c = ((o_c / RAIL_STEP_M).round() as i32).clamp(-steps, steps);
            let Some(k0) = (0..=2 * steps).flat_map(|d| [k_c - d, k_c + d]).filter(|k| k.abs() <= steps).find(|&k| good(k)) else {
                return (f32::NAN, o_c);
            };
            let (mut lo, mut hi) = (k0, k0);
            while lo > -steps && good(lo - 1) {
                lo -= 1;
            }
            while hi < steps && good(hi + 1) {
                hi += 1;
            }
            (lo as f32 * RAIL_STEP_M, hi as f32 * RAIL_STEP_M)
        })
        .collect();
    let pinned: Vec<bool> = bounds.iter().map(|b| b.0.is_nan()).collect();
    let bounds: Vec<(f32, f32)> = bounds.iter().map(|&(lo, hi)| if lo.is_nan() { (hi, hi) } else { (lo, hi) }).collect();
    let mut off: Vec<f32> = (0..n)
        .map(|i| {
            let o = (line[i][0] - base[i][0]) * side[i][0] + (line[i][1] - base[i][1]) * side[i][1];
            o.clamp(bounds[i].0, bounds[i].1)
        })
        .collect();
        let w = cfg.shortness.clamp(0.0, 1.0);
    for step in SCALES {
        let mut idx: Vec<usize> = (0..n).step_by(step).collect();
        if idx.last() != Some(&(n - 1)) {
            idx.push(n - 1);
        }
        let m = idx.len();
        if m < 5 {
            continue;
        }
        let before = off.clone();
        for _ in 0..cfg.iters {
            for j in 1..m - 1 {
                let (b, c) = (at(idx[j - 1], off[idx[j - 1]]), at(idx[j + 1], off[idx[j + 1]]));
                let short = [(b[0] + c[0]) * 0.5, (b[1] + c[1]) * 0.5];
                let best = if j < 2 || j + 2 >= m {
                    short
                } else {
                    let (a, d) = (at(idx[j - 2], off[idx[j - 2]]), at(idx[j + 2], off[idx[j + 2]]));
                    let bend = [(-a[0] + 4.0 * b[0] + 4.0 * c[0] - d[0]) / 6.0, (-a[1] + 4.0 * b[1] + 4.0 * c[1] - d[1]) / 6.0];
                    [bend[0] + (short[0] - bend[0]) * w, bend[1] + (short[1] - bend[1]) * w]
                };
                let i = idx[j];
                let p = at(i, off[i]);
                let along = (best[0] - p[0]) * side[i][0] + (best[1] - p[1]) * side[i][1];
                off[i] = (off[i] + RELAX * along).clamp(bounds[i].0, bounds[i].1);
            }
        }
        for win in idx.windows(2) {
            let (i, k) = (win[0], win[1]);
            for t in i + 1..k {
                let f = (t - i) as f32 / (k - i) as f32;
                let d = (off[i] - before[i]) * (1.0 - f) + (off[k] - before[k]) * f;
                off[t] = (before[t] + d).clamp(bounds[t].0, bounds[t].1);
            }
        }
    }
    let mut out: Vec<V> = (0..n).map(|i| if pinned[i] { line[i] } else { at(i, off[i]) }).collect();
    (out[0], out[n - 1]) = (line[0], line[n - 1]);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Car {
    pub mass_kg: f64,
    pub power_w: f64,
    pub drag: f64,
    pub grip: f64,
    pub driven: f64,
    pub top_mps: f64,
    pub roll: f64,
    pub downforce: f64,
    pub load_sens: f64,
    pub brake_n: f64,
    pub brake_grip: f64,
    pub pull: Vec<Pull>,
    pub shift_s: f64,
    pub balance: Option<Balance>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    pub front: Axle,
    pub rear: Axle,
    pub dive: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axle {
    pub weight: f64,
    pub downforce: f64,
    pub grip: f64,
    pub brakes: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pull {
    pub gear: usize,
    pub force_n: f64,
    pub mass_kg: f64,
}

const MIN_LONG_SHARE: f64 = 0.25;
const MAX_RUN_S: f64 = 120.0;
const DIVE_ROUNDS: usize = 8;

impl Car {
    pub fn ease(&mut self, effort: f64) {
        self.grip *= effort;
        self.power_w *= effort;
        self.brake_n *= effort;
        for p in &mut self.pull {
            p.force_n *= effort;
        }
    }

    pub fn sprint_s(&self, to: f64) -> Option<f64> {
        let (mut v, mut t, dt) = (0.0, 0.0, 0.01);
        while v < to {
            let p = self.pull_at(v);
            let a = self.accel(p, v, self.tyre_accel(v, 1.0), 0.0);
            if a <= 0.0 || t > MAX_RUN_S {
                return None;
            }
            v += a * dt;
            t += dt;
            if self.pull_at(v).gear > p.gear {
                t += self.shift_s;
            }
        }
        Some(t)
    }

    pub fn stopping_m(&self, from: f64) -> Option<f64> {
        let (mut v, mut d, mut t, dt) = (from, 0.0, 0.0, 0.01);
        while v > 0.0 {
            if t > MAX_RUN_S {
                return None;
            }
            d += v * dt;
            v -= ((self.tyre_accel(v, 1.0) * self.brake_grip).min(self.brake_n / self.mass_kg) + self.drag * v * v / self.mass_kg + G * self.roll) * dt;
            t += dt;
        }
        Some(d)
    }

    fn pull_at(&self, v: f64) -> Pull {
        self.pull.get((v.round() as usize).min(self.pull.len().saturating_sub(1))).copied().unwrap_or(Pull { gear: 0, force_n: self.power_w / v.max(MIN_SPEED), mass_kg: self.mass_kg })
    }

    fn accel(&self, pull: Pull, v: f64, tyres: f64, slope: f64) -> f64 {
        let resist = self.drag * v * v + self.mass_kg * G * (slope + self.roll);
        let engine_limited = (pull.force_n - resist) / pull.mass_kg;
        let grip_limited = tyres * self.driven - resist / self.mass_kg;
        engine_limited.min(grip_limited)
    }

    fn spare_accel(&self, v: f64, local: f64, radius: f64) -> f64 {
        let (all, side) = (self.tyre_accel(v, local), v * v / radius);
        (all * all - side * side).max(0.0).sqrt().max(all * MIN_LONG_SHARE)
    }

    pub fn tyre_accel(&self, v: f64, local: f64) -> f64 {
        let load = 1.0 + self.downforce * v * v / (self.mass_kg * G);
        self.grip * local * G * load.powf(1.0 - self.load_sens)
    }

    fn corner_speed(&self, radius: f64, local: f64) -> f64 {
        (0..20).fold(0.0, |v, _| (self.side_accel(v, local) * radius).sqrt().min(self.top_mps))
    }

    fn side_accel(&self, v: f64, local: f64) -> f64 {
        let Some(b) = self.balance else { return self.tyre_accel(v, local) };
        let holds = |a: &Axle| self.axle_grip_n(a, v, local, 0.0) / (self.mass_kg * a.weight);
        holds(&b.front).min(holds(&b.rear))
    }

    fn axle_grip_n(&self, axle: &Axle, v: f64, local: f64, shifted_n: f64) -> f64 {
        let parked_n = self.mass_kg * G * axle.weight;
        let load = ((parked_n + axle.downforce * v * v + shifted_n) / parked_n).max(0.0);
        self.grip * axle.grip * local * parked_n * load.powf(1.0 - self.load_sens)
    }

    fn brake_accel(&self, v: f64, local: f64, radius: f64) -> f64 {
        let Some(b) = self.balance else { return (self.spare_accel(v, local, radius) * self.brake_grip).min(self.brake_n / self.mass_kg) };
        let axle_n = |a: &Axle, shifted_n: f64| {
            let (all, side) = (self.axle_grip_n(a, v, local, shifted_n), self.mass_kg * a.weight * v * v / radius);
            let spare = (all * all - side * side).max(0.0).sqrt().max(all * MIN_LONG_SHARE);
            (spare * self.brake_grip).min(self.brake_n * a.brakes)
        };
        (0..DIVE_ROUNDS).fold(0.0, |decel, _| {
            let shifted_n = decel * self.mass_kg * b.dive;
            (axle_n(&b.front, shifted_n) + axle_n(&b.rear, -shifted_n)) / self.mass_kg
        })
    }
}

fn segment_lengths(line: &[V]) -> Vec<f64> {
    line.windows(2).map(|w| ((w[0][0] - w[1][0]) as f64).hypot((w[0][1] - w[1][1]) as f64).max(1e-3)).collect()
}

fn radii(line: &[V]) -> Vec<f64> {
    let n = line.len();
    (0..n).map(|i| radius(line[i.saturating_sub(BEND_SPAN)], line[i], line[(i + BEND_SPAN).min(n - 1)])).collect()
}

pub fn speeds(line: &[V], h: &[f32], local: &[f32], car: &Car) -> Vec<f64> {
    let n = line.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let ds = segment_lengths(line);
    let grip = |i: usize| local.get(i).copied().unwrap_or(1.0) as f64;
    let height = |i: usize| h.get(i).copied().unwrap_or(0.0) as f64;
    let mut v = limits(line, h, local, car);
    let bend = radii(line);
    v[0] = 0.0;
    let mut shifting: f64 = 0.0;
    for i in 0..n - 1 {
        let slope = (height(i + 1) - height(i)) / ds[i];
        let pull = car.pull_at(v[i]);
        let a = car.accel(pull, v[i], car.spare_accel(v[i], grip(i), bend[i]), slope);
        let a = if a > 0.0 { a * (1.0 - shifting.max(0.0) * v[i].max(MIN_SPEED) / ds[i]).clamp(0.0, 1.0) } else { a };
        v[i + 1] = v[i + 1].min((v[i] * v[i] + 2.0 * a * ds[i]).max(0.0).sqrt());
        shifting -= ds[i] / ((v[i] + v[i + 1]) * 0.5).max(MIN_SPEED);
        if car.pull_at(v[i + 1]).gear > pull.gear {
            shifting = car.shift_s;
        }
    }
    v
}

pub fn times(line: &[V], h: &[f32], local: &[f32], car: &Car) -> Vec<f64> {
    let v = speeds(line, h, local, car);
    let ds = segment_lengths(line);
    let mut t = vec![0.0; line.len().min(1)];
    for i in 0..ds.len() {
        let avg = ((v[i] + v[i + 1]) * 0.5).max(MIN_SPEED);
        t.push(t[i] + ds[i] / avg);
    }
    t
}

pub fn limits(line: &[V], h: &[f32], local: &[f32], car: &Car) -> Vec<f64> {
    limits_into(line, h, local, car, &[])
}

pub fn limits_into(line: &[V], h: &[f32], local: &[f32], car: &Car, known_end: &[f64]) -> Vec<f64> {
    let n = line.len();
    let ds = segment_lengths(line);
    let grip = |i: usize| local.get(i).copied().unwrap_or(1.0) as f64;
    let height = |i: usize| h.get(i).copied().unwrap_or(0.0) as f64;
    let bend = radii(line);
    let mut v: Vec<f64> = (0..n).map(|i| car.corner_speed(bend[i], grip(i))).collect();
    let open = n - known_end.len();
    v[open..].copy_from_slice(known_end);
    for i in (0..open.min(n.saturating_sub(1))).rev() {
        let slope = (height(i + 1) - height(i)) / ds[i];
        let a = car.brake_accel(v[i + 1], grip(i + 1), bend[i + 1]) + car.drag * v[i + 1] * v[i + 1] / car.mass_kg + G * slope;
        v[i] = v[i].min((v[i + 1] * v[i + 1] + 2.0 * a.max(0.1) * ds[i]).sqrt());
    }
    v
}

const NEAR_M: f32 = 30.0;
const REJOIN_S: f32 = 3.0;
const REJOIN_MIN_M: f32 = 15.0;
const MAX_OFF_M: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Rejoin {
    pub first: usize,
    pub here: usize,
    pub joined: usize,
    pub path: Vec<V>,
}

pub fn rejoin(line: &[V], here_m: f32, car: V, speed: f32) -> Option<Rejoin> {
    let n = line.len();
    let mut along = vec![0.0f32; n];
    let mut near = (f32::MAX, 0, 0.0, 0.0);
    for i in 1..n {
        let (a, b) = (line[i - 1], line[i]);
        let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
        let len = ux.hypot(uz);
        along[i] = along[i - 1] + len;
        if len < 1e-3 || along[i] < here_m - NEAR_M || along[i - 1] > here_m + NEAR_M {
            continue;
        }
        let (px, pz) = (car[0] - a[0], car[1] - a[1]);
        let t = ((px * ux + pz * uz) / (len * len)).clamp(0.0, 1.0);
        let gap = (px - ux * t).hypot(pz - uz * t);
        if gap < near.0 {
            near = (gap, i - 1, along[i - 1] + len * t, (pz * ux - px * uz) / len);
        }
    }
    let (gap, here, at_m, off) = near;
    if gap == f32::MAX {
        return None;
    }
    let off = off.clamp(-MAX_OFF_M, MAX_OFF_M);
    let merge = (speed * REJOIN_S).max(REJOIN_MIN_M);
    let joined = along.partition_point(|&s| s < at_m + merge).max(here + 1);
    let first = here.saturating_sub(BEND_SPAN);
    let path = (first..(joined + BEND_SPAN + 1).min(n))
        .map(|i| {
            let t = ((along[i] - at_m) / merge).clamp(0.0, 1.0);
            let left = off * (1.0 - t * t * (3.0 - 2.0 * t));
            let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(n - 1)]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz).max(1e-3);
            [line[i][0] - dz / len * left, line[i][1] + dx / len * left]
        })
        .collect();
    Some(Rejoin { first, here, joined, path })
}

pub fn bend_coins(line: &[V], half_w: &[f32], raced: &[V], max_radius_m: f64, gap_m: f32, edge_m: f32, clear_m: f32) -> Vec<V> {
    let (kept, along_all) = forward_samples(line);
    let m = kept.len();
    if m < 2 * BEND_SPAN + 1 {
        return Vec::new();
    }
    let along: Vec<f32> = kept.iter().map(|&i| along_all[i]).collect();
    let end = along[m - 1];
    let r: Vec<f64> = (0..m).map(|k| if k < BEND_SPAN || k + BEND_SPAN >= m { 1e6 } else { radius(line[kept[k - BEND_SPAN]], line[kept[k]], line[kept[k + BEND_SPAN]]) }).collect();
    let mut coins = Vec::new();
    let mut last = f32::NEG_INFINITY;
    let mut k = 0;
    while k < m {
        if r[k] >= max_radius_m {
            k += 1;
            continue;
        }
        let start = k;
        while k < m && r[k] < max_radius_m {
            k += 1;
        }
        let apex = (start..k).min_by(|&x, &y| r[x].total_cmp(&r[y])).unwrap();
        if along[apex] - last < gap_m || along[apex] < gap_m * 0.5 || end - along[apex] < gap_m * 0.5 {
            continue;
        }
        let (a, i, b) = (line[kept[apex - BEND_SPAN]], line[kept[apex]], line[kept[apex + BEND_SPAN]]);
        let (tx, tz) = (b[0] - a[0], b[1] - a[1]);
        let len = tx.hypot(tz).max(1e-3);
        let turn = (i[0] - a[0]) * (b[1] - i[1]) - (i[1] - a[1]) * (b[0] - i[0]);
        let out = if turn > 0.0 { [tz / len, -tx / len] } else { [-tz / len, tx / len] };
        let off = (half_w.get(kept[apex]).copied().unwrap_or(0.0) - edge_m).max(0.0);
        let p = [i[0] + out[0] * off, i[1] + out[1] * off];
        let near_line = raced.iter().map(|q| (q[0] - p[0]).hypot(q[1] - p[1])).fold(f32::INFINITY, f32::min);
        if near_line >= clear_m {
            coins.push(p);
            last = along[apex];
        }
    }
    coins
}

fn radius(a: V, b: V, c: V) -> f64 {
    let (ab, bc, ca) = (((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64), ((b[0] - c[0]) as f64).hypot((b[1] - c[1]) as f64), ((c[0] - a[0]) as f64).hypot((c[1] - a[1]) as f64));
    let cross = ((b[0] - a[0]) as f64 * (c[1] - a[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - a[0]) as f64).abs();
    if cross < 1e-6 {
        return 1e6;
    }
    ab * bc * ca / (2.0 * cross)
}

pub fn at_time(line: &[V], t: &[f64], s: f64) -> Option<(V, V)> {
    if line.len() < 2 || t.len() != line.len() {
        return None;
    }
    let n = line.len();
    let i = t.partition_point(|&x| x <= s).clamp(1, n - 1);
    let span = (t[i] - t[i - 1]).max(1e-6);
    let f = ((s - t[i - 1]) / span).clamp(0.0, 1.0) as f32;
    let (a, b) = (line[i - 1], line[i]);
    let way = |j: usize| {
        let (p, q) = (line[j.saturating_sub(1)], line[(j + 1).min(n - 1)]);
        let (dx, dz) = (q[0] - p[0], q[1] - p[1]);
        let l = dx.hypot(dz).max(1e-6);
        [dx / l, dz / l]
    };
    let (u, w) = (way(i - 1), way(i));
    Some(([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f], [u[0] + (w[0] - u[0]) * f, u[1] + (w[1] - u[1]) * f]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Line = Line { margin_m: 1.0, iters: 200, shortness: 0.0 };

    fn tarmac(road: &[V], half: f32) -> impl Fn(f32, f32) -> f32 + '_ {
        move |x, z| {
            road.windows(2)
                .map(|w| {
                    let (a, b) = (w[0], w[1]);
                    let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
                    let t = (((x - a[0]) * ux + (z - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
                    half - (x - a[0] - ux * t).hypot(z - a[1] - uz * t)
                })
                .fold(f32::MIN, f32::max)
        }
    }

    fn car() -> Car {
        Car { mass_kg: 1200.0, power_w: 100_000.0, drag: 0.4, grip: 1.0, driven: 0.5, top_mps: 60.0, roll: 0.0, downforce: 0.0, load_sens: 0.0, brake_n: f64::INFINITY, brake_grip: 1.0, pull: Vec::new(), shift_s: 0.0, balance: None }
    }

    fn straight(n: usize) -> Vec<V> {
        (0..n).map(|i| [i as f32 * 2.0, 0.0]).collect()
    }

    #[test]
    fn a_gear_change_costs_time_without_stopping_the_car() {
        let pull = (0..61).map(|v| Pull { gear: 1 + v / 10, force_n: 4000.0, mass_kg: 1200.0 }).collect();
        let slow = Car { pull, shift_s: 0.5, ..car() };
        let quick = Car { shift_s: 0.0, ..slow.clone() };
        let line = straight(200);
        let (t, q) = (times(&line, &[], &[], &slow), times(&line, &[], &[], &quick));
        assert!(t.last() > q.last());
        let steps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.windows(2).skip(1).all(|w| w[1] <= w[0] + 1e-9), "the car never slows on a straight");
    }

    #[test]
    fn a_heavy_spinning_engine_slows_the_car_only_when_the_tyres_have_grip_to_spare() {
        let with = |force_n: f64, mass_kg: f64| Car { pull: vec![Pull { gear: 1, force_n, mass_kg }; 61], ..car() };
        let line = straight(200);
        let both = |c: &Car| (*times(&line, &[], &[], c).last().unwrap(), c.sprint_s(20.0).unwrap());
        assert_eq!(both(&with(50_000.0, 1200.0)), both(&with(50_000.0, 2400.0)), "wheelspin: the spare torque spins the engine up");
        let (light, heavy) = (both(&with(3000.0, 1200.0)), both(&with(3000.0, 2400.0)));
        assert!(heavy.0 > light.0 && heavy.1 > light.1, "short of torque, the engine's inertia costs time");
    }

    #[test]
    fn a_car_that_cannot_slow_down_has_no_stopping_distance() {
        assert!(car().stopping_m(10.0).is_some());
        let stuck = Car { drag: 0.0, roll: 0.0, brake_n: 0.0, ..car() };
        assert_eq!(stuck.stopping_m(10.0), None);
    }

    fn hairpins(n: usize) -> Vec<V> {
        (0..n).map(|i| { let a = i as f32 * 0.2; [a.sin() * 10.0 + i as f32 * 0.5, a.cos() * 10.0] }).collect()
    }

    #[test]
    fn downforce_raises_the_speed_allowed_and_weak_brakes_lower_it() {
        let line: Vec<V> = (0..60).map(|i| [i as f32 * 4.0, 0.0]).chain((1..20).map(|i| { let a = i as f32 * 0.15; [236.0 + 25.0 * a.sin(), 25.0 - 25.0 * a.cos()] })).collect();
        let plain = limits(&line, &[], &[], &car());
        let winged = limits(&line, &[], &[], &Car { downforce: 3.0, ..car() });
        let weak = limits(&line, &[], &[], &Car { brake_n: 2000.0, ..car() });
        assert!(plain.iter().zip(&winged).all(|(a, b)| b >= a) && plain != winged);
        assert!(plain.iter().zip(&weak).all(|(a, b)| b <= a) && plain != weak);
    }

    #[test]
    fn times_rise_from_zero_and_bends_climbs_and_less_grip_are_slower() {
        let flat = times(&straight(500), &[], &[], &car());
        assert_eq!(flat[0], 0.0);
        assert!(flat.windows(2).all(|w| w[1] > w[0]));
        let twisty = times(&hairpins(500), &[], &[], &car());
        let len = |l: &[V]| l.windows(2).map(|w| ((w[1][0] - w[0][0]) as f64).hypot((w[1][1] - w[0][1]) as f64)).sum::<f64>();
        assert!(twisty[499] / len(&hairpins(500)) > flat[499] / len(&straight(500)), "bends cost time per metre");
        let up: Vec<f32> = (0..500).map(|i| i as f32 * 0.2).collect();
        assert!(times(&straight(500), &up, &[], &car())[499] > flat[499]);
        let wet = Car { grip: 0.6, ..car() };
        assert!(times(&hairpins(500), &[], &[], &wet)[499] > twisty[499]);
        assert!(times(&hairpins(500), &[], &[0.5; 500], &car())[499] > twisty[499], "a slippery stretch is slower");
        let strong = Car { power_w: 300_000.0, ..car() };
        assert!(times(&straight(500), &[], &[], &strong)[499] < flat[499]);
    }

    #[test]
    fn the_racing_line_stays_on_the_road_turns_less_and_is_faster() {
        let road: Vec<V> = (0..400).map(|i| [i as f32 * 2.0, (i as f32 * 0.05).sin() * 30.0]).collect();
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        assert_eq!(raced.len(), road.len());
        assert_eq!((raced[0], raced[399]), (road[0], road[399]), "the ends stay put");
        let low = raced.iter().map(|p| tarmac(&road, 4.0)(p[0], p[1])).fold(f32::MAX, f32::min);
        assert!(low >= LINE.margin_m - 0.1, "inside the road less the margin: {low}");
        assert!(times(&raced, &[], &[], &car())[399] < times(&road, &[], &[], &car())[399]);
        let tight = racing_line(&road, &vec![1.0; road.len()], LINE);
        assert!(road.iter().zip(&tight).all(|(c, p)| (c[0] - p[0]).hypot(c[1] - p[1]) < 0.05), "no room, the centre line");
    }

    #[test]
    fn a_junction_hop_back_and_sideways_leaves_no_kink() {
        let mut road: Vec<V> = (0..200).map(|i| [i as f32 * 2.0, 0.0]).collect();
        road.insert(100, [197.0, 1.5]);
        road.insert(101, [196.5, -1.0]);
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        let worst = raced.iter().map(|p| p[1].abs()).fold(0.0, f32::max);
        assert!(worst < 0.3, "the line runs straight past the hop, off by {worst}");
    }

    #[test]
    fn an_overshoot_into_a_junction_leaves_no_kink() {
        let mut road: Vec<V> = (0..50).map(|i| [i as f32 * 2.0, 0.0]).collect();
        road.push([100.0, 1.0]);
        road.extend((1..50).map(|i| [98.0, i as f32 * 2.0]));
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        let turn = |a: V, b: V, c: V| { let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]); (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-6) };
        let mut pts = raced.clone();
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.1);
        let sharpest = pts.windows(3).map(|w| turn(w[0], w[1], w[2])).fold(1.0, f32::min);
        assert!(sharpest > 0.5, "no step turns more than 60 degrees (cos {sharpest})");
    }

    #[test]
    fn a_v_hairpin_clips_its_inside_apex() {
        let mut road: Vec<V> = (0..60).map(|i| [i as f32 * 2.0, 0.0]).collect();
        road.extend((1..60).map(|i| [120.0 - i as f32 * 2.0 * 0.5, i as f32 * 2.0 * 0.87]));
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        let apex = [120.0 - 8.0 * 0.866, 8.0 * 0.5];
        let closest = raced.iter().map(|p| (p[0] - apex[0]).hypot(p[1] - apex[1])).fold(f32::MAX, f32::min);
        assert!(closest < LINE.margin_m + 1.0, "the line passes {closest} m from the apex");
        let mut pts = raced.clone();
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.1);
        let cos = |w: &[V]| { let (u, v) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [w[2][0] - w[1][0], w[2][1] - w[1][1]]); (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-6) };
        let sharpest = pts.windows(3).map(cos).fold(1.0, f32::min);
        assert!(sharpest > 0.9, "no kink against the outside edge (sharpest step cos {sharpest})");
    }

    #[test]
    fn shortness_takes_a_shorter_way_and_overlapping_tarmac_gives_room() {
        let road: Vec<V> = (0..400).map(|i| [i as f32 * 2.0, (i as f32 * 0.05).sin() * 30.0]).collect();
        let len = |l: &[V]| l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>();
        let smooth = racing_line(&road, &vec![4.0; road.len()], LINE);
        let short = racing_line(&road, &vec![4.0; road.len()], Line { shortness: 1.0, ..LINE });
        assert!(len(&short) < len(&smooth));
        let wide = racing_line(&road, &(0..400).map(|i| if (150..250).contains(&i) { 10.0 } else { 4.0 }).collect::<Vec<_>>(), LINE);
        let most = |l: &[V]| road.iter().zip(l).map(|(c, p)| (c[0] - p[0]).hypot(c[1] - p[1])).fold(0.0, f32::max);
        assert!(most(&wide) > most(&smooth), "a wider stretch of road is used");
    }

    #[test]
    fn a_later_stretch_of_the_route_alongside_is_never_jumped_to() {
        let mut road: Vec<V> = (0..=100).map(|i| [i as f32 * 2.0, 0.0]).collect();
        road.extend((1..=30).map(|i| [200.0, i as f32 * 2.0]));
        road.extend((1..=50).map(|i| [200.0 - i as f32 * 2.0, 60.0]));
        road.extend((1..=26).map(|i| [100.0, 60.0 - i as f32 * 2.0]));
        let back = road.len();
        road.extend((1..=50).map(|i| [100.0 - i as f32 * 2.0, 7.0]));
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        let low = raced[back + 5..road.len() - 5].iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        assert!(low > 7.0 - 4.0 + LINE.margin_m - 0.2, "the way back stays on its own road (lowest z {low})");
    }

    #[test]
    fn a_wiggle_narrower_than_the_road_is_driven_straight() {
        let road: Vec<V> = (0..200).map(|i| [i as f32 * 2.0, (i as f32 * 0.8).sin() * 0.5]).collect();
        let raced = racing_line(&road, &vec![4.0; road.len()], LINE);
        let (a, b) = (raced[20], raced[170]);
        let worst = raced[20..170].iter().map(|p| (p[1] - (a[1] + (b[1] - a[1]) * (p[0] - a[0]) / (b[0] - a[0]))).abs()).fold(0.0, f32::max);
        assert!(worst < 0.35, "the line runs nearly straight through the 0.5 m wiggle, off by {worst}");
    }

    #[test]
    fn the_pace_point_moves_along_the_line_with_time() {
        let line = straight(100);
        let t = times(&line, &[], &[], &car());
        let (p0, _) = at_time(&line, &t, 0.0).unwrap();
        let (mid, dir) = at_time(&line, &t, t[50]).unwrap();
        let (end, _) = at_time(&line, &t, t[99] + 5.0).unwrap();
        assert!(p0[0] < 1e-3 && (mid[0] - 100.0).abs() < 1e-3 && (end[0] - 198.0).abs() < 1e-3);
        assert!(dir[0] > 0.0);
    }

    #[test]
    fn coins_stand_on_the_outside_of_sharp_bends_off_the_racing_line() {
        let mut road: Vec<V> = (0..50).map(|i| [i as f32, 0.0]).collect();
        road.extend((1..24).map(|k| { let a = k as f32 / 24.0 * std::f32::consts::FRAC_PI_2; [49.0 + 15.0 * a.sin(), 15.0 - 15.0 * a.cos()] }));
        road.extend((0..50).map(|i| [64.0, 15.0 + i as f32]));
        let half = vec![5.0; road.len()];
        let raced = racing_line(&road, &half, LINE);
        let coins = bend_coins(&road, &half, &raced, 30.0, 10.0, 1.0, 3.0);
        assert_eq!(coins.len(), 1, "{coins:?}");
        let c = coins[0];
        let from_centre = (c[0] - 49.0).hypot(c[1] - 15.0);
        assert!(from_centre > 15.0 + 2.0, "outside the bend: {c:?}");
        assert!(raced.iter().all(|q| (q[0] - c[0]).hypot(q[1] - c[1]) >= 3.0));
        assert!(bend_coins(&straight(200), &vec![5.0; 200], &straight(200), 30.0, 10.0, 1.0, 3.0).is_empty(), "no coins on a straight");
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;

    #[test]
    fn the_speed_limit_falls_before_a_bend_and_not_after_it() {
        let car = Car { mass_kg: 1200.0, power_w: 100_000.0, drag: 0.4, grip: 1.0, driven: 0.5, top_mps: 60.0, roll: 0.0, downforce: 0.0, load_sens: 0.0, brake_n: f64::INFINITY, brake_grip: 1.0, pull: Vec::new(), shift_s: 0.0, balance: None };
        let mut line: Vec<V> = (0..100).map(|i| [i as f32 * 2.0, 0.0]).collect();
        line.extend((1..60).map(|i| [198.0, i as f32 * 2.0]));
        let v = limits(&line, &[], &[], &car);
        assert!(v[99] < 20.0 && v[0] > 40.0, "slow in the bend, free far before it");
        assert!(v[60] > v[80] && v[80] > v[99], "falling on the way in");
        assert!(v[130] > 40.0, "free after it");
    }

    fn cornering_car() -> Car {
        Car { mass_kg: 1200.0, power_w: 100_000.0, drag: 0.4, grip: 1.0, driven: 0.5, top_mps: 60.0, roll: 0.0, downforce: 2.0, load_sens: 0.1, brake_n: 11_000.0, brake_grip: 1.1, pull: Vec::new(), shift_s: 0.0, balance: None }
    }

    fn even() -> Balance {
        let axle = Axle { weight: 0.5, downforce: 1.0, grip: 1.0, brakes: 0.5 };
        Balance { front: axle, rear: axle, dive: 0.0 }
    }

    fn with(balance: Balance) -> Car {
        Car { balance: Some(balance), ..cornering_car() }
    }

    fn into_a_bend() -> Vec<V> {
        (0..100).map(|i| [i as f32 * 2.0, 0.0]).chain((1..30).map(|i| { let a = i as f32 * 0.1; [198.0 + 20.0 * a.sin(), 20.0 - 20.0 * a.cos()] })).collect()
    }

    #[test]
    fn evenly_shared_axles_brake_and_corner_like_the_whole_car() {
        let line = into_a_bend();
        let (whole, shared) = (limits(&line, &[], &[], &cornering_car()), limits(&line, &[], &[], &with(even())));
        assert!(whole.iter().zip(&shared).all(|(a, b)| (a - b).abs() < 1e-6), "{whole:?} {shared:?}");
    }

    #[test]
    fn the_weaker_axle_sets_the_cornering_speed() {
        let e = even();
        let lopsided = with(Balance { front: Axle { grip: 0.8, ..e.front }, rear: Axle { grip: 1.2, ..e.rear }, ..e });
        assert!(lopsided.corner_speed(20.0, 1.0) < with(e).corner_speed(20.0, 1.0));
    }

    #[test]
    fn brakes_sent_to_the_wrong_axle_stop_the_car_later_and_dive_wants_them_forward() {
        let biased = |front: f64, dive: f64| {
            let e = even();
            with(Balance { front: Axle { brakes: front, ..e.front }, rear: Axle { brakes: 1.0 - front, ..e.rear }, dive }).brake_accel(20.0, 1.0, 1e6)
        };
        assert!(biased(0.5, 0.0) > biased(1.0, 0.0) && biased(0.5, 0.0) > biased(0.0, 0.0));
        assert!(biased(0.65, 0.25) > biased(0.35, 0.25), "braking presses the front tyres down and lifts the rear");
        assert!(biased(0.0, 5.0).is_finite(), "a lifted axle just stops helping");
    }

    #[test]
    fn a_car_on_the_line_keeps_the_lines_own_limits() {
        let (line, car) = (into_a_bend(), cornering_car());
        let known = limits(&line, &[], &[], &car);
        let r = rejoin(&line, 100.0, [101.0, 0.0], 25.0).unwrap();
        assert_eq!(r.here, 50);
        let end = r.first + r.path.len();
        let live = limits_into(&r.path, &[], &[], &car, &known[r.joined.min(end)..end]);
        assert!((r.here..end).all(|i| (live[i - r.first] - known[i]).abs() < 1e-3));
    }

    #[test]
    fn a_car_off_the_line_starts_from_its_own_place_and_eases_back() {
        let line: Vec<V> = (0..200).map(|i| [i as f32 * 2.0, 0.0]).collect();
        for side in [-4.0, 4.0] {
            let r = rejoin(&line, 90.0, [100.0, side], 20.0).unwrap();
            let at = |i: usize| r.path[i - r.first];
            assert!((at(50)[1] - side).abs() < 1e-3, "{:?}", at(50));
            assert!(at(r.joined)[1].abs() < 1e-3);
            assert!((50..r.joined).all(|i| at(i + 1)[1].abs() <= at(i)[1].abs()));
        }
        assert_eq!(rejoin(&[], 0.0, [0.0, 0.0], 0.0), None);
    }

    #[test]
    fn slippery_ground_under_the_car_brings_the_braking_forward() {
        let (line, car) = (into_a_bend(), cornering_car());
        let known = limits(&line, &[], &[], &car);
        let r = rejoin(&line, 150.0, [150.0, 5.0], 25.0).unwrap();
        let end = r.first + r.path.len();
        let known_end = &known[r.joined.min(end)..end];
        let on = |grip: f32| limits_into(&r.path, &[], &vec![grip; r.path.len()], &car, known_end)[r.here - r.first];
        assert!(on(0.4) < on(1.0));
    }
}

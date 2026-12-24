//! Where a car's body has been pushed in: a coarse grid of offsets over the body box, which the drawn body and the wheel mounts both follow.

use gdcompat::Vec3;

const NODES: [usize; 3] = [5, 3, 9];
const LONGEST_CAR_M: f32 = 30.0;
const COUNT: usize = NODES[0] * NODES[1] * NODES[2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub at: Vec3,
    pub push: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hub {
    pub at: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    pub moved: Vec3,
    pub down: Vec3,
}

impl Mount {
    pub const STRAIGHT: Mount = Mount { moved: Vec3::ZERO, down: Vec3::new(0.0, -1.0, 0.0) };

    pub fn lean(&self) -> f32 {
        if self.down.x == 0.0 { 0.0 } else { libm::atan2f(-self.down.x, -self.down.y) }
    }

    pub fn eased(&self, keep: f32) -> Mount {
        Mount { moved: self.moved * keep, down: Mount::STRAIGHT.down.lerp(self.down, keep).normalized() }
    }
}

impl Default for Mount {
    fn default() -> Self {
        Mount::STRAIGHT
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dents {
    lo: Vec3,
    size: Vec3,
    offsets: [Vec3; COUNT],
}

impl Default for Dents {
    fn default() -> Self {
        Dents::new(Vec3::new(-1.0, -0.5, -2.0), Vec3::new(1.0, 0.5, 2.0))
    }
}

fn split(x: f32, lo: f32, size: f32, nodes: usize) -> (usize, f32) {
    let cells = (nodes - 1) as f32;
    let t = ((x - lo) / size * cells).clamp(0.0, cells);
    let i = (t as usize).min(nodes - 2);
    (i, t - i as f32)
}

fn index(x: usize, y: usize, z: usize) -> usize {
    (z * NODES[1] + y) * NODES[0] + x
}

impl Dents {
    pub fn new(lo: Vec3, hi: Vec3) -> Dents {
        let size = hi - lo;
        Dents { lo, size: Vec3::new(size.x.max(0.01), size.y.max(0.01), size.z.max(0.01)), offsets: [Vec3::ZERO; COUNT] }
    }

    pub fn any(&self) -> bool {
        self.offsets.iter().any(|o| *o != Vec3::ZERO)
    }

    pub fn gap(&self, other: &Dents) -> f32 {
        if (self.lo, self.size) != (other.lo, other.size) {
            return f32::INFINITY;
        }
        self.offsets.iter().zip(&other.offsets).map(|(a, b)| a.distance_to(*b)).fold(0.0, f32::max)
    }

    pub fn clear(&mut self) {
        self.offsets = [Vec3::ZERO; COUNT];
    }

    pub fn ease(&mut self, keep: f32) {
        for o in &mut self.offsets {
            *o = *o * keep;
        }
    }

    fn node(&self, x: usize, y: usize, z: usize) -> Vec3 {
        let share = |i: usize, n: usize| i as f32 / (n - 1) as f32;
        Vec3::new(self.lo.x + self.size.x * share(x, NODES[0]), self.lo.y + self.size.y * share(y, NODES[1]), self.lo.z + self.size.z * share(z, NODES[2]))
    }

    pub fn push(&mut self, hit: Hit, depth: f32, radius: f32, deepest: f32) {
        let push = hit.push.normalized() * depth;
        for z in 0..NODES[2] {
            for y in 0..NODES[1] {
                for x in 0..NODES[0] {
                    let t = (1.0 - self.node(x, y, z).distance_to(hit.at) / radius.max(0.01)).max(0.0);
                    let o = &mut self.offsets[index(x, y, z)];
                    *o = (*o + push * (t * t * (3.0 - 2.0 * t))).limit_length(deepest);
                }
            }
        }
    }

    pub fn sample(&self, at: Vec3) -> Vec3 {
        let (x, fx) = split(at.x, self.lo.x, self.size.x, NODES[0]);
        let (y, fy) = split(at.y, self.lo.y, self.size.y, NODES[1]);
        let (z, fz) = split(at.z, self.lo.z, self.size.z, NODES[2]);
        let row = |y: usize, z: usize| self.offsets[index(x, y, z)].lerp(self.offsets[index(x + 1, y, z)], fx);
        let sheet = |z: usize| row(y, z).lerp(row(y + 1, z), fy);
        sheet(z).lerp(sheet(z + 1), fz)
    }

    pub fn bend(&self, hub: Hub, angle_max: f32, move_max: f32) -> (f64, Mount) {
        let r = hub.radius;
        let at = |x: f32, y: f32, z: f32| self.sample(hub.at + Vec3::new(x, y, z));
        let (ahead, behind) = (at(0.0, 0.0, -r), at(0.0, 0.0, r));
        let toe = libm::atan2f(behind.x - ahead.x, (2.0 * r + behind.z - ahead.z).max(r)).clamp(-angle_max, angle_max);
        let (above, below) = (at(0.0, r, 0.0), at(0.0, -r, 0.0));
        let drop = (2.0 * r + above.y - below.y).max(r);
        let lean = Vec3::new((below.x - above.x) / drop, 0.0, (below.z - above.z) / drop).limit_length(libm::tanf(angle_max));
        (toe as f64, Mount { moved: at(0.0, 0.0, 0.0).limit_length(move_max), down: Vec3::new(lean.x, -1.0, lean.z).normalized() })
    }

    pub fn pack(&self) -> ([[f32; 3]; 2], Vec<i8>) {
        let cm = |v: f32| (v * 100.0).round() as i8;
        let packed: Vec<i8> = self.offsets.iter().flat_map(|o| [cm(o.x), cm(o.y), cm(o.z)]).collect();
        let empty = packed.iter().all(|v| *v == 0);
        ([crate::vehicle::arr(self.lo), crate::vehicle::arr(self.size)], if empty { Vec::new() } else { packed })
    }

    pub fn unpack([lo, size]: [[f32; 3]; 2], cm: &[i8]) -> Option<Dents> {
        let sane = lo.iter().all(|v| v.abs() < LONGEST_CAR_M) && size.iter().all(|v| *v > 0.0 && *v < LONGEST_CAR_M);
        if !sane || !(cm.is_empty() || cm.len() == COUNT * 3) {
            return None;
        }
        let v = |a: [f32; 3]| Vec3::new(a[0], a[1], a[2]);
        let mut dents = Dents::new(v(lo), v(lo) + v(size));
        dents.load_flat(&cm.iter().map(|v| *v as f32 / 100.0).collect::<Vec<_>>());
        Some(dents)
    }

    pub fn to_flat(&self) -> Vec<f32> {
        if !self.any() {
            return Vec::new();
        }
        self.offsets.iter().flat_map(|o| [o.x, o.y, o.z]).collect()
    }

    pub fn load_flat(&mut self, flat: &[f32]) {
        self.clear();
        if flat.len() == COUNT * 3 && flat.iter().all(|v| v.is_finite()) {
            for (o, v) in self.offsets.iter_mut().zip(flat.chunks_exact(3)) {
                *o = Vec3::new(v[0], v[1], v[2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_dents_come_back_to_the_nearest_centimetre_and_nonsense_is_refused() {
        let mut d = Dents::new(Vec3::new(-0.8, -0.4, -2.0), Vec3::new(0.8, 0.9, 2.1));
        assert!(d.pack().1.is_empty());
        d.push(Hit { at: Vec3::new(-0.8, 0.0, -2.0), push: Vec3::new(1.0, 0.0, 1.0) }, 0.4, 1.0, 0.6);
        let (bounds, cm) = d.pack();
        let back = Dents::unpack(bounds, &cm).unwrap();
        let at = Vec3::new(-0.7, 0.1, -1.7);
        assert!(back.any() && back.sample(at).distance_to(d.sample(at)) < 0.01);
        assert!(!Dents::unpack(bounds, &[]).unwrap().any());
        assert!(Dents::unpack(bounds, &[1, 2, 3]).is_none());
        assert!(Dents::unpack([[f32::NAN; 3], bounds[1]], &cm).is_none());
        assert!(Dents::unpack([bounds[0], [1e9; 3]], &cm).is_none());
    }

    const ANGLE: f32 = 0.4;
    const MOVE: f32 = 0.2;

    fn body() -> Dents {
        Dents::new(Vec3::new(-0.9, -0.4, -2.0), Vec3::new(0.9, 0.7, 2.0))
    }

    fn hub(x: f32, z: f32) -> Hub {
        Hub { at: Vec3::new(x, -0.1, z), radius: 0.3 }
    }

    fn struck(at: [f32; 3], push: [f32; 3]) -> Dents {
        let mut d = body();
        d.push(Hit { at: Vec3::new(at[0], at[1], at[2]), push: Vec3::new(push[0], push[1], push[2]) }, 0.4, 1.0, 0.6);
        d
    }

    #[test]
    fn a_hit_pushes_in_the_place_it_landed_and_leaves_the_far_end_alone() {
        let d = struck([0.0, 0.0, -2.0], [0.0, 0.0, 1.0]);
        assert!(d.sample(Vec3::new(0.0, 0.0, -2.0)).z > 0.2);
        assert_eq!(d.sample(Vec3::new(0.0, 0.0, 1.8)), Vec3::ZERO);
    }

    #[test]
    fn the_gap_between_two_shapes_is_the_furthest_any_spot_differs() {
        let straight = Dents::default();
        let mut dented = straight.clone();
        dented.offsets[7] = Vec3::new(0.0, 0.03, 0.04);
        dented.offsets[9] = Vec3::new(0.01, 0.0, 0.0);
        assert!((dented.gap(&straight) - 0.05).abs() < 1e-6);
        assert_eq!(dented.gap(&dented), 0.0);
        let longer = Dents::new(Vec3::new(-1.0, -0.5, -3.0), Vec3::new(1.0, 0.5, 3.0));
        assert_eq!(longer.gap(&straight), f32::INFINITY);
    }

    #[test]
    fn repeated_hits_stop_at_the_deepest_dent() {
        let mut d = body();
        for _ in 0..20 {
            d.push(Hit { at: Vec3::new(0.9, 0.0, 0.0), push: Vec3::new(-1.0, 0.0, 0.0) }, 0.4, 1.0, 0.6);
        }
        assert!((d.sample(Vec3::new(0.9, 0.15, 0.0)).length() - 0.6).abs() < 1e-4);
    }

    #[test]
    fn a_side_hit_ahead_of_a_wheel_turns_and_moves_only_that_wheel() {
        let d = struck([-0.9, 0.0, -1.6], [1.0, 0.0, 0.0]);
        let (toe, mount) = d.bend(hub(-0.7, -1.2), ANGLE, MOVE);
        assert!(toe < -0.02 && mount.moved.x > 0.02, "{toe} {mount:?}");
        for (x, z) in [(0.7, -1.2), (-0.7, 1.2), (0.7, 1.2)] {
            assert_eq!(d.bend(hub(x, z), ANGLE, MOVE), (0.0, Mount::STRAIGHT));
        }
    }

    #[test]
    fn a_square_head_on_hit_pushes_both_front_wheels_back_without_steering_them() {
        let d = struck([0.0, 0.0, -2.0], [0.0, 0.0, 1.0]);
        let (l, r) = (d.bend(hub(-0.5, -1.5), ANGLE, MOVE), d.bend(hub(0.5, -1.5), ANGLE, MOVE));
        assert!(l.0.abs() < 1e-6 && r.0.abs() < 1e-6);
        assert!(l.1.moved.z > 0.0 && (l.1.moved.z - r.1.moved.z).abs() < 1e-5);
    }

    #[test]
    fn a_push_high_on_the_side_tips_the_wheel_and_the_line_it_travels_along() {
        let d = struck([-0.9, 0.7, -1.2], [1.0, 0.0, 0.0]);
        let (_, mount) = d.bend(hub(-0.7, -1.2), ANGLE, MOVE);
        assert!(mount.lean() > 0.02 && mount.down.x < 0.0, "{mount:?}");
        assert!((mount.down.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_hit_from_below_lifts_the_mount() {
        let d = struck([-0.7, -0.4, -1.2], [0.0, 1.0, 0.0]);
        assert!(d.bend(hub(-0.7, -1.2), ANGLE, MOVE).1.moved.y > 0.05);
    }

    #[test]
    fn the_bend_never_passes_its_limits() {
        let mut d = body();
        for _ in 0..20 {
            d.push(Hit { at: Vec3::new(-0.9, 0.5, -1.7), push: Vec3::new(1.0, 0.5, 0.3) }, 0.6, 0.8, 2.0);
        }
        let (toe, mount) = d.bend(hub(-0.7, -1.2), 0.1, 0.05);
        assert!(toe.abs() <= 0.1 + 1e-6 && mount.moved.length() <= 0.05 + 1e-6 && mount.lean().abs() <= 0.1 + 1e-5);
    }

    #[test]
    fn dents_survive_being_flattened_and_junk_reads_as_undamaged() {
        let d = struck([0.9, 0.0, 0.5], [-1.0, 0.0, 0.2]);
        let mut back = body();
        back.load_flat(&d.to_flat());
        assert_eq!(back, d);
        back.load_flat(&[1.0; 7]);
        assert!(!back.any() && back.to_flat().is_empty());
    }
}

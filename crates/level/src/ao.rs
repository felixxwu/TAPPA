//! The ground's fake ambient occlusion: a coarse map of darkening round buildings, log piles and trees that the terrain shader reads.

pub const TREE_STRENGTH: f32 = 0.35;
pub const BUILDING_STRENGTH: f64 = 0.5;
pub const LOG_STRENGTH: f64 = 0.45;
pub const TREE_RADIUS_SCALE: f32 = 0.3;
pub const BUILDING_REACH_M: f64 = 3.0;
pub const LOG_REACH_M: f64 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub centre: [f32; 2],
    pub length_dir: [f32; 2],
    pub half_length_width: [f32; 2],
}

impl Footprint {
    pub fn building(x: f32, z: f32, rot: f32, length: f32, width: f32) -> Footprint {
        Footprint { centre: [x, z], length_dir: [rot.cos(), rot.sin()], half_length_width: [length / 2.0, width / 2.0] }
    }

    pub fn shop(x: f32, z: f32, yaw: f32, local_box: [f32; 5]) -> Footprint {
        let [x0, x1, z0, z1, _height] = local_box;
        let (s, c) = yaw.sin_cos();
        let local = [(x0 + x1) * 0.5, (z0 + z1) * 0.5];
        let axis = [c, -s];
        let side = [s, c];
        Footprint {
            centre: [x + axis[0] * local[0] + side[0] * local[1], z + axis[1] * local[0] + side[1] * local[1]],
            length_dir: axis,
            half_length_width: [(x1 - x0) * 0.5, (z1 - z0) * 0.5],
        }
    }
}

pub struct Ao {
    size: f64,
    n: usize,
    ground: Vec<u8>,
    trees: Vec<u8>,
}

fn length(v: [f32; 2]) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

impl Ao {
    pub fn new(size: f64, n: usize) -> Ao {
        Ao { size, n, ground: vec![255; n * n], trees: vec![0; n * n * 2] }
    }

    fn cell(&self) -> f64 {
        self.size / (self.n - 1) as f64
    }

    pub fn stamp_trees(&mut self, transforms_3x4: &[f32], radius_per_width: f32) {
        let inv = 1.0 / self.cell();
        let off = self.size * 0.5;
        for t in transforms_3x4.chunks_exact(12) {
            let fx = (t[3] as f64 + off) * inv;
            let fz = (t[11] as f64 + off) * inv;
            let (c, r) = (fx.round(), fz.round());
            if c < 0.0 || r < 0.0 || c >= self.n as f64 || r >= self.n as f64 {
                continue;
            }
            let rad = (length([t[0], t[8]]) as f64 * radius_per_width as f64 * inv * 255.0).round().clamp(1.0, 255.0) as u8;
            let k = (r as usize * self.n + c as usize) * 2;
            if rad <= self.trees[k + 1] {
                continue;
            }
            let q = |f: f64, i: f64| (((f - i + 0.5) * 16.0) as i32).clamp(0, 15) as u8;
            self.trees[k] = q(fx, c) << 4 | q(fz, r);
            self.trees[k + 1] = rad;
        }
    }

    pub fn stamp_box(&mut self, f: &Footprint, reach_m: f64, strength: f64) {
        let side = [-f.length_dir[1], f.length_dir[0]];
        let span = length(f.half_length_width) as f64 + reach_m;
        let inv = 1.0 / self.cell();
        let off = self.size * 0.5;
        let (cx, cz) = (f.centre[0] as f64, f.centre[1] as f64);
        let last = self.n as i64 - 1;
        let lo = |v: f64| ((v - span + off) * inv).floor().max(0.0) as i64;
        let hi = |v: f64| ((v + span + off) * inv).ceil().min(last as f64) as i64;
        for r in lo(cz)..=hi(cz) {
            for c in lo(cx)..=hi(cx) {
                let d = [(c as f64 / inv - off) as f32 - f.centre[0], (r as f64 / inv - off) as f32 - f.centre[1]];
                let along = (d[0] * f.length_dir[0] + d[1] * f.length_dir[1]).abs() - f.half_length_width[0];
                let across = (d[0] * side[0] + d[1] * side[1]).abs() - f.half_length_width[1];
                let out = length([along.max(0.0), across.max(0.0)]) as f64;
                let t = 1.0 - out / reach_m.max(0.001);
                if t <= 0.0 {
                    continue;
                }
                let v = (255.0 - (255.0 * strength * t * t).trunc()) as u8;
                let at = r as usize * self.n + c as usize;
                self.ground[at] = self.ground[at].min(v);
            }
        }
    }

    pub fn rgba(&self) -> Vec<u8> {
        (0..self.n * self.n).flat_map(|i| [self.ground[i], self.trees[i * 2], self.trees[i * 2 + 1], 255]).collect()
    }

    pub fn ground(&self) -> &[u8] {
        &self.ground
    }

    pub fn trees(&self) -> &[u8] {
        &self.trees
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_darkens_inside_and_fades_to_clear() {
        let mut ao = Ao::new(20.0, 21);
        ao.stamp_box(&Footprint { centre: [0.0, 0.0], length_dir: [1.0, 0.0], half_length_width: [2.0, 1.0] }, 3.0, 0.5);
        let at = |x: usize, z: usize| ao.ground()[z * 21 + x];
        assert_eq!(at(10, 10), 128);
        assert!(at(10, 10) < at(13, 10) && at(13, 10) < 255);
        assert_eq!(at(18, 10), 255);
    }

    #[test]
    fn the_wider_tree_keeps_a_shared_texel() {
        let mut ao = Ao::new(20.0, 21);
        let tree = |w: f32| [w, 0.0, 0.0, 0.1, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, w, 0.1];
        let mut xf = tree(2.0).to_vec();
        xf.extend(tree(8.0));
        ao.stamp_trees(&xf, 0.3);
        assert!(ao.trees()[(10 * 21 + 10) * 2 + 1] >= 100);
    }
}

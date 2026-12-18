//! The fixed icy-patch mask: one noise field over the map, identical on every snow stage, shared by grip and the shader.

const EDGE_WIDTH: f32 = 0.05;

fn hash(ix: i32, iz: i32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x9E37_79B1) ^ (iz as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

fn fade(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub fn ice_noise(x: f64, z: f64, freq_per_m: f64) -> f32 {
    let (px, pz) = (x * freq_per_m, z * freq_per_m);
    let (fx, fz) = (px.floor(), pz.floor());
    let (ix, iz) = (fx as i32, fz as i32);
    let (tx, tz) = (fade((px - fx) as f32), fade((pz - fz) as f32));
    let top = hash(ix, iz) + (hash(ix + 1, iz) - hash(ix, iz)) * tx;
    let bottom = hash(ix, iz + 1) + (hash(ix + 1, iz + 1) - hash(ix, iz + 1)) * tx;
    top + (bottom - top) * tz
}

pub fn ice_at(x: f64, z: f64, freq_per_m: f64, cutoff: f64) -> f32 {
    let n = ice_noise(x, z, freq_per_m);
    let c = cutoff as f32;
    let t = ((n - c) / EDGE_WIDTH).clamp(0.0, 1.0);
    if c >= 1.0 { 0.0 } else { fade(t) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(freq: f64, cutoff: f64) -> Vec<f32> {
        (0..2000).map(|i| ice_at(i as f64 * 0.5, 137.0, freq, cutoff)).collect()
    }

    #[test]
    fn same_inputs_give_same_ice() {
        assert_eq!(ice_at(12.3, -45.6, 0.05, 0.6), ice_at(12.3, -45.6, 0.05, 0.6));
    }

    #[test]
    fn ice_stays_between_zero_and_one() {
        assert!(scan(0.05, 0.5).iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn cutoff_one_means_no_ice() {
        assert!(scan(0.05, 1.0).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn cutoff_zero_means_ice_everywhere() {
        assert!(scan(0.05, -0.1).iter().all(|&v| v == 1.0));
    }

    #[test]
    fn middle_cutoff_gives_patches_with_gaps() {
        let s = scan(0.05, 0.6);
        assert!(s.iter().any(|&v| v == 1.0));
        assert!(s.iter().any(|&v| v == 0.0));
    }

    #[test]
    fn higher_frequency_flips_more_often() {
        let flips = |s: Vec<f32>| s.windows(2).filter(|w| (w[0] > 0.5) != (w[1] > 0.5)).count();
        assert!(flips(scan(0.4, 0.5)) > flips(scan(0.02, 0.5)));
    }

    #[test]
    fn negative_coordinates_are_continuous() {
        let a = ice_noise(-0.001, -0.001, 0.1);
        let b = ice_noise(0.001, 0.001, 0.1);
        assert!((a - b).abs() < 0.05);
    }
}

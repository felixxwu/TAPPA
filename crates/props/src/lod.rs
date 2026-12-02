//! Level of detail for generated triangle meshes: far copies drop parts too thin to cover a pixel.

use std::collections::HashMap;

/// The thinnest-part sizes dropped by the levels of a part-dropping LOD chain.
pub const PART_ERRORS_M: [f32; 3] = [0.12, 0.25, 0.5];

/// The coarsest level usable at distance `d`, 0 being full detail. `px_per_m` is the pixels a metre covers at 1 m, so an error is under a pixel once `d >= error * px_per_m`.
pub fn level_for(errors: impl IntoIterator<Item = f32>, d: f32, px_per_m: f32) -> usize {
    errors.into_iter().take_while(|e| d >= e * px_per_m).count()
}

/// The vertex indices of a triangle list left after dropping each connected part whose middle bounding-box side is under `min_m`.
pub fn big_parts(pos: &[[f32; 3]], min_m: f32) -> Vec<u32> {
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    let mut parent: Vec<u32> = (0..pos.len() as u32).collect();
    let mut seen = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        let i = i as u32;
        let shared = *seen.entry(p.map(|v| (v * 1000.0).round() as i64)).or_insert(i);
        for other in [shared, i - i % 3] {
            let (a, b) = (root(&mut parent, i), root(&mut parent, other));
            parent[a as usize] = b;
        }
    }
    let mut bounds: HashMap<u32, ([f32; 3], [f32; 3])> = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        let b = bounds.entry(root(&mut parent, i as u32)).or_insert((*p, *p));
        for k in 0..3 {
            (b.0[k], b.1[k]) = (b.0[k].min(p[k]), b.1[k].max(p[k]));
        }
    }
    (0..pos.len() as u32)
        .filter(|&i| {
            let (lo, hi) = bounds[&root(&mut parent, i)];
            let mut side = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
            side.sort_by(f32::total_cmp);
            side[1] >= min_m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_parts_go_and_wide_ones_stay() {
        let wall = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 3.0, 0.0]];
        let stick = [[9.0, 0.0, 0.0], [9.05, 0.0, 0.0], [9.05, 2.0, 0.0]];
        let mesh: Vec<_> = wall.into_iter().chain(stick).collect();
        assert_eq!(big_parts(&mesh, 0.12), [0, 1, 2]);
        assert_eq!(big_parts(&mesh, 0.01).len(), 6);
    }

    #[test]
    fn a_level_waits_until_its_error_is_under_a_pixel() {
        assert_eq!(level_for(PART_ERRORS_M, 50.0, 565.0), 0);
        assert_eq!(level_for(PART_ERRORS_M, 100.0, 565.0), 1);
        assert_eq!(level_for(PART_ERRORS_M, 1000.0, 565.0), 3);
    }
}

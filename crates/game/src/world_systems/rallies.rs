//! `LevelRallies`' pure rules: which baked line a rally end draws and where its spectator groups stand.

use gdcompat::hash::{hash, Value as H};

const AREA_HALF_L: f64 = 25.0;
const CROWD_SIDE_M: f64 = 5.6;
const CROWD_STEP_M: f64 = 7.0;
pub const CROWD_R: f64 = 2.2;
pub const CROWD_N: usize = 6;
const CONTROL_ZONE: (f64, f64) = (-5.0, 13.0);

/// The baked variant (by seed) a rally end draws, picked by a hash of its rally and end; `None` with none baked.
pub fn variant_for(rally: &str, end: &str, seeds: &[i64]) -> Option<i64> {
    let mut sorted = seeds.to_vec();
    sorted.sort_unstable();
    let h = hash(&H::Str(&format!("{rally}/{end}"))) ;
    sorted.get(h as usize % sorted.len().max(1)).copied()
}

/// Spectator group centres {x, z} along both sides of a line at (x, z) turned by `yaw`, leaving out the start control.
pub fn crowd_groups(x: f64, z: f64, yaw: f64) -> Vec<(f64, f64)> {
    let (s, c) = yaw.sin_cos();
    let mut out = Vec::new();
    for side in [-1.0, 1.0] {
        let mut along = -AREA_HALF_L + CROWD_R;
        while along <= AREA_HALF_L - CROWD_R {
            if along < CONTROL_ZONE.0 || along > CONTROL_ZONE.1 {
                let (lx, lz) = (side * CROWD_SIDE_M, along);
                out.push((x + c * lx + s * lz, z - s * lx + c * lz));
            }
            along += CROWD_STEP_M;
        }
    }
    out
}

/// `crowd_groups` as the spectator groups `Spectators::set_extra` takes.
pub fn crowd_defs(x: f64, z: f64, yaw: f64) -> Vec<crate::spectators::GroupDef> {
    crowd_groups(x, z, yaw).into_iter().map(|(x, z)| crate::spectators::GroupDef { x, z, r: CROWD_R, n: CROWD_N, on_road: false }).collect()
}

/// One piece of baked sign text standing in the world: `pos` is its centre, `normal` the way it faces, `w` x `h` metres the room it fits in.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub color: [f32; 4],
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub w: f32,
    pub h: f32,
}

fn hex_color(s: &str) -> [f32; 4] {
    let h = s.trim_start_matches('#');
    let d: Vec<u32> = h.chars().filter_map(|c| c.to_digit(16)).collect();
    let (r, g, b) = match d.len() {
        3 => (d[0] * 17, d[1] * 17, d[2] * 17),
        6 => (d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5]),
        _ => (255, 255, 255),
    };
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The labels of a start line standing at `(x, y, z)` turned to `yaw`, from its baked `texts` (`LevelBuildings.text_label` placed under `line_model`'s root).
pub fn line_labels(texts: &serde_json::Value, x: f64, y: f64, z: f64, yaw: f64) -> Vec<Label> {
    let (s, c) = yaw.sin_cos();
    let num = |v: &serde_json::Value, i: usize, d: f64| v[i].as_f64().unwrap_or(d);
    let turn = |v: [f64; 3]| [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]];
    texts
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let p = [num(&t["p"], 0, 0.0), num(&t["p"], 1, 0.0), num(&t["p"], 2, 0.0)];
            let q = [num(&t["q"], 0, 0.0), num(&t["q"], 1, 0.0), num(&t["q"], 2, 0.0), num(&t["q"], 3, 1.0)];
            let n = turn([2.0 * (q[0] * q[2] + q[3] * q[1]), 2.0 * (q[1] * q[2] - q[3] * q[0]), 1.0 - 2.0 * (q[0] * q[0] + q[1] * q[1])]);
            let p = turn(p);
            Label {
                text: t["text"].as_str().unwrap_or("").to_string(),
                color: hex_color(t["color"].as_str().unwrap_or("#ffffff")),
                pos: [(x + p[0]) as f32, (y + p[1]) as f32, (z + p[2]) as f32],
                normal: [n[0] as f32, n[1] as f32, n[2] as f32],
                w: t["w"].as_f64().unwrap_or(1.0) as f32,
                h: t["h"].as_f64().unwrap_or(0.2) as f32,
            }
        })
        .collect()
}

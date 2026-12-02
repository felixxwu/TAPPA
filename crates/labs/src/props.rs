//! Fences, hedges and log piles for the editor's preview: the game's own prop meshes (crates/props) flattened into arrays for three.js.

use crate::ground::LabGround;
use props::{clear_of_road, leaf_pixels, net_pixels, Surface};
use wasm_bindgen::prelude::*;

/// Triangle lists as flat arrays: solid parts carry colours, netting does not (the page tints it).
#[wasm_bindgen]
#[derive(Default)]
pub struct LabProps {
    positions: Vec<f32>,
    colors: Vec<f32>,
    uvs: Vec<f32>,
    net_positions: Vec<f32>,
    net_uvs: Vec<f32>,
}

#[wasm_bindgen]
impl LabProps {
    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<f32> {
        self.colors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn uvs(&self) -> Vec<f32> {
        self.uvs.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn net_positions(&self) -> Vec<f32> {
        self.net_positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn net_uvs(&self) -> Vec<f32> {
        self.net_uvs.clone()
    }
}

impl LabProps {
    fn add(&mut self, mesh: &props::PropMesh) {
        for v in &mesh.vertices {
            if mesh.surface == Surface::Net {
                self.net_positions.extend(v.pos);
                self.net_uvs.extend(v.uv);
            } else {
                self.positions.extend(v.pos);
                self.colors.extend(&v.color[..3]);
                self.uvs.extend(v.uv);
            }
        }
    }
}

/// Every fence and hedge in `lines_json` (`[{kind, pts: [[x, z], ..]}, ..]`), standing on the ground and skipping spans near a road.
#[wasm_bindgen]
pub fn fence_meshes(ground: &LabGround, lines_json: &str) -> LabProps {
    let list: serde_json::Value = serde_json::from_str(lines_json).unwrap_or_default();
    let lines: Vec<(bool, Vec<[f32; 2]>)> = list.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .map(|f| (f["kind"] == "hedge", f["pts"].as_array().map_or_else(Vec::new, |p| p.iter().map(|p| [p[0].as_f64().unwrap_or(0.0) as f32, p[1].as_f64().unwrap_or(0.0) as f32]).collect())))
            .collect()
    });
    let height = |x: f32, z: f32| ground.height(x as f64, z as f64) as f32;
    let clear = |x: f32, z: f32| ground.nearest_road(x as f64, z as f64).is_none_or(|n| clear_of_road(n.dist as f32, n.half_width as f32));
    let mut out = LabProps::default();
    for m in props::fences(&lines, &height, &clear, 500.0) {
        out.add(&m);
    }
    out
}

/// The `index`th roadside pile of the level as the game builds it, standing at (x, z) with its logs along `rot` (the road heading plus a quarter turn).
#[wasm_bindgen]
pub fn log_pile_mesh(ground: &LabGround, index: i32, x: f32, z: f32, rot: f32) -> LabProps {
    let i = index as i64;
    let (rows, base, sections) = (4 + i % 3, 7 + i % 4, 1 + i % 2);
    let y = ground.height(x as f64, z as f64) as f32 - 0.1;
    let phi = std::f32::consts::FRAC_PI_2 - rot;
    let (s, c) = phi.sin_cos();
    let place = [[c, 0.0, s, x], [0.0, 1.0, 0.0, y], [-s, 0.0, c, z]];
    let vertices = props::log_pile(i + 1, i % 2 == 1, rows as i32, base as i32, 4.0, 0.16, sections as i32, &place, 0);
    let mut out = LabProps::default();
    out.add(&props::PropMesh::new(Surface::Bark, vertices, 0.0));
    out
}

/// The leaf noise as 32x32 RGBA8 pixels.
#[wasm_bindgen]
pub fn leaf_texture() -> Vec<u8> {
    leaf_pixels()
}

/// The stock netting as 16x128 RGBA8 pixels (row 0 is the top).
#[wasm_bindgen]
pub fn net_texture() -> Vec<u8> {
    net_pixels()
}

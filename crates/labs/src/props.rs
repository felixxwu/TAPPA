//! Fences, hedges and log piles for the editor's preview: the game's own prop meshes (crates/props) flattened into arrays for three.js.

use crate::ground::LabGround;
use props::{clear_of_road, leaf_pixels, net_pixels, Surface};
use wasm_bindgen::prelude::*;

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

#[wasm_bindgen]
pub fn log_pile_mesh(ground: &LabGround, index: usize, x: f32, z: f32) -> LabProps {
    let mut out = LabProps::default();
    out.add(&props::PropMesh::new(Surface::Bark, ground.log_pile(index, x, z).mesh(0), 0.0));
    out
}

#[wasm_bindgen]
pub fn log_pile_footprint(ground: &LabGround, index: usize, x: f32, z: f32) -> Vec<f32> {
    let pile = ground.log_pile(index, x, z);
    let ([width, _, length], [.., along]) = (pile.size(), pile.columns);
    vec![pile.foot[0], pile.foot[2], along[2].atan2(along[0]), length, width]
}

#[wasm_bindgen]
pub fn leaf_texture() -> Vec<u8> {
    leaf_pixels()
}

#[wasm_bindgen]
pub fn net_texture() -> Vec<u8> {
    net_pixels()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_pile_is_drawn_where_its_footprint_says() {
        let road = r#"{"roads": [[{"x":-60,"z":0,"w":3,"tension":1},{"x":60,"z":0,"w":3,"tension":1}]]}"#;
        for json in [road, "{}"] {
            let ground = LabGround::from_json(json, Vec::new(), 200.0);
            let [x, z, rot, length, width] = log_pile_footprint(&ground, 3, 10.0, 12.0)[..] else { panic!("five numbers") };
            assert_eq!([x, z], [10.0, 12.0]);
            let mesh = log_pile_mesh(&ground, 3, 10.0, 12.0);
            for p in mesh.positions().chunks_exact(3) {
                let d = [p[0] - x, p[2] - z];
                let along = d[0] * rot.cos() + d[1] * rot.sin();
                let across = d[1] * rot.cos() - d[0] * rot.sin();
                assert!(along.abs() < length / 2.0 + 0.4 && across.abs() < width / 2.0 + 0.2, "{along} {across} outside {length} x {width}");
            }
        }
    }
}

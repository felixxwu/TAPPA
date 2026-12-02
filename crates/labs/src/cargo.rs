//! The cargo lab's side: catalogue cars, the body the game draws, and the layout rules and mesh from crates/render `cargo`.

use assets::scene::Scene;
use config::{Catalogue, Value};
use render::car::{from_scene, CarPart, WheelSpec};
use render::cargo::{layout, part_from};
use serde_json::json;
use wasm_bindgen::prelude::*;

/// `[{id, name, node, texture}]` for every catalogue car; `texture` is a repo path.
#[wasm_bindgen]
pub fn cargo_cars() -> String {
    let cars: Vec<_> = Catalogue::authored()
        .cars
        .iter()
        .map(|car| {
            let text = |k: &str| car.get(k).and_then(Value::as_str).unwrap_or("").replace("res://", "");
            json!({ "id": text("id"), "name": text("name"), "node": text("model_node"), "texture": text("model_texture") })
        })
        .collect();
    json!(cars).to_string()
}

fn flat(parts: &[CarPart], pick: impl Fn(&render::batches::Vertex) -> Vec<f32>) -> Vec<f32> {
    parts.iter().flat_map(|p| p.indices.iter().flat_map(|&i| pick(&p.vertices[i as usize]))).collect()
}

/// One car's body (no wheels or wing), posed as the game poses it.
#[wasm_bindgen]
pub struct LabCarBody {
    parts: Vec<CarPart>,
    triangles: Vec<layout::Triangle>,
}

#[wasm_bindgen]
impl LabCarBody {
    /// `scene` is the imported `car.tscn.tapn`; `node` a car's body node.
    #[wasm_bindgen(constructor)]
    pub fn new(scene: &[u8], node: &str) -> Result<LabCarBody, JsError> {
        let scene = Scene::load(scene).map_err(|e| JsError::new(&e))?;
        let unused = WheelSpec { track: 0.0, wheelbase: 0.0, radius: 1.0, width_front: 1.0, width_rear: 1.0, drop_front: 0.0, drop_rear: 0.0 };
        let mut parts = from_scene(&scene, node, &unused, None, |_| None).map_err(|e| JsError::new(&e))?.parts;
        parts.retain(|p| !p.wheel);
        let triangles = parts.iter().flat_map(layout::triangles).collect();
        Ok(LabCarBody { parts, triangles })
    }

    pub fn positions(&self) -> Vec<f32> {
        flat(&self.parts, |v| v.pos.to_vec())
    }

    pub fn normals(&self) -> Vec<f32> {
        flat(&self.parts, |v| v.normal.to_vec())
    }

    pub fn uvs(&self) -> Vec<f32> {
        flat(&self.parts, |v| vec![v.u, v.v])
    }

    /// The layout with every box rested and every strap draped.
    pub fn settle(&self, layout_json: &str) -> Result<String, JsError> {
        let mut l = serde_json::from_str(layout_json).map_err(|e| JsError::new(&format!("bad layout: {e}")))?;
        layout::settle(&self.triangles, &mut l);
        Ok(l.to_string())
    }

    pub fn first_guess(&self, id: &str, zone: &str, count: usize) -> String {
        layout::first_guess(&self.triangles, id, zone, count).to_string()
    }
}

/// A settled layout's mesh as the game builds it: 6 floats per vertex (position, colour), three vertices per triangle.
#[wasm_bindgen]
pub fn cargo_mesh(layout_json: &str) -> Vec<f32> {
    let Some(part) = serde_json::from_str(layout_json).ok().and_then(|l| part_from(&l)) else { return vec![] };
    flat(&[part], |v| [v.pos, [v.color[0], v.color[1], v.color[2]]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_car_is_listed_with_a_body_node() {
        let cars: serde_json::Value = serde_json::from_str(&cargo_cars()).unwrap();
        let cars = cars.as_array().unwrap();
        assert_eq!(cars.len(), Catalogue::authored().cars.len());
        assert!(cars.iter().all(|c| c["id"] != "" && c["node"] != ""));
    }
}

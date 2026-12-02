//! The level's procedural models (buildings, spectators) for the labs and the editor: crates/models flattened into arrays for three.js.

use models::{buildings, spectators, Mesh, Rng};
use wasm_bindgen::prelude::*;

/// Flat triangle arrays; `normals` and `uvs` are empty for models that have none (spectators).
#[wasm_bindgen]
pub struct LabModel(Mesh);

#[wasm_bindgen]
impl LabModel {
    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.0.pos.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn normals(&self) -> Vec<f32> {
        self.0.nrm.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn uvs(&self) -> Vec<f32> {
        self.0.uv.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<f32> {
        self.0.col.clone()
    }
}

#[wasm_bindgen]
pub fn building_types() -> Vec<String> {
    buildings::TYPES.iter().map(|t| t.to_string()).collect()
}

/// One building as the game bakes it; `l`, `w`, `h` (metres, optional) come from a map footprint.
#[wasm_bindgen]
pub fn build_building(kind: &str, seed: u32, l: Option<f64>, w: Option<f64>, h: Option<f64>) -> Option<LabModel> {
    buildings::build(kind, seed, buildings::Size { l, w, h }).map(LabModel)
}

/// The shared building atlas as RGBA bytes, `atlas_width()` x `atlas_height()`.
#[wasm_bindgen]
pub fn atlas_pixels() -> Vec<u8> {
    buildings::paint_atlas().rgba
}

#[wasm_bindgen]
pub fn atlas_width() -> u32 {
    buildings::ATLAS_W as u32
}

#[wasm_bindgen]
pub fn atlas_height() -> u32 {
    buildings::ATLAS_H as u32
}

#[wasm_bindgen]
pub fn texels_per_metre() -> f64 {
    buildings::PPM
}

#[wasm_bindgen]
pub fn spectator_poses() -> Vec<String> {
    spectators::POSE_NAMES.iter().map(|p| p.to_string()).collect()
}

/// A crowd merged into one model. `roots` holds 16 numbers per person (a column-major 4x4, e.g. three.js `Matrix4.elements`), `seeds` one seed each.
/// `opts_json` is `{limbless, pose, rain, marshals}`.
#[wasm_bindgen]
pub fn spectator_crowd(roots: &[f64], seeds: &[u32], opts_json: &str) -> LabModel {
    let o: serde_json::Value = serde_json::from_str(opts_json).unwrap_or_default();
    let opts = spectators::Opts {
        marshals: o["marshals"].as_bool().unwrap_or(false),
        rain: o["rain"].as_bool().unwrap_or(false),
        limbless: o["limbless"].as_bool().unwrap_or(false),
        pose: o["pose"].as_str().unwrap_or("random").to_string(),
    };
    let mut mesh = Mesh::default();
    for (root, seed) in roots.chunks_exact(16).zip(seeds) {
        spectators::spectator(&mut mesh, root.try_into().unwrap(), *seed, &opts);
    }
    LabModel(mesh)
}

/// The generators' seeded random numbers, for pages that place people the same way the models are seeded.
#[wasm_bindgen]
pub struct LabRng(Rng);

#[wasm_bindgen]
impl LabRng {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: u32) -> LabRng {
        LabRng(Rng::new(seed))
    }

    pub fn next(&mut self) -> f64 {
        self.0.next()
    }
}

//! Ground-cover tufts for the labs: the game's own `build_tuft` and `build_far_bush`, returned as flat arrays for three.js.

use terrain::placement::{build_far_bush, build_tuft, Tuft};
use wasm_bindgen::prelude::*;

/// One tuft mesh; each getter copies an attribute out as a typed array.
#[wasm_bindgen]
pub struct LabTuft(Tuft);

#[wasm_bindgen]
impl LabTuft {
    pub fn positions(&self) -> Vec<f32> {
        self.0.pos.iter().flatten().copied().collect()
    }
    pub fn colours(&self) -> Vec<f32> {
        self.0.col.iter().flat_map(|c| [c[0], c[1], c[2]]).collect()
    }
    pub fn normals(&self) -> Vec<f32> {
        self.0.nrm.iter().flatten().copied().collect()
    }
    /// uv.x: positive scales the shader's blocky leaf noise, negative asks for round leaf clumps, 0 is a plain blade.
    pub fn leaf(&self) -> Vec<f32> {
        self.0.uv.iter().map(|u| u[0]).collect()
    }
    pub fn indices(&self) -> Vec<u32> {
        self.0.idx.iter().map(|&i| i as u32).collect()
    }
}

fn recipe(json: &str) -> Result<serde_json::Value, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&format!("bad tuft recipe: {e}")))
}

#[wasm_bindgen]
pub fn tuft(seed: u32, recipe_json: &str) -> Result<LabTuft, JsError> {
    Ok(LabTuft(build_tuft(seed as u64, &recipe(recipe_json)?)))
}

#[wasm_bindgen]
pub fn far_bush(recipe_json: &str) -> Result<LabTuft, JsError> {
    Ok(LabTuft(build_far_bush(&recipe(recipe_json)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRASS: &str = r##"{"blades":5,"radius":0.1,"height":0.6,"heightJitter":0.4,"width":0.1,"segments":2,"lean":20,"leanJitter":15,"bend":0,"colourVar":0.15,"base":"#749a4c","tip":"#97ba60","flowers":0}"##;

    #[test]
    fn grass_tuft_arrays_line_up() {
        let t = build_tuft(1, &serde_json::from_str(GRASS).unwrap());
        let t = LabTuft(t);
        let n = t.positions().len() / 3;
        assert!(n > 0);
        assert_eq!(t.colours().len(), n * 3);
        assert_eq!(t.normals().len(), n * 3);
        assert_eq!(t.leaf().len(), n);
        assert!(t.indices().len() % 3 == 0 && t.indices().iter().all(|&i| (i as usize) < n));
    }
}

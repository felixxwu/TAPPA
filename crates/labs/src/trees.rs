//! The tree lab's side of crates/models `trees`: one grown tree as typed arrays for three.js, plus its texture art.

use models::trees::{self, Part, Tree};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct LabTree(Tree);

#[wasm_bindgen]
impl LabTree {
    /// Part 0 is bark, 1 leaves, 2 snow.
    fn part(&self, i: u32) -> &Part {
        [&self.0.bark, &self.0.leaves, &self.0.snow][i.min(2) as usize]
    }
    pub fn positions(&self, part: u32) -> Vec<f32> {
        self.part(part).pos.clone()
    }
    pub fn normals(&self, part: u32) -> Vec<f32> {
        self.part(part).nrm.clone()
    }
    pub fn uvs(&self, part: u32) -> Vec<f32> {
        self.part(part).uv.clone()
    }
    pub fn colors(&self, part: u32) -> Vec<f32> {
        self.part(part).col.clone()
    }
    pub fn indices(&self, part: u32) -> Vec<u32> {
        self.part(part).idx.clone()
    }
    /// `[branches, leaves, snow clumps, reach from the trunk, highest point, size x, size y, size z]`.
    pub fn stats(&self) -> Vec<f64> {
        let (reach, top) = self.0.reach();
        let size = self.0.size();
        vec![self.0.branches as f64, self.0.leaf_count as f64, self.0.pad_count as f64, reach, top, size[0], size[1], size[2]]
    }
}

/// `{params, shapes, leafShapes, extra, presets, gameTrees}`.
#[wasm_bindgen]
pub fn tree_data() -> String {
    trees::DATA.to_string()
}

#[wasm_bindgen]
pub fn tree(seed: u32, state_json: &str, leaves: bool) -> Result<LabTree, JsError> {
    let state = serde_json::from_str(state_json).map_err(|e| JsError::new(&format!("bad tree settings: {e}")))?;
    Ok(LabTree(trees::build(seed, &state, leaves)))
}

#[wasm_bindgen]
pub fn tree_bark_streaks() -> Vec<f64> {
    trees::bark_streaks()
}

#[wasm_bindgen]
pub fn tree_leaf_art(kind: &str) -> String {
    trees::leaf_art(kind).to_string()
}

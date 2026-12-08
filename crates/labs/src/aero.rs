//! The aero lab's way into the game's kit builder.

use models::aero::{self, Body};
use wasm_bindgen::prelude::*;

/// The kit fitted to a body (`tris`: nine numbers a triangle), as `[{piece, positions, normals, color}]`.
#[wasm_bindgen]
pub fn aero_kit(tris: &[f32], kit_json: &str) -> String {
    let kit: serde_json::Value = serde_json::from_str(kit_json).unwrap_or_default();
    let pieces: Vec<serde_json::Value> = aero::build(&Body(tris), &kit)
        .iter()
        .zip(aero::PIECES)
        .map(|(m, piece)| serde_json::json!({"piece": piece, "positions": m.pos, "normals": m.nrm, "colors": m.col}))
        .collect();
    serde_json::Value::Array(pieces).to_string()
}

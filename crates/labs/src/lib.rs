//! The game's algorithms for the browser labs in `tools/`, compiled to WASM by `tools/build_labs.sh`.

pub mod aero;
pub mod ground;
pub mod models;
pub mod props;
pub mod shops;
pub mod sound;
pub mod stage;
pub mod trees;
pub mod tufts;

#[path = "../../game/src/audio/synth_config.rs"]
mod synth_config;

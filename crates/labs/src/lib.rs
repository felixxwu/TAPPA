//! The game's algorithms for the browser labs in `tools/`, compiled to WASM by `tools/build_labs.sh`.

pub mod aero;
#[path = "../../game/src/audio/driving.rs"]
mod driving;
pub mod ground;
pub mod models;
pub mod props;
#[path = "../../game/src/audio/rolling.rs"]
#[allow(dead_code)]
mod rolling;
pub mod shops;
#[path = "../../game/src/audio/skids.rs"]
mod skids;
pub mod sound;
mod sounds;
pub mod stage;
#[path = "../../game/src/audio/stones.rs"]
mod stones;
pub mod trees;
pub mod tufts;

#[path = "../../game/src/audio/synth_config.rs"]
mod synth_config;

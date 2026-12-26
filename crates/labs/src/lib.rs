//! The game's algorithms for the browser labs in `tools/`, compiled to WASM by `tools/build_labs.sh`.

pub mod aero;
#[path = "../../game/src/audio/buses.rs"]
#[allow(dead_code)]
mod buses;
#[path = "../../game/src/audio/car_noises.rs"]
mod car_noises;
#[path = "../../game/src/audio/driving.rs"]
mod driving;
#[path = "../../game/src/fall_curve.rs"]
mod fall_curve;
#[path = "../../game/src/audio/falls.rs"]
#[allow(dead_code)]
mod falls;
#[path = "../../game/src/audio/forest.rs"]
#[allow(dead_code)]
mod forest;
pub mod ground;
#[path = "../../game/src/audio/impacts.rs"]
mod impacts;
#[path = "../../game/src/audio/lobby_hits.rs"]
#[allow(dead_code)]
mod lobby_hits;
pub mod models;
#[path = "../../game/src/audio/noise.rs"]
mod noise;
pub mod props;
#[path = "../../game/src/audio/rattle.rs"]
#[allow(dead_code)]
mod rattle;
#[path = "../../game/src/audio/rolling.rs"]
#[allow(dead_code)]
mod rolling;
#[path = "../../game/src/audio/scrape.rs"]
#[allow(dead_code)]
mod scrape;
pub mod shops;
#[path = "../../game/src/audio/skids.rs"]
mod skids;
pub mod sound;
mod sounds;
pub mod stage;
#[path = "../../game/src/audio/steam.rs"]
#[allow(dead_code)]
mod steam;
#[path = "../../game/src/audio/stones.rs"]
mod stones;
pub mod trees;
pub mod tufts;
#[path = "../../game/src/audio/weather.rs"]
#[allow(dead_code)]
mod weather;

#[path = "../../game/src/audio/synth_config.rs"]
mod synth_config;

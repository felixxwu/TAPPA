//! The level's runtime terrain queries (height, road frame, surface, poses) over the bake, ported from scripts/level_bake.gd and scripts/level_data.gd.

mod bake;
mod roads;
mod vec;

pub use bake::{Bake, ALONG_PERIOD, FRAME_RANGE};
pub use roads::{polygon_distance, Roads};
pub use vec::{looking_at, Pose};

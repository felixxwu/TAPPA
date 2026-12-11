//! The level's runtime terrain queries over the bake: height, road frame, surface and poses.

mod ao;
mod bake;
mod roads;
mod vec;

pub use ao::{Ao, Footprint, BUILDING_REACH_M, BUILDING_STRENGTH, LOG_REACH_M, LOG_STRENGTH, TREE_RADIUS_SCALE, TREE_STRENGTH};
pub use bake::{Bake, ALONG_PERIOD, FRAME_RANGE};
pub use roads::{polygon_distance, PatchHit, RoadFrame, RoadPoint, Roads, SurfaceMix, POSE_LIFT_M};
pub use vec::{len2, lerpf, looking_at, smoothstep, Pose};

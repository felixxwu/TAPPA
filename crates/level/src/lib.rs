//! The level's runtime terrain queries over the bake: height, road frame, surface and poses.

pub mod key;
mod ao;
mod bake;
mod ice;
mod roads;
mod vec;

pub use ice::{ice_at, ice_noise};
pub use ao::{Ao, Footprint};
pub use bake::{Bake, ALONG_PERIOD, FRAME_RANGE};
pub use roads::{polygon_distance, PatchHit, RoadFrame, RoadPoint, Roads, SurfaceMix, POSE_LIFT_M};
pub use vec::{len2, lerpf, looking_at, normalized, smoothstep, Pose};

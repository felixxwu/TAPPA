//! The cameras: the chase camera stepped each tick and the manager that picks which one is in use (Phase 5 WP10).

pub mod chase;
pub mod manager;

pub use chase::{ChaseCamera, ChaseParams, LookInput, Target};
pub use manager::{CameraManager, Mode, View};

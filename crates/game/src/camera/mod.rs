//! The cameras: the chase camera stepped each tick and the manager that picks which one is in use.

pub mod chase;
pub mod manager;

pub use chase::{ChaseCamera, ChaseParams, LookInput, Target};
pub use manager::{CameraManager, Look, Mode, View};

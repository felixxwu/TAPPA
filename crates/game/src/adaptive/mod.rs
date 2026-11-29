//! Adaptive graphics: a controller that cuts or raises quality knobs to keep the frame inside its budget (WP20). Pure logic fed frame samples; the caller applies each knob's level.

pub mod controller;
pub mod knob;
pub mod level_knobs;

pub use controller::{Change, Controller, Params, Sample};
pub use knob::Knob;

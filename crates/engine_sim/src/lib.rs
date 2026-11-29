//! engine_sim crate: Rust ports of the car's engine (flywheel, gearbox, clutch, forced induction) and, later, drivetrain.

pub mod config;
pub mod engine;

pub use config::EngineConfig;
pub use engine::Engine;

//! engine_sim crate: Rust ports of the car's engine (flywheel, gearbox, clutch, forced induction) and, later, drivetrain.

pub mod config;
pub mod drivetrain;
pub mod engine;
pub mod geometry;
pub mod linkage;
pub mod surface;
pub mod tire;

pub use config::EngineConfig;
pub use drivetrain::Drivetrain;
pub use engine::Engine;

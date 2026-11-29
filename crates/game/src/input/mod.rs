//! Input: the action table, Godot-numbered bindings with platform name tables, and rebinding (Phase 5 WP7).

pub mod actions;
pub mod bindings;
pub mod remap;
mod table;

pub use table::*;

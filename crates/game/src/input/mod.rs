//! Input: the action table, saved bindings with platform name tables, and rebinding.

pub mod actions;
pub mod bindings;
pub mod remap;
pub mod wheel;
mod table;

pub use table::*;

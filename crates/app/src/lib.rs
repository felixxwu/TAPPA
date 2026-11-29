//! The viewer app: the Hafren replay (`viewer --replay`, `?replay=1` on web) and the spike checks (`--check=<name>`, `?check=<name>`).

pub mod checks;
pub mod perf;
pub mod shot;
pub mod stream;
pub mod viewer;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub mod mobile;

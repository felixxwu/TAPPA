//! The app: the playable game (`viewer --play`, the web page with no query), the whole-game Hafren replay (`viewer --replay`, `?replay=1` on web) and the platform checks (`--check=<name>`, `?check=<name>`).

#[cfg(not(target_arch = "wasm32"))]
pub mod args;
pub mod checks;
pub mod debug_log;
pub mod game_loop;
mod graphics_lost;
pub mod link;
pub mod local_player;
pub mod map_input;
pub mod multiplayer;
pub mod play;
pub mod seats;
pub mod perf;
pub mod present;
pub mod shell;
pub mod smooth;
pub mod shot;
pub mod state;
pub mod stream;
pub mod suspension;
pub mod ui_shot;
pub mod viewer;
#[cfg(not(target_arch = "wasm32"))]
pub mod wheel_setup;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub mod mobile;

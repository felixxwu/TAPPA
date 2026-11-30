//! The app: the playable game (`viewer --play`, the web page with no query), the whole-game Hafren replay (`viewer --replay`, `?replay=1` on web), the older camera-only viewer (`--viewer`, `?viewer=1`) and the spike checks (`--check=<name>`, `?check=<name>`).

pub mod checks;
pub mod game_loop;
pub mod link;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod play;
pub mod perf;
pub mod present;
pub mod shell;
pub mod shot;
pub mod stream;
pub mod ui_shot;
pub mod viewer;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub mod mobile;

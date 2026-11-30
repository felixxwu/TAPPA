//! The wasm entry points the page calls (web/game/index.html).

use wasm_bindgen::prelude::*;

// Re-exported so wasm-bindgen emits `initThreadPool` for the page; nothing in Rust calls it.
#[allow(unused_imports)]
pub use wasm_bindgen_rayon::init_thread_pool;

extern "C" {
    fn __wasm_call_ctors();
}

// The linker no longer re-runs C++ static constructors on every export call, so the first thread (main) runs them once.
#[wasm_bindgen(start)]
fn start() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::SeqCst) {
        unsafe { __wasm_call_ctors() }
    }
}

async fn json(name: &str) -> String {
    crate::checks::run(name).await.to_json()
}

#[wasm_bindgen]
pub async fn run_jolt_trace() -> String {
    json("jolt").await
}

#[wasm_bindgen]
pub async fn run_jolt_worker() -> String {
    json("jolt_worker").await
}

#[wasm_bindgen]
pub async fn run_gpu_probe() -> String {
    json("gpu").await
}

/// The default page: the playable game on `<canvas id="view">`, keyboard and gamepad driven; returns at once and runs on the browser's frames.
#[wasm_bindgen]
pub fn run_game(assets: String, levels: String) -> Result<(), JsValue> {
    use crate::game_loop::GameFiles;
    use crate::play::{run, PlayOptions};
    use crate::viewer::Paths;
    let files = GameFiles { rec: "hafren.rec".into(), car_setup: "car_setup.json".into(), levels: levels.clone(), car: None };
    run(PlayOptions { paths: Paths { assets, levels }, files, frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false }).map_err(|e| JsValue::from_str(&e))
}

/// `?replay=1`: plays the Hafren recording through the game on the page's `<canvas id="view">` and posts the report to `/bench`; `until` ticks (0 = all). `viewer` selects the camera-only replay (`?viewer=1`).
#[wasm_bindgen]
pub async fn run_replay(assets: String, levels: String, label: String, until: u32, viewer: bool) -> Result<String, JsValue> {
    use crate::game_loop::{self, GameFiles};
    use crate::viewer::{self, Options, Paths, World};
    let err = |e: String| JsValue::from_str(&e);
    let canvas: web_sys::HtmlCanvasElement = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("view"))
        .ok_or_else(|| err("no <canvas id=view>".into()))?
        .dyn_into()
        .map_err(|_| err("#view isn't a canvas".into()))?;
    let (gpu, surface) = render::Gpu::with_surface(wgpu::SurfaceTarget::Canvas(canvas.clone())).await.map_err(err)?;
    let inputs = viewer::load(&Paths { assets, levels: levels.clone() }).await.map_err(err)?;
    let mut world = World::new(&gpu, inputs, 0, 0).map_err(err)?;
    canvas.set_width(world.size.0);
    canvas.set_height(world.size.1);
    let format = render::present::configure(&gpu.adapter, &gpu.device, &surface, world.size.0, world.size.1);
    let present = render::present::Present::new(&gpu.device, world.renderer.color_view(), format);
    let opts = Options { fixed: false, ticks: until as usize };
    let target = Some((&present, &surface));
    let (perf, sim) = if viewer {
        (viewer::replay(&gpu, &mut world, target, &opts).await, "camera-path")
    } else {
        let files = GameFiles { rec: "hafren.rec".into(), car_setup: "car_setup.json".into(), levels: levels.clone(), car: None };
        game_loop::replay_auto(&gpu, &mut world, &files, target, &opts).await
    };
    let mut device = viewer::device_info(&gpu, true);
    device["sim"] = sim.into();
    let report = perf.report(&label, &platform::iso_now(), device).to_string();
    let _ = platform::post("/bench", report.clone()).await;
    Ok(report)
}

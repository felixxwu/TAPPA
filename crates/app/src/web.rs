//! The wasm entry points the page calls (web/game/index.html).

use wasm_bindgen::prelude::*;

#[allow(unused_imports)]
pub use wasm_bindgen_rayon::init_thread_pool;

extern "C" {
    fn __wasm_call_ctors();
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

#[wasm_bindgen(start)]
fn start() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::SeqCst) {
        unsafe { __wasm_call_ctors() }
        std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
        game::log::send_warnings_to(platform::warn);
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

fn game_files(levels: &str) -> crate::game_loop::GameFiles {
    crate::game_loop::GameFiles { rec: "hafren.rec".into(), levels: levels.into(), car: None }
}

#[wasm_bindgen]
pub fn run_game(assets: String, levels: String) -> Result<(), JsValue> {
    use crate::play::{run, PlayOptions};
    use crate::viewer::Paths;
    let files = game_files(&levels);
    run(PlayOptions { paths: Paths { assets, levels }, files, frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false, windowed: false, fullscreen: false, wheel_script: false }).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn graphics_lost() {
    platform::set_graphics_lost();
}

fn view_canvas() -> Result<web_sys::HtmlCanvasElement, JsValue> {
    let element = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("view"))
        .ok_or_else(|| JsValue::from_str("no <canvas id=view>"))?;
    element.dyn_into().map_err(|_| JsValue::from_str("#view isn't a canvas"))
}

#[wasm_bindgen]
pub async fn run_replay(assets: String, levels: String, label: String, until: u32, minutes: f64, fps_cap: i32, height: u32) -> Result<String, JsValue> {
    use crate::game_loop;
    use crate::viewer::{self, Options, Paths, World};
    let err = |e: String| JsValue::from_str(&e);
    let canvas = view_canvas()?;
    let (gpu, surface) = render::Gpu::with_surface_timed(wgpu::SurfaceTarget::Canvas(canvas.clone())).await.map_err(err)?;
    let inputs = viewer::load(&Paths { assets: assets.clone(), levels: levels.clone() }).await.map_err(err)?;
    let size = if height == 0 { (0, 0) } else { World::size_at_height(&inputs, height) };
    let mut world = World::new(&gpu, inputs, size.0, size.1).map_err(err)?;
    canvas.set_width(world.size.0);
    canvas.set_height(world.size.1);
    let format = render::present::configure(&gpu.adapter, &gpu.device, &surface, world.size.0, world.size.1);
    let mut present = render::present::Present::new(&gpu.device, world.renderer.color_view(), world.size, format);
    world.renderer.gpu_timer = render::gpu_timer::GpuTimer::new(&gpu).map(std::sync::Arc::new);
    present.timer = world.renderer.gpu_timer.clone();
    let opts = Options { fixed: false, ticks: until as usize, minutes, fps_cap: fps_cap as i64 };
    let target = Some((&present, &surface));
    let files = game_files(&levels);
    let perf = game_loop::replay_game(&gpu, &mut world, &files, target, &opts).await.map_err(err)?;
    let mut device = viewer::device_info(&gpu, true);
    device["sim"] = "game".into();
    device["fps_cap"] = fps_cap.into();
    device["render_size"] = serde_json::json!([world.size.0, world.size.1]);
    let report = perf.report(&label, &platform::iso_now(), device).to_string();
    if let Err(e) = platform::post("/bench", report.clone()).await {
        platform::warn(&format!("benchmark report not sent: {e}"));
    }
    Ok(report)
}

#[wasm_bindgen]
pub async fn run_state(assets: String, levels: String, url: String) -> Result<(), JsValue> {
    use crate::viewer::Paths;
    let err = |e: String| JsValue::from_str(&e);
    let canvas = view_canvas()?;
    let (gpu, surface) = render::Gpu::with_surface(wgpu::SurfaceTarget::Canvas(canvas.clone())).await.map_err(err)?;
    let files = game_files(&levels);
    let (mut world, game) = crate::state::load(&gpu, &Paths { assets, levels }, &files, &url, (0, 0)).await.map_err(err)?;
    canvas.set_width(world.size.0);
    canvas.set_height(world.size.1);
    let format = render::present::configure(&gpu.adapter, &gpu.device, &surface, world.size.0, world.size.1);
    let present = render::present::Present::new(&gpu.device, world.renderer.color_view(), world.size, format);
    world.settle_game(&gpu, &game);
    for _ in 0..3 {
        crate::present::frame(&gpu, &mut world, Some(&game), Some((&present, &surface)), 0.0, &mut |_| {});
        platform::next_frame().await;
    }
    Ok(())
}

//! The wasm entry points the page calls (web/viewer/index.html).

use wasm_bindgen::prelude::*;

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

/// `?replay=1`: flies the Hafren path on the page's `<canvas id="view">` and posts the report to `/bench`; `until` ticks (0 = all).
#[wasm_bindgen]
pub async fn run_replay(assets: String, levels: String, label: String, until: u32) -> Result<String, JsValue> {
    use crate::viewer::{self, Options, Paths, World};
    let err = |e: String| JsValue::from_str(&e);
    let canvas: web_sys::HtmlCanvasElement = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("view"))
        .ok_or_else(|| err("no <canvas id=view>".into()))?
        .dyn_into()
        .map_err(|_| err("#view isn't a canvas".into()))?;
    let (gpu, surface) = render::Gpu::with_surface(wgpu::SurfaceTarget::Canvas(canvas.clone())).await.map_err(err)?;
    let inputs = viewer::load(&Paths { assets, levels }).await.map_err(err)?;
    let mut world = World::new(&gpu, inputs, 0, 0).map_err(err)?;
    canvas.set_width(world.size.0);
    canvas.set_height(world.size.1);
    let format = render::present::configure(&gpu.adapter, &gpu.device, &surface, world.size.0, world.size.1);
    let present = render::present::Present::new(&gpu.device, world.renderer.color_view(), format);
    let perf = viewer::replay(&gpu, &mut world, Some((&present, &surface)), &Options { fixed: false, ticks: until as usize }).await;
    let report = perf.report(&label, &platform::iso_now(), viewer::device_info(&gpu, true)).to_string();
    platform::post("/bench", report.clone()).await.map_err(err)?;
    Ok(report)
}

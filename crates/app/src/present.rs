//! Turns the game's state into one drawn frame: the camera and instance changes go to the renderer, then the result is shown.

use crate::viewer::World;
use render::Gpu;

/// Draws the scene as of `tick` and, with a canvas, shows it; returns the ms spent recording the draw.
pub fn frame(gpu: &Gpu, world: &mut World, target: Option<(&render::present::Present, &wgpu::Surface<'_>)>, tick: usize, seconds: f32) -> f64 {
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let at = platform::now_ms();
    world.draw_tick(tick, seconds, &mut enc);
    let draw_ms = platform::now_ms() - at;
    let shown = target.and_then(|(p, s)| s.get_current_texture().ok().map(|t| (p, t)));
    if let Some((p, t)) = &shown {
        p.draw(&mut enc, &t.texture.create_view(&Default::default()));
    }
    gpu.queue.submit([enc.finish()]);
    if let Some((_, t)) = shown {
        t.present();
    }
    draw_ms
}

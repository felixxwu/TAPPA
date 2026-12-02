//! Turns the game's state into one drawn frame: the camera, car and ground go to the renderer, the UI draws over the result, then it is shown.

use crate::viewer::World;
use game::Game;
use render::Gpu;

/// Draws `game` (nothing with none, as while loading), lets `ui` draw over it (on the window surface when there is one, else on the frame at logical size), and with a canvas shows it; returns the ms spent recording the scene draw and the ms spent waiting for a free screen image.
pub fn frame(
    gpu: &Gpu,
    world: &mut World,
    game: Option<&Game>,
    target: Option<(&render::present::Present, &wgpu::Surface<'_>)>,
    seconds: f32,
    ui: &mut dyn FnMut(&mut wgpu::RenderPass<'_>),
) -> (f64, f64) {
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let at = platform::now_ms();
    if let Some(g) = game {
        world.draw_game(g, seconds, &mut enc);
    }
    let draw_ms = platform::now_ms() - at;
    let at = platform::now_ms();
    let shown = target.and_then(|(p, s)| s.get_current_texture().ok().map(|t| (p, t)));
    let wait_ms = platform::now_ms() - at;
    if let Some((p, t)) = &shown {
        p.draw(&mut enc, &t.texture.create_view(&Default::default()), ui);
    } else if target.is_none() {
        world.renderer.draw_over(&mut enc, ui);
    }
    gpu.queue.submit([enc.finish()]);
    if let Some((_, t)) = shown {
        t.present();
    }
    (draw_ms, wait_ms)
}

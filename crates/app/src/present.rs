//! Turns the game's state into one drawn frame: the camera, car and ground go to the renderer, the UI draws over the result, then it is shown.

use crate::viewer::World;
use game::Game;
use render::Gpu;

#[derive(Default, Clone, Copy)]
pub struct Timing {
    pub draw_ms: f64,
    pub wait_ms: f64,
    pub submit_ms: f64,
    pub present_ms: f64,
}

impl Timing {
    pub fn add(&mut self, o: Timing) {
        self.draw_ms += o.draw_ms;
        self.wait_ms += o.wait_ms;
        self.submit_ms += o.submit_ms;
        self.present_ms += o.present_ms;
    }
}

pub fn frame(
    gpu: &Gpu,
    world: &mut World,
    game: Option<&Game>,
    target: Option<(&render::present::Present, &wgpu::Surface<'_>)>,
    seconds: f32,
    ui: &mut dyn FnMut(&mut wgpu::RenderPass<'_>),
) -> Timing {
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
    let at = platform::now_ms();
    gpu.queue.submit([enc.finish()]);
    let submit_ms = platform::now_ms() - at;
    let at = platform::now_ms();
    if let Some((_, t)) = shown {
        t.present();
    }
    Timing { draw_ms, wait_ms, submit_ms, present_ms: platform::now_ms() - at }
}

pub struct Pane<'a> {
    pub present: &'a render::present::Present,
    pub rect: [u32; 4],
    pub ui: &'a dyn Fn(&mut wgpu::RenderPass<'_>),
}

pub fn finish_panes(gpu: &Gpu, mut enc: wgpu::CommandEncoder, target: &wgpu::Surface<'_>, panes: &[Pane<'_>]) {
    let Ok(t) = target.get_current_texture() else { return };
    let shown: Vec<_> = panes.iter().map(|p| render::present::Pane { present: p.present, rect: p.rect, ui: p.ui }).collect();
    render::present::draw_panes(&mut enc, &t.texture.create_view(&Default::default()), &shown);
    gpu.queue.submit([enc.finish()]);
    t.present();
}

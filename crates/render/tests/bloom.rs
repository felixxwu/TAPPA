//! The glow and the brightness curve of the last step before the screen.

use render::bloom::{level_sizes, stats_row, Look};
use render::present::Present;
use render::{Gpu, TextureTarget};

const SIZE: (u32, u32) = (64, 64);

fn shown(gpu: &Gpu, look: Look, grey: f64, white_patch: Option<[u32; 4]>) -> Vec<u8> {
    let (scene, target) = (TextureTarget::new(&gpu.device, SIZE), TextureTarget::new(&gpu.device, SIZE));
    let white = TextureTarget::new(&gpu.device, SIZE);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let present = Present::with_look(&gpu.device, scene.view(), SIZE, format, look);
    let stamp = Present::with_look(&gpu.device, white.view(), SIZE, format, Look { strength: 0.0, ..look });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    drop(scene.pass(&mut enc, Some(wgpu::Color { r: grey, g: grey, b: grey, a: 1.0 })));
    drop(white.pass(&mut enc, Some(wgpu::Color::WHITE)));
    if let Some(rect) = white_patch {
        let nothing = |_: &mut wgpu::RenderPass<'_>| {};
        render::present::draw_panes(&mut enc, scene.view(), &[render::present::Pane { present: &stamp, rect, ui: &nothing }]);
    }
    present.draw(&mut enc, target.view(), &mut |_| {});
    gpu.queue.submit([enc.finish()]);
    pollster::block_on(target.read(&gpu.device, &gpu.queue))
}

#[test]
fn a_soft_frame_blurs_the_scene_edge_and_keeps_flat_areas() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let size = (256, 256);
    let [scene, white, sharp, soft] = [(); 4].map(|_| TextureTarget::new(&gpu.device, size));
    let look = Look { threshold: 0.99, strength: 0.001, darken: 0.0 };
    let with = |source: &TextureTarget| Present::with_look(&gpu.device, source.view(), size, wgpu::TextureFormat::Rgba8Unorm, look);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    drop(white.pass(&mut enc, Some(wgpu::Color::WHITE)));
    let nothing = |_: &mut wgpu::RenderPass<'_>| {};
    render::present::draw_panes(&mut enc, scene.view(), &[render::present::Pane { present: &with(&white), rect: [0, 0, 128, 256], ui: &nothing }]);
    let mut present = with(&scene);
    present.draw(&mut enc, sharp.view(), &mut |_| {});
    present.soft = true;
    present.draw(&mut enc, soft.view(), &mut |_| {});
    gpu.queue.submit([enc.finish()]);
    let read = |t: &TextureTarget| pollster::block_on(t.read(&gpu.device, &gpu.queue));
    let (sharp, soft) = (read(&sharp), read(&soft));
    let at = |px: &[u8], x: usize| px[(128 * 256 + x) * 4];
    assert!(at(&sharp, 129) < 10 && at(&soft, 129) > 40, "beside the edge: {} then {}", at(&sharp, 129), at(&soft, 129));
    assert!(at(&soft, 60) > 250 && at(&soft, 200) < 5);
}

fn red(px: &[u8], x: u32, y: u32) -> u8 {
    px[((y * SIZE.0 + x) * 4) as usize]
}

#[test]
fn a_bright_patch_glows_onto_the_black_beside_it_but_not_across_the_picture() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let look = Look { threshold: 0.5, strength: 0.5, darken: 0.0 };
    let px = shown(&gpu, look, 0.0, Some([0, 0, 16, 64]));
    assert_eq!(red(&px, 4, 32), 255, "the patch itself stays white");
    assert!(red(&px, 18, 32) > 10, "glow next to it: {}", red(&px, 18, 32));
    assert!(red(&px, 18, 32) > red(&px, 30, 32), "it fades with distance");
    let off = shown(&gpu, Look { strength: 0.0, ..look }, 0.0, Some([0, 0, 16, 64]));
    assert_eq!(red(&off, 18, 32), 0);
}

#[test]
fn a_saved_picture_fills_the_window_with_the_frames_own_unblended_pixels() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let (scene, white) = (TextureTarget::new(&gpu.device, (7, 4)), TextureTarget::new(&gpu.device, (7, 4)));
    let look = Look { threshold: 0.5, strength: 0.0, darken: 0.0 };
    let stamp = Present::with_look(&gpu.device, white.view(), (7, 4), wgpu::TextureFormat::Rgba8Unorm, look);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    drop(white.pass(&mut enc, Some(wgpu::Color::WHITE)));
    let nothing = |_: &mut wgpu::RenderPass<'_>| {};
    render::present::draw_panes(&mut enc, scene.view(), &[render::present::Pane { present: &stamp, rect: [3, 0, 1, 4], ui: &nothing }]);
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(render::present::picture(&gpu, scene.view(), (7, 4), (16, 8), look));
    assert_eq!(px.len(), 16 * 8 * 4);
    let row: Vec<u8> = px[..16 * 4].chunks(4).map(|p| p[0]).collect();
    assert_eq!(row, [0, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn the_curve_darkens_the_middle_and_keeps_black_and_white() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let look = Look { threshold: 0.9, strength: 0.5, darken: 0.4 };
    let at = |grey: f64| red(&shown(&gpu, look, grey, None), 32, 32);
    assert_eq!((at(0.0), at(1.0)), (0, 255));
    let mid = at(0.5);
    assert!((100..=104).contains(&mid), "0.5 * (1 - 0.4 * 0.5) = 0.4, got {mid}");
}

#[test]
fn the_glow_is_blurred_at_half_size_and_below_and_never_at_zero() {
    assert_eq!(level_sizes((640, 480)), [(320, 240), (160, 120), (80, 60), (40, 30)]);
    assert_eq!(level_sizes((3, 1)), [(1, 1); 4]);
}

#[test]
fn the_stats_row_counts_the_glow_only_while_it_is_on() {
    let on = Look { threshold: 0.5, strength: 0.5, darken: 0.0 };
    assert_eq!(stats_row(on, false, 10).map(|r| (r.draws, r.tris)), Some((8, 27)));
    assert_eq!(stats_row(on, true, 10).map(|r| (r.draws, r.tris)), Some((9, 28)), "blurring the world behind a menu is one more");
    assert!(stats_row(Look { strength: 0.0, ..on }, false, 10).is_none());
}

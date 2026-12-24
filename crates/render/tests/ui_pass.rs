use render::{Gpu, TextureTarget, UiPass};
use ui::Quad;

#[test]
fn solid_and_glyph_quads_land_on_the_right_pixels() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let target = TextureTarget::new(&gpu.device, (8, 4));
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 2, 1, &[255, 0]);
    let quads = [
        Quad { rect: [0.0, 0.0, 2.0, 2.0], uv: [-1.0, 0.0, 0.0, 0.0], color: [1.0, 0.0, 0.0, 1.0] },
        Quad { rect: [4.0, 0.0, 4.0, 2.0], uv: [0.0, 0.0, 2.0, 1.0], color: [0.0, 1.0, 0.0, 1.0] },
    ];
    pass.prepare(&gpu.device, &gpu.queue, &quads, [8.0, 4.0]);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut p = target.pass(&mut enc, Some(wgpu::Color::BLACK));
        pass.draw(&mut p);
    }
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(target.read(&gpu.device, &gpu.queue));
    let at = |x: usize, y: usize| px[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].to_vec();
    assert_eq!(at(1, 1), [255, 0, 0, 255], "solid quad");
    assert_eq!(at(2, 1)[..3], [0, 0, 0], "outside is untouched");
    assert_eq!(at(4, 0)[1], 255, "a covered glyph texel, scaled 2x, is full colour");
    assert_eq!(at(5, 0)[1], 255);
    assert_eq!(at(6, 0)[1], 0, "an empty texel draws nothing");
    assert_eq!(at(7, 1)[1], 0);
}

#[test]
fn a_scaled_image_shows_the_same_texels_stretched() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let target = TextureTarget::new(&gpu.device, (8, 4));
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 1, 1, &[255]);
    pass.set_image(&gpu.device, &gpu.queue, 2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    let mut list = ui::DrawList::default();
    list.image_scaled(ui::Rect::new(0.0, 0.0, 4.0, 4.0), 0.5);
    list.image(ui::Rect::new(4.0, 0.0, 2.0, 2.0));
    pass.prepare(&gpu.device, &gpu.queue, &list.quads, [8.0, 4.0]);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut p = target.pass(&mut enc, Some(wgpu::Color::BLACK));
        pass.draw(&mut p);
    }
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(target.read(&gpu.device, &gpu.queue));
    let at = |x: usize, y: usize| px[(y * 8 + x) * 4..(y * 8 + x) * 4 + 3].to_vec();
    assert_eq!((at(1, 1), at(2, 1), at(1, 2), at(3, 3)), (vec![255, 0, 0], vec![0, 255, 0], vec![0, 0, 255], vec![255, 255, 255]));
    assert_eq!((at(4, 0), at(5, 0)), (vec![255, 0, 0], vec![0, 255, 0]), "an unscaled image is one texel per pixel");
}

#[test]
fn patterns_leave_gaps_and_fade_across() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let target = TextureTarget::new(&gpu.device, (32, 12));
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 1, 1, &[255]);
    let mut list = ui::DrawList::default();
    let red = [1.0, 0.0, 0.0, 1.0];
    list.checker(ui::Rect::new(0.0, 0.0, 32.0, 4.0), red, [1.0, 0.0]);
    list.dotted(ui::Rect::new(0.0, 4.0, 32.0, 2.0), red);
    list.hatch(ui::Rect::new(0.0, 6.0, 32.0, 6.0), red);
    pass.prepare(&gpu.device, &gpu.queue, &list.quads, [32.0, 12.0]);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut p = target.pass(&mut enc, Some(wgpu::Color::BLACK));
        pass.draw(&mut p);
    }
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(target.read(&gpu.device, &gpu.queue));
    let red_at = |x: usize, y: usize| px[(y * 32 + x) * 4];
    assert_eq!((red_at(2, 0), red_at(0, 2)), (0, 0), "the gaps of the checker");
    assert!(red_at(0, 0) > 240 && red_at(2, 2) > 200);
    assert!(red_at(28, 0) < 40, "faded at the far end");
    let lit = |y: usize| (0..30).filter(|&x| red_at(x, y) > 0).count();
    assert!((1..16).contains(&lit(4)) && lit(4) == lit(5));
    assert!((1..30).contains(&lit(6)) && lit(6) == lit(9));
    assert_ne!((0..32).map(|x| red_at(x, 6)).collect::<Vec<_>>(), (0..32).map(|x| red_at(x, 8)).collect::<Vec<_>>(), "the hatch slants");
}

#[test]
fn a_new_picture_replaces_the_old_one_at_the_same_size_and_at_another() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let target = TextureTarget::new(&gpu.device, (4, 4));
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 1, 1, &[255]);
    let (red, green, blue) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]);
    for (side, color) in [(2, red), (2, green), (4, blue), (2, red)] {
        pass.set_image(&gpu.device, &gpu.queue, side, side, &color.repeat((side * side) as usize));
        let mut list = ui::DrawList::default();
        list.image(ui::Rect::new(0.0, 0.0, side as f32, side as f32));
        pass.prepare(&gpu.device, &gpu.queue, &list.quads, [4.0, 4.0]);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        {
            let mut p = target.pass(&mut enc, Some(wgpu::Color::BLACK));
            pass.draw(&mut p);
        }
        gpu.queue.submit([enc.finish()]);
        let px = pollster::block_on(target.read(&gpu.device, &gpu.queue));
        assert_eq!(px[..4], color, "{side} px");
    }
}

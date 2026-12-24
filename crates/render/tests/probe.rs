use glam::{Mat4, Vec2, Vec3};
use render::{cull_cpu, Gpu, Probe};

fn pixels_covered_by_visible_cubes() -> u32 {
    let (records, camera) = Probe::scene();
    let view_proj = Mat4::from_cols_array_2d(&camera.view_proj);
    let footprints: Vec<(Vec2, Vec2)> = records
        .iter()
        .filter(|r| cull_cpu(std::slice::from_ref(*r), &camera).iter().sum::<u32>() > 0)
        .map(|r| {
            let centre = Vec3::new(r.rows[0][3], r.rows[1][3], r.rows[2][3]);
            (view_proj.project_point3(centre - 0.5).truncate(), view_proj.project_point3(centre + 0.5).truncate())
        })
        .collect();
    let ndc = |pixel: u32| (pixel as f32 + 0.5) / Probe::SIZE as f32 * 2.0 - 1.0;
    (0..Probe::SIZE * Probe::SIZE)
        .map(|i| Vec2::new(ndc(i % Probe::SIZE), ndc(i / Probe::SIZE)))
        .filter(|p| footprints.iter().any(|(lo, hi)| p.cmpge(*lo).all() && p.cmple(*hi).all()))
        .count() as u32
}

#[test]
fn probe_matches_cull_cpu() {
    let fallback = std::env::var("TAPPA_GPU_FALLBACK").as_deref() == Ok("1");
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(fallback))) else { return };
    eprintln!("adapter: {}", gpu.adapter_name);
    if let Ok(want) = std::env::var("TAPPA_GPU_ADAPTER") {
        assert!(gpu.adapter_name.to_lowercase().contains(&want.to_lowercase()), "{}", gpu.adapter_name);
    }
    let result = pollster::block_on(Probe::run(&gpu.device, &gpu.queue));
    let (records, camera) = Probe::scene();
    let expected = cull_cpu(&records, &camera);
    assert_eq!(result.counts, expected);
    assert!(expected.iter().any(|&c| c > 0));
    assert_eq!(result.lit_pixels, pixels_covered_by_visible_cubes());
}

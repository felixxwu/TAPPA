//! Timing a frame on the graphics chip.

use render::gpu_timer::GpuTimer;
use render::present::Present;
use render::{Gpu, TextureTarget};
use std::sync::Arc;

#[test]
fn a_frame_reports_how_long_the_gpu_took_once_the_next_one_starts() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new_timed())) else { return };
    let Some(timer) = GpuTimer::new(&gpu).map(Arc::new) else { return };
    let size = (512, 512);
    let [scene, shown] = [(); 2].map(|_| TextureTarget::new(&gpu.device, size));
    let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl("@compute @workgroup_size(1) fn main() {}".into()) });
    let work = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: None, compilation_options: Default::default(), cache: None });
    let mut present = Present::new(&gpu.device, scene.view(), size, wgpu::TextureFormat::Rgba8Unorm);
    present.timer = Some(timer.clone());
    let frame = || {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let timestamp_writes = Some(timer.frame_start(&mut enc));
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes });
        pass.set_pipeline(&work);
        pass.dispatch_workgroups(1, 1, 1);
        drop(pass);
        present.draw(&mut enc, shown.view(), &mut |_| {});
        gpu.queue.submit([enc.finish()]);
        assert_eq!(timer.poll(), None, "the read-back has only been asked for");
        gpu.device.poll(wgpu::PollType::Wait).unwrap();
        timer.poll()
    };
    assert_eq!(frame(), None, "no frame came before the first");
    let ms = frame().expect("the first frame has a time");
    assert!(ms > 0.0 && ms < 1000.0, "{ms}");
}

#[test]
fn a_device_made_for_playing_has_no_timer() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    assert!(GpuTimer::new(&gpu).is_none());
}

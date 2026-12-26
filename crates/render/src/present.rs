//! Copies the renderer's offscreen colour to a window or canvas surface, so the same frame can be shown or read back.

use crate::bloom::{Bloom, Look};

pub struct Present {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    bloom: Option<Bloom>,
    pub soft: bool,
    pub timer: Option<std::sync::Arc<crate::gpu_timer::GpuTimer>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    pub present: wgpu::PresentMode,
    pub latency: u32,
}

impl Mode {
    pub fn from_config(c: &config::Config) -> Mode {
        let name = c.get("present_mode").and_then(config::Value::as_str).unwrap_or("fifo");
        Mode { present: parse_present(name), latency: c.i64("present_frame_latency").clamp(1, 3) as u32 }
    }

    pub fn current() -> Mode {
        static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
        *MODE.get_or_init(|| {
            let mut mode = Mode::from_config(&config::Config::defaults());
            if let Ok(name) = std::env::var("TAPPA_PRESENT_MODE") {
                mode.present = parse_present(&name);
            }
            if let Some(n) = std::env::var("TAPPA_PRESENT_LATENCY").ok().and_then(|v| v.parse::<u32>().ok()) {
                mode.latency = n.clamp(1, 3);
            }
            mode
        })
    }
}

pub fn parse_present(name: &str) -> wgpu::PresentMode {
    match name.trim().to_ascii_lowercase().as_str() {
        "mailbox" => wgpu::PresentMode::Mailbox,
        "immediate" => wgpu::PresentMode::Immediate,
        _ => wgpu::PresentMode::Fifo,
    }
}

pub fn resolve_present(wanted: wgpu::PresentMode, available: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if available.contains(&wanted) { wanted } else { wgpu::PresentMode::Fifo }
}

pub fn configure(adapter: &wgpu::Adapter, device: &wgpu::Device, surface: &wgpu::Surface, width: u32, height: u32) -> wgpu::TextureFormat {
    let mode = Mode::current();
    let caps = surface.get_capabilities(adapter);
    let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
    surface.configure(
        device,
        &wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: resolve_present(mode.present, &caps.present_modes),
            desired_maximum_frame_latency: mode.latency,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        },
    );
    format
}

impl Present {
    pub fn new(device: &wgpu::Device, source: &wgpu::TextureView, size: (u32, u32), format: wgpu::TextureFormat) -> Present {
        Present::with_look(device, source, size, format, Look::from_config(&config::Config::defaults()))
    }

    pub fn with_look(device: &wgpu::Device, source: &wgpu::TextureView, size: (u32, u32), format: wgpu::TextureFormat, look: Look) -> Present {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/blit.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let bloom = look.is_on().then(|| Bloom::new(device, source, size, format, look));
        Present { pipeline, layout, bind_group, bloom, soft: false, timer: None }
    }

    pub fn set_source(&mut self, device: &wgpu::Device, source: &wgpu::TextureView, size: (u32, u32)) {
        if let Some(b) = &mut self.bloom {
            b.set_source(device, source, size);
        }
        self.bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) }],
        });
    }

    fn draw_frame(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(b) = &self.bloom {
            return b.draw_frame(pass, self.soft);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn draw(&self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, ui: &mut dyn FnMut(&mut wgpu::RenderPass<'_>)) {
        if let Some(b) = &self.bloom {
            b.prepare(enc, self.soft, ui);
        }
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: self.timer.as_ref().map(|t| t.frame_end()),
            occlusion_query_set: None,
        });
        self.draw_frame(&mut pass);
        ui(&mut pass);
        if let Some(b) = &self.bloom {
            b.add_glow(&mut pass);
        }
    }
}

pub fn picture(gpu: &crate::Gpu, source: &wgpu::TextureView, source_size: (u32, u32), window: (u32, u32), look: Look) -> impl std::future::Future<Output = Vec<u8>> + 'static {
    let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
    let target = crate::TextureTarget::new(&device, window);
    let mut enc = device.create_command_encoder(&Default::default());
    Present::with_look(&device, source, source_size, crate::frame::COLOR, look).draw(&mut enc, target.view(), &mut |_| {});
    queue.submit([enc.finish()]);
    async move { target.read(&device, &queue).await }
}

pub struct Pane<'a> {
    pub present: &'a Present,
    pub rect: [u32; 4],
    pub ui: &'a dyn Fn(&mut wgpu::RenderPass<'_>),
}

pub fn pane_has_area(rect: [u32; 4]) -> bool {
    rect[2] > 0 && rect[3] > 0
}

pub fn draw_panes(enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, panes: &[Pane<'_>]) {
    for p in panes.iter().filter(|p| pane_has_area(p.rect)) {
        if let Some(b) = &p.present.bloom {
            b.prepare(enc, p.present.soft, &mut |pass| (p.ui)(pass));
        }
    }
    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("present panes"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    for p in panes.iter().filter(|p| pane_has_area(p.rect)) {
        let [x, y, w, h] = p.rect;
        pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
        pass.set_scissor_rect(x, y, w, h);
        p.present.draw_frame(&mut pass);
        (p.ui)(&mut pass);
        if let Some(b) = &p.present.bloom {
            b.add_glow(&mut pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::PresentMode::{Fifo, Mailbox};

    #[test]
    fn the_present_mode_name_picks_a_mode_and_anything_unknown_is_vsync() {
        assert_eq!(parse_present("Mailbox"), Mailbox);
        assert_eq!(parse_present("fifo"), Fifo);
        assert_eq!(parse_present("nonsense"), Fifo);
    }

    #[test]
    fn a_mode_the_display_lacks_falls_back_to_vsync() {
        assert_eq!(resolve_present(Mailbox, &[Fifo]), Fifo);
        assert_eq!(resolve_present(Mailbox, &[Fifo, Mailbox]), Mailbox);
    }

    #[test]
    fn a_pane_with_no_width_or_no_height_is_skipped() {
        assert!(!pane_has_area([0, 0, 0, 720]));
        assert!(!pane_has_area([640, 0, 640, 0]));
        assert!(pane_has_area([0, 0, 1, 1]));
    }
}

//! The one place a wgpu device is made: WebGPU's default limits and no optional features (the benchmark also asks for timestamps), or WebGL2's limits when the browser has no WebGPU.

pub struct Gpu {
    pub adapter_name: String,
    pub gl: bool,
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub async fn new(force_fallback: bool) -> Result<Gpu, String> {
        Ok(Gpu::create(force_fallback, None, false).await?.0)
    }

    pub async fn new_timed() -> Result<Gpu, String> {
        Ok(Gpu::create(false, None, true).await?.0)
    }

    pub async fn with_surface(target: wgpu::SurfaceTarget<'static>) -> Result<(Gpu, wgpu::Surface<'static>), String> {
        let (gpu, surface) = Gpu::create(false, Some(target), false).await?;
        Ok((gpu, surface.ok_or("no surface")?))
    }

    pub async fn with_surface_timed(target: wgpu::SurfaceTarget<'static>) -> Result<(Gpu, wgpu::Surface<'static>), String> {
        let (gpu, surface) = Gpu::create(false, Some(target), true).await?;
        Ok((gpu, surface.ok_or("no surface")?))
    }

    #[cfg(target_arch = "wasm32")]
    fn backends() -> wgpu::Backends {
        wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn backends() -> wgpu::Backends {
        wgpu::Backends::from_env().unwrap_or_default()
    }

    async fn create(force_fallback: bool, target: Option<wgpu::SurfaceTarget<'static>>, timed: bool) -> Result<(Gpu, Option<wgpu::Surface<'static>>), String> {
        let desc = wgpu::InstanceDescriptor { backends: Gpu::backends(), ..Default::default() };
        #[cfg(target_arch = "wasm32")]
        let instance = wgpu::util::new_instance_with_webgpu_detection(&desc).await;
        #[cfg(not(target_arch = "wasm32"))]
        let instance = wgpu::Instance::new(&desc);
        let surface = target.map(|t| instance.create_surface(t).map_err(|e| format!("surface: {e}"))).transpose()?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: force_fallback,
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no adapter: {e}"))?;
        let info = adapter.get_info();
        let on_gl = info.backend == wgpu::Backend::Gl;
        let required_limits = if on_gl {
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
        } else {
            wgpu::Limits::default()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("tappa"),
                required_features: if timed { adapter.features() & wgpu::Features::TIMESTAMP_QUERY } else { wgpu::Features::empty() },
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no device: {e}"))?;
        Ok((Gpu { adapter_name: info.name, gl: on_gl || std::env::var_os("TAPPA_GL").is_some(), instance, adapter, device, queue }, surface))
    }
}

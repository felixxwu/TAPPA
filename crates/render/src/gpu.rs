//! The one place a wgpu device is made, always with WebGPU's default limits and no optional features.

pub struct Gpu {
    pub adapter_name: String,
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub async fn new(force_fallback: bool) -> Result<Gpu, String> {
        Ok(Gpu::create(force_fallback, None).await?.0)
    }

    /// The device plus the surface for a window or canvas; the adapter is chosen to be able to draw to it.
    pub async fn with_surface(target: wgpu::SurfaceTarget<'static>) -> Result<(Gpu, wgpu::Surface<'static>), String> {
        let (gpu, surface) = Gpu::create(false, Some(target)).await?;
        Ok((gpu, surface.ok_or("no surface")?))
    }

    async fn create(force_fallback: bool, target: Option<wgpu::SurfaceTarget<'static>>) -> Result<(Gpu, Option<wgpu::Surface<'static>>), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            ..Default::default()
        });
        let surface = target.map(|t| instance.create_surface(t).map_err(|e| format!("surface: {e}"))).transpose()?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: force_fallback,
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no adapter: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("tappa"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no device: {e}"))?;
        Ok((Gpu { adapter_name: adapter.get_info().name, instance, adapter, device, queue }, surface))
    }
}

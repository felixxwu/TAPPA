//! The wgpu renderer: device setup, the GPU culling pass, and a probe that proves both work on any adapter.

pub mod batches;
pub mod buffers;
pub mod cull;
pub mod frame;
pub mod gpu;
pub mod material;
pub mod params;
pub mod present;
pub mod probe;
pub mod stream;
pub mod texture;

pub use cull::{cull_cpu, Camera, Instance};
pub use gpu::Gpu;
pub use probe::{Probe, ProbeResult};
pub use batches::{Assets, Batches, Material, MeshSource, Pipe, TerrainLevel, Vertex, TERRAIN_VERTEX_BYTES};
pub use frame::{Config, Renderer};
pub use stream::InstanceChange;

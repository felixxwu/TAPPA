//! The wgpu renderer: device setup, the GPU culling pass, the level pipelines, sky, car and post-process, and a probe that proves the GPU parts work.

pub mod batches;
pub mod buffers;
pub mod car;
pub mod cull;
pub mod effects;
pub mod emitters;
pub mod frame;
pub mod gpu;
pub mod material;
pub mod params;
pub mod post;
pub mod present;
pub mod probe;
pub mod props;
pub mod sky;
pub mod stats;
pub mod stream;
pub mod target;
pub mod texture;
pub mod ui;

pub use cull::{cull_cpu, Camera, Instance};
pub use gpu::Gpu;
pub use probe::{Probe, ProbeResult};
pub use batches::{Assets, Batches, Material, MeshSource, Pipe, TerrainLevel, Vertex, TERRAIN_VERTEX_BYTES};
pub use frame::{Config, Renderer};
pub use stats::FrameStats;
pub use stream::InstanceChange;
pub use car::{Car, CarSource, Cone, LampLook, Lamps, Light, Shadow};
pub use post::Grade;
pub use target::TextureTarget;
pub use ui::UiPass;
pub use props::{Beacons, PropMesh, Props, PropsSource};
pub use effects::{Effects, EffectsPass, Wheel};

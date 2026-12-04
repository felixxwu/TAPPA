//! What the renderer is given to draw (`Assets`) and the batch table built from it: one batch per mesh level of detail or terrain level.

use bytemuck::{Pod, Zeroable};

/// Static-mesh vertex as the shaders read it from a storage buffer (three vec4 worth).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub u: f32,
    pub normal: [f32; 3],
    pub v: f32,
    pub color: [f32; 4],
}

/// Which pipeline draws a batch: the placeholder shader, or one of the level's looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pipe {
    #[default]
    Plain,
    Terrain,
    Cover,
    Tree,
    Prop,
}

/// A static mesh: shared vertices and one index list per level of detail, finest first.
#[derive(Default)]
pub struct MeshSource {
    pub vertices: Vec<Vertex>,
    pub lods: Vec<Vec<u32>>,
    pub pipe: Pipe,
    /// Lower levels that share the finest batch and its draw: (largest error in metres, indices), finest first. See `Renderer::set_places`.
    pub coarse: Vec<(f32, Vec<u32>)>,
}

/// Bytes of one terrain vertex in a slot: three vec4 (position and snow, light colour, lift and tarmac weight).
pub const TERRAIN_VERTEX_BYTES: u32 = 48;

/// 512 px tall down to 16.
pub const SHEET_LEVELS: usize = 6;

/// What the level pipelines read: a table of numbers (see `params.rs`), seven 2D textures by slot (the seventh, the ground AO map, is binding 9) and the tree sheets.
#[derive(Default)]
pub struct Material {
    pub params: Vec<[f32; 4]>,
    pub slots: [Option<usize>; 7],
    /// One tree sheet per species at each size, each half the one before; the shader picks by size on screen.
    pub layers: Vec<[assets::texture::Texture; SHEET_LEVELS]>,
}

/// One terrain level of detail: every chunk has `vertex_count` vertices of `vertex_bytes` in total and shares `indices`.
pub struct TerrainLevel {
    pub vertex_count: u32,
    pub vertex_bytes: u32,
    pub indices: Vec<u32>,
    pub slots: u32,
}

#[derive(Default)]
pub struct Assets {
    pub meshes: Vec<MeshSource>,
    pub terrain: Vec<TerrainLevel>,
    pub textures: Vec<assets::texture::Texture>,
    pub material: Material,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mesh,
    Terrain(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub kind: Kind,
    pub pipe: Pipe,
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

#[derive(Default)]
pub struct Batches {
    pub list: Vec<Batch>,
    mesh_first: Vec<u32>,
    mesh_lods: Vec<u32>,
    terrain_first: Vec<u32>,
    terrain_vertices: Vec<u32>,
    pub coarse: Vec<Coarse>,
}

/// The index ranges a mesh's one batch can switch between: (error, first index, count), full detail first.
pub struct Coarse {
    pub mesh: usize,
    pub batch: usize,
    pub levels: Vec<(f32, u32, u32)>,
}

impl Batches {
    /// The batch table plus the merged vertex and index data every batch points into.
    /// With `bake_base` each mesh's indices already include its first vertex, for draws that cannot add a base vertex (WebGL2).
    pub fn build(assets: &Assets, bake_base: bool) -> Result<(Batches, Vec<Vertex>, Vec<u32>), String> {
        let mut out = Batches::default();
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (i, m) in assets.meshes.iter().enumerate() {
            if m.lods.is_empty() || m.lods.len() > 256 {
                return Err(format!("mesh {i}: needs 1..=256 levels of detail"));
            }
            out.mesh_first.push(out.list.len() as u32);
            out.mesh_lods.push(m.lods.len() as u32);
            let base_vertex = vertices.len() as i32;
            let shift = if bake_base { base_vertex as u32 } else { 0 };
            vertices.extend_from_slice(&m.vertices);
            for lod in &m.lods {
                out.list.push(Batch {
                    kind: Kind::Mesh,
                    pipe: m.pipe,
                    first_index: indices.len() as u32,
                    index_count: lod.len() as u32,
                    base_vertex,
                });
                indices.extend(lod.iter().map(|i| i + shift));
            }
            if !m.coarse.is_empty() {
                let batch = out.mesh_first[i] as usize;
                let mut levels = vec![(0.0, out.list[batch].first_index, out.list[batch].index_count)];
                for (error, lod) in &m.coarse {
                    levels.push((*error, indices.len() as u32, lod.len() as u32));
                    indices.extend(lod.iter().map(|i| i + shift));
                }
                out.coarse.push(Coarse { mesh: i, batch, levels });
            }
        }
        for (i, t) in assets.terrain.iter().enumerate() {
            if t.vertex_bytes % 4 != 0 {
                return Err(format!("terrain level {i}: vertex_bytes must be a multiple of 4"));
            }
            out.terrain_first.push(out.list.len() as u32);
            out.terrain_vertices.push(t.vertex_count);
            out.list.push(Batch {
                kind: Kind::Terrain(i as u32),
                pipe: Pipe::Terrain,
                first_index: indices.len() as u32,
                index_count: t.indices.len() as u32,
                base_vertex: 0,
            });
            indices.extend_from_slice(&t.indices);
        }
        if out.list.len() >= 1 << 24 {
            return Err("too many batches".into());
        }
        Ok((out, vertices, indices))
    }

    /// The `Instance::mesh_id` that makes an instance step through all of mesh `mesh`'s levels of detail.
    pub fn mesh_id(&self, mesh: usize) -> u32 {
        self.mesh_first[mesh] | ((self.mesh_lods[mesh] - 1) << 24)
    }

    /// Vertices per slot of the terrain level that batch `b` draws; 0 for any other batch.
    pub fn slot_vertices(&self, b: usize) -> u32 {
        match self.list[b].kind {
            Kind::Terrain(l) => self.terrain_vertices[l as usize],
            Kind::Mesh => 0,
        }
    }

    pub fn terrain_id(&self, level: usize) -> u32 {
        self.terrain_first[level]
    }

    /// The `draw_indexed_indirect` records, five u32 per batch, with every instance count zero.
    pub fn args(&self) -> Vec<u32> {
        self.list
            .iter()
            .flat_map(|b| [b.index_count, 0, b.first_index, b.base_vertex as u32, 0])
            .collect()
    }
}

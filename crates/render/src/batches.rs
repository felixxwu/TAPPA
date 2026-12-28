//! What the renderer is given to draw (`Assets`) and the batch table built from it: one batch per mesh level of detail or terrain level.

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub u: f32,
    pub normal: [f32; 3],
    pub v: f32,
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pipe {
    #[default]
    Plain,
    Terrain,
    Cover,
    Tree,
    Prop,
}

#[derive(Default)]
pub struct MeshSource {
    pub vertices: Vec<Vertex>,
    pub lods: Vec<Vec<u32>>,
    pub pipe: Pipe,
    pub coarse: Vec<(f32, Vec<u32>)>,
}

pub const TERRAIN_VERTEX_BYTES: u32 = 48;

pub const SHEET_LEVELS: usize = 6;

#[derive(Default)]
pub struct Material {
    pub params: Vec<[f32; 4]>,
    pub slots: [Option<usize>; 7],
    pub layers: Vec<[assets::texture::Texture; SHEET_LEVELS]>,
}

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
    pub instance_limits: Vec<(usize, u32)>,
    pub row_names: Vec<(usize, &'static str)>,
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
    limits: Vec<u32>,
    pub row_names: Vec<(usize, &'static str)>,
}

pub struct Coarse {
    pub mesh: usize,
    pub batch: usize,
    pub levels: Vec<(f32, u32, u32)>,
}

impl Batches {
    pub fn build(assets: &Assets, bake_base: bool) -> Result<(Batches, Vec<Vertex>, Vec<u32>), String> {
        let mut out = Batches::default();
        let mut vertices = Vec::with_capacity(assets.meshes.iter().map(|m| m.vertices.len()).sum());
        let mut indices = Vec::new();
        for (i, m) in assets.meshes.iter().enumerate() {
            if m.lods.is_empty() || m.lods.len() > 256 {
                return Err(format!("mesh {i}: needs 1..=256 levels of detail"));
            }
            let vertex_count = m.vertices.len();
            let in_range = m.lods.iter().chain(m.coarse.iter().map(|(_, lod)| lod)).all(|lod| lod.iter().all(|&v| (v as usize) < vertex_count));
            if !in_range {
                return Err(format!("mesh {i}: an index points past its {vertex_count} vertices"));
            }
            out.mesh_first.push(out.list.len() as u32);
            out.row_names.extend(assets.row_names.iter().filter(|n| n.0 == i).map(|n| (out.list.len(), n.1)));
            out.mesh_lods.push(m.lods.len() as u32);
            let limit = assets.instance_limits.iter().find(|l| l.0 == i).map_or(u32::MAX, |l| l.1);
            out.limits.resize(out.list.len() + m.lods.len(), limit);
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
            if t.indices.iter().any(|&v| v >= t.vertex_count) {
                return Err(format!("terrain level {i}: an index points past its {} vertices", t.vertex_count));
            }
            out.terrain_first.push(out.list.len() as u32);
            out.terrain_vertices.push(t.vertex_count);
            out.limits.push(t.slots);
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

    pub fn mesh_id(&self, mesh: usize) -> u32 {
        self.mesh_first[mesh] | ((self.mesh_lods[mesh] - 1) << 24)
    }

    pub fn slot_vertices(&self, b: usize) -> u32 {
        match self.list[b].kind {
            Kind::Terrain(l) => self.terrain_vertices[l as usize],
            Kind::Mesh => 0,
        }
    }

    pub fn visible_bases(&self, capacity: u32) -> (Vec<u32>, u64) {
        let mut end = 0u64;
        let bases = self.limits.iter().map(|&limit| {
            let base = end as u32;
            end += limit.min(capacity) as u64;
            base
        });
        (bases.collect(), end)
    }

    pub fn terrain_id(&self, level: usize) -> u32 {
        self.terrain_first[level]
    }

    pub fn args(&self) -> Vec<u32> {
        self.list
            .iter()
            .flat_map(|b| [b.index_count, 0, b.first_index, b.base_vertex as u32, 0])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limited_mesh_reserves_only_its_limit_in_every_level_of_detail() {
        let mesh = || MeshSource { vertices: vec![Vertex::default(); 3], lods: vec![vec![0, 1, 2]; 2], pipe: Pipe::Prop, coarse: Vec::new() };
        let terrain = TerrainLevel { vertex_count: 3, vertex_bytes: 4, indices: vec![0, 1, 2], slots: 5 };
        let assets = Assets { meshes: vec![mesh(), mesh()], terrain: vec![terrain], instance_limits: vec![(1, 2)], ..Default::default() };
        let (batches, ..) = Batches::build(&assets, false).unwrap();
        assert_eq!(batches.visible_bases(100), (vec![0, 100, 200, 202, 204], 209));
    }

    #[test]
    fn an_index_past_the_mesh_vertices_is_rejected() {
        let mesh = MeshSource { vertices: vec![Vertex::default(); 3], lods: vec![vec![0, 1, 3]], ..Default::default() };
        let assets = Assets { meshes: vec![mesh], ..Default::default() };
        assert!(Batches::build(&assets, false).is_err());
    }

    #[test]
    fn a_terrain_index_past_the_level_vertices_is_rejected() {
        let terrain = TerrainLevel { vertex_count: 3, vertex_bytes: 4, indices: vec![0, 1, 3], slots: 5 };
        let assets = Assets { terrain: vec![terrain], ..Default::default() };
        assert!(Batches::build(&assets, false).is_err());
    }

    #[test]
    fn a_coarse_index_past_the_mesh_vertices_is_rejected() {
        let mesh = MeshSource { vertices: vec![Vertex::default(); 3], lods: vec![vec![0, 1, 2]], coarse: vec![(0.5, vec![0, 3, 2])], ..Default::default() };
        let assets = Assets { meshes: vec![mesh], ..Default::default() };
        assert!(Batches::build(&assets, false).is_err());
    }
}

//! Everything streamed round the car that is too slow for a physics tick (ground, trees, ground cover, bushes), as jobs any thread can run.

use crate::cover::{build_tile, Layer};
use crate::streamer;
use physics::bushes::BushField;
use physics::static_world::{BuiltTrees, Saplings, TreeJob};
use serde_json::Value;
use std::cell::Cell;
use std::sync::Arc;
use terrain::cover::{tile_bushes, COVER_TILE};
use terrain::planner::JobId;
use terrain::{Chunk, Terrain};

const SAPLING_RADIUS_M: f64 = 1.0;

thread_local! {
    static COVER_TILES_BUILT: Cell<usize> = const { Cell::new(0) };
}

pub fn cover_tiles_built_on_this_thread() -> usize {
    COVER_TILES_BUILT.get()
}

#[derive(Clone)]
pub struct CoverSource {
    pub cover: Arc<Vec<u8>>,
    pub json: Arc<Value>,
    pub saplings: Option<Saplings>,
}

impl CoverSource {
    pub fn layers(&self, terrain: &Terrain, tile: [i64; 2]) -> Vec<Layer> {
        COVER_TILES_BUILT.set(COVER_TILES_BUILT.get() + 1);
        build_tile(terrain.bake.raw.size as i64, &self.cover, &self.json["coverKinds"], tile, &|x, z| terrain.bake.height(x, z) as f64)
    }

    pub fn bushes(&self, terrain: &Terrain, tile: [i64; 2]) -> BushField {
        COVER_TILES_BUILT.set(COVER_TILES_BUILT.get() + 1);
        let mut bushes = tile_bushes(&self.cover, terrain.bake.raw.size as i64, &self.json["coverKinds"], tile, &|x, z| terrain.bake.height(x, z) as f64);
        if let Some(saplings) = &self.saplings {
            bushes.extend(saplings.in_square(tile.map(|t| (t as f64 * COVER_TILE) as f32), COVER_TILE as f32, SAPLING_RADIUS_M));
        }
        BushField::new(&bushes)
    }
}

pub enum Work {
    Ground(streamer::Work),
    Trees(TreeJob),
    Cover(CoverSource, [i64; 2]),
    Bushes(CoverSource, [i64; 2]),
}

pub enum Done {
    Ground(JobId, Box<Chunk>),
    Trees(BuiltTrees),
    Cover([i64; 2], Vec<Layer>),
    Bushes([i64; 2], BushField),
}

impl Work {
    pub fn run(self, terrain: &Terrain) -> Done {
        match self {
            Work::Ground(work) => {
                let (id, built) = work.run(terrain);
                Done::Ground(id, Box::new(built))
            }
            Work::Trees(job) => Done::Trees(job.run()),
            Work::Cover(source, tile) => Done::Cover(tile, source.layers(terrain, tile)),
            Work::Bushes(source, tile) => Done::Bushes(tile, source.bushes(terrain, tile)),
        }
    }
}

//! A bounded store of built ground chunks that several `Terrain`s of the same level can share, never blocking a caller.

use crate::{Chunk, Job};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub const CAPACITY: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    coord: [i64; 2],
    level: u8,
    tile: bool,
    mask: i64,
    snow: bool,
}

#[derive(Default)]
struct Store {
    chunks: HashMap<Key, Chunk>,
    order: VecDeque<Key>,
    hits: usize,
}

#[derive(Default)]
pub struct ChunkCache {
    store: Mutex<Store>,
}

impl ChunkCache {
    pub fn get_or_build(&self, job: &Job, mask: i64, snow: bool, build: impl FnOnce() -> Chunk) -> Chunk {
        let key = Key { coord: job.coord, level: job.level as u8, tile: job.tile, mask, snow };
        if let Ok(mut s) = self.store.try_lock() {
            if let Some(c) = s.chunks.get(&key) {
                let c = c.clone();
                s.hits += 1;
                return c;
            }
        }
        let built = build();
        if let Ok(mut s) = self.store.try_lock() {
            if s.chunks.insert(key, built.clone()).is_none() {
                s.order.push_back(key);
            }
            while s.order.len() > CAPACITY {
                if let Some(old) = s.order.pop_front() {
                    s.chunks.remove(&old);
                }
            }
        }
        built
    }

    pub fn hits(&self) -> usize {
        self.store.lock().unwrap().hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_store_is_built_around_instead_of_waited_for() {
        let cache = ChunkCache::default();
        let job = Job { coord: [0, 0], level: crate::Level::Far, tile: false, origin: [0.0; 2], size_m: 1.0, stride: 1.0, n: 2, halo: 0 };
        let chunk = || Chunk { job: job.clone(), heights: vec![], arrays: crate::Arrays { verts: vec![], colors: vec![], uvs: vec![], uv2s: vec![] }, stitch: 0 };
        let held = cache.store.lock().unwrap();
        cache.get_or_build(&job, 0, false, chunk);
        drop(held);
    }
}

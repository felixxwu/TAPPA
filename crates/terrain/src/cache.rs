//! A bounded store of built ground chunks that several `Terrain`s of the same level can share.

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
        {
            let mut s = self.store.lock().unwrap();
            if let Some(c) = s.chunks.get(&key) {
                let c = c.clone();
                s.hits += 1;
                return c;
            }
        }
        let built = build();
        let mut s = self.store.lock().unwrap();
        if s.chunks.insert(key, built.clone()).is_none() {
            s.order.push_back(key);
        }
        while s.order.len() > CAPACITY {
            if let Some(old) = s.order.pop_front() {
                s.chunks.remove(&old);
            }
        }
        built
    }

    pub fn hits(&self) -> usize {
        self.store.lock().unwrap().hits
    }
}

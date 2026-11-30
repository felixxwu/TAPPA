//! Keeps the renderer's instance table in step with "what should be drawn now": turns a wanted set into the changes that get there.

use render::{Instance, InstanceChange, Renderer};
use std::collections::{HashMap, HashSet};

/// Live-set keys; tens of thousands are rebuilt and diffed as the camera moves, so they use a fast hash.
pub type Keys = HashSet<u64, foldhash::fast::FixedState>;

/// One thing to draw; a terrain chunk also carries its level and vertex bytes, and gets its slot here.
pub struct Want {
    pub instance: Instance,
    pub terrain: Option<(usize, Vec<u8>)>,
}

pub struct Live {
    held: HashMap<u64, (u32, Option<(usize, u32)>), foldhash::fast::FixedState>,
    free: Vec<u32>,
    next: u32,
    capacity: u32,
    fresh: Vec<u64>,
    released: Vec<(usize, u32)>,
    pub dropped: u32,
}

impl Live {
    pub fn new(capacity: u32) -> Live {
        Live { held: HashMap::default(), free: Vec::new(), next: 0, capacity, fresh: Vec::new(), released: Vec::new(), dropped: 0 }
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    fn take_id(&mut self) -> Option<u32> {
        self.free.pop().or_else(|| {
            (self.next < self.capacity).then(|| {
                self.next += 1;
                self.next - 1
            })
        })
    }

    /// Removes what left `keys`, then adds what is new, asking `make` for each.
    pub fn update(&mut self, r: &mut Renderer, keys: &Keys, make: &mut dyn FnMut(u64) -> Want) -> Vec<InstanceChange> {
        let mut out = self.retarget(keys);
        out.extend(self.fill(r, make, usize::MAX));
        out
    }

    /// Whether `fill` still has new things to add.
    pub fn backlog(&self) -> usize {
        self.fresh.len()
    }

    /// Clears what left `keys` now and queues what is new for `fill`, most important first.
    pub fn retarget(&mut self, keys: &Keys) -> Vec<InstanceChange> {
        let mut out = Vec::new();
        let gone: Vec<u64> = self.held.keys().filter(|k| !keys.contains(k)).copied().collect();
        for k in gone {
            let (id, slot) = self.held.remove(&k).unwrap();
            if let Some((level, s)) = slot {
                self.released.push((level, s));
            }
            out.push(InstanceChange::Clear(id));
            self.free.push(id);
        }
        self.fresh = keys.iter().copied().filter(|k| !self.held.contains_key(k)).collect();
        // A full table should lose grass tufts first: ground (tag 1), buildings (4), trees (3), then tufts (2). Popped from the back, so sorted last-first.
        self.fresh.sort_by_key(|k| std::cmp::Reverse((match k >> 60 { 1 => 0, 4 => 1, 3 => 2, _ => 3 }, *k)));
        out
    }

    /// Adds up to `budget` of the queued things, asking `make` for each.
    pub fn fill(&mut self, r: &mut Renderer, make: &mut dyn FnMut(u64) -> Want, budget: usize) -> Vec<InstanceChange> {
        let mut out = Vec::new();
        for (level, s) in self.released.drain(..) {
            r.free_slot(level, s);
        }
        for _ in 0..budget {
            let Some(k) = self.fresh.pop() else { break };
            let Some(id) = self.take_id() else {
                self.dropped += 1;
                continue;
            };
            let mut want = make(k);
            let mut slot = None;
            if let Some((level, bytes)) = want.terrain.take() {
                let Some(s) = r.alloc_slot(level) else {
                    self.free.push(id);
                    self.dropped += 1;
                    continue;
                };
                want.instance.custom = s as f32;
                out.push(InstanceChange::TerrainVertices { level: level as u32, slot: s, bytes });
                slot = Some((level, s));
            }
            out.push(InstanceChange::Set(id, want.instance));
            self.held.insert(k, (id, slot));
        }
        out
    }
}

//! Keeps the renderer's instance table in step with "what should be drawn now": turns a wanted set into the changes that get there.

use render::{Instance, InstanceChange, Renderer};
use std::collections::{HashMap, HashSet};

pub type Keys = HashSet<u64, foldhash::fast::FixedState>;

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
    stale: bool,
}

impl Live {
    pub fn new(capacity: u32) -> Live {
        Live { held: HashMap::default(), free: Vec::new(), next: 0, capacity, fresh: Vec::new(), released: Vec::new(), dropped: 0, stale: false }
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

    pub fn backlog(&self) -> usize {
        self.fresh.len()
    }

    pub fn restock(&mut self) {
        self.stale = true;
    }

    pub fn retarget(&mut self, keys: &Keys) -> Vec<InstanceChange> {
        let mut out = Vec::new();
        let stale = std::mem::take(&mut self.stale);
        let gone: Vec<u64> = self.held.keys().filter(|k| stale || !keys.contains(k)).copied().collect();
        for k in gone {
            let (id, slot) = self.held.remove(&k).unwrap();
            if let Some((level, s)) = slot {
                self.released.push((level, s));
            }
            out.push(InstanceChange::Clear(id));
            self.free.push(id);
        }
        self.fresh = keys.iter().copied().filter(|k| !self.held.contains_key(k)).collect();
        self.fresh.sort_by_key(|k| std::cmp::Reverse((match k >> 60 { 1 => 0, 4 => 1, 3 => 2, _ => 3 }, *k)));
        out
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restocking_clears_every_held_instance_in_the_next_retarget() {
        let mut live = Live::new(4);
        live.held.insert(7, (0, None));
        live.next = 1;
        let keys: Keys = [7].into_iter().collect();
        live.restock();
        assert!(matches!(live.retarget(&keys)[..], [InstanceChange::Clear(0)]));
        assert_eq!(live.backlog(), 1);
        assert!(live.is_empty());
    }
}

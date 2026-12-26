//! Keeps the renderer's instance table in step with "what should be drawn now": turns a wanted set into the changes that get there.

use render::{Instance, InstanceChange, Renderer};
use std::collections::{BTreeMap, HashMap, HashSet};

pub type Keys = HashSet<u64, foldhash::fast::FixedState>;
type Held = (u32, Option<(usize, u32)>);

pub struct Want {
    pub instance: Instance,
    pub terrain: Option<(usize, Vec<u8>)>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Swap {
    pub gone: Vec<u64>,
    pub come: Vec<u64>,
}

impl Swap {
    pub fn is_empty(&self) -> bool {
        self.gone.is_empty() && self.come.is_empty()
    }
}

pub struct Live {
    held: BTreeMap<u64, HashMap<u64, Held, foldhash::fast::FixedState>>,
    free: Vec<u32>,
    next: u32,
    capacity: u32,
    fresh: Vec<(u64, u64)>,
    unplaced: Vec<(u64, u64)>,
    released: Vec<(usize, u32)>,
    pub dropped: u32,
}

impl Live {
    pub fn new(capacity: u32) -> Live {
        Live { held: BTreeMap::new(), free: Vec::new(), next: 0, capacity, fresh: Vec::new(), unplaced: Vec::new(), released: Vec::new(), dropped: 0 }
    }

    fn release(&mut self, (id, slot): Held) -> InstanceChange {
        self.released.extend(slot);
        self.free.push(id);
        InstanceChange::Clear(id)
    }

    fn sort_fresh(&mut self) {
        self.fresh.sort_unstable_by_key(|(_, k)| std::cmp::Reverse((match k >> 60 { 1 => 0, 4 => 1, 3 => 2, _ => 3 }, *k)));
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

    pub fn restock(&mut self) -> Vec<InstanceChange> {
        let held: Vec<(u64, u64, Held)> = self.held.iter_mut().flat_map(|(&part, held)| held.drain().map(move |(k, h)| (part, k, h))).collect();
        self.fresh.extend(held.iter().map(|&(part, k, _)| (part, k)));
        self.sort_fresh();
        held.into_iter().map(|(_, _, h)| self.release(h)).collect()
    }

    pub fn retarget(&mut self, part: u64, keys: &Keys) -> Vec<InstanceChange> {
        self.fresh.append(&mut self.unplaced);
        self.fresh.retain(|(p, _)| *p != part);
        let mut held = self.held.remove(&part).unwrap_or_default();
        let out = held.extract_if(|k, _| !keys.contains(k)).map(|(_, h)| self.release(h)).collect();
        self.fresh.extend(keys.iter().filter(|k| !held.contains_key(k)).map(|&k| (part, k)));
        if !keys.is_empty() {
            held.reserve(keys.len() - held.len());
            self.held.insert(part, held);
        }
        self.sort_fresh();
        out
    }

    pub fn swap(&mut self, part: u64, Swap { gone, come }: Swap) -> Vec<InstanceChange> {
        let mut out = Vec::new();
        self.fresh.append(&mut self.unplaced);
        let held = self.held.entry(part).or_default();
        let (left, waiting): (Vec<_>, Vec<_>) = gone.into_iter().map(|k| (k, held.remove(&k))).partition(|(_, h)| h.is_some());
        out.extend(left.into_iter().filter_map(|(_, h)| h).map(|h| self.release(h)));
        if !waiting.is_empty() {
            let waiting: Keys = waiting.into_iter().map(|(k, _)| k).collect();
            self.fresh.retain(|(p, k)| *p != part || !waiting.contains(k));
        }
        self.fresh.extend(come.into_iter().map(|k| (part, k)));
        self.sort_fresh();
        out
    }

    pub fn fill(&mut self, r: &mut Renderer, make: &mut dyn FnMut(u64) -> Want, budget: usize) -> Vec<InstanceChange> {
        let mut out = Vec::new();
        for (level, s) in self.released.drain(..) {
            r.free_slot(level, s);
        }
        for _ in 0..budget {
            let Some((part, k)) = self.fresh.pop() else { break };
            let Some(id) = self.take_id() else {
                self.dropped += 1;
                self.unplaced.push((part, k));
                continue;
            };
            let mut want = make(k);
            let mut slot = None;
            if let Some((level, bytes)) = want.terrain.take() {
                let Some(s) = r.alloc_slot(level) else {
                    self.free.push(id);
                    self.dropped += 1;
                    self.unplaced.push((part, k));
                    continue;
                };
                want.instance.custom = s as f32;
                out.push(InstanceChange::TerrainVertices { level: level as u32, slot: s, bytes });
                slot = Some((level, s));
            }
            out.push(InstanceChange::Set(id, want.instance));
            self.held.entry(part).or_default().insert(k, (id, slot));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(keys: &[(u64, u64)]) -> Live {
        let mut live = Live::new(16);
        for &(part, key) in keys {
            let id = live.take_id().unwrap();
            live.held.entry(part).or_default().insert(key, (id, None));
        }
        live
    }

    fn wanted(keys: &[u64]) -> Keys {
        keys.iter().copied().collect()
    }

    #[test]
    fn restocking_clears_every_held_instance_and_queues_it_again() {
        let mut live = holding(&[(0, 7), (1, 8)]);
        assert!(matches!(live.restock()[..], [InstanceChange::Clear(0), InstanceChange::Clear(1)]));
        assert_eq!(live.backlog(), 2);
        assert!(live.held.values().all(|h| h.is_empty()));
    }

    #[test]
    fn retargeting_one_part_leaves_the_others_held_and_queued() {
        let mut live = holding(&[(0, 7), (1, 8), (1, 9)]);
        live.retarget(2, &wanted(&[20]));
        assert!(matches!(live.retarget(1, &wanted(&[9, 10]))[..], [InstanceChange::Clear(1)]));
        assert_eq!(live.fresh, [(2, 20), (1, 10)], "queued last-first, the other part's backlog kept");
        assert!(live.held[&0].contains_key(&7) && live.held[&1].contains_key(&9));
    }

    #[test]
    fn a_part_that_wants_nothing_is_forgotten_with_its_backlog() {
        let mut live = holding(&[(1, 8)]);
        live.retarget(1, &wanted(&[8, 9]));
        assert!(matches!(live.retarget(1, &wanted(&[]))[..], [InstanceChange::Clear(0)]));
        assert!(live.held.is_empty());
        assert_eq!(live.backlog(), 0);
    }

    #[test]
    fn swapping_clears_what_went_and_queues_what_came() {
        let mut live = holding(&[(0, 7), (1, 8), (1, 9)]);
        live.unplaced = vec![(0, 5)];
        assert!(live.swap(1, Swap { gone: vec![], come: vec![10, 11] }).is_empty());
        assert!(matches!(live.swap(1, Swap { gone: vec![8, 10], come: vec![12] })[..], [InstanceChange::Clear(1)]));
        assert_eq!(live.fresh, [(1, 12), (1, 11), (0, 5)], "10 went before it was placed, and 5 is tried again");
        assert!(live.held[&0].contains_key(&7) && live.held[&1].contains_key(&9));
    }

    #[test]
    fn what_found_no_room_is_tried_again_when_any_part_changes() {
        let mut live = holding(&[(0, 7)]);
        live.unplaced = vec![(1, 8), (2, 9)];
        live.retarget(2, &wanted(&[]));
        assert_eq!(live.fresh, [(1, 8)]);
    }
}

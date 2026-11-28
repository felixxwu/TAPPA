//! Changes the app hands the renderer each frame, queued and released under a per-frame byte budget.

use crate::cull::Instance;
use std::collections::VecDeque;

/// Applied in order: push a chunk's `TerrainVertices` before the `Set` that makes it visible.
#[derive(Clone, Debug)]
pub enum InstanceChange {
    Set(u32, Instance),
    Clear(u32),
    TerrainVertices { level: u32, slot: u32, bytes: Vec<u8> },
}

impl InstanceChange {
    fn cost(&self) -> usize {
        match self {
            InstanceChange::TerrainVertices { bytes, .. } => bytes.len(),
            _ => std::mem::size_of::<Instance>(),
        }
    }
}

pub struct Stream {
    queue: VecDeque<InstanceChange>,
    budget: usize,
}

impl Stream {
    pub fn new(budget: usize) -> Stream {
        Stream { queue: VecDeque::new(), budget }
    }

    pub fn push(&mut self, changes: &[InstanceChange]) {
        self.queue.extend(changes.iter().cloned());
    }

    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    /// The oldest changes that fit this frame's budget. The first one always goes, so an oversized chunk can't stall the queue.
    pub fn take(&mut self) -> Vec<InstanceChange> {
        let mut spent = 0;
        let mut out = Vec::new();
        while let Some(next) = self.queue.front() {
            if !out.is_empty() && spent + next.cost() > self.budget {
                break;
            }
            spent += next.cost();
            out.push(self.queue.pop_front().unwrap());
        }
        out
    }
}

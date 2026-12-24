//! What a frame drew, read back from the GPU's cull results without stalling: the numbers behind the P overlay.

use crate::batches::{Batch, Pipe};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameStats {
    pub rows: Vec<Row>,
    pub draws: u32,
    pub drew: u32,
    pub tris: u64,
    pub objects: u64,
    pub trees: [u64; 2],
    pub cover: [u64; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: &'static str,
    pub count: u64,
    pub lods: Vec<u64>,
    pub tris: u64,
    pub draws: u32,
}

pub fn add(rows: &mut Vec<Row>, name: &'static str, (level, levels): (usize, usize), count: u64, tris: u64, draws: u32) {
    let i = rows.iter().position(|r| r.name == name).unwrap_or_else(|| {
        rows.push(Row { name, lods: vec![0; levels], ..Row::default() });
        rows.len() - 1
    });
    let r = &mut rows[i];
    r.count += count;
    r.tris += tris;
    r.draws += draws;
    if let Some(l) = r.lods.get_mut(level) {
        *l += count;
    }
}

pub fn tally(batches: &[Batch], args: &[u32], rows: Vec<Row>) -> FrameStats {
    let mut s = FrameStats { draws: rows.iter().map(|r| r.draws).sum(), tris: rows.iter().map(|r| r.tris).sum(), rows, ..Default::default() };
    for (b, batch) in batches.iter().enumerate() {
        let n = args.get(b * 5 + 1).copied().unwrap_or(0) as u64;
        if n == 0 {
            continue;
        }
        let tris = args[b * 5] as u64 / 3 * n;
        s.drew += 1;
        s.objects += n;
        let kind = match batch.pipe {
            Pipe::Tree => &mut s.trees,
            Pipe::Cover => &mut s.cover,
            _ => continue,
        };
        kind[0] += n;
        kind[1] += tris;
    }
    s
}

const IDLE: u8 = 0;
const COPIED: u8 = 1;
const MAPPING: u8 = 2;
const MAPPED: u8 = 3;

pub(crate) struct Readback {
    pub buf: wgpu::Buffer,
    state: Arc<AtomicU8>,
}

impl Readback {
    pub fn new(buf: wgpu::Buffer) -> Readback {
        Readback { buf, state: Arc::default() }
    }

    pub fn take_copy_slot(&self) -> bool {
        self.state.compare_exchange(IDLE, COPIED, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    pub fn poll(&self, device: &wgpu::Device) -> Option<Vec<u32>> {
        match self.state.load(Ordering::Acquire) {
            COPIED => {
                self.state.store(MAPPING, Ordering::Release);
                let state = self.state.clone();
                self.buf.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { MAPPED } else { IDLE }, Ordering::Release));
                None
            }
            MAPPING => {
                let _ = device.poll(wgpu::PollType::Poll);
                None
            }
            MAPPED => {
                let words = bytemuck::cast_slice::<u8, u32>(&self.buf.slice(..).get_mapped_range()).to_vec();
                self.buf.unmap();
                self.state.store(IDLE, Ordering::Release);
                Some(words)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batches::Kind;

    fn batch(pipe: Pipe, index_count: u32) -> Batch {
        Batch { kind: Kind::Mesh, pipe, first_index: 0, index_count, base_vertex: 0 }
    }

    #[test]
    fn totals_come_from_every_row_but_objects_only_from_visible_instances() {
        let batches = [batch(Pipe::Plain, 30), batch(Pipe::Tree, 6), batch(Pipe::Cover, 12), batch(Pipe::Tree, 6)];
        let args = [30, 2, 0, 0, 0, 6, 5, 0, 0, 0, 12, 4, 0, 0, 0, 6, 0, 0, 0, 0];
        let row = |name, tris, draws| Row { name, tris, draws, ..Row::default() };
        let s = tally(&batches, &args, vec![row("batches", 46, 4), row("car body", 500, 3)]);
        assert_eq!(s.draws, 7);
        assert_eq!(s.drew, 3);
        assert_eq!(s.objects, 11);
        assert_eq!(s.tris, 546);
        assert_eq!(s.trees, [5, 10]);
        assert_eq!(s.cover, [4, 16]);
    }

    #[test]
    fn rows_merge_by_name_and_split_by_level() {
        let mut rows = Vec::new();
        add(&mut rows, "logs", (0, 3), 1, 100, 1);
        add(&mut rows, "logs", (2, 3), 2, 20, 1);
        assert_eq!(rows, [Row { name: "logs", count: 3, lods: vec![1, 0, 2], tris: 120, draws: 2 }]);
    }
}

//! The P overlay: frame times, memory, worker load and what the renderer drew, as text, graphs and a table.

use render::stats::Row;
use render::FrameStats;
use std::collections::VecDeque;
use ui::{DrawList, FontMetrics, Rect};

#[derive(Default)]
pub(super) struct Perf {
    on: bool,
    accum: f32,
    count: u32,
    worst: f32,
    feed: PerfFeed,
    text: String,
    busy: VecDeque<f32>,
    frame: VecDeque<f32>,
    memory: VecDeque<f32>,
    pub(super) ffb: VecDeque<f32>,
    pub(super) top_quads: usize,
    memory_s: f32,
    workers: [VecDeque<f32>; platform::worker_load::MAX],
    worker_ms: [f32; platform::worker_load::MAX],
}

#[derive(Default, Clone)]
struct PerfFeed {
    gpu: Option<FrameStats>,
    building: Option<usize>,
    trees_packed: usize,
    cover_tiles: usize,
    low_fps: f32,
    workers: ([f32; platform::worker_load::MAX], usize),
    audio: Option<(u32, f32)>,
}

impl Perf {
    const REFRESH_S: f32 = 0.25;
    pub(super) const BARS: usize = 240;
    const PX_PER_MS: f32 = 2.0;
    pub(super) const BAR_MAX_PX: f32 = 80.0;

    const MEMORY_EVERY_S: f32 = 1.0;
    const WORKER_BOX_PX: f32 = 40.0;

    fn push(history: &mut VecDeque<f32>, value: f32) {
        if history.len() == Self::BARS {
            history.pop_front();
        }
        history.push_back(value);
    }

    fn low_fps(frame_ms: &VecDeque<f32>) -> f32 {
        let mut sorted: Vec<f32> = frame_ms.iter().copied().collect();
        sorted.sort_by(|a, b| b.total_cmp(a));
        sorted.get(sorted.len() / 100).filter(|ms| **ms > 0.0).map_or(0.0, |ms| 1000.0 / ms)
    }

    pub(super) fn push_busy(&mut self, ms: f32) {
        Self::push(&mut self.busy, ms);
    }

    fn sample_memory(&mut self, dt: f32) {
        self.memory_s -= dt;
        if self.memory_s > 0.0 {
            return;
        }
        self.memory_s = Self::MEMORY_EVERY_S;
        if let Some(bytes) = platform::memory::used_bytes() {
            Self::push(&mut self.memory, bytes as f32 / 1e6);
        }
    }

    fn memory_scale(&self) -> f32 {
        Self::BAR_MAX_PX / self.memory.iter().fold(1.0, |a: f32, b| a.max(*b))
    }

    fn bars(history: &VecDeque<f32>, px_per_unit: f32, x: f32, y: f32, height: f32) -> impl Iterator<Item = Rect> + '_ {
        history.iter().enumerate().map(move |(i, v)| {
            let h = (v * px_per_unit).round().clamp(1.0, height);
            Rect::new(x + i as f32, y + height - h, 1.0, h)
        })
    }

    pub(super) fn tick(&mut self, period_s: f32) {
        self.sample_memory(period_s);
        platform::audio::report_drawn_frame();
        Self::push(&mut self.frame, period_s * 1000.0);
        let (ms, count) = platform::worker_load::take();
        for i in 0..count {
            Self::push(&mut self.workers[i], ms[i]);
            self.worker_ms[i] += ms[i];
        }
        self.feed.workers.1 = count;
        if !self.on {
            self.worker_ms = Default::default();
            return;
        }
        self.accum += period_s;
        self.count += 1;
        self.worst = self.worst.max(period_s);
        if self.accum >= Self::REFRESH_S {
            let frame = (self.accum / self.count as f32, self.worst);
            self.feed.low_fps = Self::low_fps(&self.frame);
            self.feed.workers.0 = std::mem::take(&mut self.worker_ms).map(|ms| ms / (self.accum * 1000.0));
            self.feed.audio = platform::audio::dropouts();
            self.text = perf_text(frame, &self.feed);
            self.accum = 0.0;
            self.count = 0;
            self.worst = 0.0;
        }
    }

    pub(super) fn toggle(&mut self) {
        *self = Perf { on: !self.on, busy: std::mem::take(&mut self.busy), frame: std::mem::take(&mut self.frame), memory: std::mem::take(&mut self.memory), ffb: std::mem::take(&mut self.ffb), memory_s: self.memory_s, workers: std::mem::take(&mut self.workers), ..Perf::default() };
    }

    pub(super) fn push_ffb(&mut self, force: f32) {
        Self::push(&mut self.ffb, force);
    }

    pub(super) fn wants_stats(&self) -> bool {
        self.on
    }

    pub(super) fn feed(&mut self, gpu: Option<FrameStats>, building: Option<usize>, (trees_packed, cover_tiles): (usize, usize)) {
        let gpu = gpu.or(self.feed.gpu.take());
        self.feed = PerfFeed { gpu, building, trees_packed, cover_tiles, low_fps: self.feed.low_fps, workers: self.feed.workers, audio: self.feed.audio };
    }

    pub(super) fn paint(&self, screen_w: f32, soft: bool, font: &FontMetrics, list: &mut DrawList) {
        if self.on {
            if let Some(g) = &self.feed.gpu {
                let quads = list.quads.len() as u64;
                let hud = Row { name: "HUD + menus", count: quads, lods: Vec::new(), tris: quads * 2, draws: 1 };
                let bloom = render::bloom::stats_row(render::bloom::Look::from_config(&config::Config::defaults()), soft, quads);
                let top = Row { name: "top labels", count: self.top_quads as u64, lods: Vec::new(), tris: self.top_quads as u64 * 2, draws: 0 };
                let last = [Some(hud), Some(top), bloom].into_iter().flatten().collect::<Vec<_>>();
                let step = font.height(1);
                let lods = g.rows.iter().map(|r| r.lods.len()).max().unwrap_or(0);
                let name_px = g.rows.iter().chain(&last).map(|r| font.width(r.name, 1)).fold(0.0, f32::max) + 8.0;
                let left = (screen_w - 4.0 - name_px - CELL_PX * (lods + 3) as f32).round();
                for (i, cells) in std::iter::once(table_head(lods)).chain(g.rows.iter().chain(&last).map(|r| table_row(r, lods))).enumerate() {
                    let y = 4.0 + (i + self.text.lines().count()) as f32 * step;
                    list.shadowed_text(font, &cells[0], left, y, 1, ui::theme::GREEN);
                    for (k, cell) in cells.iter().enumerate().skip(1) {
                        let x = (left + name_px + CELL_PX * k as f32 - font.width(cell, 1)).round();
                        list.shadowed_text(font, cell, x, y, 1, ui::theme::GREEN);
                    }
                }
            }
        }
        if self.on {
            let step = font.height(1) + ui::theme::LINE_SPACING;
            for (i, line) in self.text.lines().enumerate() {
                steady_text(list, font, line, 4.0, 4.0 + i as f32 * step);
            }
            let mut top = (8.0 + self.text.lines().count() as f32 * step).round();
            let label = self.memory.back().map(|mb| format!("memory {mb:.0} MB"));
            let graphs = [
                (&self.frame, Perf::PX_PER_MS, Some("frame time (2 px per ms, all of it)".to_string())),
                (&self.busy, Perf::PX_PER_MS, Some("cpu busy (without the waits)".to_string())),
                (&self.memory, self.memory_scale(), label),
            ];
            for (history, scale, label) in graphs {
                list.solid(Rect::new(4.0, top, Perf::BARS as f32, Perf::BAR_MAX_PX), [0.0, 0.0, 0.0, 0.6]);
                for bar in Perf::bars(history, scale, 4.0, top, Perf::BAR_MAX_PX) {
                    list.solid(bar, ui::theme::GREEN);
                }
                top += Perf::BAR_MAX_PX + 4.0;
                if let Some(label) = label {
                    list.shadowed_text(font, &label, 4.0, top, 1, ui::theme::GREEN);
                    top += step;
                }
            }
            let (x, mut y) = (4.0, (top + step).round());
            for (i, history) in self.workers[..self.feed.workers.1].iter().enumerate() {
                list.solid(Rect::new(x, y, Perf::BARS as f32, Perf::WORKER_BOX_PX), [0.0, 0.0, 0.0, 0.6]);
                for bar in Perf::bars(history, Perf::PX_PER_MS, x, y, Perf::WORKER_BOX_PX) {
                    list.solid(bar, ui::theme::GREEN);
                }
                list.shadowed_text(font, &format!("worker {}", i + 1), x + 2.0, y, 1, ui::theme::GREEN);
                y += Perf::WORKER_BOX_PX + 4.0;
            }
        }
    }
}

fn kilo(n: u64) -> String {
    if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

fn perf_text((avg, worst): (f32, f32), f: &PerfFeed) -> String {
    let low = if f.low_fps > 0.0 { format!("  1% low {:>3} fps", f.low_fps.round()) } else { String::new() };
    let mut lines = vec![format!("{:>3} fps  avg {:>5.1} ms  worst {:>5.1} ms{low}", (1.0 / avg).round(), avg * 1000.0, worst * 1000.0)];
    if let Some(g) = &f.gpu {
        lines.push(format!("tris {:>6}  draws {:>4} ({:>4} drew)  objects {:>6}", kilo(g.tris), g.draws, g.drew, g.objects));
    }
    lines.push(match f.building {
        Some(n) => format!("threads on  {n:>3} chunks building"),
        None => "threads off".into(),
    });
    let (busy, count) = f.workers;
    if count > 0 {
        let each: Vec<String> = busy[..count].iter().map(|b| format!("{:>3.0}%", b * 100.0)).collect();
        lines.push(format!("workers busy {}", each.join("  ")));
    }
    if let Some((dropouts, silent_s)) = f.audio {
        lines.push(format!("audio dropouts {dropouts} ({:.0} ms of silence)", silent_s * 1000.0));
    }
    if let Some(g) = &f.gpu {
        lines.push(format!("trees {:>6} drawn ({:>6} packed)  tris {:>6}", g.trees[0], f.trees_packed, kilo(g.trees[1])));
        lines.push(format!("cover {:>3} tiles  {:>6} tufts drawn  tris {:>6}", f.cover_tiles, g.cover[0], kilo(g.cover[1])));
    }
    lines.join("\n")
}

const CELL_PX: f32 = 44.0;

fn table_head(lods: usize) -> Vec<String> {
    let mut cells = vec![String::new(), "count".into()];
    cells.extend((0..lods).map(|i| format!("lod{i}")));
    cells.extend(["tris".into(), "draws".into()]);
    cells
}

fn table_row(r: &Row, lods: usize) -> Vec<String> {
    let mut cells = vec![r.name.to_string(), kilo(r.count)];
    cells.extend((0..lods).map(|i| r.lods.get(i).map_or(String::new(), |n| kilo(*n))));
    cells.extend([kilo(r.tris), r.draws.to_string()]);
    cells
}

fn steady_text(list: &mut DrawList, font: &FontMetrics, text: &str, mut x: f32, y: f32) {
    let digit = ('0'..='9').map(|c| font.advance(c, 1)).fold(0.0, f32::max);
    for c in text.chars() {
        let fixed = c.is_ascii_digit() || c == ' ';
        let own = font.advance(c, 1);
        if c != ' ' {
            let centred = if fixed { ((digit - own) / 2.0).round() } else { 0.0 };
            list.shadowed_text(font, c.encode_utf8(&mut [0; 4]), x + centred, y, 1, ui::theme::GREEN);
        }
        x += if fixed { digit } else { own };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p_turns_the_overlay_on_and_off() {
        let mut p = Perf::default();
        assert!(!p.on);
        p.toggle();
        assert!(p.on);
        p.toggle();
        assert!(!p.on);
    }

    #[test]
    fn busy_bars_hold_one_pixel_per_frame_drop_the_oldest_and_grow_with_the_time() {
        let mut p = Perf::default();
        for i in 0..Perf::BARS + 5 {
            p.push_busy(if i == Perf::BARS + 4 { 10.0 } else { 1.0 });
        }
        let bars: Vec<Rect> = Perf::bars(&p.busy, 1.0, 0.0, 0.0, Perf::BAR_MAX_PX).collect();
        assert_eq!(bars.len(), Perf::BARS);
        assert!(bars.iter().enumerate().all(|(i, b)| b.x == i as f32 && b.w == 1.0 && b.y + b.h == Perf::BAR_MAX_PX));
        assert!(bars[Perf::BARS - 1].h > bars[0].h);
        p.push_busy(1e6);
        assert_eq!(Perf::bars(&p.busy, 1.0, 0.0, 0.0, Perf::BAR_MAX_PX).last().unwrap().h, Perf::BAR_MAX_PX);
        p.toggle();
        assert_eq!(p.busy.len(), Perf::BARS, "turning it on keeps the history");
    }

    #[test]
    fn frame_times_are_kept_while_the_overlay_is_off_so_opening_it_shows_the_latest_frames() {
        let mut p = Perf::default();
        p.tick(0.016);
        p.tick(0.032);
        assert_eq!(p.frame, [16.0, 32.0]);
    }

    #[test]
    fn a_long_stall_shows_its_full_length_though_the_simulation_step_is_capped() {
        let Some((gpu, mut shell)) = super::super::tests::shell() else { return };
        shell.perf.toggle();
        shell.feed_period(2.0);
        shell.prepare(&gpu, None, (640, 360), 0.25, 0.0);
        assert_eq!(shell.perf.frame, [2000.0]);
        assert!(shell.perf.text.contains("worst 2000.0 ms"), "{}", shell.perf.text);
    }

    #[test]
    fn memory_is_sampled_once_per_interval_and_its_peak_fills_the_box() {
        let mut p = Perf::default();
        p.sample_memory(0.0);
        p.sample_memory(Perf::MEMORY_EVERY_S * 0.5);
        assert_eq!(p.memory.len(), 1);
        p.sample_memory(Perf::MEMORY_EVERY_S);
        assert_eq!(p.memory.len(), 2);
        p.memory = [10.0, 40.0].into();
        let bars: Vec<Rect> = Perf::bars(&p.memory, p.memory_scale(), 0.0, 0.0, Perf::BAR_MAX_PX).collect();
        assert!(bars[0].h < bars[1].h && bars[1].h == Perf::BAR_MAX_PX);
    }

    #[test]
    fn one_percent_low_is_the_frame_rate_of_the_slow_tail_so_uneven_frames_show_even_when_the_average_is_fine() {
        let steady: VecDeque<f32> = (0..200).map(|_| 16.0).collect();
        let uneven: VecDeque<f32> = (0..200).map(|i| if i % 2 == 0 { 2.0 } else { 30.0 }).collect();
        assert!((Perf::low_fps(&steady) - 62.5).abs() < 0.5);
        assert!(Perf::low_fps(&uneven) < 40.0, "the same average, a much lower tail");
        assert_eq!(Perf::low_fps(&VecDeque::new()), 0.0);
        let mut f = PerfFeed::default();
        f.low_fps = 45.0;
        assert!(perf_text((0.016, 0.03), &f).contains("1% low  45 fps"));
    }

    #[test]
    fn audio_dropouts_show_once_there_is_a_sound_ring_to_count_them() {
        let squash = |s: String| s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let mut f = PerfFeed::default();
        assert!(!perf_text((0.016, 0.03), &f).contains("audio"));
        f.audio = Some((3, 0.0427));
        assert!(squash(perf_text((0.016, 0.03), &f)).contains("audio dropouts 3 (43 ms of silence)"));
    }

    #[test]
    fn perf_page_shows_draws_threads_and_scenery_once_the_read_back_lands() {
        let mut f = PerfFeed { gpu: None, building: None, trees_packed: 40, cover_tiles: 6, low_fps: 0.0, workers: Default::default(), audio: None };
        let squash = |s: String| s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let before = squash(perf_text((0.01, 0.02), &f));
        assert_eq!(before, "100 fps avg 10.0 ms worst 20.0 ms\nthreads off");
        f.gpu = Some(FrameStats { rows: Vec::new(), draws: 12, drew: 7, tris: 25_000, objects: 300, trees: [30, 900], cover: [200, 2400] });
        f.building = Some(2);
        let text = squash(perf_text((0.01, 0.02), &f));
        for want in ["tris 25.0k draws 12 ( 7 drew) objects 300", "threads on 2 chunks building", "trees 30 drawn ( 40 packed) tris 900", "cover 6 tiles 200 tufts drawn tris 2400"] {
            assert!(text.contains(want), "{want} in {text}");
        }
    }
}

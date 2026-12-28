//! The slot-machine reveal of a newly rolled draft: how far each card's reel has to turn and when it ticks and lands, for the menus to draw and sound.

use super::common::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use ui::layout::{Kind, Tree};

pub struct Params {
    pub spin_s: f32,
    pub gap_s: f32,
    items_per_s: f32,
    settle_s: f32,
    overshoot_px: f32,
    tick: (f64, f64, f64),
    clunk: (f64, f64, f64),
}

pub static SPIN: std::sync::LazyLock<Params> = std::sync::LazyLock::new(|| {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(&format!("upgrade_spin_{k}"));
    let sound = |k: &str| (f(&format!("{k}_hz")), f(&format!("{k}_s")), f(&format!("{k}_db")));
    Params { spin_s: f("s") as f32, gap_s: f("gap_s") as f32, items_per_s: f("items_per_s") as f32, settle_s: f("settle_s") as f32, overshoot_px: f("overshoot_px") as f32, tick: sound("tick"), clunk: sound("clunk") }
});

const WIND_UP: f32 = 0.14;
const FADE_OUT_S: f32 = 0.35;
const FADE: f32 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Tick,
    Clunk,
}

impl Cue {
    pub fn beep(self) -> (f64, f64, f64) {
        match self {
            Cue::Tick => SPIN.tick,
            Cue::Clunk => SPIN.clunk,
        }
    }
}

pub struct Spin {
    pub deal: u64,
    pub reels: Vec<Vec<Entry>>,
    t: f32,
}

fn end(card: usize) -> f32 {
    SPIN.spin_s + card as f32 * SPIN.gap_s
}

fn turned(t: f32, card: usize) -> f32 {
    let x = (t / (end(card) - SPIN.settle_s).max(0.1)).clamp(0.0, 1.0);
    let cruise = (1.0 - WIND_UP) / 3.0;
    let at = if x < WIND_UP { x * x / (2.0 * WIND_UP) } else { WIND_UP / 2.0 + cruise * (1.0 - (1.0 - (x - WIND_UP) / (1.0 - WIND_UP)).powi(3)) };
    at / (WIND_UP / 2.0 + cruise)
}

fn filler(deal: u64, card: usize, last: &Entry, pool: &[Entry]) -> Vec<Entry> {
    let n = (SPIN.spin_s * SPIN.items_per_s).round() as usize + 2 * card;
    let mut out: Vec<Entry> = vec![];
    for j in 0..=n {
        let prev = out.last().map_or(&last.key, |e| &e.key);
        let beside_the_pick = j < 2 || j == n;
        let mut from: Vec<&Entry> = pool.iter().filter(|e| e.key != *prev && !(beside_the_pick && e.key == last.key)).collect();
        if from.is_empty() {
            from = vec![last];
        }
        let mut h = DefaultHasher::new();
        (deal, card, j, &last.key).hash(&mut h);
        out.push(from[(h.finish() % from.len() as u64) as usize].clone());
    }
    out
}

impl Spin {
    pub fn new(deal: u64, cards: &[Entry], pool: &[Entry]) -> Spin {
        Spin { deal, reels: cards.iter().enumerate().map(|(i, e)| filler(deal, i, e, pool)).collect(), t: 0.0 }
    }

    pub fn landed(&self) -> usize {
        (0..self.reels.len()).filter(|&i| self.t >= end(i)).count()
    }

    pub fn done(&self) -> bool {
        self.landed() == self.reels.len()
    }

    fn passed(&self) -> usize {
        let Some(last) = self.reels.len().checked_sub(1) else { return 0 };
        (turned(self.t, last) * (self.reels[last].len() - 1) as f32) as usize
    }

    pub fn step(&mut self, dt: f32) -> Vec<Cue> {
        let (landed, passed) = (self.landed(), self.passed());
        self.t += dt;
        let tick = (self.passed() > passed).then_some(Cue::Tick);
        tick.into_iter().chain((landed..self.landed()).map(|_| Cue::Clunk)).collect()
    }

    pub fn turn(&self, tree: &mut Tree, reels: &[usize]) {
        for (i, &n) in reels.iter().enumerate() {
            if let Kind::Reel { bleed, .. } = tree.n(n).kind {
                let (left, over, fade) = self.reel(i);
                tree.m(n).kind = Kind::Reel { left, over, bleed, fade };
            }
        }
    }

    pub fn reel(&self, card: usize) -> (f32, f32, f32) {
        let end = end(card);
        if self.t >= end {
            return (0.0, 0.0, 0.0);
        }
        let items = (self.reels[card].len() - 1) as f32;
        let main = (end - SPIN.settle_s).max(0.1);
        let (left, over) = if self.t < main {
            let at = turned(self.t, card);
            (items * (1.0 - at), at)
        } else {
            let y = ((self.t - main) / SPIN.settle_s).min(1.0);
            (0.0, 1.0 - y * y * (3.0 - 2.0 * y))
        };
        (left, SPIN.overshoot_px * over, FADE * ((end - self.t) / FADE_OUT_S).min(1.0))
    }
}

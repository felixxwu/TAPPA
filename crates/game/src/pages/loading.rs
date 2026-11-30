//! The loading screen: its headline, animated dots and rotating tip as plain state stepped by the frame time.

use super::common::Page;
use ui::layout::{Align, Kind};
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

pub const TIP_CYCLE_S: f32 = 7.0;
pub const DOT_STEP_S: f32 = 0.4;
pub const MAX_DOTS: usize = 3;

pub const TIPS: [&str; 26] = [
    "Stop by a spinning black obelisk to upgrade, tune or swap cars.",
    "Your car mends itself near a spinning black obelisk.",
    "Every upgrade at an obelisk is free.",
    "Any car is yours to drive: swap at an obelisk.",
    "Your car, its parts and where you left it are kept for next time.",
    "All-wheel drive gives the most grip and the least drama.",
    "Big turbos hit harder but take longer to spool up.",
    "A fitted turbo drags on the engine even when it isn't boosting.",
    "Superchargers deliver full power instantly, with no spool-up lag.",
    "An engine swap shifts a car's front-to-rear weight balance.",
    "Nitrous boosts power for as long as its tank lasts.",
    "Snow tires grip better on snow and worse on tarmac.",
    "Damage depends on how hard you decelerate, not how fast you were going.",
    "A hard impact can bend a wheel out of alignment until it's repaired.",
    "Heavy damage makes an engine misfire.",
    "Tarmac roads grip harder than the forest gravel.",
    "Snowy roads have far less grip, so brake early.",
    "Deep snow off the road bogs the car down.",
    "Hit a small tree fast enough and it falls over. Big trees take far more speed.",
    "Spectators gather by buildings, junctions and sharp bends.",
    "Open the map with M or Back to teleport to any group of buildings.",
    "Press R or click the right stick to put the car back on the nearest road.",
    "Pick a teleport point on the map to take a delivery: drive it to another point for money and a car.",
    "Stay off the road too long and the car is put back on it.",
    "A car that is stuck or flipped is put back on the road by itself.",
    "These roads are mapped from real laser scans of Hafren Forest in Wales.",
];

/// A tip other than `last`; `pick(n)` returns an index below `n` from the caller's random stream.
pub fn random_tip(last: &str, pick: &mut dyn FnMut(usize) -> usize) -> &'static str {
    for _ in 0..16 {
        let t = TIPS[pick(TIPS.len()) % TIPS.len()];
        if t != last {
            return t;
        }
    }
    TIPS.iter().copied().find(|&t| t != last).unwrap_or(TIPS[0])
}

pub struct Loading {
    pub title: String,
    pub title_pinned: bool,
    pub step: String,
    pub step_locked: bool,
    pub dots: usize,
    tip_timer: f32,
    dot_timer: f32,
}

impl Loading {
    pub fn new(pick: &mut dyn FnMut(usize) -> usize) -> Loading {
        let mut l = Loading { title: String::new(), title_pinned: false, step: String::new(), step_locked: false, dots: 0, tip_timer: 0.0, dot_timer: 0.0 };
        l.set_title("Loading…");
        l.step = theme::caps(random_tip("", pick));
        l
    }

    /// A pinned title ignores later `set_title` calls; a trailing ellipsis is dropped because the dots animate it.
    pub fn set_title(&mut self, text: &str) {
        if !self.title_pinned {
            self.title = theme::caps(text).trim_end_matches('…').to_string();
        }
    }

    pub fn pin_title(&mut self, text: &str) {
        self.set_title(text);
        self.title_pinned = true;
    }

    pub fn set_step(&mut self, text: &str) {
        self.step = theme::caps(text);
        self.step_locked = true;
    }

    pub fn dots_text(&self) -> String {
        ".".repeat(self.dots)
    }

    pub fn tick(&mut self, dt: f32, pick: &mut dyn FnMut(usize) -> usize) {
        if !self.step_locked {
            self.tip_timer += dt;
            if self.tip_timer >= TIP_CYCLE_S {
                self.tip_timer -= TIP_CYCLE_S;
                let last = self.step.clone();
                let next = TIPS.iter().copied().filter(|t| theme::caps(t) != last).collect::<Vec<_>>();
                self.step = theme::caps(next[pick(next.len()) % next.len()]);
            }
        }
        self.dot_timer += dt;
        if self.dot_timer >= DOT_STEP_S {
            self.dot_timer -= DOT_STEP_S;
            self.dots = (self.dots + 1) % (MAX_DOTS + 1);
        }
    }
}

pub struct LoadingPage {
    pub page: Page,
    pub title: NodeId,
    pub dots: NodeId,
    pub step: NodeId,
}

pub fn build(tree: &mut Tree, l: &Loading) -> LoadingPage {
    let root = tree.add(None, Kind::Layer);
    tree.full_rect(root);
    let bg = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(bg);
    let center = tree.add(Some(root), Kind::Margin([0.0; 4]));
    tree.full_rect(center);
    let col = tree.add(Some(center), Kind::VBox { sep: 0.0 });
    tree.m(col).v_align = Align::Center;
    let head = tree.add(Some(col), Kind::HBox { sep: 0.0 });
    tree.m(head).h_align = Align::Center;
    let title = tree.title(head, &l.title);
    let dots = tree.title(head, &l.dots_text());
    tree.m(dots).min[0] = 33.0;
    let step = tree.label(col, &l.step, Role::Dim);
    if let Kind::Label { wrap, center, .. } = &mut tree.m(step).kind {
        *wrap = true;
        *center = true;
    }
    let mut page = Page::new(root);
    Nav::attach(tree, root, Opts { no_grab: true, ..Default::default() });
    page.back_key = None;
    LoadingPage { page, title, dots, step }
}

/// Pushes the state onto the labels.
pub fn sync(tree: &mut Tree, p: &LoadingPage, l: &Loading) {
    tree.set_text(p.title, &l.title);
    tree.set_text(p.dots, &l.dots_text());
    tree.set_text(p.step, &l.step);
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let mut n = 0;
    build(tree, &Loading::new(&mut |len| {
        n += 1;
        n % len
    }))
    .page
    .root
}

//! The loading screen: its headline, three blocks that fill in turn and rotating tip as plain state stepped by the frame time.

use super::common::Page;
use ui::layout::{Align, Kind};
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

pub const TIP_CYCLE_S: f32 = 7.0;
pub const DOT_STEP_S: f32 = 0.4;
pub const MAX_DOTS: usize = 3;
const BLOCK: f32 = 16.0;

pub const TIPS: [&str; 28] = [
    "Free roam lets you drive any car with any upgrade, anywhere. It pays nothing.",
    "In free roam, press M or the pad's Select button for the map and pick a road to teleport to.",
    "A rally has four speed trap stages and two lap races. Only a lap race can end it.",
    "Runs start with your garage parts on. Upgrades bought between stages last for that run.",
    "A lap race has one free retry. Lose again with it used and the run is over.",
    "A free retry after a wreck mends the car. When a run ends, the money you earned stays.",
    "The see-through ghost is your opponent. Cross the line ahead of it.",
    "The bar at the top of the screen grows green to the right when you're ahead of the ghost.",
    "Racing line chevrons turn red where you're going too fast for the bend ahead.",
    "Coins sit on the outside of sharp bends. Grab them for extra pay.",
    "Beating your opponent's time pays a speed bonus, up to the stage pay itself.",
    "Later stages are longer and tend to bring worse weather.",
    "Damage stays between stages. Mending the car costs speeding tickets.",
    "Press R to go back to the last checkpoint you passed.",
    "Beat every stage and the car you raced is yours.",
    "Money buys parts. Each car has room for three, and keeps what you buy for it.",
    "A rally opens when one of your cars reaches its minimum PI.",
    "Beat a speed trap's limit for a speeding ticket. Tickets buy upgrades between stages.",
    "All-wheel drive gives the most grip and the least drama.",
    "A turbo hits hard but takes a moment to spool up.",
    "Superchargers deliver full power instantly, with no spool-up lag.",
    "Nitrous boosts power for as long as you hold it, but the engine soon overheats.",
    "Damage depends on how hard you decelerate, not how fast you were going.",
    "Heavy damage makes an engine misfire.",
    "Tarmac roads grip harder than the forest gravel. Snow grips least of all.",
    "Hit a small tree fast enough and it falls over. Big trees take far more speed.",
    "The racing line can show only where to brake, or nothing: see Settings, under Display.",
    "These roads are mapped from real laser scans of Hafren Forest in Wales.",
];

pub fn random_tip(last: &str, pick: &mut dyn FnMut(usize) -> usize) -> &'static str {
    let last = theme::caps(last);
    for _ in 0..16 {
        let t = TIPS[pick(TIPS.len()) % TIPS.len()];
        if theme::caps(t) != last {
            return t;
        }
    }
    TIPS.iter().copied().find(|&t| theme::caps(t) != last).unwrap_or(TIPS[0])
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

    pub fn tick(&mut self, dt: f32, pick: &mut dyn FnMut(usize) -> usize) {
        if !self.step_locked {
            self.tip_timer += dt;
            if self.tip_timer >= TIP_CYCLE_S {
                self.tip_timer -= TIP_CYCLE_S;
                self.step = theme::caps(random_tip(&self.step, pick));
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
    pub blocks: [NodeId; MAX_DOTS],
    pub step: NodeId,
}

pub fn build(tree: &mut Tree, l: &Loading) -> LoadingPage {
    let root = tree.add(None, Kind::Layer);
    tree.full_rect(root);
    let bg = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(bg);
    let center = tree.add(Some(root), Kind::Margin([0.0; 4]));
    tree.full_rect(center);
    let col = tree.add(Some(center), Kind::VBox { sep: BLOCK });
    tree.m(col).v_align = Align::Center;
    let title = tree.title(col, &l.title);
    let row = tree.add(Some(col), Kind::HBox { sep: BLOCK * 0.5 });
    tree.m(row).h_align = Align::Center;
    let blocks = std::array::from_fn(|_| {
        let b = tree.add(Some(row), Kind::ColorRect);
        tree.m(b).min = [BLOCK, BLOCK];
        b
    });
    let step = super::common::centred_label(tree, col, &l.step, Role::Muted, true);
    let mut page = Page::new(root);
    Nav::attach(tree, root, Opts { no_grab: true, ..Default::default() });
    page.back_key = None;
    let p = LoadingPage { page, title, blocks, step };
    sync(tree, &p, l);
    p
}

pub fn sync(tree: &mut Tree, p: &LoadingPage, l: &Loading) {
    tree.set_text(p.title, &l.title);
    for (i, &b) in p.blocks.iter().enumerate() {
        tree.m(b).color = if i < l.dots { theme::GREEN } else { theme::LINE };
    }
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

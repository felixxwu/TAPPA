//! The skill tree: a map, bigger than the screen, of everything skill points buy. A hub with the player's level sits on
//! the left; a trunk runs down from it to one line per upgrade card (level 1, then 2, then 3: each needs the one before)
//! and one per perk. The arrows (or a pad) move the cursor along a line and between lines and the map pans to keep it in
//! view; a pointer drags the map. A box along the bottom tells what the tile under the cursor does and what it takes.

use super::common::{back_button, Page};
use ui::layout::{Kind, NodeId};
use ui::nav::{Nav, Opts};
use ui::layout::Grow;
use ui::theme::{self, BoxStyle, Color};
use ui::{Rect, Tree};

/// Where a tile stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Owned,
    /// The one before it is owned and a skill point is free.
    Ready,
    /// Buyable once a skill point comes in.
    NoPoints,
    /// The level before it is not owned yet.
    Locked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillNode {
    /// What a press sends back (`Effect::RunKey`).
    pub key: String,
    pub title: String,
    pub desc: String,
    pub icon: String,
    pub state: State,
}

/// One line of the tree, bought from left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub icon: String,
    pub nodes: Vec<SkillNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillTree {
    pub level: i64,
    pub points: i64,
    pub branches: Vec<Branch>,
}

/// The tile under the cursor's name and what it says, for the info box.
#[derive(Clone, Debug)]
pub struct TileInfo {
    pub button: NodeId,
    pub title: String,
    pub desc: String,
    pub status: String,
    pub status_color: Color,
}

/// What the menus need to pan the map and fill the info box.
#[derive(Clone, Debug)]
pub struct MapPage {
    /// The panned layer: its offsets are the pan.
    pub canvas: NodeId,
    /// The screen area the map shows in.
    pub view: NodeId,
    /// The whole map's size, from its top-left corner.
    pub size: [f32; 2],
    pub tiles: Vec<TileInfo>,
    pub info_title: NodeId,
    pub info_desc: NodeId,
    pub info_status: NodeId,
}

impl MapPage {
    /// The info for the tile whose button is `b`.
    pub fn tile(&self, b: NodeId) -> Option<&TileInfo> {
        self.tiles.iter().find(|t| t.button == b)
    }

    /// The pan that puts tile button `b` in the middle of the view, kept so the map never slides further off than half a view.
    pub fn pan_to(&self, tree: &Tree, b: NodeId) -> Option<[f32; 2]> {
        let view = tree.n(self.view).rect;
        let tile = tree.n(b).rect;
        if view.w <= 0.0 || tile.w <= 0.0 {
            return None;
        }
        let pan = tree.n(self.canvas).offsets;
        let local = [tile.center()[0] - view.x - pan[0], tile.center()[1] - view.y - pan[1]];
        Some(self.clamp(view, [view.w * 0.5 - local[0], view.h * 0.5 - local[1]]))
    }

    /// Keeps a pan where some of the map shows: a map smaller than the view sits in its middle.
    pub fn clamp(&self, view: Rect, pan: [f32; 2]) -> [f32; 2] {
        let axis = |p: f32, size: f32, room: f32| if size <= room { (room - size) * 0.5 } else { p.clamp(room - size - room * 0.25, room * 0.25) };
        [axis(pan[0], self.size[0], view.w), axis(pan[1], self.size[1], view.h)]
    }

    pub fn pan(&self, tree: &Tree) -> [f32; 2] {
        let o = tree.n(self.canvas).offsets;
        [o[0], o[1]]
    }

    pub fn set_pan(&self, tree: &mut Tree, p: [f32; 2]) {
        let p = [p[0].round(), p[1].round()];
        if self.pan(tree) != p {
            tree.m(self.canvas).offsets = [p[0], p[1], p[0], p[1]];
            tree.dirty_layout = true;
        }
    }

    /// Writes the focused tile's name, blurb and status into the info box.
    pub fn show_info(&self, tree: &mut Tree) {
        let Some(t) = tree.focus.and_then(|f| self.tile(f)).cloned() else { return };
        for (node, text, colour) in [(self.info_title, &t.title, theme::GOLD), (self.info_desc, &t.desc, theme::INK), (self.info_status, &t.status, t.status_color)] {
            let caps = theme::caps(text);
            let n = tree.m(node);
            n.color = colour;
            if let Kind::Label { text, .. } = &mut n.kind {
                if *text != caps {
                    *text = caps;
                    tree.dirty_layout = true;
                }
            }
        }
    }
}

const TILE: f32 = 72.0;
const STEP_X: f32 = 126.0;
const ROW_H: f32 = 108.0;
const HUB: f32 = 144.0;
const LINE_W: f32 = 6.0;
/// The map's left edge to the trunk, the trunk to a line's name, and its name to its first tile.
const TRUNK_X: f32 = HUB + 54.0;
const NAME_X: f32 = TRUNK_X + 36.0;
const FIRST_X: f32 = NAME_X + 270.0;
const MAP_PAD: f32 = 36.0;
const HEADER_H: f32 = 96.0;
const INFO_H: f32 = 132.0;

const LINE_LIT: Color = theme::GOLD;
const LINE_DIM: Color = [0.35, 0.38, 0.32, 1.0];
const TILE_EDGE_OWNED: Color = theme::GOLD;
const TILE_EDGE_READY: Color = theme::GREEN;
const TILE_EDGE_LOCKED: Color = [0.3, 0.32, 0.28, 1.0];
const TILE_FILL: Color = [0.07, 0.09, 0.07, 0.95];
const TILE_FILL_OWNED: Color = [0.32, 0.25, 0.05, 0.95];
const BACKDROP: Color = [0.02, 0.03, 0.02, 0.88];
const BAND: Color = [0.0, 0.0, 0.0, 0.85];
const NAME_FILL: Color = [0.05, 0.06, 0.05, 1.0];
const GRID: Color = [1.0, 1.0, 1.0, 0.04];

fn status(s: State) -> (&'static str, Color) {
    match s {
        State::Owned => ("Owned", theme::GOLD),
        State::Ready => ("Press to buy: 1 skill point", theme::GREEN),
        State::NoPoints => ("Needs 1 skill point: level up to earn one", theme::INK_DIM),
        State::Locked => ("Locked: buy the one before it first", theme::RED),
    }
}

fn at(tree: &mut Tree, parent: NodeId, kind: Kind, r: Rect) -> NodeId {
    let n = tree.add(Some(parent), kind);
    tree.m(n).offsets = [r.x, r.y, r.x + r.w, r.y + r.h];
    n
}

fn rect(tree: &mut Tree, parent: NodeId, r: Rect, c: Color) -> NodeId {
    let n = at(tree, parent, Kind::ColorRect, r);
    tree.m(n).color = c;
    n
}

/// A label pinned at a spot on the map.
fn text(tree: &mut Tree, parent: NodeId, s: &str, x: f32, y: f32, mult: u32, c: Color) -> NodeId {
    let n = at(tree, parent, Kind::Label { text: theme::caps(s), mult, wrap: false, center: false }, Rect::new(x, y, 0.0, 0.0));
    tree.m(n).color = c;
    n
}

/// A square frame: a coloured edge round a dark middle.
fn frame(tree: &mut Tree, parent: NodeId, r: Rect, edge: Color, fill: Color, w: f32) {
    rect(tree, parent, r, edge);
    rect(tree, parent, Rect::new(r.x + w, r.y + w, r.w - 2.0 * w, r.h - 2.0 * w), fill);
}

/// A dark strip pinned by `anchors` and `offsets`, for things drawn over the map; returns the box to put them in.
fn band(tree: &mut Tree, parent: NodeId, anchors: [f32; 4], offsets: [f32; 4]) -> NodeId {
    let b = tree.add(Some(parent), Kind::Control);
    tree.m(b).anchors = anchors;
    tree.m(b).offsets = offsets;
    let fill = tree.add(Some(b), Kind::ColorRect);
    tree.full_rect(fill);
    tree.m(fill).color = BAND;
    b
}

/// The middle height of line `i` on the map.
fn row_y(i: usize) -> f32 {
    MAP_PAD + TILE * 0.5 + i as f32 * ROW_H
}

pub fn build(tree: &mut Tree, m: &SkillTree, title: &str, pan: Option<[f32; 2]>) -> (Page, MapPage) {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = BACKDROP;
    let view = tree.add(Some(root), Kind::Control);
    tree.full_rect(view);
    tree.m(view).offsets = [0.0, HEADER_H, 0.0, -INFO_H];
    let canvas = tree.add(Some(view), Kind::Control);
    let rows = m.branches.len();
    let longest = m.branches.iter().map(|b| b.nodes.len()).max().unwrap_or(1);
    let size = [FIRST_X + (longest.max(1) - 1) as f32 * STEP_X + TILE + MAP_PAD, row_y(rows.max(1) - 1) + TILE * 0.5 + MAP_PAD];
    // A faint grid under it all, so a drag reads as moving a map.
    // It runs a screen past the map's edges so a pan never shows where it stops.
    let (lo, hi) = ([-1280.0, -720.0], [size[0] + 1280.0, size[1] + 720.0]);
    let mut gx = lo[0];
    while gx <= hi[0] {
        rect(tree, canvas, Rect::new(gx, lo[1], 2.0, hi[1] - lo[1]), GRID);
        gx += STEP_X * 0.5;
    }
    let mut gy = lo[1];
    while gy <= hi[1] {
        rect(tree, canvas, Rect::new(lo[0], gy, hi[0] - lo[0], 2.0), GRID);
        gy += ROW_H * 0.5;
    }
    // The trunk from the hub down every line, lit as far as the last line with anything bought.
    let mid = |i: usize| row_y(i);
    let hub_y = ((mid(0) + mid(rows.max(1) - 1)) * 0.5 - HUB * 0.5).round();
    let lit_to = m.branches.iter().rposition(|b| b.nodes.first().is_some_and(|n| n.state == State::Owned));
    let (top, bottom) = (mid(0).min(hub_y + HUB * 0.5), mid(rows.max(1) - 1).max(hub_y + HUB * 0.5));
    rect(tree, canvas, Rect::new(TRUNK_X - LINE_W * 0.5, top - LINE_W * 0.5, LINE_W, bottom - top + LINE_W), LINE_DIM);
    rect(tree, canvas, Rect::new(MAP_PAD + HUB, hub_y + HUB * 0.5 - LINE_W * 0.5, TRUNK_X - MAP_PAD - HUB, LINE_W), LINE_LIT);
    if let Some(l) = lit_to {
        let (a, b) = (mid(0).min(hub_y + HUB * 0.5), mid(l).max(hub_y + HUB * 0.5));
        rect(tree, canvas, Rect::new(TRUNK_X - LINE_W * 0.5, a - LINE_W * 0.5, LINE_W, b - a + LINE_W), LINE_LIT);
    }
    // The hub: the player's level.
    frame(tree, canvas, Rect::new(MAP_PAD, hub_y, HUB, HUB), theme::GOLD, TILE_FILL_OWNED, 6.0);
    for (s, y, mult, c) in [("Level".to_string(), 22.0, theme::BODY, theme::INK), (m.level.to_string(), 54.0, 3, theme::GOLD)] {
        let l = at(tree, canvas, Kind::Label { text: theme::caps(&s), mult, wrap: false, center: true }, Rect::new(MAP_PAD, hub_y + y, HUB, 0.0));
        tree.m(l).color = c;
    }
    let mut page = Page::new(root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    let mut tiles = vec![];
    let focus_box = BoxStyle { bg: [1.0, 1.0, 1.0, 0.16], underline: Some((6.0, theme::INK)), margin: [0.0; 4], shadow: false };
    for (i, b) in m.branches.iter().enumerate() {
        let y = mid(i);
        let first_lit = b.nodes.first().is_some_and(|n| n.state == State::Owned);
        rect(tree, canvas, Rect::new(TRUNK_X, y - LINE_W * 0.5, FIRST_X - TRUNK_X, LINE_W), if first_lit { LINE_LIT } else { LINE_DIM });
        let label_bg = Rect::new(NAME_X, y - 21.0, FIRST_X - NAME_X - 24.0, 42.0);
        rect(tree, canvas, label_bg, NAME_FILL);
        text(tree, canvas, &b.name, NAME_X + 12.0, y - 9.0, theme::BODY, if first_lit { theme::GOLD } else { theme::INK });
        let mut row = vec![];
        for (j, n) in b.nodes.iter().enumerate() {
            let x = FIRST_X + j as f32 * STEP_X;
            if j > 0 {
                let lit = n.state == State::Owned;
                rect(tree, canvas, Rect::new(x - STEP_X + TILE, y - LINE_W * 0.5, STEP_X - TILE, LINE_W), if lit { LINE_LIT } else { LINE_DIM });
            }
            let r = Rect::new(x, y - TILE * 0.5, TILE, TILE);
            let (edge, fill) = match n.state {
                State::Owned => (TILE_EDGE_OWNED, TILE_FILL_OWNED),
                State::Ready => (TILE_EDGE_READY, TILE_FILL),
                State::NoPoints => (theme::INK_DIM, TILE_FILL),
                State::Locked => (TILE_EDGE_LOCKED, TILE_FILL),
            };
            frame(tree, canvas, r, edge, fill, 4.0);
            let icon = at(tree, canvas, Kind::Icon { name: if n.icon.is_empty() { "generic".into() } else { n.icon.clone() } }, Rect::new(x + 12.0, r.y + 10.0, TILE - 24.0, TILE - 26.0));
            tree.m(icon).alpha = if n.state == State::Locked { 0.35 } else { 1.0 };
            if b.nodes.len() > 1 {
                let num = format!("{}", j + 1);
                let c = if n.state == State::Owned { theme::GOLD } else { theme::INK_DIM };
                text(tree, canvas, &num, x + TILE - 18.0, r.y + TILE - 24.0, theme::BODY, c);
            }
            let button = at(tree, canvas, Kind::Button { text: String::new(), disabled: false, mult: theme::BODY }, Rect::new(x - 6.0, r.y - 6.0, TILE + 12.0, TILE + 12.0));
            tree.m(button).style = Some(BoxStyle::EMPTY);
            tree.m(button).focus_style = Some(focus_box);
            page.key(button, &n.key);
            let (s, c) = status(n.state);
            tiles.push(TileInfo { button, title: n.title.clone(), desc: n.desc.clone(), status: s.into(), status_color: c });
            row.push(button);
        }
        order.push(row);
    }
    // The bands drawn over the map: the title and points along the top, the info box and Back along the bottom.
    let head = band(tree, root, [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, HEADER_H]);
    text(tree, head, title, 36.0, 18.0, theme::TITLE, theme::INK);
    let pts = crate::world_systems::run::game::points_text(m.points);
    let pts_text = format!("{pts} to spend");
    let p = tree.add(Some(head), Kind::Label { text: theme::caps(&pts_text), mult: theme::TITLE, wrap: false, center: false });
    tree.m(p).anchors = [1.0, 0.0, 1.0, 0.0];
    tree.m(p).offsets = [-36.0, 18.0, -36.0, 18.0];
    tree.m(p).grow[0] = Grow::Begin;
    tree.m(p).color = if m.points > 0 { theme::GOLD } else { theme::INK_DIM };
    let foot = band(tree, root, [0.0, 1.0, 1.0, 1.0], [0.0, -INFO_H, 0.0, 0.0]);
    let info_title = text(tree, foot, "", 36.0, 16.0, theme::BODY, theme::GOLD);
    let info_desc = text(tree, foot, "", 36.0, 48.0, theme::BODY, theme::INK);
    let info_status = text(tree, foot, "", 36.0, 80.0, theme::BODY, theme::INK_DIM);
    let back = back_button(tree, foot, "< Back");
    tree.m(back).anchors = [1.0, 0.5, 1.0, 0.5];
    tree.m(back).offsets = [-36.0, 0.0, -36.0, 0.0];
    tree.m(back).grow = [Grow::Begin, Grow::Both];
    page.key(back, "back");
    page.back_key = Some("back".into());
    let first = tiles.iter().find(|t| m.branches.iter().flat_map(|b| &b.nodes).any(|n| n.state == State::Ready && page.node(&n.key) == Some(t.button))).or(tiles.first()).map(|t| t.button);
    order.push(vec![back]);
    Nav::attach(tree, root, Opts { first: first.or(Some(back)), has_back: true, no_grab: false, order });
    let p = pan.unwrap_or([0.0, 0.0]);
    tree.m(canvas).offsets = [p[0], p[1], p[0], p[1]];
    let map = MapPage { canvas, view, size, tiles, info_title, info_desc, info_status };
    (page, map)
}

/// A small tree with every state, for the navigation check.
pub fn default_build(tree: &mut Tree) -> NodeId {
    let node = |k: &str, s: State| SkillNode { key: k.into(), title: k.into(), desc: String::new(), icon: "turbo".into(), state: s };
    let m = SkillTree {
        level: 3,
        points: 1,
        branches: vec![
            Branch { name: "Turbo".into(), icon: "turbo".into(), nodes: vec![node("level:turbo:1", State::Owned), node("level:turbo:2", State::Ready), node("level:turbo:3", State::Locked)] },
            Branch { name: "Coin magnet".into(), icon: "parts".into(), nodes: vec![node("perk:magnet", State::Ready)] },
        ],
    };
    build(tree, &m, "Skill tree", None).0.root
}

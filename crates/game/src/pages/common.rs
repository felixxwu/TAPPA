//! Shared page shapes: the house page frame, the card page and the list page, and how a nav outcome becomes an intent.

use ui::layout::{Align, Focus, Kind, NodeId};
use ui::nav::{Nav, Opts, Outcome};
use ui::theme::{self, BoxStyle, Role};
use ui::Tree;

pub struct Page {
    pub root: NodeId,
    pub keys: Vec<(NodeId, String)>,
    pub back_key: Option<String>,
    pub carousel: Option<NodeId>,
    pub rows: Vec<NodeId>,
    pub steps: Vec<(NodeId, [NodeId; 2])>,
    pub area: Option<NodeId>,
    pub bar_gap: Option<NodeId>,
    pub stacked_footer: bool,
    pub reels: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    None,
    Back,
    Press(String),
    Set(String, f32),
}

impl Page {
    pub fn new(root: NodeId) -> Page {
        Page { root, keys: vec![], back_key: None, carousel: None, rows: vec![], steps: vec![], area: None, bar_gap: None, stacked_footer: false, reels: vec![] }
    }

    pub fn key(&mut self, id: NodeId, key: &str) {
        self.keys.push((id, key.to_string()));
    }

    pub fn node(&self, key: &str) -> Option<NodeId> {
        self.keys.iter().find(|(_, k)| k == key).map(|(n, _)| *n)
    }

    pub fn intent(&self, o: Outcome) -> Intent {
        let key_of = |n: NodeId| self.keys.iter().find(|(i, _)| *i == n).map(|(_, k)| k.clone());
        match o {
            Outcome::Activated(n) => key_of(n).map_or(Intent::None, Intent::Press),
            Outcome::Adjusted(n, v) => key_of(n).map_or(Intent::None, |k| Intent::Set(k, v)),
            Outcome::Back => self.back_key.clone().map_or(Intent::Back, Intent::Press),
            _ => Intent::None,
        }
    }

    pub fn card_at(&self, tree: &Tree, p: [f32; 2]) -> Option<usize> {
        let row = self.carousel?;
        tree.n(row).children.iter().position(|&c| tree.n(c).rect.contains(p))
    }

    pub fn select_card(&self, tree: &mut Tree, i: usize) {
        let Some(row) = self.carousel else { return };
        let Some(&card) = tree.n(row).children.get(i) else { return };
        if let Some(b) = tree.descendants(card).into_iter().find(|&d| matches!(tree.n(d).kind, Kind::Button { .. })) {
            tree.focus = Some(b);
            tree.editing = false;
        }
    }

    pub fn row_x(&self, tree: &Tree) -> f32 {
        self.carousel.map_or(0.0, |r| tree.n(r).offsets[0])
    }

    pub fn set_row_x(&self, tree: &mut Tree, x: f32) {
        let Some(row) = self.carousel else { return };
        tree.m(row).offsets[0] = x;
        tree.m(row).offsets[2] = x;
        for (j, card) in tree.n(row).children.clone().into_iter().enumerate() {
            let near = (1.0 - (x - carousel_x(tree, row, j)).abs() / CAROUSEL.step).clamp(0.0, 1.0);
            for held in tree.n(card).children.clone() {
                if matches!(tree.n(held).kind, Kind::Reel { .. }) {
                    continue;
                }
                tree.m(held).alpha = card_alpha(false) + (card_alpha(true) - card_alpha(false)) * near;
            }
        }
        tree.dirty_layout = true;
    }

    pub fn glide_from(&self, tree: &Tree) -> Option<Glide> {
        let to = carousel_x(tree, self.carousel?, self.selected_card(tree)?);
        let from = self.row_x(tree);
        ((to - from).abs() > 0.01).then_some(Glide { from, to, t: 0.0 })
    }

    pub fn end_drag(&self, tree: &mut Tree, selected: Option<usize>, row_x: f32) {
        let Some(row) = self.carousel else { return };
        let n = tree.n(row).children.len();
        let mut to = selected.unwrap_or_else(|| self.nearest_card(tree, row_x));
        let forward = row_x < carousel_x(tree, row, to);
        while let Some(next) = if forward { Some(to + 1).filter(|&i| i < n) } else { to.checked_sub(1) } {
            let here = carousel_x(tree, row, to);
            if (row_x - here) / (carousel_x(tree, row, next) - here) <= CAROUSEL.drag_step {
                break;
            }
            to = next;
        }
        self.select_card(tree, to);
    }

    fn nearest_card(&self, tree: &Tree, x: f32) -> usize {
        let Some(row) = self.carousel else { return 0 };
        (0..tree.n(row).children.len()).min_by(|&a, &b| (carousel_x(tree, row, a) - x).abs().total_cmp(&(carousel_x(tree, row, b) - x).abs())).unwrap_or(0)
    }

    pub fn selected_card(&self, tree: &Tree) -> Option<usize> {
        let (row, f) = (self.carousel?, tree.focus?);
        tree.n(row).children.iter().position(|&c| tree.is_ancestor_of(c, f))
    }

    pub fn sync_carousel(&self, tree: &mut Tree) {
        let (Some(row), Some(i)) = (self.carousel, self.selected_card(tree)) else { return };
        let x = carousel_x(tree, row, i);
        if x != self.row_x(tree) {
            self.set_row_x(tree, x);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub from: f32,
    pub to: f32,
    pub t: f32,
}

impl Glide {
    pub fn step(&mut self, dt: f32) -> (f32, bool) {
        self.t = (self.t + dt / CAROUSEL.glide_s).min(1.0);
        let k = 1.0 - (1.0 - self.t).powi(3);
        (self.from + (self.to - self.from) * k, self.t >= 1.0)
    }
}

pub const CARD_H: f32 = 292.0;

pub struct Carousel {
    pub card_w: f32,
    stats_card_w: f32,
    pub step: f32,
    drag_step: f32,
    unselected_alpha: f32,
    glide_s: f32,
}

pub static CAROUSEL: std::sync::LazyLock<Carousel> = std::sync::LazyLock::new(|| {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(k) as f32;
    let card_w = f("card_carousel_card_width").round();
    Carousel { card_w, stats_card_w: f("card_carousel_stats_card_width").round(), step: card_w + f("card_carousel_gap").round(), drag_step: f("card_carousel_drag_step_fraction"), unselected_alpha: f("card_carousel_unselected_alpha"), glide_s: f("card_carousel_snap_duration_s") }
});

fn card_alpha(selected: bool) -> f32 {
    if selected {
        1.0
    } else {
        CAROUSEL.unselected_alpha
    }
}

pub const CARD_ICONS: [&str; 34] = [
    "aero", "brakes", "car", "dice", "drive_awd", "drive_fwd", "drive_rwd", "engine_swap", "garage", "gearbox", "generic", "lightweight", "lock", "multiplayer", "nitrous", "quit", "race", "repair", "reset_road", "resume_run", "roam", "settings", "shield", "stats", "streamline", "supercharger", "tire", "trophy", "turbo", "weather_dry", "weather_fog", "weather_night", "weather_snow", "weather_storm",
];

pub fn weather_icon(id: &str) -> String {
    format!("weather_{id}")
}

const CARD_VIEW_PAD: f32 = 4.0;
const UNDER_CARDS_W: f32 = 360.0;
const UNDER_CARDS_GAP: f32 = 10.0;
const UNDER_CARDS_END_PAD: f32 = 3.0;
const UNDER_CARDS_TWO_LINES_BELOW: f32 = 146.0;
const UNDER_CARDS_SIDE_PAD: f32 = 14.0;
const UNDER_CARDS_ICON: f32 = 40.0;
const ART_H: f32 = 124.0;
const CAR_ART_H: f32 = 130.0;
const CARD_ICON_INSET: f32 = 0.22;
const STATS_CAR_PX: f32 = 144.0;
const STATS_ART: [f32; 2] = [STATS_CAR_PX / 1.2, 104.0];
const CARD_COL_SEP: f32 = 6.0;
const CARD_PAD: i32 = 10;

fn carousel_x(tree: &Tree, row: NodeId, i: usize) -> f32 {
    match tree.n(row).children.get(i).map(|&c| tree.n(c).rect) {
        Some(c) if c.w > 0.0 => tree.n(row).rect.x - c.center()[0],
        _ => -CAROUSEL.card_w / 2.0 - i as f32 * CAROUSEL.step,
    }
}

pub const TOP_BAR_H: f32 = 80.0;
pub const BOTTOM_BAR_H: f32 = 86.0;
pub const STRIP_H: f32 = 36.0;
const TICKETS_PAD: [f32; 4] = [14.0, 2.0, 14.0, 2.0];
const GEAR_W: f32 = 56.0;
const BAR_ICON: f32 = 40.0;
const BAR_BUTTON_MIN_W: f32 = 150.0;
const BAR_BUTTON_H: f32 = 48.0;
const BAR_BUTTON_SIDE_PAD: f32 = 28.0;
const CONTENT_GAP: f32 = 20.0;
const SHORT_STRIP_GAP: f32 = 8.0;
pub const PANEL_GAP: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub stages: usize,
    pub done: usize,
    pub current: Option<usize>,
}

pub struct Frame {
    pub root: NodeId,
    col: NodeId,
    top: Option<TopBar>,
}

#[derive(Clone, Copy)]
struct TopBar {
    row: NodeId,
    line: NodeId,
}

fn top_bar(tree: &mut Tree, bar: NodeId) -> TopBar {
    let sides = tree.add(Some(bar), Kind::Sides { top: 8.0, bottom: 8.0 });
    tree.full_rect(sides);
    let row = tree.add(Some(sides), Kind::HBox { sep: PANEL_GAP });
    let line = tree.add(Some(row), Kind::Flow { sep: 28.0, dots: false, clear_corner: true });
    tree.m(line).h_expand = true;
    TopBar { row, line }
}

pub fn wrapped(tree: &mut Tree, label: NodeId) {
    if let Kind::Label { wrap, .. } = &mut tree.m(label).kind {
        *wrap = true;
    }
}

fn bar(tree: &mut Tree, col: NodeId, h: f32) -> NodeId {
    let bar = tree.add(Some(col), Kind::Panel);
    tree.m(bar).style = Some(BoxStyle { bg: theme::BLACK, ..BoxStyle::EMPTY });
    tree.m(bar).min[1] = h;
    tree.m(bar).bleed = true;
    bar
}

fn rule(tree: &mut Tree, col: NodeId) {
    let line = tree.add(Some(col), Kind::ColorRect);
    tree.m(line).color = theme::LINE;
    tree.m(line).min[1] = theme::LINE_W;
    tree.m(line).bleed = true;
}

pub fn dim(tree: &mut Tree, root: NodeId, color: theme::Color) {
    let d = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(d);
    tree.m(d).color = color;
}

pub fn frame(tree: &mut Tree, title: &str, notes: &[(String, Role)], strip: Option<Strip>, dimmed: bool) -> Frame {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if dimmed {
        dim(tree, root, theme::PANEL_DIM);
    }
    let col = tree.add(Some(root), Kind::VBox { sep: 0.0 });
    tree.full_rect(col);
    let mut top = None;
    if !title.is_empty() {
        let holder = bar(tree, col, TOP_BAR_H);
        let made = top_bar(tree, holder);
        let line = made.line;
        top = Some(made);
        let t = tree.title(line, title);
        if let Kind::Label { center, wrap, .. } = &mut tree.m(t).kind {
            (*center, *wrap) = (false, true);
        }
        for (text, role) in notes {
            let l = tree.label(line, text, if *role == Role::Ink { Role::Muted } else { *role });
            wrapped(tree, l);
        }
        rule(tree, col);
    }
    if let Some(s) = strip {
        let top = if tree.short { SHORT_STRIP_GAP } else { CONTENT_GAP };
        let sides = tree.add(Some(col), Kind::Sides { top, bottom: 0.0 });
        let n = tree.add(Some(sides), Kind::Strip { stages: s.stages, done: s.done, current: s.current });
        tree.m(n).min[1] = STRIP_H;
    }
    Frame { root, col, top }
}

impl Frame {
    pub fn gear(&self, tree: &mut Tree, page: &mut Page) -> NodeId {
        let top = self.top.unwrap_or_else(|| {
            let open = tree.add(Some(self.col), Kind::Control);
            tree.m(open).min[1] = TOP_BAR_H;
            top_bar(tree, open)
        });
        let drop = (TOP_BAR_H - BAR_BUTTON_H) * 0.5 - 8.0;
        let held = tree.add(Some(top.row), Kind::Margin([0.0, drop, 0.0, 0.0]));
        tree.m(held).v_align = Align::Begin;
        tree.m(top.row).children.rotate_right(1);
        let b = bar_button(tree, page, held, &Entry::new("settings", ""));
        tree.m(b).min[0] = GEAR_W;
        for style in [true, false] {
            let n = tree.m(b);
            let face = if style { &mut n.style } else { &mut n.focus_style };
            if let Some(s) = face {
                s.margin = [(GEAR_W - BAR_ICON) * 0.5, (BAR_BUTTON_H - BAR_ICON) * 0.5, (GEAR_W - BAR_ICON) * 0.5, (BAR_BUTTON_H - BAR_ICON) * 0.5];
            }
        }
        bar_icon(tree, b, "settings");
        b
    }

    fn tickets(&self, tree: &mut Tree, text: &str) {
        let Some(top) = self.top else { return };
        let plate = tree.add(Some(top.line), Kind::Panel);
        tree.m(plate).style = Some(BoxStyle { bg: theme::GOLD, margin: TICKETS_PAD, ..BoxStyle::EMPTY });
        let l = tree.title(plate, text);
        tree.m(l).color = theme::BLACK;
        let line = &mut tree.m(top.line).children;
        line.pop();
        line.insert(1, plate);
    }

    pub fn next_weather(&self, tree: &mut Tree, id: &str) {
        let Some(top) = self.top.filter(|_| !id.is_empty()) else { return };
        let pair = tree.add(Some(top.line), Kind::HBox { sep: 10.0 });
        bar_icon(tree, pair, &weather_icon(id));
        let l = tree.label(pair, &format!("Next stage: {id}"), Role::Ink);
        tree.m(l).v_align = Align::Center;
    }

    pub fn content(&self, tree: &mut Tree) -> NodeId {
        let sides = tree.add(Some(self.col), Kind::Sides { top: CONTENT_GAP, bottom: CONTENT_GAP });
        tree.m(sides).v_expand = true;
        tree.add(Some(sides), Kind::VBox { sep: PANEL_GAP })
    }

    fn wide_content(&self, tree: &mut Tree) -> NodeId {
        let c = tree.add(Some(self.col), Kind::Center);
        tree.m(c).v_expand = true;
        c
    }

    pub fn actions(&self, tree: &mut Tree, page: &mut Page, left: &[Entry], right: &[Entry], solid: bool) -> Vec<NodeId> {
        self.actions_round(tree, page, left, &[], right, solid)
    }

    fn actions_round(&self, tree: &mut Tree, page: &mut Page, left: &[Entry], middle: &[Entry], right: &[Entry], solid: bool) -> Vec<NodeId> {
        if left.is_empty() && middle.is_empty() && right.is_empty() {
            return vec![];
        }
        let holder = self.footer(tree, BOTTOM_BAR_H, solid);
        let pad = (BOTTOM_BAR_H - BAR_BUTTON_H) * 0.5;
        let sides = tree.add(Some(holder), Kind::Sides { top: pad, bottom: pad });
        tree.full_rect(sides);
        let row = tree.add(Some(sides), Kind::HBox { sep: theme::GAP as f32 });
        let shared = tree.narrow && left.len() + right.len() > 1;
        let mut out: Vec<NodeId> = left.iter().map(|e| bar_button(tree, page, row, e)).collect();
        if !middle.is_empty() {
            out.extend(middle.iter().map(|e| under_cards_button(tree, page, row, e)));
            for &b in &out[left.len()..] {
                tree.m(b).max_w = f32::INFINITY;
            }
            out.extend(right.iter().map(|e| bar_button(tree, page, row, e)));
            return out;
        }
        let spacer = tree.add(Some(row), Kind::Control);
        tree.m(spacer).h_expand = !shared;
        page.bar_gap = Some(spacer);
        out.extend(right.iter().map(|e| bar_button(tree, page, row, e)));
        if shared {
            tree.m(spacer).visible = false;
            for &b in &out {
                let n = tree.m(b);
                (n.min[0], n.h_expand, n.wrap_text) = (0.0, true, true);
            }
        }
        out
    }

    fn footer(&self, tree: &mut Tree, h: f32, solid: bool) -> NodeId {
        if solid {
            rule(tree, self.col);
            bar(tree, self.col, h)
        } else {
            let open = tree.add(Some(self.col), Kind::Control);
            tree.m(open).min[1] = h;
            open
        }
    }

    fn stacked_actions(&self, tree: &mut Tree, page: &mut Page, entries: &[Entry]) -> Vec<NodeId> {
        let pad = (BOTTOM_BAR_H - BAR_BUTTON_H) * 0.5;
        let gap = theme::GAP_TIGHT as f32;
        let h = 2.0 * pad + entries.len() as f32 * (BAR_BUTTON_H + gap) - gap;
        let holder = self.footer(tree, h, true);
        let sides = tree.add(Some(holder), Kind::Sides { top: pad, bottom: pad });
        tree.full_rect(sides);
        let col = tree.add(Some(sides), Kind::VBox { sep: gap });
        entries.iter().map(|e| bar_button(tree, page, col, e)).collect()
    }
}

fn bar_icon(tree: &mut Tree, parent: NodeId, name: &str) {
    let icon = tree.add(Some(parent), Kind::Icon { name: name.into() });
    tree.m(icon).min = [BAR_ICON; 2];
    tree.m(icon).v_align = Align::Center;
}

pub(super) fn bar_button(tree: &mut Tree, page: &mut Page, row: NodeId, e: &Entry) -> NodeId {
    let title = if e.title == "Back" { "< Back" } else { &e.title };
    let b = back_button(tree, row, title);
    tree.m(b).min = [BAR_BUTTON_MIN_W, BAR_BUTTON_H];
    let sized = |s: BoxStyle| BoxStyle { margin: [BAR_BUTTON_SIDE_PAD, 6.0, BAR_BUTTON_SIDE_PAD, 6.0], ..s };
    let face = |focused| theme::default_button_box(focused, e.greyed);
    tree.m(b).style = Some(sized(face(false)));
    tree.m(b).focus_style = Some(sized(face(true)));
    if let Kind::Button { disabled, .. } = &mut tree.m(b).kind {
        *disabled = e.greyed;
    }
    page.key(b, &e.key);
    b
}

pub fn back_button(tree: &mut Tree, parent: NodeId, label: &str) -> NodeId {
    let b = tree.row_button(parent, &theme::caps(label));
    tree.m(b).min[1] = theme::MENU_ROW_H as f32;
    b
}

pub fn is_way_back(key: &str, back_key: Option<&str>) -> bool {
    key == "back" || Some(key) == back_key
}

pub fn tagged_panel(tree: &mut Tree, parent: NodeId, heading: &str) -> NodeId {
    let panel = tree.add(Some(parent), Kind::Panel);
    tree.m(panel).style = Some(theme::panel_box(1.0, 0));
    let col = tree.add(Some(panel), Kind::VBox { sep: 0.0 });
    let t = tree.add(Some(col), Kind::Tag { text: theme::caps(heading) });
    tree.m(t).h_align = Align::Begin;
    let pad = tree.add(Some(col), Kind::Margin([24.0, 20.0, 24.0, 20.0]));
    tree.m(pad).v_expand = true;
    tree.add(Some(pad), Kind::VBox { sep: PANEL_GAP })
}

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub note: String,
    pub perf: String,
    pub desc: String,
    pub extra: String,
    pub dim_extra: bool,
    pub greyed: bool,
    pub icon: String,
    pub car: String,
    pub pay: String,
    pub icon_role: Option<Role>,
    pub row: Row,
    pub section: String,
    pub role: Option<Role>,
    pub opens: bool,
    pub main: bool,
    pub danger: bool,
    pub stats: Vec<CardStat>,
}

#[derive(Clone, Debug, Default)]
pub struct CardStat {
    pub name: String,
    pub value: String,
    pub best: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Row {
    #[default]
    Press,
    Step,
    Info,
}

impl Entry {
    pub fn new(key: &str, title: &str) -> Entry {
        Entry { key: key.into(), title: title.into(), ..Default::default() }
    }
    pub fn sub(mut self, s: &str) -> Entry {
        self.subtitle = s.into();
        self
    }
    pub fn desc(mut self, s: &str) -> Entry {
        self.desc = s.into();
        self
    }
    pub fn perf(mut self, s: &str) -> Entry {
        self.perf = s.into();
        self
    }
    pub fn icon(mut self, s: &str) -> Entry {
        self.icon = s.into();
        self
    }
    pub fn car(mut self, id: &str) -> Entry {
        self.car = id.into();
        self
    }
    pub fn greyed(mut self) -> Entry {
        self.greyed = true;
        self
    }
    pub fn extra(mut self, s: &str, dim: bool) -> Entry {
        self.extra = s.into();
        self.dim_extra = dim;
        self
    }
}

impl Entry {
    pub fn value(mut self, s: &str, role: Role) -> Entry {
        self.extra = s.into();
        self.role = Some(role);
        self
    }
    pub fn kind(mut self, row: Row) -> Entry {
        self.row = row;
        self
    }
    pub fn opens(mut self) -> Entry {
        self.opens = true;
        self
    }
    pub fn danger(mut self) -> Entry {
        self.danger = true;
        self
    }
    pub fn main(mut self) -> Entry {
        self.main = true;
        self
    }
    pub fn section(mut self, s: &str) -> Entry {
        self.section = s.into();
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct CardSpec {
    pub title: String,
    pub tickets: Option<String>,
    pub header: Vec<String>,
    pub header_roles: Vec<Role>,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub back: Option<String>,
    pub back_key: Option<String>,
    pub actions: Vec<Entry>,
    pub left_actions: Vec<Entry>,
    pub under_cards: Vec<Entry>,
    pub strip: Option<Strip>,
    pub cards_centred: bool,
    pub reels: Vec<Vec<Entry>>,
    pub gear: bool,
    pub next_weather: String,
}

fn card_face(tree: &mut Tree, parent: NodeId, e: &Entry, art_h: f32, centred: bool) -> (NodeId, NodeId) {
    let col = tree.add(Some(parent), Kind::VBox { sep: CARD_COL_SEP });
    if centred {
        tree.m(col).v_align = Align::Center;
    }
    let art = tree.add(Some(col), Kind::Control);
    let inset = art_h * CARD_ICON_INSET * 0.8;
    let top = if centred { 0.0 } else { inset };
    tree.m(art).min = [0.0, art_h - inset + top];
    let kind = if e.car.is_empty() { Kind::Icon { name: if e.icon.is_empty() { "generic".into() } else { e.icon.clone() } } } else { Kind::CarPreview { id: e.car.clone(), px: ui::PREVIEW_PX } };
    let icon = tree.add(Some(art), kind);
    if let Some(r) = e.icon_role {
        tree.m(icon).color = theme::role_color(r);
    }
    tree.m(icon).anchors = [CARD_ICON_INSET, 0.0, 1.0 - CARD_ICON_INSET, 1.0];
    tree.m(icon).offsets = [0.0, top, 0.0, -inset];
    let b = tree.add(Some(col), Kind::Button { text: theme::caps(&e.title), disabled: false, mult: theme::TITLE });
    tree.m(b).wrap_text = true;
    tree.m(b).style = Some(BoxStyle::EMPTY);
    tree.m(b).focus_style = Some(BoxStyle::EMPTY);
    if e.greyed {
        tree.m(b).color = theme::MUTED;
    }
    for (t, role, wraps) in [(&e.desc, Role::Dim, true), (&e.subtitle, Role::Dim, true), (&e.pay, Role::Money, true), (&e.perf, Role::Accent, false), (&e.extra, e.role.unwrap_or(if e.dim_extra { Role::Dim } else { Role::Money }), false), (&e.note, Role::Dim, true)] {
        if !t.is_empty() {
            let l = tree.label(col, t, role);
            if let Kind::Label { center, wrap, .. } = &mut tree.m(l).kind {
                (*center, *wrap) = (true, wraps);
            }
        }
    }
    (col, b)
}

fn stats_face(tree: &mut Tree, parent: NodeId, e: &Entry) -> (NodeId, NodeId) {
    let col = tree.add(Some(parent), Kind::VBox { sep: 0.0 });
    let head = tree.add(Some(col), Kind::HBox { sep: PANEL_GAP });
    let art = tree.add(Some(head), Kind::CarPreview { id: e.car.clone(), px: STATS_CAR_PX });
    tree.m(art).min = STATS_ART;
    let lines = tree.add(Some(head), Kind::VBox { sep: 0.0 });
    tree.m(lines).h_expand = true;
    let b = tree.add(Some(lines), Kind::Button { text: theme::caps(&e.title), disabled: false, mult: theme::TITLE });
    tree.m(b).h_align = Align::Begin;
    tree.m(b).style = Some(BoxStyle::EMPTY);
    tree.m(b).focus_style = Some(BoxStyle::EMPTY);
    for (t, role) in [(&e.perf, Role::Accent), (&e.desc, Role::Dim), (&e.subtitle, Role::Dim)] {
        if !t.is_empty() {
            let l = tree.label(lines, t, role);
            if let Kind::Label { center, wrap, .. } = &mut tree.m(l).kind {
                (*center, *wrap) = (false, true);
            }
        }
    }
    for s in &e.stats {
        let line = tree.add(Some(col), Kind::HBox { sep: PANEL_GAP });
        let name = tree.add(Some(line), Kind::Flow { sep: 0.0, dots: true, clear_corner: false });
        tree.m(name).h_expand = true;
        let l = tree.label(name, &s.name, Role::Dim);
        wrapped(tree, l);
        tree.label(line, &s.value, if s.best { Role::Green } else { Role::Ink });
    }
    (col, b)
}

fn under_cards_button(tree: &mut Tree, page: &mut Page, parent: NodeId, e: &Entry) -> NodeId {
    let b = bar_button(tree, page, parent, &Entry { title: String::new(), ..e.clone() });
    tree.m(b).min[0] = 0.0;
    tree.m(b).max_w = UNDER_CARDS_W;
    tree.m(b).h_expand = true;
    let n = tree.m(b);
    for style in [&mut n.style, &mut n.focus_style].into_iter().flatten() {
        style.margin = [UNDER_CARDS_SIDE_PAD, UNDER_CARDS_END_PAD, UNDER_CARDS_SIDE_PAD, UNDER_CARDS_END_PAD];
    }
    let line = tree.add(Some(b), Kind::HBox { sep: PANEL_GAP });
    let role = |r| if e.greyed { Role::Muted } else { r };
    let icon = tree.add(Some(line), Kind::Icon { name: e.icon.clone() });
    tree.m(icon).min = [UNDER_CARDS_ICON; 2];
    tree.m(icon).v_align = Align::Center;
    tree.m(icon).color = theme::role_color(role(Role::Ink));
    let words = tree.add(Some(line), Kind::Split { sep: UNDER_CARDS_GAP, stack_below: UNDER_CARDS_TWO_LINES_BELOW });
    tree.m(words).h_expand = true;
    tree.m(words).v_align = Align::Center;
    for (text, r) in [(&e.title, Role::Ink), (&e.extra, e.role.unwrap_or(Role::Gold))] {
        if !text.is_empty() {
            let l = tree.label(words, text, role(r));
            tree.m(l).v_align = Align::Center;
            tree.m(l).h_expand = text == &e.title;
        }
    }
    b
}

pub fn card_page(tree: &mut Tree, spec: &CardSpec) -> Page {
    let notes: Vec<(String, Role)> = spec.header.iter().enumerate().map(|(i, h)| (h.clone(), spec.header_roles.get(i).copied().unwrap_or(Role::Ink))).collect();
    let f = frame(tree, &spec.title, &notes, spec.strip, true);
    let mut page = Page::new(f.root);
    if let Some(text) = &spec.tickets {
        f.tickets(tree, text);
    }
    let gear = spec.gear.then(|| f.gear(tree, &mut page));
    f.next_weather(tree, &spec.next_weather);
    let body = f.wide_content(tree);
    let art_h = if spec.entries.iter().any(|e| !e.car.is_empty()) { CAR_ART_H } else { ART_H };
    let card_h = CARD_H + art_h - ART_H;
    let stack = tree.add(Some(body), Kind::VBox { sep: UNDER_CARDS_GAP });
    tree.m(stack).h_expand = true;
    let view = tree.add(Some(stack), Kind::Control);
    tree.m(view).min = [0.0, card_h + 2.0 * CARD_VIEW_PAD];
    let row = tree.add(Some(view), Kind::HBox { sep: CAROUSEL.step - CAROUSEL.card_w });
    tree.m(row).anchors = [0.5, 0.0, 0.5, 0.0];
    tree.m(row).offsets[3] = -CARD_VIEW_PAD;
    let mut buttons = vec![];
    for (i, e) in spec.entries.iter().enumerate() {
        let reel = spec.reels.get(i);
        let card = tree.add(Some(row), Kind::Panel);
        tree.m(card).min = [if e.stats.is_empty() { CAROUSEL.card_w } else { CAROUSEL.stats_card_w }, card_h];
        tree.m(card).style = Some(theme::mark_panel_focused(false, CARD_PAD));
        tree.m(card).focus_style = reel.is_none().then(|| theme::mark_panel_focused(true, CARD_PAD));
        let parent = match reel {
            Some(_) => {
                let window = tree.add(Some(card), Kind::Reel { left: 0.0, over: 0.0, bleed: CARD_PAD as f32 - theme::LINE_W, fade: 0.0 });
                page.reels.push(window);
                window
            }
            None => card,
        };
        let (col, b) = if e.stats.is_empty() { card_face(tree, parent, e, art_h, spec.cards_centred) } else { stats_face(tree, parent, e) };
        if reel.is_none() {
            tree.m(col).alpha = card_alpha(i == spec.selected);
        }
        for filler in reel.into_iter().flatten() {
            let (_, b) = card_face(tree, parent, filler, art_h, spec.cards_centred);
            tree.m(b).focus = Focus::None;
        }
        if !e.key.is_empty() {
            page.key(b, &e.key);
        }
        buttons.push(b);
    }
    page.carousel = Some(row);
    let mut order = vec![];
    if !buttons.is_empty() {
        order.push(buttons.clone());
    }
    let in_bar: &[Entry] = if tree.short { &spec.under_cards } else { &[] };
    if !spec.under_cards.is_empty() && in_bar.is_empty() {
        let held = tree.add(Some(stack), Kind::Margin([UNDER_CARDS_GAP, 0.0, UNDER_CARDS_GAP, 0.0]));
        let line = tree.add(Some(held), Kind::HBox { sep: UNDER_CARDS_GAP });
        tree.m(line).max_w = 2.0 * UNDER_CARDS_W + UNDER_CARDS_GAP;
        order.push(spec.under_cards.iter().map(|e| under_cards_button(tree, &mut page, line, e)).collect());
    }
    let mut first = buttons.get(spec.selected.min(buttons.len().saturating_sub(1))).copied();
    let back: Vec<Entry> = spec.back.iter().map(|label| Entry::new("back", label)).chain(spec.left_actions.iter().cloned()).collect();
    let bottom = f.actions_round(tree, &mut page, &back, in_bar, &spec.actions, true);
    first = first.or(bottom.first().copied());
    if !bottom.is_empty() {
        order.push(bottom);
    }
    order.splice(0..0, gear.map(|g| vec![g]));
    page.back_key = spec.back_key.clone();
    let has_back = spec.back.is_some() || spec.back_key.is_some();
    Nav::attach(tree, f.root, Opts { first, has_back, order, ..Default::default() });
    let x = carousel_x(tree, row, spec.selected.min(buttons.len().saturating_sub(1)));
    tree.m(row).offsets = [x, CARD_VIEW_PAD, x, CARD_VIEW_PAD];
    page
}

const ROW_SIDE_PAD: f32 = 24.0;
pub const ROW_PAD: f32 = 8.0;
const ROW_STACK_BELOW: f32 = 640.0;
const SLIDER_NAME_W: f32 = 250.0;
const SLIDER_END_W: f32 = 78.0;
const SLIDER_VALUE_W: f32 = 70.0;
const SLIDER_MIN_W: f32 = 60.0;

pub fn row_panel(tree: &mut Tree, parent: NodeId) -> NodeId {
    let panel = tree.add(Some(parent), Kind::Panel);
    tree.m(panel).min[1] = theme::MENU_ROW_H as f32;
    tree.m(panel).style = Some(theme::row_box(false, [0.0; 4]));
    tree.m(panel).focus_style = Some(theme::row_box(true, [0.0; 4]));
    panel
}

pub fn row_room(tree: &mut Tree, panel: NodeId, pad: f32) -> NodeId {
    tree.add(Some(panel), Kind::Margin([ROW_SIDE_PAD, pad, ROW_SIDE_PAD, pad]))
}

const STEP_BOX_W: f32 = 48.0;
const STEP_VALUE_W: f32 = 136.0;

fn step_box(tree: &mut Tree, line: NodeId, text: &str, off: bool) -> NodeId {
    let side = tree.add(Some(line), Kind::Panel);
    tree.m(side).min = [STEP_BOX_W, theme::MENU_ROW_H as f32 - 2.0 * ROW_PAD];
    tree.m(side).style = Some(BoxStyle { outline: Some(theme::LINE), ..BoxStyle::EMPTY });
    let l = centred_label(tree, side, text, if off { Role::Muted } else { Role::Ink }, false);
    tree.m(l).v_align = Align::Center;
    side
}

fn row_line(tree: &mut Tree, panel: NodeId, e: &Entry) -> Option<[NodeId; 2]> {
    let room = row_room(tree, panel, ROW_PAD);
    let line = tree.add(Some(room), Kind::HBox { sep: PANEL_GAP });
    let role = |r| if e.greyed { Role::Muted } else { r };
    let value = &e.extra;
    let left = tree.add(Some(line), Kind::Flow { sep: 28.0, dots: !value.is_empty() || e.opens, clear_corner: false });
    tree.m(left).h_expand = true;
    let name = tree.label(left, &e.title, role(if e.danger { Role::Red } else { Role::Ink }));
    wrapped(tree, name);
    points_label(tree, left, &e.perf);
    if !e.desc.is_empty() {
        let note = tree.label(left, &e.desc, Role::Muted);
        wrapped(tree, note);
    }
    let less = (e.row == Row::Step).then(|| step_box(tree, line, "-", e.greyed));
    if !value.is_empty() {
        let role = role(e.role.unwrap_or(Role::Gold));
        let v = if less.is_some() { centred_label(tree, line, value, role, false) } else { tree.label(line, value, role) };
        if less.is_some() {
            tree.m(v).min[0] = STEP_VALUE_W;
        }
        tree.m(v).v_align = Align::Center;
    }
    if e.opens {
        tree.add(Some(line), Kind::Chevron);
    }
    less.map(|less| [less, step_box(tree, line, "+", e.greyed)])
}

pub fn press_row(tree: &mut Tree, page: &mut Page, parent: NodeId, e: &Entry) -> NodeId {
    let panel = row_panel(tree, parent);
    let sides = row_line(tree, panel, e);
    let b = cover_button(tree, page, panel, e);
    page.steps.extend(sides.map(|s| (b, s)));
    b
}

pub fn cover_button(tree: &mut Tree, page: &mut Page, panel: NodeId, e: &Entry) -> NodeId {
    let b = tree.add(Some(panel), Kind::Button { text: String::new(), disabled: e.greyed, mult: theme::BODY });
    tree.m(b).style = Some(BoxStyle::EMPTY);
    tree.m(b).focus_style = Some(BoxStyle::EMPTY);
    page.key(b, &e.key);
    b
}

#[allow(clippy::too_many_arguments)]
pub fn slider_row(tree: &mut Tree, parent: NodeId, name: &str, value: f32, min: f32, max: f32, step: f32, shown: &str, ends: (&str, &str)) -> NodeId {
    let panel = row_panel(tree, parent);
    let room = row_room(tree, panel, ROW_PAD);
    let line = tree.add(Some(room), Kind::Split { sep: 6.0, stack_below: ROW_STACK_BELOW });
    let label = tree.label(line, name, Role::Ink);
    tree.m(label).min[0] = SLIDER_NAME_W;
    tree.m(label).v_align = Align::Center;
    let under = tree.narrow && !(ends.0.is_empty() && ends.1.is_empty());
    let held = tree.add(Some(line), Kind::VBox { sep: 0.0 });
    tree.m(held).h_expand = true;
    let right = tree.add(Some(held), Kind::HBox { sep: 8.0 });
    let side = |tree: &mut Tree, text: &str, near_right: bool| {
        if !text.is_empty() {
            let room = tree.add(Some(right), Kind::HBox { sep: 0.0 });
            tree.m(room).min[0] = SLIDER_END_W;
            if near_right {
                let space = tree.add(Some(room), Kind::Control);
                tree.m(space).h_expand = true;
            }
            let l = tree.label(room, text, Role::Muted);
            tree.m(l).v_align = Align::Center;
        }
    };
    if !under {
        side(tree, ends.0, true);
    }
    let s = tree.add(Some(right), Kind::Slider { value: value.clamp(min, max), min, max, step, editable: true });
    tree.m(s).min = [SLIDER_MIN_W, 38.0];
    tree.m(s).h_expand = true;
    if !under {
        side(tree, ends.1, false);
    }
    let v = tree.label(right, shown, Role::Ink);
    tree.m(v).min[0] = SLIDER_VALUE_W;
    tree.m(v).v_align = Align::Center;
    if under {
        let names = tree.add(Some(held), Kind::HBox { sep: 0.0 });
        tree.label(names, ends.0, Role::Muted);
        let space = tree.add(Some(names), Kind::Control);
        tree.m(space).h_expand = true;
        tree.label(names, ends.1, Role::Muted);
    }
    s
}

#[derive(Clone, Debug, Default)]
pub struct ListSpec {
    pub title: String,
    pub header: Vec<(String, Role)>,
    pub rows: Vec<Entry>,
    pub cells: Vec<(String, bool)>,
    pub keypad: Vec<Vec<Entry>>,
    pub slots: Vec<Entry>,
    pub slots_pi: String,
    pub slots_total: String,
    pub slots_note: Option<(String, Role)>,
    pub selected: usize,
    pub footer: Vec<Entry>,
    pub leave: Option<Entry>,
    pub focus: Option<String>,
    pub back_key: Option<String>,
    pub strip: Option<Strip>,
    pub gear: bool,
    pub stack_footer: bool,
}

const KEYPAD_KEY_PAD: f32 = 6.0;
const CELL: f32 = 112.0;
const NARROW_CELL_W: f32 = 72.0;
const NARROW_KEYS: usize = 7;
const CELL_MULT: u32 = theme::BODY * 4;
const SLOT: f32 = 52.0;
const SLOTS_RATIO: f32 = 0.48;
const SLOTS_STACK_BELOW: f32 = 760.0;

pub fn scroll_list(tree: &mut Tree, parent: NodeId) -> NodeId {
    let scroll = tree.add(Some(parent), Kind::Scroll { follow_focus: true, scroll_y: 0.0 });
    tree.m(scroll).v_expand = true;
    tree.add(Some(scroll), Kind::VBox { sep: theme::GAP_TIGHT as f32 })
}

pub fn section_tag(tree: &mut Tree, parent: NodeId, text: &str) {
    let t = tree.add(Some(parent), Kind::Tag { text: theme::caps(text) });
    tree.m(t).h_align = Align::Begin;
}


fn slots_panel(tree: &mut Tree, parent: NodeId, spec: &ListSpec) {
    let inner = tagged_panel(tree, parent, "Fitted parts");
    let mut top = inner;
    while tree.n(top).parent != Some(parent) {
        top = tree.n(top).parent.unwrap_or(parent);
    }
    tree.m(top).h_expand = true;
    tree.m(top).ratio = SLOTS_RATIO;
    for e in &spec.slots {
        let line = tree.add(Some(inner), Kind::HBox { sep: PANEL_GAP });
        let slot = tree.add(Some(line), Kind::Slot { icon: e.icon.clone() });
        tree.m(slot).min = [SLOT, SLOT];
        let l = tree.label(line, &e.title, if e.icon.is_empty() { Role::Muted } else { Role::Ink });
        wrapped(tree, l);
        tree.m(l).h_expand = true;
        tree.m(l).v_align = Align::Center;
        points_label(tree, line, &e.perf);
    }
    if !spec.slots_total.is_empty() {
        let line = tree.add(Some(inner), Kind::HBox { sep: PANEL_GAP });
        let l = tree.label(line, "Total", Role::Ink);
        wrapped(tree, l);
        tree.m(l).h_expand = true;
        points_label(tree, line, &spec.slots_pi);
        points_label(tree, line, &spec.slots_total);
    }
    if let Some((text, role)) = &spec.slots_note {
        let l = tree.label(inner, text, *role);
        wrapped(tree, l);
    }
}

fn points_label(tree: &mut Tree, parent: NodeId, text: &str) {
    if !text.is_empty() {
        let l = tree.label(parent, text, Role::Accent);
        tree.m(l).v_align = Align::Center;
    }
}

pub fn list_page(tree: &mut Tree, spec: &ListSpec) -> Page {
    let f = frame(tree, &spec.title, spec.header.get(..1).unwrap_or(&[]), spec.strip, true);
    let mut page = Page::new(f.root);
    let gear = spec.gear.then(|| f.gear(tree, &mut page));
    let content = f.content(tree);
    for (text, role) in spec.header.iter().skip(1) {
        let l = tree.label(content, text, *role);
        wrapped(tree, l);
    }
    if !spec.cells.is_empty() {
        let row = tree.add(Some(content), Kind::HBox { sep: 8.0 });
        tree.m(row).h_align = Align::Center;
        for (text, here) in &spec.cells {
            let cell = tree.add(Some(row), Kind::Panel);
            tree.m(cell).min = [if tree.narrow { NARROW_CELL_W } else { CELL.min(80.0) }, CELL];
            tree.m(cell).style = Some(theme::mark_panel_focused(*here, 8));
            let l = tree.label(cell, text, Role::Gold);
            tree.m(l).v_align = Align::Center;
            if let Kind::Label { mult, center, .. } = &mut tree.m(l).kind {
                (*mult, *center) = (CELL_MULT, true);
            }
        }
    }
    let list = if spec.slots.is_empty() {
        scroll_list(tree, content)
    } else {
        let split = tree.add(Some(content), Kind::Split { sep: PANEL_GAP, stack_below: SLOTS_STACK_BELOW });
        tree.m(split).v_expand = true;
        slots_panel(tree, split, spec);
        let list = scroll_list(tree, split);
        let scroll = tree.ancestors(list).find(|&a| tree.n(a).parent == Some(split)).unwrap_or(list);
        tree.m(scroll).h_expand = true;
        list
    };
    let mut buttons: Vec<(usize, NodeId)> = vec![];
    let mut section = "";
    for (i, e) in spec.rows.iter().enumerate() {
        if e.section != section {
            section = &e.section;
            section_tag(tree, list, section);
        }
        if e.row == Row::Info {
            let panel = row_panel(tree, list);
            row_line(tree, panel, e);
            continue;
        }
        let b = press_row(tree, &mut page, list, e);
        page.rows.push(b);
        if !e.greyed {
            buttons.push((i, b));
        }
    }
    let mut order: Vec<Vec<NodeId>> = buttons.iter().map(|b| vec![b.1]).collect();
    for row in &keypad_rows(tree, &spec.keypad) {
        let line = tree.add(Some(list), Kind::HBox { sep: theme::GAP_TIGHT as f32 });
        let mut keys = Vec::new();
        for e in row {
            let b = back_button(tree, line, &e.title);
            tree.m(b).h_expand = true;
            if tree.narrow && e.title.len() > 1 {
                tree.m(b).ratio = DELETE_RATIO;
            }
            let key_box = |focused| BoxStyle { margin: [KEYPAD_KEY_PAD, 6.0, KEYPAD_KEY_PAD, 6.0], ..theme::default_button_box(focused, false) };
            tree.m(b).style = Some(key_box(false));
            tree.m(b).focus_style = Some(key_box(true));
            page.key(b, &e.key);
            keys.push(b);
        }
        order.push(keys);
    }
    let (mut left, mut right): (Vec<Entry>, Vec<Entry>) = spec.footer.iter().cloned().partition(|e| !e.main && is_way_back(&e.key, spec.back_key.as_deref()));
    left.extend(spec.leave.clone());
    if order.is_empty() {
        if let Some(e) = right.last_mut() {
            e.main = true;
        }
    }
    let stacked = spec.stack_footer && tree.narrow;
    page.stacked_footer = stacked;
    let footer = if stacked {
        f.stacked_actions(tree, &mut page, &right.iter().chain(&left).cloned().collect::<Vec<_>>())
    } else {
        f.actions(tree, &mut page, &left, &right, true)
    };
    let live = footer.iter().copied().filter(|&b| !tree.n(b).disabled()).collect::<Vec<_>>();
    if stacked {
        order.extend(footer.iter().map(|&b| vec![b]));
    } else if !footer.is_empty() {
        order.push(footer);
    }
    let landing = right.iter().find(|e| e.main).and_then(|e| page.node(&e.key));
    let first = spec.focus.as_deref().and_then(|k| page.node(k)).or(buttons.iter().find(|b| b.0 >= spec.selected).map(|b| b.1)).or(buttons.last().map(|b| b.1)).or(live.last().copied().filter(|_| spec.keypad.is_empty())).or(order.iter().flatten().copied().next());
    order.splice(0..0, gear.map(|g| vec![g]));
    page.back_key = spec.back_key.clone();
    Nav::attach(tree, f.root, Opts { first, has_back: spec.back_key.is_some(), order, landing, ..Default::default() });
    page
}

const DELETE_RATIO: f32 = 2.0;

fn keypad_rows(tree: &Tree, rows: &[Vec<Entry>]) -> Vec<Vec<Entry>> {
    if !tree.narrow {
        return rows.to_vec();
    }
    let mut keys: Vec<Entry> = rows.iter().flatten().cloned().collect();
    keys.sort_by_key(|e| (e.title.len() > 1, e.title.clone()));
    keys.chunks(NARROW_KEYS).map(<[Entry]>::to_vec).collect()
}

pub fn centred_label(tree: &mut Tree, parent: NodeId, text: &str, role: Role, wrap: bool) -> NodeId {
    let l = tree.label(parent, text, role);
    if let Kind::Label { center, wrap: w, .. } = &mut tree.m(l).kind {
        (*center, *w) = (true, wrap);
    }
    l
}

pub fn sample_list() -> ListSpec {
    let rows = (0..14).map(|i| Entry::new(&format!("row:{i}"), &format!("Part {}", i + 1)).value("£1.8K", Role::Money).desc("Weight, engine drag").section(if i < 3 { "Fitted" } else { "For sale" }));
    ListSpec { title: "Car parts".into(), header: vec![("Slots 2 of 3".into(), Role::Ink), ("£4.2K".into(), Role::Money)], rows: rows.collect(), footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() }
}

pub fn list_default_build(tree: &mut Tree) -> NodeId {
    list_page(tree, &sample_list()).root
}

pub struct Rows<'a> {
    pub tree: &'a mut Tree,
    pub page: Page,
    pub list: NodeId,
    frame: Frame,
    order: Vec<Vec<NodeId>>,
}

impl<'a> Rows<'a> {
    pub fn new(tree: &'a mut Tree, title: &str, note: &str) -> Rows<'a> {
        let notes: Vec<(String, Role)> = Some(note).filter(|n| !n.is_empty()).map(|n| (n.to_string(), Role::Muted)).into_iter().collect();
        let frame = frame(tree, title, &notes, None, true);
        let content = frame.content(tree);
        let list = scroll_list(tree, content);
        Rows { page: Page::new(frame.root), tree, list, frame, order: vec![] }
    }

    pub fn row(&mut self, e: Entry) -> NodeId {
        let b = press_row(self.tree, &mut self.page, self.list, &e);
        self.order.push(vec![b]);
        b
    }

    pub fn info(&mut self, e: &Entry) {
        let panel = row_panel(self.tree, self.list);
        row_line(self.tree, panel, e);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, key: &str, name: &str, v: f32, range: (f32, f32), step: f32, shown: &str, ends: (&str, &str)) {
        let s = slider_row(self.tree, self.list, name, v, range.0, range.1, step, shown, ends);
        self.page.key(s, key);
        self.order.push(vec![s]);
    }

    pub fn text(&mut self, text: &str, role: Role) {
        let l = self.tree.label(self.list, text, role);
        wrapped(self.tree, l);
    }

    pub fn stops(&mut self, nodes: Vec<NodeId>) {
        self.order.push(nodes);
    }

    pub fn finish(mut self, first: Option<NodeId>) -> Page {
        let back = self.frame.actions(self.tree, &mut self.page, &[Entry::new("back", "< Back")], &[], true);
        self.order.push(back);
        self.page.back_key = Some("back".into());
        Nav::attach(self.tree, self.page.root, Opts { first, has_back: true, order: self.order, ..Default::default() });
        self.page
    }
}

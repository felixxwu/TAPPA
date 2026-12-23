//! Shared page shapes: the house page frame, the card page and the list page, and how a nav outcome becomes an intent.

use ui::layout::{Align, Kind, NodeId};
use ui::nav::{Nav, Opts, Outcome};
use ui::theme::{self, BoxStyle, Role};
use ui::Tree;

pub struct Page {
    pub root: NodeId,
    pub keys: Vec<(NodeId, String)>,
    pub back_key: Option<String>,
    pub carousel: Option<NodeId>,
    pub rows: Vec<NodeId>,
    pub steps: Vec<NodeId>,
    pub area: Option<NodeId>,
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
        Page { root, keys: vec![], back_key: None, carousel: None, rows: vec![], steps: vec![], area: None }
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
            tree.m(card).alpha = card_alpha(false) + (card_alpha(true) - card_alpha(false)) * near;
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
        let base = selected.unwrap_or_else(|| self.nearest_card(tree, row_x));
        let from = (carousel_x(tree, row, base) - row_x) / CAROUSEL.step;
        let moved = if from > CAROUSEL.drag_step { from.ceil() } else if from < -CAROUSEL.drag_step { from.floor() } else { 0.0 };
        let to = (base as f32 + moved).clamp(0.0, n.saturating_sub(1) as f32) as usize;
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
    pub step: f32,
    drag_step: f32,
    unselected_alpha: f32,
    glide_s: f32,
}

pub static CAROUSEL: std::sync::LazyLock<Carousel> = std::sync::LazyLock::new(|| {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(k) as f32;
    let card_w = f("card_carousel_card_width").round();
    Carousel { card_w, step: card_w + f("card_carousel_gap").round(), drag_step: f("card_carousel_drag_step_fraction"), unselected_alpha: f("card_carousel_unselected_alpha"), glide_s: f("card_carousel_snap_duration_s") }
});

fn card_alpha(selected: bool) -> f32 {
    if selected {
        1.0
    } else {
        CAROUSEL.unselected_alpha
    }
}

pub const CARD_ICONS: [&str; 30] = [
    "aero", "brakes", "car", "drive_awd", "drive_fwd", "drive_rwd", "engine_swap", "garage", "gearbox", "generic", "lightweight", "lock", "multiplayer", "nitrous", "quit", "race", "repair", "reset_road", "rest_stop", "resume_run", "roam", "settings", "shield", "shop", "stats", "streamline", "supercharger", "tire", "trophy", "turbo",
];

const CARD_VIEW_PAD: f32 = 4.0;
const ART_H: f32 = 124.0;
const CAR_ART_H: f32 = 130.0;
const CARD_ICON_INSET: f32 = 0.22;
const CARD_COL_SEP: f32 = 6.0;
const CARD_PAD: i32 = 10;
const HEADER_SLOT_H: f32 = 30.0;

fn carousel_x(tree: &Tree, row: NodeId, i: usize) -> f32 {
    match tree.n(row).children.get(i).map(|&c| tree.n(c).rect) {
        Some(c) if c.w > 0.0 => tree.n(row).rect.x - c.center()[0],
        _ => -CAROUSEL.card_w / 2.0 - i as f32 * CAROUSEL.step,
    }
}

pub struct Frame {
    pub root: NodeId,
    pub body: NodeId,
    pub actions: NodeId,
}

fn frame_with(tree: &mut Tree, title: &str, width: Option<f32>, dim: bool, alpha: f32, pad: i32, margin: i32) -> Frame {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if dim {
        let d = tree.add(Some(root), Kind::ColorRect);
        tree.full_rect(d);
        tree.m(d).color = theme::MODAL_DIM;
    }
    let margin = margin as f32;
    let m = tree.add(Some(root), Kind::Margin([margin; 4]));
    tree.full_rect(m);
    let center = tree.add(Some(m), Kind::Center);
    let col = tree.add(Some(center), Kind::VBox { sep: theme::GAP as f32 });
    let panel = tree.add(Some(col), Kind::Panel);
    tree.m(panel).h_align = Align::Center;
    tree.m(panel).style = Some(theme::shadowed(theme::panel_box(alpha, pad)));
    let inner = tree.add(Some(panel), Kind::VBox { sep: theme::GAP as f32 });
    if !title.is_empty() {
        tree.title(inner, title);
    }
    let body = tree.add(Some(inner), Kind::VBox { sep: theme::GAP as f32 });
    if let Some(w) = width {
        tree.m(body).min[0] = w;
    }
    let actions = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
    tree.m(actions).h_align = Align::Center;
    Frame { root, body, actions }
}

pub fn back_button(tree: &mut Tree, parent: NodeId, label: &str) -> NodeId {
    let b = tree.row_button(parent, &theme::caps(label));
    tree.m(b).min[1] = theme::MENU_ROW_H as f32;
    b
}

pub const TILE_W: f32 = 300.0;
pub const TILE_H: f32 = 128.0;
const TILE_ICON: f32 = 40.0;

pub fn action_tile(tree: &mut Tree, parent: NodeId, label: &str, icon: &str, disabled: bool) -> NodeId {
    let b = tree.add(Some(parent), Kind::Button { text: String::new(), disabled, mult: theme::BODY });
    tree.m(b).min[1] = TILE_H;
    tree.m(b).h_expand = true;
    let col = tree.add(Some(b), Kind::VBox { sep: theme::GAP as f32 });
    tree.m(col).v_align = ui::layout::Align::Center;
    let ic = tree.add(Some(col), Kind::Icon { name: icon.into() });
    tree.m(ic).min = [TILE_ICON, TILE_ICON];
    tree.m(ic).h_align = ui::layout::Align::Center;
    let l = centred_label(tree, col, label, theme::Role::Ink, true);
    if let Kind::Label { mult, .. } = &mut tree.m(l).kind {
        *mult = theme::TITLE;
    }
    if disabled {
        for n in [ic, l] {
            tree.m(n).color = theme::MUTED;
        }
    }
    b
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
    pub row: Row,
    pub section: String,
    pub role: Option<Role>,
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
    pub fn section(mut self, s: &str) -> Entry {
        self.section = s.into();
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct CardSpec {
    pub title: String,
    pub header: Vec<String>,
    pub header_roles: Vec<Role>,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub back: Option<String>,
    pub back_key: Option<String>,
    pub backdrop: bool,
    pub actions: Vec<Entry>,
}

pub fn card_page(tree: &mut Tree, spec: &CardSpec) -> Page {
    let f = frame_with(tree, &spec.title, None, !spec.backdrop, 0.0, 0, 0);
    if spec.backdrop {
        let d = tree.add(Some(f.root), Kind::ColorRect);
        tree.full_rect(d);
        tree.m(d).color = theme::PANEL_DIM;
        tree.m(f.root).children.rotate_right(1);
    }
    let mut page = Page::new(f.root);
    let slot = tree.add(Some(f.body), Kind::VBox { sep: 0.0 });
    tree.m(slot).min = [0.0, HEADER_SLOT_H];
    let fill = tree.add(Some(slot), Kind::Control);
    tree.m(fill).v_expand = true;
    for (i, h) in spec.header.iter().enumerate() {
        let l = tree.label(slot, h, spec.header_roles.get(i).copied().unwrap_or(Role::Ink));
        if let Kind::Label { center, .. } = &mut tree.m(l).kind {
            *center = true;
        }
    }
    let art_h = if spec.entries.iter().any(|e| !e.car.is_empty()) { CAR_ART_H } else { ART_H };
    let card_h = CARD_H + art_h - ART_H;
    let view = tree.add(Some(f.body), Kind::Control);
    tree.m(view).min = [0.0, card_h + 2.0 * CARD_VIEW_PAD];
    let row = tree.add(Some(view), Kind::HBox { sep: CAROUSEL.step - CAROUSEL.card_w });
    tree.m(row).anchors = [0.5, 0.0, 0.5, 0.0];
    tree.m(row).offsets[3] = -CARD_VIEW_PAD;
    let mut buttons = vec![];
    for e in &spec.entries {
        let card = tree.add(Some(row), Kind::Panel);
        tree.m(card).min = [CAROUSEL.card_w, card_h];
        tree.m(card).style = Some(theme::shadowed(theme::panel_box(1.0, CARD_PAD)));
        tree.m(card).alpha = card_alpha(buttons.len() == spec.selected);
        let col = tree.add(Some(card), Kind::VBox { sep: CARD_COL_SEP });
        let art = tree.add(Some(col), Kind::Control);
        tree.m(art).min = [0.0, art_h];
        let kind = if e.car.is_empty() { Kind::Icon { name: if e.icon.is_empty() { "generic".into() } else { e.icon.clone() } } } else { Kind::CarPreview { id: e.car.clone() } };
        let icon = tree.add(Some(art), kind);
        tree.m(icon).anchors = [CARD_ICON_INSET, CARD_ICON_INSET * 0.8, 1.0 - CARD_ICON_INSET, 1.0 - CARD_ICON_INSET * 0.8];
        let b = tree.add(Some(col), Kind::Button { text: theme::caps(&e.title), disabled: false, mult: theme::TITLE });
        tree.m(b).wrap_text = true;
        tree.m(b).style = Some(BoxStyle::EMPTY);
        tree.m(b).focus_style = Some(BoxStyle::EMPTY);
        if e.greyed {
            tree.m(b).color = theme::MUTED;
        }
        for (t, role, wraps) in [(&e.desc, Role::Dim, true), (&e.subtitle, Role::Dim, true), (&e.perf, Role::Accent, false), (&e.extra, e.role.unwrap_or(if e.dim_extra { Role::Dim } else { Role::Money }), false), (&e.note, Role::Dim, true)] {
            if !t.is_empty() {
                let l = tree.label(col, t, role);
                if let Kind::Label { center, wrap, .. } = &mut tree.m(l).kind {
                    (*center, *wrap) = (true, wraps);
                }
            }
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
    let mut first = buttons.get(spec.selected.min(buttons.len().saturating_sub(1))).copied();
    let back = spec.back.iter().map(|label| ("back".to_string(), label.clone()));
    let mut bottom = vec![];
    for (key, label) in back.chain(spec.actions.iter().map(|a| (a.key.clone(), a.title.clone()))) {
        let b = back_button(tree, f.actions, &label);
        page.key(b, &key);
        bottom.push(b);
        first = first.or(Some(b));
    }
    if !bottom.is_empty() {
        order.push(bottom);
    }
    page.back_key = spec.back_key.clone();
    let has_back = spec.back.is_some() || spec.back_key.is_some();
    Nav::attach(tree, f.root, Opts { first, has_back, no_grab: false, order });
    let x = carousel_x(tree, row, spec.selected.min(buttons.len().saturating_sub(1)));
    tree.m(row).offsets = [x, CARD_VIEW_PAD, x, CARD_VIEW_PAD];
    page
}

#[allow(clippy::too_many_arguments)]
pub fn slider_row(tree: &mut Tree, parent: NodeId, name: &str, value: f32, min: f32, max: f32, step: f32, shown: &str, ends: (&str, &str)) -> (NodeId, NodeId) {
    let panel = tree.add(Some(parent), Kind::Panel);
    tree.m(panel).style = Some(theme::mark_panel_focused(false, 6));
    tree.m(panel).focus_style = Some(theme::mark_panel_focused(true, 6));
    let row = tree.add(Some(panel), Kind::HBox { sep: 16.0 });
    let names = tree.add(Some(row), Kind::VBox { sep: 2.0 });
    tree.m(names).min[0] = theme::px(70.0) as f32;
    tree.label(names, name, Role::Ink);
    let v = tree.label(names, shown, Role::Dim);
    let right = tree.add(Some(row), Kind::VBox { sep: 2.0 });
    tree.m(right).h_expand = true;
    tree.m(right).min[0] = theme::px(90.0) as f32;
    let s = tree.add(Some(right), Kind::Slider { value: value.clamp(min, max), min, max, step, editable: true });
    tree.m(s).min[1] = 36.0;
    let end = tree.add(Some(right), Kind::HBox { sep: 0.0 });
    let lo = tree.label(end, ends.0, Role::Dim);
    tree.m(lo).h_expand = true;
    tree.label(end, ends.1, Role::Dim);
    (s, v)
}

#[derive(Clone, Debug, Default)]
pub struct ListSpec {
    pub title: String,
    pub header: Vec<(String, Role)>,
    pub rows: Vec<Entry>,
    pub keypad: Vec<Vec<Entry>>,
    pub selected: usize,
    pub footer: Vec<Entry>,
    pub back_key: Option<String>,
    pub backdrop: bool,
}

const LIST_W: f32 = 620.0;
const LIST_MARGIN: f32 = 24.0;
const ROW_PAD: i32 = 6;
const ROW_SIDE_PAD: f32 = 18.0;
const KEYPAD_KEY_PAD: f32 = 6.0;

pub fn list_page(tree: &mut Tree, spec: &ListSpec) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if spec.backdrop {
        let d = tree.add(Some(root), Kind::ColorRect);
        tree.full_rect(d);
        tree.m(d).color = theme::PANEL_DIM;
    }
    let col = tree.add(Some(root), Kind::VBox { sep: theme::GAP as f32 });
    tree.m(col).anchors = [0.0, 0.0, 1.0, 1.0];
    tree.m(col).offsets = [LIST_MARGIN, LIST_MARGIN, -LIST_MARGIN, -theme::PAGE_BOTTOM_MARGIN];
    tree.m(col).max_w = LIST_W;
    let centre = |tree: &mut Tree, l: NodeId| {
        if let Kind::Label { center, .. } = &mut tree.m(l).kind {
            *center = true;
        }
    };
    if !spec.title.is_empty() {
        let t = tree.title(col, &spec.title);
        centre(tree, t);
        if let Kind::Label { wrap, .. } = &mut tree.m(t).kind {
            *wrap = true;
        }
    }
    for (text, role) in &spec.header {
        let l = tree.label(col, text, *role);
        centre(tree, l);
        if let Kind::Label { wrap, .. } = &mut tree.m(l).kind {
            *wrap = true;
        }
    }
    let scroll = tree.add(Some(col), Kind::Scroll { follow_focus: true, scroll_y: 0.0 });
    tree.m(scroll).v_expand = true;
    let s = theme::shadow_offset();
    let inset = tree.add(Some(scroll), Kind::Margin([s, 0.0, s, s]));
    let list = tree.add(Some(inset), Kind::VBox { sep: theme::GAP_TIGHT as f32 });
    let mut page = Page::new(root);
    let mut buttons: Vec<(usize, NodeId)> = vec![];
    let mut section = "";
    for (i, e) in spec.rows.iter().enumerate() {
        if e.section != section {
            section = &e.section;
            tree.label(list, section, Role::Dim);
        }
        let panel = tree.add(Some(list), Kind::Panel);
        tree.m(panel).min[1] = theme::MENU_ROW_H as f32;
        let padded = |focused| BoxStyle { margin: [ROW_SIDE_PAD, ROW_PAD as f32, ROW_SIDE_PAD, ROW_PAD as f32], ..theme::mark_panel_focused(focused, ROW_PAD) };
        tree.m(panel).style = Some(padded(false));
        tree.m(panel).focus_style = Some(padded(true));
        let column = tree.add(Some(panel), Kind::VBox { sep: 0.0 });
        let above = tree.add(Some(column), Kind::Control);
        tree.m(above).v_expand = true;
        let lines = tree.add(Some(column), Kind::VBox { sep: 2.0 });
        let below = tree.add(Some(column), Kind::Control);
        tree.m(below).v_expand = true;
        let top = tree.add(Some(lines), Kind::HBox { sep: theme::GAP as f32 });
        let ink = if e.greyed { Role::Muted } else { Role::Ink };
        let name = tree.label(top, &e.title, ink);
        tree.m(name).h_expand = true;
        if !e.extra.is_empty() {
            let value = if e.row == Row::Step { format!("< {} >", e.extra) } else { e.extra.clone() };
            tree.label(top, &value, if e.greyed { Role::Muted } else { e.role.unwrap_or(Role::Gold) });
        }
        if !e.desc.is_empty() {
            let d = tree.label(lines, &e.desc, if e.greyed { Role::Muted } else { Role::Dim });
            if let Kind::Label { wrap, .. } = &mut tree.m(d).kind {
                *wrap = true;
            }
        }
        if e.row == Row::Info {
            continue;
        }
        let b = tree.add(Some(panel), Kind::Button { text: String::new(), disabled: e.greyed, mult: theme::BODY });
        tree.m(b).style = Some(BoxStyle::EMPTY);
        tree.m(b).focus_style = Some(BoxStyle::EMPTY);
        page.key(b, &e.key);
        page.rows.push(b);
        if e.row == Row::Step {
            page.steps.push(b);
        }
        if !e.greyed {
            buttons.push((i, b));
        }
    }
    let mut order: Vec<Vec<NodeId>> = buttons.iter().map(|b| vec![b.1]).collect();
    if !spec.keypad.is_empty() {
        let pad = tree.add(Some(list), Kind::VBox { sep: theme::GAP_TIGHT as f32 });
        for row in &spec.keypad {
            let line = tree.add(Some(pad), Kind::HBox { sep: theme::GAP_TIGHT as f32 });
            let mut keys = Vec::new();
            for e in row {
                let b = tree.row_button(line, &theme::caps(&e.title));
                tree.m(b).min[1] = theme::MENU_ROW_H as f32;
                tree.m(b).h_expand = true;
                let key_box = |focused| {
                    let mut s = theme::default_button_box(focused, false);
                    s.margin = [KEYPAD_KEY_PAD, 6.0, KEYPAD_KEY_PAD, 6.0];
                    s
                };
                tree.m(b).style = Some(key_box(false));
                tree.m(b).focus_style = Some(key_box(true));
                page.key(b, &e.key);
                keys.push(b);
            }
            order.push(keys);
        }
    }
    let bar = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
    tree.m(bar).h_align = Align::Center;
    let footer: Vec<NodeId> = spec
        .footer
        .iter()
        .map(|e| {
            let b = back_button(tree, bar, &e.title);
            page.key(b, &e.key);
            b
        })
        .collect();
    if !footer.is_empty() {
        order.push(footer.clone());
    }
    let first = buttons.iter().find(|b| b.0 >= spec.selected).or(buttons.last()).map(|b| b.1).or(footer.first().copied());
    page.back_key = spec.back_key.clone();
    Nav::attach(tree, root, Opts { first, has_back: spec.back_key.is_some(), no_grab: false, order });
    page
}

#[derive(Clone, Debug, Default)]
pub struct GridSpec {
    pub title: String,
    pub slots: Vec<Entry>,
    pub cards: Vec<Entry>,
    pub selected: usize,
    pub footer: Vec<Entry>,
    pub back_key: Option<String>,
    pub backdrop: bool,
}

pub const GRID_COLUMNS: usize = 4;
const GRID_CARD_W_MAX: f32 = 240.0;
const GRID_GAP: f32 = 8.0;
const GRID_CARD_H: f32 = 156.0;
const GRID_ICON: f32 = 56.0;
const GRID_SLOT_ICON: f32 = 44.0;
const GRID_SLOT_W: f32 = 150.0;
const GRID_SLOT_H: f32 = 96.0;
const GRID_CARD_PAD: i32 = 6;

fn centred_label(tree: &mut Tree, parent: NodeId, text: &str, role: Role, wrap: bool) -> NodeId {
    let l = tree.label(parent, text, role);
    if let Kind::Label { center, wrap: w, .. } = &mut tree.m(l).kind {
        (*center, *w) = (true, wrap);
    }
    l
}

pub fn grid_page(tree: &mut Tree, spec: &GridSpec) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if spec.backdrop {
        let d = tree.add(Some(root), Kind::ColorRect);
        tree.full_rect(d);
        tree.m(d).color = theme::PANEL_DIM;
    }
    let col = tree.add(Some(root), Kind::VBox { sep: theme::GAP as f32 });
    tree.m(col).anchors = [0.0, 0.0, 1.0, 1.0];
    tree.m(col).offsets = [LIST_MARGIN, LIST_MARGIN, -LIST_MARGIN, -theme::PAGE_BOTTOM_MARGIN];
    tree.m(col).max_w = GRID_CARD_W_MAX * GRID_COLUMNS as f32 + GRID_GAP * (GRID_COLUMNS as f32 - 1.0) + 2.0 * theme::shadow_offset() as f32;
    tree.m(col).centre_spare_h = true;
    if !spec.title.is_empty() {
        let t = tree.title(col, &spec.title);
        if let Kind::Label { center, wrap, .. } = &mut tree.m(t).kind {
            (*center, *wrap) = (true, true);
        }
    }
    if !spec.slots.is_empty() {
        let bar = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
        tree.m(bar).max_w = GRID_SLOT_W * spec.slots.len() as f32 + theme::GAP as f32 * (spec.slots.len() as f32 - 1.0);
        for e in &spec.slots {
            let tile = tree.add(Some(bar), Kind::Panel);
            tree.m(tile).min = [theme::px(40.0) as f32, GRID_SLOT_H];
            tree.m(tile).h_expand = true;
            tree.m(tile).style = Some(theme::mark_panel_focused(false, GRID_CARD_PAD));
            let stack = tree.add(Some(tile), Kind::VBox { sep: 2.0 });
            let above = tree.add(Some(stack), Kind::Control);
            tree.m(above).v_expand = true;
            let icon = tree.add(Some(stack), if e.icon.is_empty() { Kind::Control } else { Kind::Icon { name: e.icon.clone() } });
            tree.m(icon).min = [GRID_SLOT_ICON, GRID_SLOT_ICON];
            tree.m(icon).h_align = Align::Center;
            centred_label(tree, stack, &e.title, if e.icon.is_empty() { Role::Muted } else { Role::Ink }, true);
            let below = tree.add(Some(stack), Kind::Control);
            tree.m(below).v_expand = true;
        }
    }
    let scroll = tree.add(Some(col), Kind::Scroll { follow_focus: true, scroll_y: 0.0 });
    tree.m(scroll).v_expand = true;
    let s = theme::shadow_offset();
    let inset = tree.add(Some(scroll), Kind::Margin([s, s, s, s]));
    let grid = tree.add(Some(inset), Kind::VBox { sep: GRID_GAP });
    let mut page = Page::new(root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    let mut first: Option<NodeId> = None;
    let mut last_enabled: Option<NodeId> = None;
    for (r, chunk) in spec.cards.chunks(GRID_COLUMNS).enumerate() {
        let line = tree.add(Some(grid), Kind::HBox { sep: GRID_GAP });
        tree.m(line).max_w = GRID_CARD_W_MAX * chunk.len() as f32 + GRID_GAP * (chunk.len() as f32 - 1.0);
        let mut row = vec![];
        for (c, e) in chunk.iter().enumerate() {
            let panel = tree.add(Some(line), Kind::Panel);
            tree.m(panel).h_expand = true;
            tree.m(panel).min = [theme::px(40.0) as f32, GRID_CARD_H];
            let padded = |focused| BoxStyle { margin: [ROW_SIDE_PAD * 0.5, GRID_CARD_PAD as f32, ROW_SIDE_PAD * 0.5, GRID_CARD_PAD as f32], ..theme::mark_panel_focused(focused, GRID_CARD_PAD) };
            tree.m(panel).style = Some(padded(false));
            tree.m(panel).focus_style = Some(padded(true));
            let body = tree.add(Some(panel), Kind::VBox { sep: 2.0 });
            let above = tree.add(Some(body), Kind::Control);
            tree.m(above).v_expand = true;
            let icon = tree.add(Some(body), Kind::Icon { name: if e.icon.is_empty() { "generic".into() } else { e.icon.clone() } });
            tree.m(icon).min = [GRID_ICON, GRID_ICON];
            tree.m(icon).h_align = Align::Center;
            let ink = if e.greyed { Role::Muted } else { Role::Ink };
            centred_label(tree, body, &e.title, ink, true);
            if !e.desc.is_empty() {
                centred_label(tree, body, &e.desc, if e.greyed { Role::Muted } else { Role::Dim }, true);
            }
            if !e.extra.is_empty() {
                centred_label(tree, body, &e.extra, if e.greyed { Role::Muted } else { e.role.unwrap_or(Role::Gold) }, true);
            }
            let below = tree.add(Some(body), Kind::Control);
            tree.m(below).v_expand = true;
            let b = tree.add(Some(panel), Kind::Button { text: String::new(), disabled: e.greyed, mult: theme::BODY });
            tree.m(b).style = Some(BoxStyle::EMPTY);
            tree.m(b).focus_style = Some(BoxStyle::EMPTY);
            page.key(b, &e.key);
            page.rows.push(b);
            row.push(b);
            if !e.greyed {
                last_enabled = Some(b);
                if first.is_none() && r * GRID_COLUMNS + c >= spec.selected {
                    first = Some(b);
                }
            }
        }
        order.push(row);
    }
    let bar = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
    tree.m(bar).h_align = Align::Center;
    let footer: Vec<NodeId> = spec
        .footer
        .iter()
        .map(|e| {
            let b = back_button(tree, bar, &e.title);
            page.key(b, &e.key);
            b
        })
        .collect();
    if !footer.is_empty() {
        order.push(footer.clone());
    }
    let first = first.or(last_enabled).or_else(|| order.iter().flatten().copied().find(|b| !matches!(tree.n(*b).kind, Kind::Button { disabled: true, .. })));
    page.back_key = spec.back_key.clone();
    Nav::attach(tree, root, Opts { first, has_back: spec.back_key.is_some(), no_grab: false, order });
    page
}

pub fn sample_list() -> ListSpec {
    let rows = (0..14).map(|i| Entry::new(&format!("row:{i}"), &format!("Part {}", i + 1)).value("£1,800", Role::Money).desc("Weight, engine drag").section(if i < 3 { "Fitted" } else { "For sale" }));
    ListSpec { title: "Car parts".into(), header: vec![("Slots 2 of 3".into(), Role::Ink), ("£4,200".into(), Role::Money)], rows: rows.collect(), footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), backdrop: true, ..Default::default() }
}

pub fn list_default_build(tree: &mut Tree) -> NodeId {
    list_page(tree, &sample_list()).root
}

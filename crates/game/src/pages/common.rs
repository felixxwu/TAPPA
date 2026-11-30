//! Shared page shapes: the house page frame, card-list pages built on it, and how a nav outcome becomes an intent.

use ui::layout::{Align, Kind, NodeId};
use ui::nav::{Nav, Opts, Outcome};
use ui::theme::{self, BoxStyle, Role};
use ui::Tree;

/// A built page: its root (the nav is attached there) and what each pressable widget means.
pub struct Page {
    pub root: NodeId,
    pub keys: Vec<(NodeId, String)>,
    pub back_key: Option<String>,
    pub carousel: Option<NodeId>,
}

/// What a nav outcome asks the host to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    None,
    Back,
    Press(String),
    Set(String, f32),
}

impl Page {
    pub fn new(root: NodeId) -> Page {
        Page { root, keys: vec![], back_key: None, carousel: None }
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

    /// Slides the card row so the focused card sits in the middle, as the carousel does.
    pub fn sync_carousel(&self, tree: &mut Tree) {
        let (Some(row), Some(f)) = (self.carousel, tree.focus) else { return };
        let cards = tree.n(row).children.clone();
        if let Some(i) = cards.iter().position(|&c| tree.is_ancestor_of(c, f)) {
            let x = carousel_x(i);
            tree.m(row).offsets = [x, CARD_VIEW_PAD, x, CARD_VIEW_PAD];
            for (j, &card) in cards.iter().enumerate() {
                tree.m(card).alpha = card_alpha(j == i);
            }
            tree.dirty_layout = true;
        }
    }
}

pub const CARD_W: f32 = 220.0;
pub const CARD_H: f32 = 308.0;
pub const CARD_STEP: f32 = CARD_W + 36.0;

/// The selected card is opaque; the others fade back (`card_carousel_unselected_alpha`).
fn card_alpha(selected: bool) -> f32 {
    if selected {
        1.0
    } else {
        0.5
    }
}

/// Three lines of body text, the fixed header slot every card page reserves so its cards sit at the same height.
/// `CardUI.CARD_ICON_INSET`: how far the icon sits in from the art slot's edges.
/// Godot's card scroll view is a little taller than the cards (room for its scrollbar), so the cards sit this far in.
const CARD_VIEW_PAD: f32 = 4.0;
const CARD_ICON_INSET: f32 = 0.22;
/// Godot's card pages span the whole screen width, so the carousel centres on x = 640.
const SCREEN_W: f32 = 1280.0;
const CARD_COL_SEP: f32 = 10.0;
const HEADER_SLOT_H: f32 = 60.0;

fn carousel_x(selected: usize) -> f32 {
    -CARD_W / 2.0 - selected as f32 * CARD_STEP
}

pub struct Frame {
    pub root: NodeId,
    pub body: NodeId,
    pub actions: NodeId,
}

/// `MenuPage`: a panel that hugs its content, centred, with the action buttons in a row under it.
pub fn frame(tree: &mut Tree, title: &str, width: Option<f32>, dim: bool, alpha: f32) -> Frame {
    frame_with(tree, title, width, dim, alpha, theme::PANEL_PAD, theme::MARGIN)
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

/// A `< Back` action button at the row height.
pub fn back_button(tree: &mut Tree, parent: NodeId, label: &str) -> NodeId {
    let b = tree.row_button(parent, &theme::caps(label));
    tree.m(b).min[1] = theme::MENU_ROW_H as f32;
    b
}

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub desc: String,
    pub extra: String,
    pub dim_extra: bool,
    /// An `icons/cards/` name drawn in the card's art slot (`generic` when empty).
    pub icon: String,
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
    pub fn icon(mut self, s: &str) -> Entry {
        self.icon = s.into();
        self
    }
    pub fn extra(mut self, s: &str, dim: bool) -> Entry {
        self.extra = s.into();
        self.dim_extra = dim;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct CardSpec {
    pub title: String,
    pub header: Vec<String>,
    pub entries: Vec<Entry>,
    pub selected: usize,
    /// The `< Back` action row button, with the key Back reports as; `None` for a page whose Back is the host's.
    pub back: Option<String>,
    pub back_key: Option<String>,
    /// Dim the game behind the page (the pause overlay's backdrop).
    pub backdrop: bool,
}

/// `CardUI.card_page` + `card_list`: a titled row of cards, one focusable title button each, with the cursor on `selected`.
pub fn card_page(tree: &mut Tree, spec: &CardSpec) -> Page {
    let f = frame_with(tree, &spec.title, Some(SCREEN_W), !spec.backdrop, 0.0, 0, 0);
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
    for h in &spec.header {
        let l = tree.label(slot, h, Role::Ink);
        if let Kind::Label { center, .. } = &mut tree.m(l).kind {
            *center = true;
        }
    }
    let view = tree.add(Some(f.body), Kind::Control);
    tree.m(view).min = [0.0, CARD_H + 2.0 * CARD_VIEW_PAD];
    let row = tree.add(Some(view), Kind::HBox { sep: CARD_STEP - CARD_W });
    tree.m(row).anchors = [0.5, 0.0, 0.5, 0.0];
    let mut buttons = vec![];
    for e in &spec.entries {
        let card = tree.add(Some(row), Kind::Panel);
        tree.m(card).min = [CARD_W, CARD_H];
        tree.m(card).alpha = card_alpha(buttons.len() == spec.selected);
        let col = tree.add(Some(card), Kind::VBox { sep: CARD_COL_SEP });
        let art = tree.add(Some(col), Kind::Control);
        tree.m(art).min = [0.0, 124.0];
        let icon = tree.add(Some(art), Kind::Icon { name: if e.icon.is_empty() { "generic".into() } else { e.icon.clone() } });
        tree.m(icon).anchors = [CARD_ICON_INSET, CARD_ICON_INSET * 0.8, 1.0 - CARD_ICON_INSET, 1.0 - CARD_ICON_INSET * 0.8];
        let b = tree.add(Some(col), Kind::Button { text: theme::caps(&e.title), disabled: false, mult: theme::TITLE });
        tree.m(b).wrap_text = true;
        tree.m(b).style = Some(BoxStyle::EMPTY);
        tree.m(b).focus_style = Some(BoxStyle::EMPTY);
        for (t, role) in [(&e.desc, Role::Dim), (&e.subtitle, Role::Dim), (&e.extra, if e.dim_extra { Role::Dim } else { Role::Gold })] {
            if !t.is_empty() {
                let l = tree.label(col, t, role);
                if let Kind::Label { center, .. } = &mut tree.m(l).kind {
                    *center = true;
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
    if let Some(label) = &spec.back {
        let b = back_button(tree, f.actions, label);
        page.key(b, "back");
        order.push(vec![b]);
        first = first.or(Some(b));
    }
    page.back_key = spec.back_key.clone();
    let has_back = spec.back.is_some() || spec.back_key.is_some();
    Nav::attach(tree, f.root, Opts { first, has_back, no_grab: false, order });
    let x = carousel_x(spec.selected.min(buttons.len().saturating_sub(1)));
    tree.m(row).offsets = [x, CARD_VIEW_PAD, x, CARD_VIEW_PAD];
    page
}

/// `SliderRow.build`: a panel (lit while its slider has the cursor) with the name over the value on the left and the slider over its end labels on the right.
#[allow(clippy::too_many_arguments)]
pub fn slider_row(tree: &mut Tree, parent: NodeId, name: &str, value: f32, min: f32, max: f32, step: f32, shown: &str, ends: (&str, &str)) -> (NodeId, NodeId) {
    let panel = tree.add(Some(parent), Kind::Panel);
    tree.m(panel).style = Some(theme::mark_panel_focused(false, 6));
    tree.m(panel).focus_style = Some(theme::mark_panel_focused(true, 6));
    let row = tree.add(Some(panel), Kind::HBox { sep: 16.0 });
    let names = tree.add(Some(row), Kind::VBox { sep: 2.0 });
    tree.m(names).min[0] = theme::px(130.0) as f32;
    tree.label(names, name, Role::Ink);
    let v = tree.label(names, shown, Role::Dim);
    let right = tree.add(Some(row), Kind::VBox { sep: 2.0 });
    tree.m(right).h_expand = true;
    tree.m(right).min[0] = theme::px(200.0) as f32;
    let s = tree.add(Some(right), Kind::Slider { value, min, max, step, editable: true });
    tree.m(s).min[1] = 20.0;
    let end = tree.add(Some(right), Kind::HBox { sep: 0.0 });
    let lo = tree.label(end, ends.0, Role::Dim);
    tree.m(lo).h_expand = true;
    tree.label(end, ends.1, Role::Dim);
    (s, v)
}

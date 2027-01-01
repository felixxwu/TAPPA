//! The page tree and its box-container layout for the subset the menus use, resolved to exact rectangles.

use crate::text::FontMetrics;
use crate::theme::{self, BoxStyle, Color};

pub type NodeId = usize;
pub type Vec2 = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> Vec2 {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p[0] >= self.x && p[0] < self.right() && p[1] >= self.y && p[1] < self.bottom()
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect::new(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    fn inset(&self, m: [f32; 4]) -> Rect {
        Rect::new(self.x + m[0], self.y + m[1], self.w - m[0] - m[2], self.h - m[1] - m[3])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Fill,
    Begin,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grow {
    Begin,
    End,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focus {
    None,
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Control,
    ColorRect,
    VBox { sep: f32 },
    HBox { sep: f32 },
    Margin([f32; 4]),
    Panel,
    Center,
    Scroll { follow_focus: bool, scroll_y: f32 },
    Label { text: String, mult: u32, wrap: bool, center: bool },
    Button { text: String, disabled: bool, mult: u32 },
    Slider { value: f32, min: f32, max: f32, step: f32, editable: bool },
    TextField { text: String, hint: &'static str },
    Layer,
    Icon { name: String },
    CarPreview { id: String, px: f32 },
    Sides { top: f32, bottom: f32 },
    Flow { sep: f32, dots: bool, clear_corner: bool },
    Split { sep: f32, stack_below: f32 },
    Tag { text: String },
    Chevron,
    Strip { stages: usize, done: usize, current: Option<usize>, next_icon: String },
    Slot { icon: String },
    Reel { left: f32, over: f32, bleed: f32, fade: f32 },
}

pub const NARROW_BELOW: f32 = 480.0;
const SHORT_BELOW: f32 = 600.0;
const SHORT_MIN_W: f32 = 900.0;

pub fn is_short(frame: Vec2) -> bool {
    frame[1] < SHORT_BELOW && frame[0] >= SHORT_MIN_W
}

pub fn side_margin(w: f32) -> f32 {
    (w * 0.0375).round().clamp(16.0, 48.0)
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub name: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub visible: bool,
    pub dying: bool,
    pub min: Vec2,
    pub max_w: f32,
    pub shrink_w: bool,
    pub centre_spare_h: bool,
    pub h_align: Align,
    pub v_align: Align,
    pub h_expand: bool,
    pub v_expand: bool,
    pub ratio: f32,
    pub anchors: [f32; 4],
    pub offsets: [f32; 4],
    pub grow: [Grow; 2],
    pub focus: Focus,
    pub skip_nav: bool,
    pub wrap_text: bool,
    pub style: Option<BoxStyle>,
    pub focus_style: Option<BoxStyle>,
    pub color: Color,
    pub alpha: f32,
    pub speed: [f32; 2],
    pub bleed: bool,
    pub rect: Rect,
}

impl Node {
    fn new(kind: Kind) -> Node {
        let color = match kind {
            Kind::ColorRect => theme::BLACK,
            _ => theme::INK,
        };
        Node {
            kind,
            name: String::new(),
            parent: None,
            children: vec![],
            visible: true,
            dying: false,
            min: [0.0; 2],
            max_w: f32::INFINITY,
            shrink_w: false,
            centre_spare_h: false,
            h_align: Align::Fill,
            v_align: Align::Fill,
            h_expand: false,
            v_expand: false,
            ratio: 1.0,
            anchors: [0.0; 4],
            offsets: [0.0; 4],
            grow: [Grow::End; 2],
            focus: Focus::None,
            skip_nav: false,
            wrap_text: false,
            style: None,
            focus_style: None,
            color,
            alpha: 1.0,
            speed: [0.0; 2],
            bleed: false,
            rect: Rect::default(),
        }
    }

    pub fn is_widget(&self) -> bool {
        matches!(self.kind, Kind::Button { .. } | Kind::Slider { .. } | Kind::TextField { .. })
    }

    pub fn disabled(&self) -> bool {
        match self.kind {
            Kind::Button { disabled, .. } => disabled,
            Kind::Slider { editable, .. } => !editable,
            _ => false,
        }
    }

    pub fn box_name(&self) -> String {
        match &self.kind {
            Kind::Label { text, .. } | Kind::Button { text, .. } | Kind::Tag { text, .. } => text.clone(),
            Kind::Control | Kind::Layer | Kind::Icon { .. } | Kind::CarPreview { .. } | Kind::Chevron | Kind::Strip { .. } | Kind::Slot { .. } | Kind::Reel { .. } => "Control".into(),
            Kind::Sides { .. } | Kind::Flow { .. } | Kind::Split { .. } => "Container".into(),
            Kind::ColorRect => "ColorRect".into(),
            Kind::VBox { .. } => "VBoxContainer".into(),
            Kind::HBox { .. } => "HBoxContainer".into(),
            Kind::Margin(_) => "MarginContainer".into(),
            Kind::Panel => "PanelContainer".into(),
            Kind::Center => "CenterContainer".into(),
            Kind::Scroll { .. } => "ScrollContainer".into(),
            Kind::Slider { .. } => "HSlider".into(),
            Kind::TextField { .. } => "LineEdit".into(),
        }
    }

    fn button_box(&self) -> BoxStyle {
        self.style.unwrap_or_else(|| theme::btn_box(theme::BLACK, false))
    }

    fn button_margins(&self) -> Vec2 {
        self.button_box().min_size()
    }

    pub(crate) fn button_lines(&self, text: &str, mult: u32, font: &FontMetrics) -> Vec<String> {
        let w = self.rect.w - self.button_margins()[0];
        if self.wrap_text && w > 0.0 {
            font.wrap(text, mult, w)
        } else {
            vec![text.to_string()]
        }
    }

    pub fn panel_style(&self) -> BoxStyle {
        self.style.unwrap_or_else(|| theme::panel_box(1.0, theme::PANEL_PAD))
    }
}

#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub focus: Option<NodeId>,
    pub editing: bool,
    pub modals: Vec<NodeId>,
    pub navs: Vec<crate::nav::Nav>,
    pub dirty_layout: bool,
    pub reveal_due: bool,
    pub corner: Vec2,
    pub narrow: bool,
    pub short: bool,
}

impl Tree {
    pub fn new() -> Tree {
        Tree::default()
    }

    pub fn add(&mut self, parent: Option<NodeId>, kind: Kind) -> NodeId {
        let id = self.nodes.len();
        let mut n = Node::new(kind);
        n.parent = parent;
        self.nodes.push(n);
        if let Some(p) = parent {
            self.nodes[p].children.push(id);
        }
        id
    }

    pub fn n(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }
    pub fn m(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id]
    }

    pub fn label(&mut self, parent: NodeId, text: &str, role: theme::Role) -> NodeId {
        let id = self.add(Some(parent), Kind::Label { text: theme::caps(text), mult: theme::BODY, wrap: false, center: false });
        self.m(id).color = theme::role_color(role);
        id
    }

    pub fn title(&mut self, parent: NodeId, text: &str) -> NodeId {
        let id = self.label(parent, text, theme::Role::Ink);
        if let Kind::Label { mult, center, .. } = &mut self.m(id).kind {
            *mult = theme::TITLE;
            *center = true;
        }
        id
    }

    pub fn button(&mut self, parent: NodeId, text: &str) -> NodeId {
        let id = self.add(Some(parent), Kind::Button { text: theme::caps(text), disabled: false, mult: theme::BODY });
        self.m(id).min = [theme::BUTTON_MIN_W as f32, theme::MENU_ROW_H as f32];
        id
    }

    pub fn row_button(&mut self, parent: NodeId, text: &str) -> NodeId {
        self.add(Some(parent), Kind::Button { text: text.to_string(), disabled: false, mult: theme::BODY })
    }

    pub fn set_text(&mut self, id: NodeId, new: &str) {
        match &mut self.m(id).kind {
            Kind::Label { text, .. } | Kind::Button { text, .. } | Kind::TextField { text, .. } => *text = new.to_string(),
            _ => {}
        }
    }

    pub fn set_visible(&mut self, id: NodeId, v: bool) {
        self.m(id).visible = v;
        if let Some(f) = self.focus {
            if !self.control_visible(f) {
                self.focus = None;
                self.editing = false;
            }
        }
    }

    pub fn queue_free(&mut self, id: NodeId) {
        self.m(id).dying = true;
        if let Some(f) = self.focus {
            if self.in_dying_subtree(f) {
                self.focus = None;
                self.editing = false;
            }
        }
    }

    pub fn modal_open(&self) -> Option<NodeId> {
        self.modals.iter().copied().find(|&m| !self.in_dying_subtree(m) && self.n(m).visible)
    }

    pub fn is_text_editing(&self) -> bool {
        self.editing && self.focus.is_some_and(|f| matches!(self.n(f).kind, Kind::TextField { .. }))
    }

    pub fn in_dying_subtree(&self, id: NodeId) -> bool {
        self.ancestors(id).any(|a| self.n(a).dying)
    }

    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(id), move |&i| self.n(i).parent)
    }

    pub fn is_ancestor_of(&self, anc: NodeId, id: NodeId) -> bool {
        id != anc && self.ancestors(id).any(|a| a == anc)
    }

    pub fn control_visible(&self, id: NodeId) -> bool {
        self.ancestors(id).all(|a| self.n(a).visible || matches!(self.n(a).kind, Kind::Layer))
    }

    pub fn on_screen(&self, id: NodeId) -> bool {
        self.ancestors(id).all(|a| self.n(a).visible)
    }

    pub fn descendants(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = vec![];
        let mut stack: Vec<NodeId> = self.n(root).children.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            out.push(i);
            stack.extend(self.n(i).children.iter().rev());
        }
        out
    }

    pub fn boxes(&self, root: NodeId) -> Vec<(String, Rect)> {
        let mut out = vec![];
        let mut stack = vec![root];
        while let Some(i) = stack.pop() {
            if !self.n(i).visible {
                continue;
            }
            out.push((self.n(i).box_name(), self.n(i).rect));
            stack.extend(self.n(i).children.iter().rev());
        }
        out
    }

    fn visible_children(&self, id: NodeId) -> Vec<NodeId> {
        self.n(id).children.iter().copied().filter(|&c| self.n(c).visible).collect()
    }

    pub fn min_size(&self, id: NodeId, font: &FontMetrics) -> Vec2 {
        let n = self.n(id);
        let kids = self.visible_children(id);
        let inner: Vec2 = match &n.kind {
            Kind::Control => {
                let mut need = 0.0f32;
                for &k in &kids {
                    let n = self.n(k);
                    let (a, o) = (n.anchors, n.offsets);
                    if a[1] == 0.0 && (a[3] == 0.0 || a[3] == 1.0) {
                        need = need.max(o[1] + self.min_size(k, font)[1] - o[3]);
                    }
                }
                [0.0, need]
            }
            Kind::ColorRect | Kind::Layer | Kind::Icon { .. } | Kind::CarPreview { .. } | Kind::Slider { .. } | Kind::TextField { .. } | Kind::Strip { .. } | Kind::Slot { .. } => [0.0; 2],
            Kind::Chevron => CHEVRON,
            Kind::Tag { text, .. } => crate::draw::tag_size(font, text),
            Kind::Sides { top, bottom } => {
                let c = self.largest_child(&kids, font);
                [c[0] + 2.0 * side_margin(n.rect.w), c[1] + top + bottom]
            }
            Kind::Flow { sep, clear_corner, .. } => [0.0, self.flow(&kids, n.rect, *sep, *clear_corner, font).1],
            Kind::Split { sep, stack_below } => {
                let stacked = n.rect.w < *stack_below;
                let axis = usize::from(stacked);
                let mut m = [0.0f32; 2];
                for &k in &kids {
                    let s = self.min_size(k, font);
                    m[axis] += s[axis];
                    m[1 - axis] = m[1 - axis].max(s[1 - axis]);
                }
                m[axis] += sep * kids.len().saturating_sub(1) as f32;
                m
            }
            Kind::VBox { sep } | Kind::HBox { sep } => {
                let vertical = matches!(n.kind, Kind::VBox { .. });
                let (a, c) = if vertical { (1, 0) } else { (0, 1) };
                let mut m = [0.0f32; 2];
                for &k in &kids {
                    let s = self.min_size(k, font);
                    m[a] += s[a];
                    m[c] = m[c].max(s[c]);
                }
                m[a] += sep * kids.len().saturating_sub(1) as f32;
                m
            }
            Kind::Reel { .. } => kids.first().map_or([0.0; 2], |&k| self.min_size(k, font)),
            Kind::Margin(mg) => add(self.largest_child(&kids, font), [mg[0] + mg[2], mg[1] + mg[3]]),
            Kind::Panel => add(self.largest_child(&kids, font), n.panel_style().min_size()),
            Kind::Center => self.largest_child(&kids, font),
            Kind::Scroll { .. } => [self.largest_child(&kids, font)[0], 0.0],
            Kind::Label { text, mult, wrap, .. } => {
                if *wrap {
                    let w = n.rect.w;
                    let lines = if w > 0.0 { font.wrap(text, *mult, w).len() } else { 1 };
                    [0.0, (font.height(*mult) + theme::LINE_SPACING) * lines as f32 - theme::LINE_SPACING]
                } else {
                    [font.width(text, *mult), font.height(*mult)]
                }
            }
            Kind::Button { text, mult, .. } => {
                let m = n.button_margins();
                if !kids.is_empty() {
                    let c = self.largest_child(&kids, font);
                    [c[0] + m[0], c[1] + m[1]]
                } else if n.wrap_text {
                    [m[0], font.height(*mult) * n.button_lines(text, *mult, font).len() as f32 + m[1]]
                } else {
                    [font.width(text, *mult) + m[0], font.height(*mult) + m[1]]
                }
            }
        };
        [inner[0].max(n.min[0]), inner[1].max(n.min[1])]
    }

    fn flow(&self, kids: &[NodeId], r: Rect, sep: f32, clear_corner: bool, font: &FontMetrics) -> (Vec<Rect>, f32) {
        let full = if r.w > 0.0 { r.w } else { f32::INFINITY };
        let beside = full - if clear_corner { self.corner[0] } else { 0.0 };
        let below = clear_corner && beside < CORNER_BESIDE_MIN;
        let w = if below { full } else { beside };
        let mut rects: Vec<Rect> = vec![];
        let (mut x, mut y, mut line_h, mut line_start) = (0.0f32, if below { self.corner[1] } else { 0.0 }, 0.0f32, 0);
        let settle = |rects: &mut Vec<Rect>, from: usize, line_h: f32| {
            for k in &mut rects[from..] {
                k.y += ((line_h - k.h) / 2.0).floor();
            }
        };
        for &k in kids {
            let n = self.n(k);
            let min = self.min_size(k, font);
            let (kw, kh) = match &n.kind {
                Kind::Label { text, mult, .. } => {
                    let kw = font.width(text, *mult).ceil().max(n.min[0]).min(w);
                    let lines = if kw < w && !self.narrow { 1 } else { font.wrap(text, *mult, w).len() };
                    (kw, (font.height(*mult) + theme::LINE_SPACING) * lines as f32 - theme::LINE_SPACING)
                }
                _ => (min[0].min(w), min[1]),
            };
            if x > 0.0 && x + kw > w {
                settle(&mut rects, line_start, line_h);
                (x, y, line_h, line_start) = (0.0, y + line_h + 2.0, 0.0, rects.len());
            }
            rects.push(Rect::new(r.x + x, r.y + y, kw, kh));
            x += kw + sep;
            line_h = line_h.max(kh);
        }
        settle(&mut rects, line_start, line_h);
        (rects, y + line_h)
    }

    fn largest_child(&self, kids: &[NodeId], font: &FontMetrics) -> Vec2 {
        kids.iter().fold([0.0; 2], |m, &k| {
            let s = self.min_size(k, font);
            [m[0].max(s[0]), m[1].max(s[1])]
        })
    }

    pub fn layout(&mut self, root: NodeId, area: Rect, font: &FontMetrics) {
        let resized = self.n(root).rect != area;
        self.place(root, area, font);
        if resized {
            self.settle(root, area, font);
        }
        let Some(f) = self.focus.filter(|&f| self.reveal_due && self.is_ancestor_of(root, f)) else { return };
        self.reveal_due = false;
        self.settle(root, area, font);
        if self.reveal(f) {
            self.place(root, area, font);
        }
    }

    fn settle(&mut self, root: NodeId, area: Rect, font: &FontMetrics) {
        for _ in 0..WRAP_SETTLE_PASSES {
            self.place(root, area, font);
        }
    }

    pub fn bleed_backdrops(&mut self, root: NodeId, screen: Rect) {
        let area = self.n(root).rect;
        for i in self.descendants(root).into_iter().filter(|&i| self.n(i).bleed).collect::<Vec<_>>() {
            let r = self.n(i).rect;
            let x0 = if r.x <= area.x { screen.x } else { r.x };
            let y0 = if r.y <= area.y { screen.y } else { r.y };
            let x1 = if r.right() >= area.right() { screen.right() } else { r.right() };
            let y1 = if r.bottom() >= area.bottom() { screen.bottom() } else { r.bottom() };
            self.m(i).rect = Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        for k in self.visible_children(root) {
            let n = self.n(k);
            if matches!(n.kind, Kind::ColorRect) && n.anchors == [0.0, 0.0, 1.0, 1.0] {
                self.m(k).rect = screen;
            }
        }
    }

    fn place(&mut self, id: NodeId, r: Rect, font: &FontMetrics) {
        self.m(id).rect = r;
        let kids = self.visible_children(id);
        match self.n(id).kind.clone() {
            Kind::Control | Kind::Layer => {
                for k in kids {
                    let kr = self.anchored(k, r, font);
                    self.place(k, kr, font);
                }
            }
            Kind::VBox { sep } => self.place_box(&kids, r, sep, true, font),
            Kind::HBox { sep } => self.place_box(&kids, r, sep, false, font),
            Kind::Margin(m) => self.fit_all(&kids, r.inset(m), font),
            Kind::Reel { left, over, bleed, .. } => {
                let pitch = r.h + 2.0 * bleed;
                let scroll = (over - left * pitch).round();
                for (i, k) in kids.into_iter().enumerate() {
                    let slot = [0.0, -1.0].get(i).copied().unwrap_or((i as f32) - 1.0);
                    let kr = self.fit(k, Rect { y: r.y + scroll + slot * pitch, ..r }, font);
                    self.place(k, kr, font);
                }
            }
            Kind::Sides { top, bottom } => {
                let m = side_margin(r.w);
                self.fit_all(&kids, r.inset([m, top, m, bottom]), font)
            }
            Kind::Flow { sep, clear_corner, .. } => {
                let (rects, h) = self.flow(&kids, r, sep, clear_corner, font);
                let down = ((r.h - h) / 2.0).max(0.0).floor();
                for (k, kr) in kids.into_iter().zip(rects) {
                    self.place(k, Rect { y: kr.y + down, ..kr }, font);
                }
            }
            Kind::Split { sep, stack_below } => self.place_box(&kids, r, sep, r.w < stack_below, font),
            Kind::Button { .. } => {
                let m = self.n(id).button_box().margin;
                self.fit_all(&kids, r.inset(m), font)
            }
            Kind::Panel => {
                let m = self.n(id).panel_style().margin;
                self.fit_all(&kids, r.inset(m), font)
            }
            Kind::Center => {
                for k in kids {
                    let s = self.min_size(k, font);
                    let w = if self.n(k).h_expand { r.w } else { s[0].min(r.w) };
                    let kr = Rect::new(r.x + ((r.w - w) / 2.0).floor(), r.y + ((r.h - s[1]) / 2.0).floor(), w, s[1]);
                    self.place(k, kr, font);
                }
            }
            Kind::Scroll { scroll_y, .. } => {
                for k in kids {
                    let s = self.min_size(k, font);
                    let h = r.h.max(s[1]);
                    let sy = scroll_y.clamp(0.0, (h - r.h).max(0.0));
                    if let Kind::Scroll { scroll_y, .. } = &mut self.m(id).kind {
                        *scroll_y = sy;
                    }
                    let bar = if s[1] > r.h { SCROLLBAR_W } else { 0.0 };
                    self.place(k, Rect::new(r.x, r.y - sy, (r.w - bar).max(s[0]), h), font);
                }
            }
            _ => {}
        }
    }

    fn fit_all(&mut self, kids: &[NodeId], r: Rect, font: &FontMetrics) {
        for &k in kids {
            let kr = self.fit(k, r, font);
            self.place(k, kr, font);
        }
    }

    fn fit(&self, k: NodeId, r: Rect, font: &FontMetrics) -> Rect {
        let n = self.n(k);
        let s = self.min_size(k, font);
        let axis = |start: f32, avail: f32, min: f32, a: Align| -> (f32, f32) {
            let size = if a == Align::Fill && n.shrink_w { avail } else if a == Align::Fill { avail.max(min) } else { min };
            let off = match a {
                Align::Center => (avail - size) / 2.0,
                Align::End => avail - size,
                _ => 0.0,
            };
            (start + off, size)
        };
        let (mut x, mut w) = axis(r.x, r.w, s[0], n.h_align);
        let (y, h) = axis(r.y, r.h, s[1], n.v_align);
        if w > n.max_w {
            let slack = w - n.max_w;
            x += match n.h_align {
                Align::Begin => 0.0,
                Align::End => slack,
                Align::Fill | Align::Center => slack / 2.0,
            };
            w = n.max_w;
        }
        Rect::new(x, y, w, h)
    }

    fn unscrolled_h(&self, id: NodeId, font: &FontMetrics) -> f32 {
        let scrolled: f32 = self.visible_children(id).into_iter().filter(|&k| matches!(self.n(k).kind, Kind::Scroll { .. })).map(|k| self.largest_child(&self.visible_children(k), font)[1]).sum();
        self.min_size(id, font)[1] + scrolled
    }

    fn anchored(&self, k: NodeId, parent: Rect, font: &FontMetrics) -> Rect {
        let n = self.n(k);
        let s = self.min_size(k, font);
        let (a, o) = (n.anchors, n.offsets);
        let (l, t) = (parent.x + parent.w * a[0] + o[0], parent.y + parent.h * a[1] + o[1]);
        let (rr, b) = (parent.x + parent.w * a[2] + o[2], parent.y + parent.h * a[3] + o[3]);
        let span = |lo: f32, hi: f32, min: f32, g: Grow| -> (f32, f32) {
            if hi - lo >= min {
                return (lo, hi - lo);
            }
            match g {
                Grow::End => (lo, min),
                Grow::Begin => (hi - min, min),
                Grow::Both => ((lo + hi) / 2.0 - min / 2.0, min),
            }
        };
        let (mut x, mut w) = if n.shrink_w { (l, (rr - l).max(0.0)) } else { span(l, rr, s[0], n.grow[0]) };
        let (mut y, mut h) = span(t, b, s[1], n.grow[1]);
        if n.centre_spare_h {
            let need = self.unscrolled_h(k, font).ceil();
            if need < h {
                y = (parent.y + (parent.h - need) / 2.0).floor().clamp(y, y + h - need);
                h = need;
            }
        }
        if w > n.max_w {
            x += (w - n.max_w) / 2.0;
            w = n.max_w;
        }
        Rect::new(x, y, w, h)
    }

    fn place_box(&mut self, kids: &[NodeId], r: Rect, sep: f32, vertical: bool, font: &FontMetrics) {
        let axis = if vertical { 1 } else { 0 };
        let mins: Vec<f32> = kids.iter().map(|&k| self.min_size(k, font)[axis]).collect();
        let expand: Vec<bool> = kids.iter().map(|&k| if vertical { self.n(k).v_expand } else { self.n(k).h_expand }).collect();
        let ratio: Vec<f32> = kids.iter().map(|&k| self.n(k).ratio).collect();
        let total = if vertical { r.h } else { r.w };
        let mut avail = total - sep * kids.len().saturating_sub(1) as f32;
        let mut ratio_sum = 0.0;
        for i in 0..kids.len() {
            if expand[i] {
                ratio_sum += ratio[i];
            } else {
                avail -= mins[i];
            }
        }
        let mut pinned = vec![false; kids.len()];
        loop {
            let mut done = true;
            for i in 0..kids.len() {
                if expand[i] && !pinned[i] && avail * ratio[i] / ratio_sum < mins[i] {
                    avail -= mins[i];
                    ratio_sum -= ratio[i];
                    pinned[i] = true;
                    done = false;
                }
            }
            if done {
                break;
            }
        }
        let mut at = if vertical { r.y } else { r.x };
        for (i, &k) in kids.iter().enumerate() {
            let size = if !expand[i] || pinned[i] { mins[i] } else { avail * ratio[i] / ratio_sum };
            let cell = if vertical { Rect::new(r.x, at, r.w, size) } else { Rect::new(at, r.y, size, r.h) };
            let mut kr = self.fit(k, cell, font);
            if vertical {
                kr.h = size.max(mins[i]);
            } else {
                kr.w = size.max(mins[i]);
            }
            self.place(k, kr, font);
            at += size + sep;
        }
    }

    pub fn full_rect(&mut self, id: NodeId) {
        self.m(id).anchors = [0.0, 0.0, 1.0, 1.0];
    }

    pub fn reveal(&mut self, id: NodeId) -> bool {
        let target = self.n(id).rect;
        let mut moved = false;
        let mut cur = self.n(id).parent;
        while let Some(s) = cur {
            if let Kind::Scroll { follow_focus: true, scroll_y } = self.n(s).kind {
                let view = self.n(s).rect;
                let (above, below) = self.surroundings(s, target);
                let mut delta = 0.0;
                for (top, bottom) in [
                    (target.y, below.min(target.y + view.h)),
                    (above.max(target.bottom() - view.h), target.bottom()),
                    (target.y, target.bottom()),
                ] {
                    delta = if top - delta < view.y {
                        top - view.y
                    } else if bottom - delta > view.bottom() {
                        bottom - view.bottom()
                    } else {
                        delta
                    };
                }
                if delta != 0.0 {
                    if let Kind::Scroll { scroll_y: sy, .. } = &mut self.m(s).kind {
                        *sy = (scroll_y + delta).max(0.0);
                    }
                    moved = true;
                }
            }
            cur = self.n(s).parent;
        }
        moved
    }

    fn surroundings(&self, scroll: NodeId, target: Rect) -> (f32, f32) {
        let content = self.visible_children(scroll).into_iter().map(|k| self.n(k).rect);
        let (top, bottom) = content.fold((target.y, target.bottom()), |(t, b), r| (t.min(r.y), b.max(r.bottom())));
        let stops = self.descendants(scroll).into_iter().filter(|&i| crate::nav::is_focusable(self, i)).map(|i| self.n(i).rect);
        stops.fold((top, bottom), |(above, below), r| {
            (if r.bottom() <= target.y { above.max(r.bottom()) } else { above }, if r.y >= target.bottom() { below.min(r.y) } else { below })
        })
    }
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] + b[0], a[1] + b[1]]
}

const CHEVRON: Vec2 = [36.0, 14.0];
const CORNER_BESIDE_MIN: f32 = 320.0;
pub const SCROLLBAR_W: f32 = 8.0;
const WRAP_SETTLE_PASSES: usize = 3;

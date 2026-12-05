//! Free roam's teleport page: a map of the whole level with a cursor. Arrows, D-pad and the left stick move the cursor,
//! the right stick and the mouse wheel zoom, Enter / A or Teleport here sends the car there, and a tap on the map moves
//! the cursor (a second tap on it teleports). The page is the title, an empty map area and two buttons; the host paints
//! the map image, cursor and car into the area (`MapView::image_quad`, `to_screen`).

use super::common::{back_button, Page};
use crate::world_systems::run::game::roam::TeleportMap;
use ui::nav::{Nav, Opts};
use ui::{theme, DrawList, FontMetrics, Kind, NodeId, Rect, Tree};

pub type V = [f32; 2];

/// The picture of the whole level covers this much more than the level, so its edge pixels are the outside colour.
pub const IMAGE_MARGIN: f32 = 1.1;
/// The narrowest view, in metres across the area's shorter side.
pub const MIN_SPAN_M: f32 = 120.0;
/// A press of an arrow moves the cursor this share of the view.
const STEP_SHARE: f32 = 0.05;
/// A full stick moves the cursor this share of the view a second, and zooms by e to the power of this a second.
const STICK_SHARE_S: f32 = 0.7;
const ZOOM_RATE_S: f32 = 1.6;
/// One wheel notch zooms by this.
const WHEEL_ZOOM: f32 = 0.85;
/// Sticks inside this count as centred.
const STICK_DEAD: f32 = 0.15;
/// The cursor is kept this share of the view in from its edges; past it the view follows.
const EDGE_SHARE: f32 = 0.1;
/// A tap within this many pixels of the cursor teleports.
pub const TAP_PX: f32 = 24.0;

pub const HERE: &str = "teleport_here";
pub const BACK: &str = "back";

/// What the teleport page is looking at and pointing to, kept across rebuilds while it stays up.
#[derive(Clone, Debug, PartialEq)]
pub struct MapView {
    pub map: TeleportMap,
    /// The middle of the view and the cursor, in metres.
    pub centre: V,
    pub cursor: V,
    /// Metres across the area's shorter side.
    pub span: f32,
    /// The empty node the map is painted into.
    pub area: NodeId,
    /// Left stick x and y, right stick y, as last read.
    pub stick: [f32; 3],
    /// A pointer drag that pans: where it began, the centre then, and whether it has moved past a tap.
    pub drag: Option<(V, V, bool)>,
}

impl MapView {
    /// The whole level in view, the cursor on the car.
    pub fn new(map: TeleportMap, area: NodeId) -> MapView {
        let span = map.size_m.max(MIN_SPAN_M);
        let cursor = map.car;
        MapView { map, centre: [0.0, 0.0], cursor, span, area, stick: [0.0; 3], drag: None }
    }

    fn half(&self) -> f32 {
        self.map.size_m * 0.5
    }

    /// The widest view: the level and its margin.
    fn max_span(&self) -> f32 {
        (self.map.size_m * IMAGE_MARGIN).max(MIN_SPAN_M)
    }

    /// Metres per pixel in area `r`.
    pub fn m_per_px(&self, r: Rect) -> f32 {
        self.span / r.w.min(r.h).max(1.0)
    }

    pub fn to_screen(&self, r: Rect, w: V) -> V {
        let s = self.m_per_px(r);
        [r.x + r.w * 0.5 + (w[0] - self.centre[0]) / s, r.y + r.h * 0.5 + (w[1] - self.centre[1]) / s]
    }

    pub fn to_world(&self, r: Rect, p: V) -> V {
        let s = self.m_per_px(r);
        [self.centre[0] + (p[0] - r.x - r.w * 0.5) * s, self.centre[1] + (p[1] - r.y - r.h * 0.5) * s]
    }

    /// For a level picture `texels` square covering `size_m × IMAGE_MARGIN`: texels per pixel, and the texel at the area's top-left.
    pub fn image_quad(&self, r: Rect, texels: f32) -> (f32, V) {
        let extent = self.map.size_m * IMAGE_MARGIN;
        let tl = self.to_world(r, [r.x, r.y]);
        let k = texels / extent.max(1.0);
        (self.m_per_px(r) * k, [(tl[0] + extent * 0.5) * k, (tl[1] + extent * 0.5) * k])
    }

    /// The cursor stays on the level, and the view keeps it in from the edges and stays over the picture.
    fn settle(&mut self, r: Rect) {
        let h = self.half();
        self.cursor = [self.cursor[0].clamp(-h, h), self.cursor[1].clamp(-h, h)];
        let s = self.m_per_px(r);
        let (hw, hh) = (r.w * 0.5 * s, r.h * 0.5 * s);
        for (k, half_view) in [(0, hw), (1, hh)] {
            let keep = half_view * (1.0 - 2.0 * EDGE_SHARE);
            let d = self.cursor[k] - self.centre[k];
            if d > keep {
                self.centre[k] = self.cursor[k] - keep;
            } else if d < -keep {
                self.centre[k] = self.cursor[k] + keep;
            }
            let room = (self.max_span() * 0.5 - half_view).max(0.0);
            self.centre[k] = self.centre[k].clamp(-room, room);
        }
    }

    /// An arrow press: `dir` is (-1, 0, 1) per axis, down the screen being +z.
    pub fn step(&mut self, r: Rect, dir: V) {
        let d = self.span * STEP_SHARE;
        self.cursor = [self.cursor[0] + dir[0] * d, self.cursor[1] + dir[1] * d];
        self.settle(r);
    }

    /// Zooms by `f` (under 1 in) around the cursor.
    pub fn zoom(&mut self, r: Rect, f: f32) {
        let span = (self.span * f).clamp(MIN_SPAN_M, self.max_span());
        let k = span / self.span;
        self.centre = [self.cursor[0] + (self.centre[0] - self.cursor[0]) * k, self.cursor[1] + (self.centre[1] - self.cursor[1]) * k];
        self.span = span;
        self.settle(r);
    }

    /// Wheel notches, positive away from the user (in).
    pub fn wheel(&mut self, r: Rect, notches: f32) {
        self.zoom(r, WHEEL_ZOOM.powf(notches));
    }

    /// One frame of the sticks: the left one moves the cursor, the right one zooms (pushed up, in).
    pub fn tick(&mut self, r: Rect, dt: f32) {
        let live = |v: f32| if v.abs() < STICK_DEAD { 0.0 } else { v };
        let [x, y, z] = self.stick.map(live);
        if x != 0.0 || y != 0.0 {
            let d = self.span * STICK_SHARE_S * dt;
            self.cursor = [self.cursor[0] + x * d, self.cursor[1] + y * d];
            self.settle(r);
        }
        if z != 0.0 {
            self.zoom(r, (z * ZOOM_RATE_S * dt).exp());
        }
    }

    /// A drag of the map by `delta` pixels from where it began at `from`.
    pub fn drag_to(&mut self, r: Rect, from: V, delta: V) {
        let s = self.m_per_px(r);
        let half_view = [r.w * 0.5 * s, r.h * 0.5 * s];
        let room = |k: usize| (self.max_span() * 0.5 - half_view[k]).max(0.0);
        self.centre = [(from[0] - delta[0] * s).clamp(-room(0), room(0)), (from[1] - delta[1] * s).clamp(-room(1), room(1))];
    }
}

/// The page: title, the map area, a hint and the Teleport here and Back buttons. Returns the page and the area node.
pub fn build(tree: &mut Tree, title: &str) -> (Page, NodeId) {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = theme::PANEL_DIM;
    let margin = tree.add(Some(root), Kind::Margin([24.0; 4]));
    tree.full_rect(margin);
    let col = tree.add(Some(margin), Kind::VBox { sep: 12.0 });
    let t = tree.add(Some(col), Kind::Label { text: theme::caps(title), mult: theme::TITLE, wrap: false, center: true });
    tree.m(t).color = theme::GOLD;
    let area = tree.add(Some(col), Kind::Control);
    tree.m(area).v_expand = true;
    let foot = tree.add(Some(col), Kind::HBox { sep: 12.0 });
    let hint = tree.add(Some(foot), Kind::Label { text: "Move: arrows / left stick   Zoom: right stick / wheel   Teleport: Enter / A".into(), mult: theme::BODY, wrap: false, center: false });
    tree.m(hint).h_expand = true;
    tree.m(hint).v_align = ui::layout::Align::Center;
    let mut page = Page::new(root);
    let here = back_button(tree, foot, "Teleport here");
    let back = back_button(tree, foot, "Back");
    page.key(here, HERE);
    page.key(back, BACK);
    page.back_key = Some(BACK.into());
    Nav::attach(tree, root, Opts { first: Some(here), has_back: true, no_grab: false, order: vec![vec![here, back]] });
    page.area = Some(area);
    (page, area)
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, "Teleport").0.root
}

/// Paints the map into area `r`: the level picture given to the UI image slot (`side` texels square; `None` while it is
/// still being painted), the car as a red marker pointing its way, the white cursor and a frame.
pub fn paint(v: &MapView, r: Rect, side: Option<u32>, font: &FontMetrics, out: &mut DrawList) {
    if r.w < 2.0 || r.h < 2.0 {
        return;
    }
    match side {
        Some(side) => {
            let (scale, from) = v.image_quad(r, side as f32);
            out.image_view(r, scale, from);
        }
        None => {
            out.solid(r, [0.08, 0.09, 0.1, 1.0]);
            let text = "Drawing the map...";
            let w = font.width(text, theme::BODY);
            out.shadowed_text(font, text, (r.x + (r.w - w) * 0.5).round(), (r.y + r.h * 0.5).round(), theme::BODY, theme::INK);
        }
    }
    let inside = |p: V| p[0] >= r.x && p[1] >= r.y && p[0] <= r.x + r.w && p[1] <= r.y + r.h;
    let car = v.to_screen(r, v.map.car);
    if inside(car) {
        let h = v.map.heading;
        let len = h[0].hypot(h[1]).max(1e-6);
        for (k, size) in [(0.0, 12.0), (9.0, 6.0)] {
            let c = [car[0] + h[0] / len * k, car[1] + h[1] / len * k];
            out.solid(Rect::new((c[0] - size * 0.5 - 2.0).round(), (c[1] - size * 0.5 - 2.0).round(), size + 4.0, size + 4.0), theme::BLACK);
            out.solid(Rect::new((c[0] - size * 0.5).round(), (c[1] - size * 0.5).round(), size, size), [0.95, 0.3, 0.2, 1.0]);
        }
    }
    let c = v.to_screen(r, v.cursor);
    let (x, y) = (c[0].round(), c[1].round());
    for (dx, dy, w, h) in [(-18.0, -2.0, 12.0, 4.0), (6.0, -2.0, 12.0, 4.0), (-2.0, -18.0, 4.0, 12.0), (-2.0, 6.0, 4.0, 12.0)] {
        out.solid(Rect::new(x + dx - 2.0, y + dy - 2.0, w + 4.0, h + 4.0), theme::BLACK);
        out.solid(Rect::new(x + dx, y + dy, w, h), [1.0; 4]);
    }
    for e in [Rect::new(r.x, r.y, r.w, 2.0), Rect::new(r.x, r.y + r.h - 2.0, r.w, 2.0), Rect::new(r.x, r.y, 2.0, r.h), Rect::new(r.x + r.w - 2.0, r.y, 2.0, r.h)] {
        out.solid(e, theme::INK_DIM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> (MapView, Rect) {
        (MapView::new(TeleportMap { size_m: 1000.0, car: [0.0, 0.0], heading: [0.0, -1.0] }, 0), Rect::new(100.0, 50.0, 800.0, 500.0))
    }

    #[test]
    fn screen_and_world_are_each_others_inverse() {
        let (mut v, r) = view();
        v.zoom(r, 0.3);
        let w = [123.0, -45.0];
        let back = v.to_world(r, v.to_screen(r, w));
        assert!((back[0] - w[0]).abs() < 1e-3 && (back[1] - w[1]).abs() < 1e-3);
    }

    #[test]
    fn zoom_stays_between_its_limits_and_the_cursor_on_the_level_and_in_view() {
        let (mut v, r) = view();
        v.zoom(r, 1e-6);
        assert_eq!(v.span, MIN_SPAN_M);
        v.zoom(r, 1e6);
        assert_eq!(v.span, 1000.0 * IMAGE_MARGIN);
        v.zoom(r, 0.2);
        for _ in 0..200 {
            v.step(r, [1.0, 1.0]);
        }
        assert_eq!(v.cursor, [500.0, 500.0], "held at the level's corner");
        let c = v.to_screen(r, v.cursor);
        assert!(r.contains(c), "the view followed it: {c:?}");
    }

    #[test]
    fn the_picture_quad_puts_the_level_centre_at_the_picture_centre() {
        let (v, r) = view();
        let (scale, from) = v.image_quad(r, 2048.0);
        let mid = v.to_screen(r, [0.0, 0.0]);
        let texel = [from[0] + (mid[0] - r.x) * scale, from[1] + (mid[1] - r.y) * scale];
        assert!((texel[0] - 1024.0).abs() < 0.5 && (texel[1] - 1024.0).abs() < 0.5, "{texel:?}");
    }
}

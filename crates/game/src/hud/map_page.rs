//! The full-screen level map's state and input: open or closed, pan and zoom, what a click or Accept picks (`level_map.gd` `_input`, `zoom_by`, `pick`).

use super::map::{MapView, V};

const CLICK_PX: f32 = 6.0;
const ZOOM_MAX: f32 = 20.0;
const PAN_SPEED_PX: f32 = 600.0;

/// The input the map reacts to, already told apart from driving keys; positions are logical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapInput {
    Toggle,
    Cancel,
    Accept,
    Wheel { dy: f32, at: V },
    Down(V),
    Move(V),
    Up(V),
    Zoom(f32),
    Pan(V),
    /// Two fingers moved from `from` to `to`: zoom by their spread, and the map point between them follows their midpoint.
    Pinch { from: [V; 2], to: [V; 2] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    Teleport(V),
    Shop(V),
}

/// Zoom for `dy` wheel notches; a touchpad scrolls in small fractions of one.
pub fn wheel_factor(dy: f32) -> f32 {
    1.2f32.powf(dy.clamp(-3.0, 3.0))
}

pub struct MapPage {
    pub open: bool,
    pub center: V,
    pub zoom: f32,
    pub cursor: Option<V>,
    /// Dev setting: picking empty ground teleports there.
    pub anywhere: bool,
    down: Option<V>,
    last: V,
}

impl Default for MapPage {
    fn default() -> Self {
        MapPage { open: false, center: [0.0; 2], zoom: 1.0, cursor: None, anywhere: false, down: None, last: [0.0; 2] }
    }
}

impl MapPage {
    pub fn view(&self, size: V, size_m: f32) -> MapView {
        MapView { size, center: self.center, zoom: self.zoom, size_m }
    }

    pub fn open_at(&mut self, car: V, size: V, size_m: f32) {
        self.open = true;
        self.center = car;
        self.zoom = self.zoom.max(self.view(size, size_m).fit_zoom());
    }

    pub fn zoom_by(&mut self, f: f32, at: V, size: V, size_m: f32) {
        let v = self.view(size, size_m);
        let w = v.to_world(at);
        self.zoom = (self.zoom * f).clamp(v.fit_zoom() * 0.5, ZOOM_MAX);
        self.center = [w[0] - (at[0] - size[0] / 2.0) / self.zoom, w[1] - (at[1] - size[1] / 2.0) / self.zoom];
    }

    /// Held pan keys or stick (`dir` up to unit length): slides the map at 600 px per second, like `level_map.gd`'s `_process`.
    pub fn pan_held(&mut self, dir: V, dt: f32) {
        if self.open && dir != [0.0; 2] {
            self.center = [self.center[0] + dir[0] * PAN_SPEED_PX * dt / self.zoom, self.center[1] + dir[1] * PAN_SPEED_PX * dt / self.zoom];
        }
    }

    pub fn pinch_by(&mut self, from: [V; 2], to: [V; 2], size: V, size_m: f32) {
        let gap = |p: [V; 2]| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]);
        let mid = |p: [V; 2]| [(p[0][0] + p[1][0]) / 2.0, (p[0][1] + p[1][1]) / 2.0];
        if gap(from) < 1.0 {
            return;
        }
        let v = self.view(size, size_m);
        let w = v.to_world(mid(from));
        let at = mid(to);
        self.zoom = (self.zoom * gap(to) / gap(from)).clamp(v.fit_zoom() * 0.5, ZOOM_MAX);
        self.center = [w[0] - (at[0] - size[0] / 2.0) / self.zoom, w[1] - (at[1] - size[1] / 2.0) / self.zoom];
        self.down = None;
    }

    /// What `s` picks: a found teleport point first, else a found shop, else (with `anywhere`) the ground.
    pub fn pick(&self, size: V, size_m: f32, teleports: &[V], shops: &[V], s: V) -> Option<Picked> {
        let v = self.view(size, size_m);
        v.hovered(teleports, s).map(Picked::Teleport).or_else(|| v.hovered(shops, s).map(Picked::Shop)).or_else(|| self.anywhere.then(|| Picked::Teleport(v.to_world(s))))
    }

    /// Applies one input to an open map; returns what a click or Accept picked.
    pub fn input(&mut self, ev: MapInput, size: V, size_m: f32, teleports: &[V], shops: &[V]) -> Option<Picked> {
        let mid = [size[0] / 2.0, size[1] / 2.0];
        match ev {
            MapInput::Toggle | MapInput::Cancel => self.open = false,
            MapInput::Wheel { dy, at } => {
                // A mouse that has not moved yet reports a spot off the screen.
                let at = if at[0] < 0.0 || at[1] < 0.0 { mid } else { at };
                self.zoom_by(wheel_factor(dy), at, size, size_m)
            }
            MapInput::Zoom(f) => self.zoom_by(f, mid, size, size_m),
            MapInput::Pinch { from, to } => self.pinch_by(from, to, size, size_m),
            MapInput::Pan(d) => {
                self.center = [self.center[0] + d[0] / self.zoom, self.center[1] + d[1] / self.zoom];
            }
            MapInput::Down(p) if super::chrome::map_close(size).contains(p) => self.open = false,
            MapInput::Down(p) => {
                self.down = Some(p);
                self.last = p;
            }
            MapInput::Move(p) => {
                self.cursor = Some(p);
                if self.down.is_some() {
                    self.center = [self.center[0] - (p[0] - self.last[0]) / self.zoom, self.center[1] - (p[1] - self.last[1]) / self.zoom];
                }
                self.last = p;
            }
            MapInput::Up(p) => {
                let click = self.down.take().is_some_and(|d| (d[0] - p[0]).hypot(d[1] - p[1]) < CLICK_PX);
                if click {
                    return self.pick(size, size_m, teleports, shops, p);
                }
            }
            MapInput::Accept => {
                self.cursor = None;
                return self.pick(size, size_m, teleports, shops, mid);
            }
        }
        None
    }
}

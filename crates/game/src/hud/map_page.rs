//! The full-screen level map's state and input: open or closed, pan and zoom, and where the pointer aims to teleport.

use super::map::{MapView, V};

const CLICK_PX: f32 = 6.0;
const ZOOM_MAX: f32 = 20.0;
const STICK_DEAD: f32 = 0.15;
const ZOOM_RATE_S: f32 = 1.6;
pub const PAN_SPEED_PX: f32 = 600.0;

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
    Pinch { from: [V; 2], to: [V; 2] },
}

pub fn wheel_factor(dy: f32) -> f32 {
    1.2f32.powf(dy.clamp(-3.0, 3.0))
}

struct Press {
    at: V,
    dragged: bool,
}

impl Press {
    fn moved_to(&mut self, p: V) {
        self.dragged |= (self.at[0] - p[0]).hypot(self.at[1] - p[1]) >= CLICK_PX;
    }
}

pub struct MapPage {
    pub open: bool,
    pub center: V,
    pub zoom: f32,
    pub cursor: Option<V>,
    pub anywhere: bool,
    down: Option<Press>,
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
        self.down = None;
        self.cursor = None;
        self.center = car;
        self.zoom = self.zoom.max(self.view(size, size_m).fit_zoom());
    }

    pub fn zoom_by(&mut self, f: f32, at: V, size: V, size_m: f32) {
        let v = self.view(size, size_m);
        let w = v.to_world(at);
        self.zoom = (self.zoom * f).clamp(v.fit_zoom() * 0.5, ZOOM_MAX);
        self.center = [w[0] - (at[0] - size[0] / 2.0) / self.zoom, w[1] - (at[1] - size[1] / 2.0) / self.zoom];
    }

    pub fn pan_held(&mut self, dir: V, dt: f32) {
        if self.open && dir != [0.0; 2] {
            self.cursor = None;
            self.center = [self.center[0] + dir[0] * PAN_SPEED_PX * dt / self.zoom, self.center[1] + dir[1] * PAN_SPEED_PX * dt / self.zoom];
        }
    }

    pub fn zoom_held(&mut self, dir: f32, dt: f32, size: V, size_m: f32) {
        if !self.open || dir.abs() < STICK_DEAD {
            return;
        }
        self.cursor = None;
        self.zoom_by((dir * ZOOM_RATE_S * dt).exp(), [size[0] / 2.0, size[1] / 2.0], size, size_m);
    }

    pub fn pinch_by(&mut self, from: [V; 2], to: [V; 2], size: V, size_m: f32) {
        self.down = None;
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
    }

    pub fn aim(&self, size: V) -> V {
        self.cursor.unwrap_or([size[0] / 2.0, size[1] / 2.0])
    }

    pub fn input(&mut self, ev: MapInput, size: V, size_m: f32) -> Option<V> {
        let mid = [size[0] / 2.0, size[1] / 2.0];
        match ev {
            MapInput::Toggle | MapInput::Cancel => self.open = false,
            MapInput::Wheel { dy, at } => {
                let at = if at[0] < 0.0 || at[1] < 0.0 { mid } else { at };
                self.zoom_by(wheel_factor(dy), at, size, size_m)
            }
            MapInput::Zoom(f) => self.zoom_by(f, mid, size, size_m),
            MapInput::Pinch { from, to } => self.pinch_by(from, to, size, size_m),
            MapInput::Down(p) if super::chrome::map_close(size).contains(p) => self.open = false,
            MapInput::Down(p) if super::chrome::on_map_bars(size, p) => {}
            MapInput::Down(p) => {
                self.down = Some(Press { at: p, dragged: false });
                self.last = p;
            }
            MapInput::Move(p) => {
                self.cursor = Some(p);
                if let Some(press) = &mut self.down {
                    press.moved_to(p);
                    self.center = [self.center[0] - (p[0] - self.last[0]) / self.zoom, self.center[1] - (p[1] - self.last[1]) / self.zoom];
                }
                self.last = p;
            }
            MapInput::Up(p) => {
                let mut press = self.down.take()?;
                press.moved_to(p);
                return (!press.dragged).then(|| self.view(size, size_m).to_world(p));
            }
            MapInput::Accept => {
                return Some(self.view(size, size_m).to_world(self.aim(size)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: V = [1280.0, 720.0];
    const SIZE_M: f32 = 2000.0;

    fn open() -> MapPage {
        let mut p = MapPage::default();
        p.open_at([100.0, 200.0], SIZE, SIZE_M);
        p
    }

    #[test]
    fn reopening_the_map_drops_a_drag_whose_release_was_lost() {
        let mut p = open();
        p.input(MapInput::Down([100.0, 100.0]), SIZE, SIZE_M);
        p.input(MapInput::Toggle, SIZE, SIZE_M);
        p.open_at([100.0, 200.0], SIZE, SIZE_M);
        p.input(MapInput::Move([300.0, 300.0]), SIZE, SIZE_M);
        assert_eq!(p.center, [100.0, 200.0]);
    }

    #[test]
    fn reopening_or_steering_with_stick_or_keys_aims_at_the_centre_again() {
        let aim_after = |act: fn(&mut MapPage)| {
            let mut p = open();
            p.input(MapInput::Move([100.0, 100.0]), SIZE, SIZE_M);
            act(&mut p);
            p.aim(SIZE)
        };
        let mid = [SIZE[0] / 2.0, SIZE[1] / 2.0];
        assert_eq!(aim_after(|p| p.open_at([0.0, 0.0], SIZE, SIZE_M)), mid);
        assert_eq!(aim_after(|p| p.pan_held([1.0, 0.0], 0.1)), mid);
        assert_eq!(aim_after(|p| p.zoom_held(1.0, 0.1, SIZE, SIZE_M)), mid);
        assert_eq!(aim_after(|p| p.pan_held([0.0, 0.0], 0.1)), [100.0, 100.0]);
        assert_eq!(aim_after(|p| p.zoom_held(0.05, 0.1, SIZE, SIZE_M)), [100.0, 100.0]);
    }

    #[test]
    fn screen_and_world_are_each_others_inverse() {
        let mut p = open();
        p.zoom_by(2.0, [400.0, 300.0], SIZE, SIZE_M);
        let v = p.view(SIZE, SIZE_M);
        let w = [123.0, -45.0];
        let back = v.to_world(v.to_screen(w));
        assert!((back[0] - w[0]).abs() < 1e-3 && (back[1] - w[1]).abs() < 1e-3);
    }

    #[test]
    fn zoom_keeps_the_world_under_the_pointer_and_stays_within_its_limits() {
        let mut p = open();
        let at = [900.0, 180.0];
        let before = p.view(SIZE, SIZE_M).to_world(at);
        p.zoom_by(2.0, at, SIZE, SIZE_M);
        let after = p.view(SIZE, SIZE_M).to_world(at);
        assert!((before[0] - after[0]).abs() < 1e-3 && (before[1] - after[1]).abs() < 1e-3);
        let fit = p.view(SIZE, SIZE_M).fit_zoom();
        p.zoom_by(1e-6, at, SIZE, SIZE_M);
        assert_eq!(p.zoom, fit * 0.5);
        p.zoom_by(1e6, at, SIZE, SIZE_M);
        assert_eq!(p.zoom, ZOOM_MAX);
    }

    #[test]
    fn held_panning_slides_the_map_at_six_hundred_pixels_a_second() {
        let mut p = open();
        let z = p.zoom;
        p.pan_held([1.0, 0.0], 0.5);
        assert!((p.center[0] - (100.0 + PAN_SPEED_PX * 0.5 / z)).abs() < 1e-3);
        p.pan_held([0.0, 1.0], 0.25);
        assert!((p.center[1] - (200.0 + PAN_SPEED_PX * 0.25 / z)).abs() < 1e-3);
    }

    #[test]
    fn the_right_stick_zooms_in_when_pushed_up() {
        for (dir, expect_in) in [(1.0, true), (-1.0, false)] {
            let mut p = open();
            let z = p.zoom;
            p.zoom_held(dir, 0.5, SIZE, SIZE_M);
            assert_eq!(p.zoom > z, expect_in, "direction {dir}");
        }
        let mut p = open();
        let z = p.zoom;
        p.zoom_held(0.05, 1.0, SIZE, SIZE_M);
        assert_eq!(p.zoom, z);
    }

    #[test]
    fn pinch_zooms_by_the_finger_spread_around_their_midpoint() {
        let mut p = open();
        let v = p.view(SIZE, SIZE_M);
        let from = [[400.0, 300.0], [600.0, 300.0]];
        let to = [[300.0, 250.0], [700.0, 250.0]];
        let w = v.to_world([500.0, 300.0]);
        let z = p.zoom;
        p.pinch_by(from, to, SIZE, SIZE_M);
        assert!((p.zoom - z * 2.0).abs() < 1e-4);
        let at = p.view(SIZE, SIZE_M).to_world([500.0, 250.0]);
        assert!((at[0] - w[0]).abs() < 1e-3 && (at[1] - w[1]).abs() < 1e-3);
    }

    #[test]
    fn a_click_or_accept_returns_the_world_spot_under_the_pointer_or_the_centre() {
        let mut p = open();
        let v = p.view(SIZE, SIZE_M);
        p.input(MapInput::Move([300.0, 200.0]), SIZE, SIZE_M);
        p.input(MapInput::Down([300.0, 200.0]), SIZE, SIZE_M);
        let hit = p.input(MapInput::Up([301.0, 200.0]), SIZE, SIZE_M).expect("a click asks to teleport");
        let w = v.to_world([301.0, 200.0]);
        assert!((hit[0] - w[0]).abs() < 1e-3 && (hit[1] - w[1]).abs() < 1e-3);
        let accept = p.input(MapInput::Accept, SIZE, SIZE_M).expect("accept asks to teleport");
        let w = v.to_world([300.0, 200.0]);
        assert!((accept[0] - w[0]).abs() < 1e-3 && (accept[1] - w[1]).abs() < 1e-3);
        let mut fresh = open();
        let w = fresh.view(SIZE, SIZE_M).to_world([SIZE[0] / 2.0, SIZE[1] / 2.0]);
        let accept = fresh.input(MapInput::Accept, SIZE, SIZE_M).expect("the centre aims by default");
        assert!((accept[0] - w[0]).abs() < 1e-3 && (accept[1] - w[1]).abs() < 1e-3);
    }

    #[test]
    fn dragging_pans_without_teleporting_and_the_back_button_closes() {
        let mut p = open();
        let before = p.center;
        p.input(MapInput::Move([400.0, 300.0]), SIZE, SIZE_M);
        p.input(MapInput::Down([400.0, 300.0]), SIZE, SIZE_M);
        p.input(MapInput::Move([380.0, 300.0]), SIZE, SIZE_M);
        assert_eq!(p.input(MapInput::Up([380.0, 300.0]), SIZE, SIZE_M), None);
        assert!(p.center[0] > before[0]);
        let c = super::super::chrome::map_close(SIZE);
        p.input(MapInput::Down([c.x + 5.0, c.y + 5.0]), SIZE, SIZE_M);
        assert!(!p.open);
    }

    #[test]
    fn a_press_on_the_bars_never_teleports() {
        for y in [20.0, SIZE[1] - 20.0] {
            let mut p = open();
            assert_eq!(p.input(MapInput::Down([900.0, y]), SIZE, SIZE_M), None);
            assert_eq!(p.input(MapInput::Up([900.0, y]), SIZE, SIZE_M), None);
            assert!(p.open);
        }
    }

    #[test]
    fn a_drag_let_go_where_it_began_does_not_teleport() {
        let mut p = open();
        p.input(MapInput::Down([400.0, 300.0]), SIZE, SIZE_M);
        p.input(MapInput::Move([700.0, 300.0]), SIZE, SIZE_M);
        p.input(MapInput::Move([401.0, 300.0]), SIZE, SIZE_M);
        assert_eq!(p.input(MapInput::Up([401.0, 300.0]), SIZE, SIZE_M), None);
        p.input(MapInput::Down([400.0, 300.0]), SIZE, SIZE_M);
        p.input(MapInput::Move([402.0, 300.0]), SIZE, SIZE_M);
        assert!(p.input(MapInput::Up([402.0, 300.0]), SIZE, SIZE_M).is_some(), "a slightly shaky click still counts");
    }

    #[test]
    fn toggle_and_cancel_close_the_map() {
        for ev in [MapInput::Toggle, MapInput::Cancel] {
            let mut p = open();
            p.input(ev, SIZE, SIZE_M);
            assert!(!p.open);
        }
    }
}

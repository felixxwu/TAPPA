//! The round heading-up minimap's bookkeeping: where it sits, when its picture is redrawn and what the shader is told each frame (`level_minimap.gd`).

use super::map::V;

pub const REACH: f32 = 1.1;

#[derive(Clone, Copy, Debug)]
pub struct MinimapCfg {
    pub size_frac: f32,
    pub view_m: f32,
    pub tilt: f32,
    pub car_y: f32,
    pub texture_px: i32,
    pub redraw_move_m: f32,
    pub route_move_m: f32,
    /// Whether delivery points and shops are marked on the picture.
    pub marks: bool,
}

impl Default for MinimapCfg {
    fn default() -> Self {
        MinimapCfg { size_frac: 0.3, view_m: 400.0, tilt: 0.5, car_y: 0.68, texture_px: 1024, redraw_move_m: 20.0, route_move_m: 50.0, marks: true }
    }
}

/// Bottom-left square (x, y, w, h) with no touch controls in the way; `gap` is the house font size.
pub fn home_rect(screen: V, size_frac: f32, gap: f32) -> [f32; 4] {
    let d = (screen[0].min(screen[1]) * size_frac).round();
    [gap, screen[1] - gap - d, d, d]
}

/// What the shader needs this frame; `redraw` means the north-up picture must be painted again, with `xf` = (scale, origin_x, origin_y)
/// taking world spots to texture pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub redraw: bool,
    pub car_uv: V,
    pub pic_m: f32,
    pub turn: f32,
    pub car_depth: f32,
    pub xf: [f32; 3],
}

/// Where ground direction `dir` points on a minimap turned by `turn`.
pub fn on_map(dir: V, turn: f32) -> V {
    let (s, c) = turn.sin_cos();
    [c * dir[0] + s * dir[1], c * dir[1] - s * dir[0]]
}

#[derive(Default)]
pub struct Minimap {
    drawn_at: Option<V>,
    pic_m: f32,
    route_at: Option<V>,
    route_to: String,
    pub route_stale: bool,
}

fn dist(a: V, b: V) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

impl Minimap {
    /// Decides whether the sat-nav line must be worked out again (the target changed, or the car moved `route_move_m`).
    pub fn route_due(&mut self, cfg: &MinimapCfg, pos: V, to: &str) -> bool {
        if to.is_empty() {
            let had = self.route_at.is_some();
            self.route_at = None;
            self.route_to.clear();
            return had;
        }
        if to == self.route_to && self.route_at.is_some_and(|a| dist(pos, a) < cfg.route_move_m) {
            return false;
        }
        self.route_at = Some(pos);
        self.route_to = to.to_string();
        true
    }

    /// `fwd` is the heading on the ground plane that the map turns to put at the top; `route_changed` is `route_due`'s answer for this frame.
    pub fn refresh(&mut self, cfg: &MinimapCfg, pos: V, fwd: V, route_changed: bool) -> Frame {
        let m = cfg.tilt;
        let car_depth = cfg.car_y / (m + (1.0 - m) * cfg.car_y);
        let turn = std::f32::consts::FRAC_PI_2 + fwd[1].atan2(fwd[0]);
        if let (false, Some(at)) = (route_changed, self.drawn_at) {
            if dist(pos, at) < cfg.redraw_move_m {
                let car_uv = [0.5 + (pos[0] - at[0]) / self.pic_m, 0.5 + (pos[1] - at[1]) / self.pic_m];
                return Frame { redraw: false, car_uv, pic_m: self.pic_m, turn, car_depth, xf: self.xf(cfg, at) };
            }
        }
        self.drawn_at = Some(pos);
        self.pic_m = 2.0 * (REACH * cfg.view_m + cfg.redraw_move_m);
        Frame { redraw: true, car_uv: [0.5, 0.5], pic_m: self.pic_m, turn, car_depth, xf: self.xf(cfg, pos) }
    }

    fn xf(&self, cfg: &MinimapCfg, at: V) -> [f32; 3] {
        let px = cfg.texture_px as f32;
        let zm = px / self.pic_m;
        [zm, px * 0.5 - at[0] * zm, px * 0.5 - at[1] * zm]
    }
}

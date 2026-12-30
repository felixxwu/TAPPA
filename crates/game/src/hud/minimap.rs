//! The round heading-up minimap's bookkeeping: where it sits, when its picture is redrawn and what the shader is told each frame.

use super::map::V;
use std::sync::OnceLock;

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
}

impl Default for MinimapCfg {
    fn default() -> Self {
        static DEFAULT: OnceLock<MinimapCfg> = OnceLock::new();
        *DEFAULT.get_or_init(|| {
            let c = config::Config::defaults();
            let f = |k: &str| c.f64(k) as f32;
            MinimapCfg { size_frac: f("level_minimap_size_frac"), view_m: f("level_minimap_view_m"), tilt: f("level_minimap_tilt"), car_y: f("level_minimap_car_y"), texture_px: c.i64("level_minimap_texture_px") as i32, redraw_move_m: f("level_minimap_redraw_move_m"), route_move_m: f("level_minimap_route_move_m") }
        })
    }
}

impl MinimapCfg {
    pub fn car_depth(&self) -> f32 {
        self.car_y / (self.tilt + (1.0 - self.tilt) * self.car_y)
    }
}

pub const UPRIGHT_MARGIN: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Round,
    Square,
}

pub fn upright(screen: V) -> bool {
    screen[1] > screen[0]
}

pub fn shape(screen: V) -> Shape {
    if upright(screen) { Shape::Square } else { Shape::Round }
}

pub fn home_rect(screen: V, size_frac: f32, gap: f32) -> [f32; 4] {
    let d = (screen[0].min(screen[1]) * size_frac).round();
    if upright(screen) { [UPRIGHT_MARGIN, UPRIGHT_MARGIN, d, d] } else { [gap, screen[1] - gap - d, d, d] }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub redraw: bool,
    pub car_uv: V,
    pub pic_m: f32,
    pub turn: f32,
    pub car_depth: f32,
    pub xf: [f32; 3],
}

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
}

fn dist(a: V, b: V) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

impl Minimap {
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

    pub fn refresh(&mut self, cfg: &MinimapCfg, pos: V, fwd: V, route_changed: bool) -> Frame {
        let car_depth = cfg.car_depth();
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

pub fn clear_of(screen: V, size_frac: f32, gap: f32) -> f32 {
    if !upright(screen) {
        return 0.0;
    }
    let [_, y, _, h] = home_rect(screen, size_frac, gap);
    y + h + gap
}

pub fn lift(screen: V, band_lift: f32) -> f32 {
    if upright(screen) { 0.0 } else { band_lift }
}

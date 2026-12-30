//! On-screen touch controls: the six schemes' layouts, per-finger ownership, the steering slider and tilt, and the buttons' painting.

use crate::hud::{dash, dial, minimap};
use config::Config;
use std::collections::HashMap;
use ui::{theme, DrawList, FontMetrics, Rect};

pub const SETTING_KEY: &str = "mobile_control_scheme";
pub const DEFAULT_SCHEME: i64 = SCHEME_BUTTONS_GAS_BRAKE;
pub const SCHEME_SLIDER_GAS_BRAKE: i64 = 0;
pub const SCHEME_BUTTONS_GAS_BRAKE: i64 = 1;
pub const SCHEME_SLIDER_BRAKE_AUTO: i64 = 2;
pub const SCHEME_BUTTONS_BRAKE_AUTO: i64 = 3;
pub const SCHEME_SIMPLE_LR_AUTO: i64 = 4;
pub const SCHEME_TILT_GAS_BRAKE: i64 = 5;
pub const SCHEME_COUNT: i64 = 6;

const BUTTON_SHRINK: f32 = 0.16;
const MIN_NITROUS_W: f32 = 8.0;
const G: f32 = 9.80665;
const HELD_TINT: [f32; 4] = [1.0, 1.0, 1.0, 0.10];

pub fn scheme_from_setting(v: Option<&serde_json::Value>) -> i64 {
    v.and_then(serde_json::Value::as_i64).map_or(DEFAULT_SCHEME, |s| s.clamp(0, SCHEME_COUNT - 1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    Gas,
    Brake,
    Nitrous,
    SteerLeft,
    SteerRight,
    SimpleLeft,
    SimpleRight,
}

impl Region {
    fn label(self) -> &'static str {
        match self {
            Region::Gas => "GAS",
            Region::Brake => "BRAKE",
            Region::Nitrous => "NOS",
            Region::SteerLeft | Region::SimpleLeft => "<",
            Region::SteerRight | Region::SimpleRight => ">",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub pedal_band_frac: f32,
    pub steer_width_frac: f32,
    pub steer_max_px: f32,
    pub tilt_sensitivity: f32,
    pub tilt_deadzone: f32,
    pub tilt_invert: bool,
}

impl Params {
    pub fn from_config(c: &Config) -> Params {
        Params {
            pedal_band_frac: c.f64("mobile_pedal_band_frac") as f32,
            steer_width_frac: c.f64("mobile_steer_width_frac") as f32,
            steer_max_px: c.f64("mobile_steer_max_px") as f32,
            tilt_sensitivity: c.f64("tilt_sensitivity") as f32,
            tilt_deadzone: c.f64("tilt_deadzone") as f32,
            tilt_invert: c.bool("tilt_invert"),
        }
    }
}

fn has_slider(s: i64) -> bool {
    s == SCHEME_SLIDER_GAS_BRAKE || s == SCHEME_SLIDER_BRAKE_AUTO
}
fn has_steer_buttons(s: i64) -> bool {
    s == SCHEME_BUTTONS_GAS_BRAKE || s == SCHEME_BUTTONS_BRAKE_AUTO
}
fn is_simple(s: i64) -> bool {
    s == SCHEME_SIMPLE_LR_AUTO
}
fn is_tilt(s: i64) -> bool {
    s == SCHEME_TILT_GAS_BRAKE
}
fn is_auto_gas(s: i64) -> bool {
    matches!(s, SCHEME_SLIDER_BRAKE_AUTO | SCHEME_BUTTONS_BRAKE_AUTO | SCHEME_SIMPLE_LR_AUTO)
}
fn has_gas_button(s: i64) -> bool {
    matches!(s, SCHEME_SLIDER_GAS_BRAKE | SCHEME_BUTTONS_GAS_BRAKE | SCHEME_TILT_GAS_BRAKE)
}
fn has_brake_button(s: i64) -> bool {
    !is_simple(s)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slider {
    pub rect: Rect,
    pub thumb_w: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub rects: Vec<(Region, Rect)>,
    pub slider: Option<Slider>,
    pub deck: Option<Rect>,
}

impl Layout {
    pub fn rect(&self, r: Region) -> Option<Rect> {
        self.rects.iter().find(|(g, _)| *g == r).map(|(_, rect)| *rect)
    }

    pub fn region_at(&self, p: [f32; 2]) -> Option<Region> {
        use Region::*;
        [Nitrous, Gas, Brake, SteerLeft, SteerRight, SimpleLeft, SimpleRight].into_iter().find(|r| self.rect(*r).is_some_and(|rc| rc.contains(p)))
    }

    pub fn owns(&self, p: [f32; 2]) -> bool {
        self.slider.is_some_and(|s| s.rect.contains(p)) || self.region_at(p).is_some()
    }

    pub fn button_rects(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = self.slider.iter().map(|s| s.rect).collect();
        out.extend(self.rects.iter().filter(|(r, _)| !matches!(r, Region::SimpleLeft | Region::SimpleRight)).map(|(_, rc)| *rc));
        out
    }
}

pub fn compute_layout(scheme: i64, screen: [f32; 2], nitrous: bool, p: &Params) -> Layout {
    if screen[1] > screen[0] {
        return portrait_layout(scheme, screen, nitrous, p);
    }
    let [w, h] = screen;
    let mut l = Layout::default();
    let band_h = h * 0.20;
    let btn_w = (w * 0.26).clamp(60.0, 260.0);
    let bx = w - btn_w;
    let pedal_h = h * p.pedal_band_frac;
    let (gas, brake) = (has_gas_button(scheme), has_brake_button(scheme));
    if brake && gas {
        let half = pedal_h * 0.5;
        l.rects.push((Region::Brake, Rect::new(bx, h - half, btn_w, half)));
        l.rects.push((Region::Gas, Rect::new(bx, h - pedal_h, btn_w, half)));
    } else if brake {
        l.rects.push((Region::Brake, Rect::new(bx, h - pedal_h, btn_w, pedal_h)));
    } else if gas {
        l.rects.push((Region::Gas, Rect::new(bx, h - pedal_h, btn_w, pedal_h)));
    }
    if has_slider(scheme) {
        let (sw, sh) = (w * 0.42, h * 0.16);
        l.slider = Some(Slider { rect: Rect::new(0.0, h - sh, sw, sh), thumb_w: sh * 0.6 });
    } else if has_steer_buttons(scheme) {
        let steer_w = (w * p.steer_width_frac).clamp(100.0, p.steer_max_px.max(100.0));
        let half = steer_w * 0.5;
        l.rects.push((Region::SteerLeft, Rect::new(0.0, h - band_h, half, band_h)));
        l.rects.push((Region::SteerRight, Rect::new(half, h - band_h, half, band_h)));
    } else if is_simple(scheme) {
        let top = h * 0.2;
        l.rects.push((Region::SimpleLeft, Rect::new(0.0, top, w * 0.5, h - top)));
        l.rects.push((Region::SimpleRight, Rect::new(w * 0.5, top, w * 0.5, h - top)));
    }
    if nitrous {
        let anchor = l.rect(Region::Gas).or_else(|| l.rect(Region::Brake)).unwrap_or(Rect::new(bx, h - band_h, btn_w, band_h));
        let left_limit = match (l.slider, l.rect(Region::SteerRight)) {
            (Some(s), _) => s.rect.right(),
            (None, Some(r)) if has_steer_buttons(scheme) => r.right(),
            _ => 0.0,
        };
        let hgap = w * 0.01;
        let avail = anchor.x - hgap - (left_limit + hgap);
        let nw = (btn_w * 0.45).min(avail);
        if nw >= MIN_NITROUS_W {
            l.rects.push((Region::Nitrous, Rect::new(anchor.x - hgap - nw, anchor.y, nw, anchor.h)));
        }
    }
    l
}

const PORTRAIT_BAND: f32 = 0.145;
const PORTRAIT_NITROUS: f32 = 0.36;
const PORTRAIT_INSET: f32 = 2.0;

fn portrait_layout(scheme: i64, [w, h]: [f32; 2], nitrous: bool, p: &Params) -> Layout {
    let mut l = Layout::default();
    if is_simple(scheme) {
        let top = h * 0.2;
        l.rects.push((Region::SimpleLeft, Rect::new(0.0, top, w * 0.5, h - top)));
        l.rects.push((Region::SimpleRight, Rect::new(w * 0.5, top, w * 0.5, h - top)));
        l.deck = Some(Rect::new(0.0, h - dash::STRIP_H, w, dash::STRIP_H));
        return l;
    }
    let band = (h * PORTRAIT_BAND).round();
    let y = h - band;
    l.deck = Some(Rect::new(0.0, y - dash::STRIP_H, w, dash::STRIP_H));
    let half = (w * 0.5).round();
    if has_slider(scheme) {
        l.slider = Some(Slider { rect: Rect::new(0.0, y, half, band), thumb_w: band * p.pedal_band_frac });
    } else if has_steer_buttons(scheme) {
        let column = (half * 0.5).round();
        l.rects.push((Region::SteerLeft, Rect::new(0.0, y, column, band)));
        l.rects.push((Region::SteerRight, Rect::new(column, y, half - column, band)));
    }
    let left = if is_tilt(scheme) { 0.0 } else { half };
    let middle = (left + (w - left) * 0.5).round();
    let gas = has_gas_button(scheme);
    let brake_w = if gas || nitrous { middle - left } else { w - left };
    l.rects.push((Region::Brake, Rect::new(left, y, brake_w, band)));
    let nitrous_h = if !nitrous { 0.0 } else if gas { (band * PORTRAIT_NITROUS).round() } else { band };
    if nitrous {
        l.rects.push((Region::Nitrous, Rect::new(middle, y, w - middle, nitrous_h)));
    }
    if gas {
        l.rects.push((Region::Gas, Rect::new(middle, y + nitrous_h, w - middle, band - nitrous_h)));
    }
    l
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

pub fn bottom_band_lift(buttons: &[Rect], screen: [f32; 2], gap: f32) -> f32 {
    let homes = [minimap::home_rect(screen, minimap::MinimapCfg::default().size_frac, gap), dial::home_rect(screen, gap)];
    let mut dy = 0.0f32;
    for _ in 0..2 {
        for h in homes {
            for b in buttons {
                let moved = Rect::new(h[0] - gap, h[1] + dy - gap, h[2] + 2.0 * gap, h[3] + 2.0 * gap);
                if overlaps(*b, moved) {
                    dy = dy.min(b.y - gap - (h[1] + h[3]));
                }
            }
        }
    }
    dy
}

pub fn steer_from_x(slider: &Slider, x: f32) -> f32 {
    let usable = slider.rect.w * 0.5 - slider.thumb_w * 0.5;
    if usable <= 0.0 {
        return 0.0;
    }
    ((x - (slider.rect.x + slider.rect.w * 0.5)) / usable).clamp(-1.0, 1.0)
}

pub fn tilt_steer(gravity_x: f32, sensitivity: f32, deadzone: f32) -> f32 {
    let raw = gravity_x / G;
    if raw.abs() <= deadzone {
        return 0.0;
    }
    let mag = (raw.abs() - deadzone) / (1.0 - deadzone).max(1e-6);
    (raw.signum() * mag * sensitivity).clamp(-1.0, 1.0)
}

pub fn gravity_from_orientation(beta: f32, gamma: f32, screen_angle: f32) -> [f32; 3] {
    let (b, g, a) = (beta.to_radians(), gamma.to_radians(), screen_angle.to_radians());
    let (dx, dy, dz) = (b.cos() * g.sin(), -b.sin(), -b.cos() * g.cos());
    [(dx * a.cos() + dy * a.sin()) * G, (-dx * a.sin() + dy * a.cos()) * G, dz * G]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outputs {
    pub gas: bool,
    pub brake: bool,
    pub nitrous: bool,
    pub steer: f32,
}

#[derive(Clone, Debug)]
pub struct Controls {
    pub active: bool,
    scheme: i64,
    screen: [f32; 2],
    nitrous: bool,
    params: Params,
    layout: Layout,
    pointers: HashMap<u64, Region>,
    slider_owner: Option<u64>,
    slider_x: f32,
    out: Outputs,
}

impl Controls {
    pub fn new(params: Params) -> Controls {
        Controls { active: false, scheme: DEFAULT_SCHEME, screen: [0.0; 2], nitrous: false, params, layout: Layout::default(), pointers: HashMap::new(), slider_owner: None, slider_x: 0.0, out: Outputs::default() }
    }

    pub fn scheme(&self) -> i64 {
        self.scheme
    }

    pub fn deck(&self) -> Option<Rect> {
        self.layout.deck.filter(|_| self.active)
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn outputs(&self) -> Outputs {
        self.out
    }

    pub fn configure(&mut self, scheme: i64, screen: [f32; 2], nitrous: bool, params: Params) {
        let scheme = scheme.clamp(0, SCHEME_COUNT - 1);
        if scheme != self.scheme {
            self.clear();
        }
        if (scheme, screen, nitrous, params) != (self.scheme, self.screen, self.nitrous, self.params) || self.layout.rects.is_empty() && self.layout.slider.is_none() {
            (self.scheme, self.screen, self.nitrous, self.params) = (scheme, screen, nitrous, params);
            self.layout = compute_layout(scheme, screen, nitrous, &params);
        }
    }

    pub fn clear(&mut self) {
        self.pointers.clear();
        self.slider_owner = None;
        self.out = Outputs::default();
    }

    pub fn owns(&self, p: [f32; 2]) -> bool {
        self.layout.owns(p)
    }

    pub fn press(&mut self, id: u64, p: [f32; 2]) {
        self.release(id);
        self.take(id, p);
    }

    fn take(&mut self, id: u64, p: [f32; 2]) {
        self.pointers.remove(&id);
        if let (Some(s), None) = (self.layout.slider, self.slider_owner) {
            if s.rect.contains(p) {
                self.slider_owner = Some(id);
                self.slider_x = p[0];
                return;
            }
        }
        if let Some(r) = self.layout.region_at(p) {
            self.pointers.insert(id, r);
        }
    }

    pub fn drag(&mut self, id: u64, p: [f32; 2]) {
        if self.slider_owner == Some(id) {
            self.slider_x = p[0];
        } else {
            self.take(id, p);
        }
    }

    pub fn release(&mut self, id: u64) {
        if self.slider_owner == Some(id) {
            self.slider_owner = None;
        } else {
            self.pointers.remove(&id);
        }
    }

    fn held(&self, r: Region) -> bool {
        self.pointers.values().any(|g| *g == r)
    }

    pub fn update(&mut self, gravity: Option<[f32; 3]>) -> Outputs {
        let s = self.scheme;
        let steer = if let (Some(sl), Some(_)) = (self.layout.slider, self.slider_owner) {
            steer_from_x(&sl, self.slider_x)
        } else if has_steer_buttons(s) {
            self.held(Region::SteerRight) as u8 as f32 - self.held(Region::SteerLeft) as u8 as f32
        } else if is_simple(s) {
            let (l, r) = (self.held(Region::SimpleLeft), self.held(Region::SimpleRight));
            if l && !r {
                -1.0
            } else if r && !l {
                1.0
            } else {
                0.0
            }
        } else if is_tilt(s) {
            let v = tilt_steer(gravity.map_or(0.0, |g| g[0]), self.params.tilt_sensitivity, self.params.tilt_deadzone);
            if self.params.tilt_invert {
                -v
            } else {
                v
            }
        } else {
            0.0
        };
        let brake = if is_simple(s) { self.held(Region::SimpleLeft) && self.held(Region::SimpleRight) } else { has_brake_button(s) && self.held(Region::Brake) };
        let nitrous = self.held(Region::Nitrous);
        let gas = if is_auto_gas(s) { !brake } else { has_gas_button(s) && (self.held(Region::Gas) || nitrous) };
        self.out = Outputs { gas, brake, nitrous, steer };
        self.out
    }

    pub fn paint(&self, font: &FontMetrics, out: &mut DrawList) {
        if !self.active {
            return;
        }
        for (region, hit) in &self.layout.rects {
            let held = match region {
                Region::Gas => self.out.gas && has_gas_button(self.scheme),
                Region::Brake => self.out.brake,
                r => self.held(*r),
            };
            if matches!(region, Region::SimpleLeft | Region::SimpleRight) {
                if held {
                    out.solid(*hit, HELD_TINT);
                }
                let (lw, lh) = (font.width(region.label(), 2), font.height(2));
                out.shadowed_text(font, region.label(), (hit.x + (hit.w - lw) * 0.5).round(), (hit.y + (hit.h - lh) * 0.5).round(), 2, theme::INK_DIM);
                continue;
            }
            let upright = self.layout.deck.is_some();
            let face = if upright { inset(*hit, PORTRAIT_INSET) } else { face(*region, *hit) };
            out.style_box(face, &theme::BoxStyle { bg: theme::BLACK, outline: Some(theme::LINE), ..theme::BoxStyle::EMPTY });
            if held {
                out.checker(face, [theme::GREEN[0], theme::GREEN[1], theme::GREEN[2], 0.35], [1.0, 1.0]);
            }
            let size = if matches!(region, Region::SteerLeft | Region::SteerRight) { if upright { 2 * theme::TITLE } else { theme::TITLE } } else { theme::BODY };
            out.text_in(font, region.label(), face, size, if held { theme::GREEN } else { theme::INK });
        }
        if let Some(mut s) = self.layout.slider {
            if self.layout.deck.is_some() {
                s.rect = inset(s.rect, PORTRAIT_INSET);
            }
            out.style_box(s.rect, &theme::panel_box(1.0, 0));
            let usable = s.rect.w * 0.5 - s.thumb_w * 0.5;
            let cx = s.rect.x + s.rect.w * 0.5;
            let thumb = Rect::new((cx + self.out.steer * usable - s.thumb_w * 0.5).round(), s.rect.y, s.thumb_w, s.rect.h);
            out.checker(thumb, theme::MUTED, [1.0, 1.0]);
            out.outline(thumb, theme::LINE_W, theme::GREEN);
            out.solid(Rect::new((thumb.x + thumb.w * 0.5).round() - 2.0, thumb.y, 4.0, thumb.h), theme::INK);
        }
    }
}

fn face(region: Region, hit: Rect) -> Rect {
    if region == Region::Nitrous {
        let inset = hit.h * BUTTON_SHRINK;
        return Rect::new(hit.x, (hit.y + inset).round(), hit.w, (hit.h - 2.0 * inset).round());
    }
    shrink(hit)
}

fn shrink(r: Rect) -> Rect {
    inset(r, r.w.min(r.h) * BUTTON_SHRINK)
}

fn inset(r: Rect, by: f32) -> Rect {
    Rect::new((r.x + by).round(), (r.y + by).round(), (r.w - 2.0 * by).round(), (r.h - 2.0 * by).round())
}

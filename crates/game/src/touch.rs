//! On-screen touch controls (port of `mobile_controls.gd` and `tilt_input.gd`'s maths): the six schemes' layouts, per-finger ownership, the steering slider and tilt, and the buttons' painting.

use crate::hud::{dial, minimap};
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
const TRACK: [f32; 4] = [1.0, 1.0, 1.0, 0.10];
const THUMB: [f32; 4] = [1.0, 1.0, 1.0, 0.30];
const HELD_TINT: [f32; 4] = [1.0, 1.0, 1.0, 0.10];

/// A saved scheme id clamped to a real one; anything unset or odd is the default.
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

/// The tuning the layouts and tilt read from `GameConfig`.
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
}

impl Layout {
    pub fn rect(&self, r: Region) -> Option<Rect> {
        self.rects.iter().find(|(g, _)| *g == r).map(|(_, rect)| *rect)
    }

    /// Which digital region a point is in. Tested in the order that lets NOS and the pedals win over the simple scheme's halves.
    pub fn region_at(&self, p: [f32; 2]) -> Option<Region> {
        use Region::*;
        [Nitrous, Gas, Brake, SteerLeft, SteerRight, SimpleLeft, SimpleRight].into_iter().find(|r| self.rect(*r).is_some_and(|rc| rc.contains(p)))
    }

    /// Whether a touch here lands on a control; the chase camera's free look takes only touches that land on none.
    pub fn owns(&self, p: [f32; 2]) -> bool {
        self.slider.is_some_and(|s| s.rect.contains(p)) || self.region_at(p).is_some()
    }

    /// The controls that need a clear thumb (the simple halves cover the screen and are left out).
    pub fn button_rects(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = self.slider.iter().map(|s| s.rect).collect();
        out.extend(self.rects.iter().filter(|(r, _)| !matches!(r, Region::SimpleLeft | Region::SimpleRight)).map(|(_, rc)| *rc));
        out
    }
}

/// The hit rects for a scheme: big, bled to the screen edges and tiled with no gaps; the drawn buttons are insets of these.
pub fn compute_layout(scheme: i64, screen: [f32; 2], nitrous: bool, p: &Params) -> Layout {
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
        let hgap = w * 0.02;
        let avail = anchor.x - hgap - (left_limit + hgap);
        let nw = (btn_w * 0.45).min(avail);
        if nw >= MIN_NITROUS_W {
            l.rects.push((Region::Nitrous, Rect::new(anchor.x - hgap - nw, anchor.y, nw, anchor.h * 0.5)));
        }
    }
    l
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// How far up (a negative offset) the bottom-corner minimap and dial move together so neither sits on a touch control.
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

/// Steer in -1..1 for a thumb at screen x on a slider; the track's centre is straight and the thumb stays on the rail.
pub fn steer_from_x(slider: &Slider, x: f32) -> f32 {
    let usable = slider.rect.w * 0.5 - slider.thumb_w * 0.5;
    if usable <= 0.0 {
        return 0.0;
    }
    ((x - (slider.rect.x + slider.rect.w * 0.5)) / usable).clamp(-1.0, 1.0)
}

/// Steer from the screen-space gravity vector (m/s², pointing down; +x = the screen's right edge down): deadzone, then sensitivity.
pub fn tilt_steer(gravity_x: f32, sensitivity: f32, deadzone: f32) -> f32 {
    let raw = gravity_x / G;
    if raw.abs() <= deadzone {
        return 0.0;
    }
    let mag = (raw.abs() - deadzone) / (1.0 - deadzone).max(1e-6);
    (raw.signum() * mag * sensitivity).clamp(-1.0, 1.0)
}

/// Gravity in screen space from the browser's `deviceorientation` angles and the screen's rotation, all in degrees.
pub fn gravity_from_orientation(beta: f32, gamma: f32, screen_angle: f32) -> [f32; 3] {
    let (b, g, a) = (beta.to_radians(), gamma.to_radians(), screen_angle.to_radians());
    let (dx, dy, dz) = (b.cos() * g.sin(), -b.sin(), -b.cos() * g.cos());
    [(dx * a.cos() + dy * a.sin()) * G, (-dx * a.sin() + dy * a.cos()) * G, dz * G]
}

/// What the controls hold this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outputs {
    pub gas: bool,
    pub brake: bool,
    pub nitrous: bool,
    /// -1 full left to +1 full right.
    pub steer: f32,
}

/// The live state: which finger holds which button, who owns the slider, and the layout they are tested against.
#[derive(Clone, Debug)]
pub struct Controls {
    /// Shown and read only while the player is using touch, not keyboard or pad.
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

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn outputs(&self) -> Outputs {
        self.out
    }

    /// Adopts the scheme, screen size, nitrous fitting and tuning, re-laying out when any changed; a new scheme drops everything held.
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

    /// Lets go of every finger (a menu opened, the app was hidden, or the scheme changed).
    pub fn clear(&mut self) {
        self.pointers.clear();
        self.slider_owner = None;
        self.out = Outputs::default();
    }

    pub fn owns(&self, p: [f32; 2]) -> bool {
        self.layout.owns(p)
    }

    /// A finger lands; one that is still thought down lost its release, so its old hold is dropped first.
    pub fn press(&mut self, id: u64, p: [f32; 2]) {
        if self.slider_owner == Some(id) {
            self.slider_owner = None;
        }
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

    /// A finger moves: the slider's finger keeps steering even off the rail, any other re-tests which button it is over.
    pub fn drag(&mut self, id: u64, p: [f32; 2]) {
        if self.slider_owner == Some(id) {
            self.slider_x = p[0];
        } else if let Some(r) = self.layout.region_at(p) {
            self.pointers.insert(id, r);
        } else {
            self.pointers.remove(&id);
        }
    }

    /// A finger lifts; letting go of the slider springs the steering back to centre.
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

    /// Works out this frame's outputs; `gravity` is the screen-space reading for the tilt scheme (none reads as level).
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

    /// Draws the buttons and slider: black faces with a hard shadow, lifted to the hover colour while held.
    pub fn paint(&self, font: &FontMetrics, out: &mut DrawList) {
        if !self.active {
            return;
        }
        let off = theme::shadow_offset();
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
            let face = if *region == Region::Nitrous { *hit } else { shrink(*hit) };
            out.solid(Rect::new(face.x + off, face.y + off, face.w, face.h), theme::CARD_SHADOW_COLOR);
            out.solid(face, if held { theme::SURFACE_HOVER } else { theme::BLACK });
            let (lw, lh) = (font.width(region.label(), 1), font.height(1));
            out.text(font, region.label(), (face.x + (face.w - lw) * 0.5).round(), (face.y + (face.h - lh) * 0.5).round(), 1, theme::INK);
        }
        if let Some(s) = self.layout.slider {
            out.solid(s.rect, TRACK);
            let usable = s.rect.w * 0.5 - s.thumb_w * 0.5;
            let cx = s.rect.x + s.rect.w * 0.5;
            out.solid(Rect::new((cx + self.out.steer * usable - s.thumb_w * 0.5).round(), s.rect.y, s.thumb_w, s.rect.h), THUMB);
        }
    }
}

fn shrink(r: Rect) -> Rect {
    let inset = r.w.min(r.h) * BUTTON_SHRINK;
    Rect::new((r.x + inset).round(), (r.y + inset).round(), (r.w - 2.0 * inset).round(), (r.h - 2.0 * inset).round())
}

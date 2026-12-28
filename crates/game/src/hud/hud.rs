//! The drive HUD's readout logic: gear and debug texts, grip cells, gauge tints, the health pulse and impact flash.

use super::dial::{scale_for, Dial};
use crate::Game;
use ui::{theme, DrawList, FontMetrics, Rect};

pub const GRIP_CORNERS: [&str; 4] = ["FL", "FR", "RL", "RR"];
pub const GRIP_WARN_FRAC: f32 = 0.9;
pub const GRIP_LIMIT_FRAC: f32 = 1.0;
pub const HP_PULSE_SPEED: f32 = 9.0;
pub const IMPACT_FLASH_GAIN: f32 = 6.0;
pub const IMPACT_FLASH_MAX: f32 = 0.6;
pub const IMPACT_FLASH_DECAY: f32 = 2.0;
pub const GAUGE_SAT: f32 = 0.55;
pub const GAUGE_VAL: f32 = 0.60;
use crate::world_systems::run::speed_traps::MPH_PER_MPS;
pub const HP_HUE_FULL: f32 = 0.33;
pub const BOOST_HUE: f32 = 0.58;

pub fn gear_text(gear: i32) -> String {
    match gear {
        g if g < 0 => "R".into(),
        0 => "N".into(),
        g => g.to_string(),
    }
}

pub fn boost_text(forced_induction: bool, boost: f32) -> String {
    if forced_induction {
        format!("Boost {}%", (boost.clamp(0.0, 1.0) * 100.0).round() as i32)
    } else {
        "Boost N/A".into()
    }
}

pub fn seed_text(track_seed: i64) -> String {
    format!("Seed {track_seed}")
}

pub fn corner_index(rear: bool, local_x: f32) -> usize {
    (if rear { 2 } else { 0 }) + (local_x > 0.0) as usize
}

pub fn grip_text(corner: &str, fraction: f32) -> String {
    if fraction < 0.0 {
        format!("{corner}  --")
    } else {
        format!("{corner} {}%", (fraction * 100.0).round() as i32)
    }
}

pub fn grip_color(fraction: f32) -> theme::Color {
    if fraction < 0.0 {
        theme::INK
    } else if fraction >= GRIP_LIMIT_FRAC {
        theme::RED
    } else if fraction >= GRIP_WARN_FRAC {
        theme::GOLD
    } else {
        theme::INK
    }
}

pub fn from_hsv(h: f32, s: f32, v: f32) -> theme::Color {
    let h = h.rem_euclid(1.0) * 6.0;
    let (i, f) = (h.floor() as i32, h - h.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b, 1.0]
}

pub fn gauge_color(hue: f32) -> theme::Color {
    from_hsv(hue, GAUGE_SAT, GAUGE_VAL)
}

#[derive(Clone, Copy, Debug)]
pub struct Damage {
    pub hp: f32,
    pub max_hp: f32,
    pub impact_loss_total: f32,
    pub thermal: bool,
    pub cooling_broken: bool,
    pub temp_fraction: f32,
    pub overheating: bool,
}

#[derive(Debug)]
pub struct Hud {
    pub dial: Dial,
    pub impact_flash: f32,
    pub camera_flash: f32,
    pub cooling_text: String,
    last_seen: Option<Damage>,
    hp_pulse_t: f32,
}

impl Default for Hud {
    fn default() -> Self {
        Hud { dial: Dial { boost_color: gauge_color(BOOST_HUE), ..Dial::default() }, impact_flash: 0.0, camera_flash: 0.0, cooling_text: String::new(), last_seen: None, hp_pulse_t: 0.0 }
    }
}

impl Hud {
    pub fn paint_flash(&self, screen: [f32; 2], out: &mut DrawList) {
        if self.impact_flash > 0.0 {
            out.solid(super::chrome::past_edges(screen), [1.0, 0.15, 0.1, self.impact_flash]);
        }
        if self.camera_flash > 0.0 {
            out.solid(super::chrome::past_edges(screen), [1.0, 1.0, 1.0, self.camera_flash]);
        }
    }

    pub fn paint_dial(&self, r: [f32; 4], font: &FontMetrics, seconds: f32, out: &mut DrawList) {
        self.dial.paint([r[0], r[1]], r[2], font, seconds, out);
        if !self.cooling_text.is_empty() {
            let (w, h) = (font.width(&self.cooling_text, 1).ceil() + 16.0, 26.0);
            let tag = Rect::new((r[0] + r[2] - w).round(), (r[1] - h - 4.0).round(), w, h);
            out.style_box(tag, &ui::theme::panel_box(1.0, 0));
            out.text_in(font, &self.cooling_text, tag, 1, ui::theme::RED);
        }
    }

    pub fn update_health(&mut self, game: &Game, dt: f32) {
        let (enabled, low) = (game.config.bool("hud_hp_enabled"), game.config.f64("hud_low_hp_warn_frac") as f32);
        let car = game.shown_car();
        self.update_damage(car.damage, enabled, low, dt);
        if enabled && car.damage.is_none() {
            self.show_hp(car.health, low, dt);
        }
    }

    pub fn update_gauges(&mut self, game: &Game) {
        let car = game.shown_car();
        let d = &mut self.dial;
        d.speed_mph = car.speed_mps * MPH_PER_MPS as f32;
        d.rpm = car.rpm;
        d.redline_rpm = car.redline_rpm;
        d.scale_rpm = scale_for(car.redline_rpm);
        d.gear_text = gear_text(car.gear);
        d.boost = car.boost.unwrap_or(-1.0);
        d.abs = car.abs;
    }

    fn show_hp(&mut self, frac: f32, low_hp_warn_frac: f32, dt: f32) {
        self.dial.hp = frac;
        let mut col = gauge_color(frac * HP_HUE_FULL);
        if frac < low_hp_warn_frac {
            self.hp_pulse_t += dt * HP_PULSE_SPEED;
            col[3] = 0.35 + (1.0 - 0.35) * (0.5 + 0.5 * self.hp_pulse_t.sin());
        } else {
            self.hp_pulse_t = 0.0;
        }
        self.dial.hp_color = col;
    }

    pub fn update_damage(&mut self, dmg: Option<Damage>, hp_enabled: bool, low_hp_warn_frac: f32, dt: f32) {
        self.dial.hp = -1.0;
        match dmg.filter(|_| hp_enabled) {
            Some(d) => {
                let frac = if d.max_hp > 0.0 { (d.hp / d.max_hp).clamp(0.0, 1.0) } else { 0.0 };
                self.show_hp(frac, low_hp_warn_frac, dt);
                let lost_to_impact = self.last_seen.map_or(0.0, |last| (last.hp - d.hp).min(d.impact_loss_total - last.impact_loss_total));
                if lost_to_impact > 0.0 {
                    self.impact_flash = (self.impact_flash + lost_to_impact / d.max_hp * IMPACT_FLASH_GAIN).min(IMPACT_FLASH_MAX);
                }
                self.last_seen = Some(d);
            }
            None => self.last_seen = None,
        }
        if self.impact_flash > 0.0 {
            self.impact_flash = (self.impact_flash - dt * IMPACT_FLASH_DECAY).max(0.0);
        }
        self.update_temp(dmg);
    }

    fn update_temp(&mut self, dmg: Option<Damage>) {
        self.dial.temp = -1.0;
        self.dial.overheating = false;
        self.cooling_text.clear();
        let Some(d) = dmg.filter(|d| d.thermal) else { return };
        self.dial.temp = d.temp_fraction;
        self.dial.overheating = d.overheating;
        self.cooling_text = match (d.overheating, d.cooling_broken) {
            (true, true) => "OVERHEATING \u{2014} LOSING HEALTH",
            (true, false) => "OVERHEATING \u{2014} EASE OFF",
            (false, true) => "RADIATOR DAMAGED",
            (false, false) => "",
        }
        .into();
    }
}

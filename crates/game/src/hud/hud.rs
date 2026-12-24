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
pub const HP_HUE_FULL: f32 = 0.33;
pub const BOOST_HUE: f32 = 0.58;
pub const NITROUS_HUE: f32 = 0.70;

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
    pub cooling_text: String,
    last_seen: Option<Damage>,
    hp_pulse_t: f32,
}

impl Default for Hud {
    fn default() -> Self {
        Hud { dial: Dial { boost_color: gauge_color(BOOST_HUE), nitrous_color: gauge_color(NITROUS_HUE), ..Dial::default() }, impact_flash: 0.0, cooling_text: String::new(), last_seen: None, hp_pulse_t: 0.0 }
    }
}

impl Hud {
    pub fn paint_flash(&self, screen: [f32; 2], out: &mut DrawList) {
        if self.impact_flash > 0.0 {
            out.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), [1.0, 0.15, 0.1, self.impact_flash]);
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
        if let Some(watched) = game.spectate_pose() {
            self.update_damage(None, enabled, low, dt);
            if enabled {
                self.show_hp(watched.hp.clamp(0.0, 1.0), low, dt);
            }
            return;
        }
        let (dm, dc) = (&game.car.damage, &game.car.dcfg);
        let own = Damage { hp: dm.hp as f32, max_hp: dm.max_hp as f32, impact_loss_total: dm.impact_loss_total as f32, thermal: dm.thermal, cooling_broken: dm.cooling_broken, temp_fraction: dm.temp_fraction(dc) as f32, overheating: dm.is_overheating(dc) };
        self.update_damage(Some(own), enabled, low, dt);
    }

    pub fn update_revs(&mut self, game: &Game) {
        let e = &game.car.drivetrain.engine;
        let own_redline = e.config.redline_rpm as f32;
        let (rpm, redline, gear) = match game.spectate_pose() {
            Some(watched) => (watched.rpm, if watched.redline > 0.0 { watched.redline } else { own_redline }, watched.gear),
            None => (e.rpm() as f32, own_redline, e.gear),
        };
        self.dial.rpm = rpm;
        self.dial.redline_rpm = redline;
        self.dial.scale_rpm = scale_for(redline);
        self.dial.gear_text = gear_text(gear);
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
        if d.cooling_broken {
            self.cooling_text = if d.overheating { "OVERHEATING \u{2014} REACH A CHECKPOINT" } else { "RADIATOR DAMAGED" }.into();
        }
    }
}

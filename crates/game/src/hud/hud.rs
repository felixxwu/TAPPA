//! The drive HUD's readout logic: gear and debug texts, grip cells, gauge tints, the health pulse and impact flash (`hud.gd`).

use super::dial::Dial;
use ui::theme;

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
pub const DEBUG_READOUT: [&str; 6] = ["SpeedLabel", "GearLabel", "RPMLabel", "BoostLabel", "SeedLabel", "GripGrid"];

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

/// The grid cell for a wheel: front axle on the top row, left wheel in the left column.
pub fn corner_index(rear: bool, local_x: f32) -> usize {
    (if rear { 2 } else { 0 }) + (local_x > 0.0) as usize
}

/// One grip cell's text; `fraction` is not clamped (over 1 means sliding) and negative means no reading.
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

/// HSV to RGBA, as Godot's `Color.from_hsv`.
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

/// The car's damage readings this frame; `None` for a car with no damage model.
#[derive(Clone, Copy, Debug)]
pub struct Damage {
    pub hp: f32,
    pub max_hp: f32,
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
    last_hp: f32,
    hp_pulse_t: f32,
}

impl Default for Hud {
    fn default() -> Self {
        Hud { dial: Dial { boost_color: gauge_color(BOOST_HUE), nitrous_color: gauge_color(NITROUS_HUE), ..Dial::default() }, impact_flash: 0.0, cooling_text: String::new(), last_hp: -1.0, hp_pulse_t: 0.0 }
    }
}

impl Hud {
    /// Drives the dial's health rim, impact flash and heat gauge off the damage model.
    pub fn update_damage(&mut self, dmg: Option<Damage>, hp_enabled: bool, low_hp_warn_frac: f32, dt: f32) {
        self.dial.hp = -1.0;
        match dmg.filter(|_| hp_enabled) {
            Some(d) => {
                let frac = if d.max_hp > 0.0 { (d.hp / d.max_hp).clamp(0.0, 1.0) } else { 0.0 };
                self.dial.hp = frac;
                let mut col = gauge_color(frac * HP_HUE_FULL);
                if frac < low_hp_warn_frac {
                    self.hp_pulse_t += dt * HP_PULSE_SPEED;
                    col[3] = 0.35 + (1.0 - 0.35) * (0.5 + 0.5 * self.hp_pulse_t.sin());
                } else {
                    self.hp_pulse_t = 0.0;
                }
                self.dial.hp_color = col;
                if self.last_hp >= 0.0 && d.hp < self.last_hp {
                    let bump = (self.last_hp - d.hp) / d.max_hp * IMPACT_FLASH_GAIN;
                    self.impact_flash = (self.impact_flash + bump).min(IMPACT_FLASH_MAX);
                }
                self.last_hp = d.hp;
            }
            None => self.last_hp = -1.0,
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

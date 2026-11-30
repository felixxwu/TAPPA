//! The band across the screen ("Delivery complete"): fades in, holds, fades out, painted as quads (`level_banner.gd`).

use ui::{theme, DrawList, FontMetrics, Rect};

pub const FADE_S: f32 = 0.6;
pub const HOLD_S: f32 = 3.0;

#[derive(Default)]
pub struct Banner {
    text: String,
    subtitle: String,
    t: Option<f32>,
}

impl Banner {
    pub fn show(&mut self, text: &str, subtitle: &str) {
        self.text = theme::caps(text);
        self.subtitle = theme::caps(subtitle);
        self.t = Some(0.0);
    }

    pub fn is_showing(&self) -> bool {
        self.t.is_some()
    }

    /// Advances by `dt` (it runs while paused too, so the caller passes real frame time).
    pub fn tick(&mut self, dt: f32) {
        if let Some(t) = &mut self.t {
            *t += dt;
            if *t >= FADE_S * 2.0 + HOLD_S {
                self.t = None;
            }
        }
    }

    pub fn alpha(&self) -> f32 {
        match self.t {
            None => 0.0,
            Some(t) if t < FADE_S => t / FADE_S,
            Some(t) if t < FADE_S + HOLD_S => 1.0,
            Some(t) => ((FADE_S * 2.0 + HOLD_S - t) / FADE_S).max(0.0),
        }
    }

    pub fn paint(&self, screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
        let a = self.alpha();
        if a <= 0.0 {
            return;
        }
        let h = theme::px(110.0) as f32;
        let y = (screen[1] - h) / 2.0;
        let mut dim = theme::PANEL_DIM;
        dim[3] *= a;
        out.solid(Rect::new(0.0, y, screen[0], h), dim);
        let mut gold = theme::GOLD;
        gold[3] *= a;
        let big = font.height(4);
        let sub_h = if self.subtitle.is_empty() { 0.0 } else { font.height(1) };
        let top = (y + (h - big - sub_h) / 2.0).round();
        out.shadowed_text(font, &self.text, ((screen[0] - font.width(&self.text, 4)) / 2.0).floor() - 1.0, top, 4, gold);
        if sub_h > 0.0 {
            let mut ink = theme::INK;
            ink[3] *= a;
            out.shadowed_text(font, &self.subtitle, ((screen[0] - font.width(&self.subtitle, 1)) / 2.0).floor() - 1.0, top + big, 1, ink);
        }
    }
}

/// Watches the delivery job and the car's money and health between frames, and says which banner (title, subtitle) a change earns (`level_view.gd` `_picked_up`, `_on_car_damaged`, the drop-off).
#[derive(Default)]
pub struct DeliveryWatch {
    primed: bool,
    cargo: Option<String>,
    money: i64,
    hp: f32,
}

impl DeliveryWatch {
    pub fn update(&mut self, delivery: &serde_json::Value, money: i64, hp: f32) -> Option<(String, String)> {
        let cargo = delivery.get("cargo").and_then(|c| c.as_str()).map(str::to_lowercase);
        let to = delivery.get("to").and_then(|t| t.as_str()).unwrap_or("");
        let out = match (&self.cargo, &cargo) {
            _ if !self.primed => None,
            (None, Some(c)) => Some(("Delivery started".to_string(), format!("Take the {c} to {to}"))),
            (Some(_), None) if money > self.money => Some(("Delivery complete".to_string(), format!("+\u{a3}{}", money - self.money))),
            (Some(c), None) if hp < self.hp => Some(("Cargo destroyed".to_string(), format!("The {c} didn't make it"))),
            _ => None,
        };
        (self.primed, self.cargo, self.money, self.hp) = (true, cargo, money, hp);
        out
    }
}

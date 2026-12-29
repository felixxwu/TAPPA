//! The band across the screen ("State sent", "Photo saved"): fades in, holds, fades out, painted as quads.

use ui::{theme, DrawList, FontMetrics, Rect};

pub const FADE_S: f32 = 0.6;
pub const HOLD_S: f32 = 3.0;
const BIG: u32 = 4;
const SIDE: f32 = 8.0;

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

    pub fn paint(&self, screen: [f32; 2], clear_y: f32, font: &FontMetrics, out: &mut DrawList) {
        let a = self.alpha();
        if a <= 0.0 {
            return;
        }
        let lines = font.wrap(&self.text, BIG, screen[0] - 2.0 * SIDE);
        let big = font.height(BIG);
        let h = theme::px(110.0) as f32 + big * (lines.len() - 1) as f32;
        let y = ((screen[1] - h) / 2.0).max(clear_y);
        let mut dim = theme::PANEL_DIM;
        dim[3] *= a;
        out.solid(Rect::new(0.0, y, screen[0], h), dim);
        let mut gold = theme::GOLD;
        gold[3] *= a;
        let sub_h = if self.subtitle.is_empty() { 0.0 } else { font.height(1) };
        let top = (y + (h - big * lines.len() as f32 - sub_h) / 2.0).round();
        for (i, line) in lines.iter().enumerate() {
            out.shadowed_text(font, line, ((screen[0] - font.width(line, BIG)) / 2.0).floor() - 1.0, top + big * i as f32, BIG, gold);
        }
        if sub_h > 0.0 {
            let mut ink = theme::INK;
            ink[3] *= a;
            out.shadowed_text(font, &self.subtitle, ((screen[0] - font.width(&self.subtitle, 1)) / 2.0).floor() - 1.0, top + big * lines.len() as f32, 1, ink);
        }
    }
}

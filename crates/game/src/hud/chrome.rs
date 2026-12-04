//! The two fixed boxes in the top-right corner of the drive screen: the pause button and the money readout (`pause_menu.gd`, `level_view.gd`).

use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const PAUSE_BUTTON: [f32; 4] = [-58.0, 8.0, 50.0, 40.0];

/// The glyph's two bars, relative to the button's top-left.
const BARS: [[f32; 4]; 2] = [[18.0, 13.0, 6.0, 14.0], [26.0, 13.0, 6.0, 14.0]];

pub fn pause_button(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] + PAUSE_BUTTON[0], PAUSE_BUTTON[1], PAUSE_BUTTON[2], PAUSE_BUTTON[3])
}

/// The map page's close button, top-left so it clears the money readout; touch and mouse press it like Esc.
pub fn map_close(_screen: [f32; 2]) -> Rect {
    Rect::new(8.0, 8.0, 90.0, 40.0)
}

pub fn paint_map_close(screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
    paint_label_button(map_close(screen), "Close", font, out);
}

fn paint_label_button(r: Rect, label: &str, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    let w = font.width(label, theme::BODY);
    out.shadowed_text(font, label, (r.x + (r.w - w) / 2.0).round(), (r.y + (r.h - font.height(theme::BODY)) / 2.0).round(), theme::BODY, theme::INK);
}

/// Photo mode's touch buttons: Exit top-left, Shoot bottom-right, both inside the safe area `screen`.
pub fn photo_exit(_screen: [f32; 2]) -> Rect {
    Rect::new(8.0, 8.0, 90.0, 40.0)
}

pub fn photo_shoot(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] - 8.0 - 110.0, screen[1] - 8.0 - 40.0, 110.0, 40.0)
}

pub fn paint_photo_buttons(screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
    paint_label_button(photo_exit(screen), "Exit", font, out);
    paint_label_button(photo_shoot(screen), "Shoot", font, out);
}

pub fn paint_pause_button(screen: [f32; 2], out: &mut DrawList) {
    let r = pause_button(screen);
    out.style_box(r, &theme::default_button_box(false, false));
    for b in BARS {
        out.solid(Rect::new(r.x + b[0], r.y + b[1], b[2], b[3]), theme::INK);
    }
}

pub fn money_text(money: i64) -> String {
    format!("\u{a3}{money}")
}

/// Gold amount in a black box hugging the text, `FONT_SIZE` in from the top-right corner.
pub fn paint_money(screen: [f32; 2], money: i64, font: &FontMetrics, out: &mut DrawList) {
    let s = money_text(money);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(&s, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new((screen[0] - 18.0 - w).round(), 18.0, w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, &s, r.x + pad, r.y + pad, theme::BODY, theme::GOLD);
}

/// The delivery objective in a black box hugging the text, centred `FONT_SIZE` down from the top.
pub fn paint_delivery_label(screen: [f32; 2], text: &str, font: &FontMetrics, out: &mut DrawList) {
    paint_top_label(screen, 18.0, text, font, out);
}

/// A black box of text centred across the top of the screen at `y`; returns the y just below it.
pub fn paint_top_label(screen: [f32; 2], y: f32, text: &str, font: &FontMetrics, out: &mut DrawList) -> f32 {
    paint_top_label_in(screen, y, text, theme::INK, font, out)
}

/// `paint_top_label` in `color`.
pub fn paint_top_label_in(screen: [f32; 2], y: f32, text: &str, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(((screen[0] - w) * 0.5).round(), y.round(), w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, color);
    r.y + h
}

/// The warning while the off-road clock runs: nothing until `warn_after` seconds, then the seconds left before the reset.
pub fn off_road_text(off_s: f64, warn_after: f64, timeout: f64) -> Option<String> {
    (off_s >= warn_after).then(|| format!("OFF ROAD - RESET IN {:.1}", (timeout - off_s).max(0.0)))
}

const PROMPT_LINES: [(usize, u32); 2] = [(0, 1), (1, 2)];
const PROMPT_SLIDE_S: f32 = 0.35;
const COMET_LAP_S: f32 = 1.6;
const COMET_W: f32 = 4.0;

/// The prompt's slide in from above the screen and its spark clock; it keeps the last texts so it can slide out after the car leaves.
#[derive(Default)]
pub struct PromptSlide {
    drop: f32,
    clock: f32,
    texts: Option<[String; 3]>,
}

impl PromptSlide {
    /// `want` is the prompt to show, or None to slide it away (car gone, a banner or menu up).
    pub fn tick(&mut self, want: Option<[String; 3]>, dt: f32) {
        let step = dt / PROMPT_SLIDE_S;
        match want {
            Some(t) => {
                self.texts = Some(t);
                self.drop = (self.drop + step).min(1.0);
            }
            None => self.drop = (self.drop - step).max(0.0),
        }
        if self.drop == 0.0 {
            self.texts = None;
        }
        self.clock = (self.clock + dt / COMET_LAP_S).fract();
    }

    /// How far down it has come, with a small overshoot as it lands.
    pub fn eased(&self) -> f32 {
        let (c1, x) = (1.70158, self.drop - 1.0);
        1.0 + (c1 + 1.0) * x * x * x + c1 * x * x
    }

    pub fn texts(&self) -> Option<&[String; 3]> {
        self.texts.as_ref()
    }

    pub fn rect(&self, screen: [f32; 2], font: &FontMetrics) -> Option<Rect> {
        let t = self.texts.as_ref()?;
        Some(service_prompt_rect(screen, [&t[0], &t[1], &t[2]], font, self.eased()))
    }

    pub fn paint(&self, screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
        if let Some(t) = &self.texts {
            paint_service_prompt(screen, [&t[0], &t[1], &t[2]], font, self.eased(), self.clock, out);
        }
    }
}

fn prompt_button(texts: [&str; 3], font: &FontMetrics) -> [f32; 2] {
    let pad = theme::px(4.0) as f32;
    [font.width(texts[2], theme::BODY) + 4.0 * pad, font.height(theme::BODY) + 2.0 * pad]
}

/// The card `paint_service_prompt` fills, `drop` 0 tucked above the screen and 1 resting under the delivery label.
pub fn service_prompt_rect(screen: [f32; 2], texts: [&str; 3], font: &FontMetrics, drop: f32) -> Rect {
    let pad = theme::px(4.0) as f32;
    let button = prompt_button(texts, font);
    let w = PROMPT_LINES.iter().map(|&(i, size)| font.width(texts[i], size)).fold(button[0], f32::max) + 4.0 * pad;
    let h = PROMPT_LINES.iter().map(|&(_, size)| font.height(size)).sum::<f32>() + button[1] + 4.0 * pad;
    let rest = 36.0 + font.height(theme::BODY) + 2.0 * pad;
    Rect::new(((screen[0] - w) * 0.5).round(), (-h + (rest + h) * drop).round(), w, h)
}

/// The card over a delivery point or shop the car has stopped at: what it is, its name, and the press hint in a button a gold spark circles.
pub fn paint_service_prompt(screen: [f32; 2], texts: [&str; 3], font: &FontMetrics, drop: f32, clock: f32, out: &mut DrawList) {
    let pad = theme::px(4.0) as f32;
    let r = service_prompt_rect(screen, texts, font, drop);
    out.solid(Rect::new(r.x + 4.0, r.y + 4.0, r.w, r.h), [0.0, 0.0, 0.0, 0.8]);
    out.solid(r, theme::BLACK);
    let mut y = r.y + pad;
    for &(i, size) in &PROMPT_LINES {
        let color = if i == 0 { theme::INK_DIM } else { theme::INK };
        out.shadowed_text(font, texts[i], (r.x + (r.w - font.width(texts[i], size)) * 0.5).round(), y, size, color);
        y += font.height(size);
    }
    let [bw, bh] = prompt_button(texts, font);
    let b = Rect::new((r.x + (r.w - bw) * 0.5).round(), (y + pad).round(), bw, bh);
    out.style_box(b, &theme::default_button_box(false, false));
    paint_comet(b, clock, out);
    out.shadowed_text(font, texts[2], (b.x + 2.0 * pad).round(), b.y + pad, theme::BODY, theme::INK);
}

/// A white-hot head with a fading gold tail running clockwise round the inside of `r`'s edge; `clock` 0..1 is one lap.
fn paint_comet(r: Rect, clock: f32, out: &mut DrawList) {
    let inner = Rect::new(r.x, r.y, r.w - COMET_W, r.h - COMET_W);
    let perimeter = 2.0 * (inner.w + inner.h);
    let steps = (perimeter * 0.3 / 2.0) as usize;
    for i in 0..steps {
        let fade = 1.0 - i as f32 / steps as f32;
        let hot = (1.0 - i as f32 / 4.0).max(0.0);
        let g = theme::GOLD;
        let c = [g[0] + (1.0 - g[0]) * hot, g[1] + (1.0 - g[1]) * hot, g[2] + (1.0 - g[2]) * hot, fade];
        let p = edge_point(inner, clock * perimeter - i as f32 * 2.0);
        out.solid(Rect::new(p[0].round(), p[1].round(), COMET_W, COMET_W), c);
    }
}

/// The point `d` along `r`'s edge, clockwise from its top-left corner, wrapping each lap.
pub fn edge_point(r: Rect, d: f32) -> [f32; 2] {
    let (w, h) = (r.w, r.h);
    let mut d = d.rem_euclid(2.0 * (w + h));
    if d < w {
        return [r.x + d, r.y];
    }
    d -= w;
    if d < h {
        return [r.x + w, r.y + d];
    }
    d -= h;
    if d < w {
        return [r.x + w - d, r.y + h];
    }
    [r.x, r.y + h - (d - w)]
}

/// The minimap's square on screen; it shows the image given to `UiPass::set_image`.
pub fn paint_minimap(screen: [f32; 2], out: &mut DrawList) {
    paint_minimap_lifted(screen, 0.0, out);
}

/// A short readout in the bottom middle of the minimap: the distance to go, or the money.
pub fn paint_minimap_readout(screen: [f32; 2], lift: f32, text: &str, color: [f32; 4], font: &FontMetrics, out: &mut DrawList) {
    let cfg = super::minimap::MinimapCfg::default();
    let r = super::minimap::home_rect(screen, cfg.size_frac, 18.0);
    let (w, h) = (font.width(text, theme::BODY), font.height(theme::BODY));
    let (x, y) = ((r[0] + (r[2] - w) * 0.5).round(), (r[1] + lift + r[3] * 0.93 - h).round());
    out.solid(Rect::new(x - 4.0, y, w + 8.0, h), theme::BLACK);
    out.text(font, text, x, y, theme::BODY, color);
}

/// The last stunt's pay in a black box just above the minimap.
pub fn paint_stunt(screen: [f32; 2], lift: f32, text: &str, font: &FontMetrics, out: &mut DrawList) {
    let m = super::minimap::home_rect(screen, super::minimap::MinimapCfg::default().size_frac, 18.0);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(m[0], (m[1] + lift - 4.0 - h).round(), w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, theme::GOLD);
}

pub fn distance_text(metres: f32) -> String {
    format!("{:.1} km", metres / 1000.0)
}

/// The same square, moved up by `lift` (negative) to clear the touch controls.
pub fn paint_minimap_lifted(screen: [f32; 2], lift: f32, out: &mut DrawList) {
    let r = super::minimap::home_rect(screen, super::minimap::MinimapCfg::default().size_frac, 18.0);
    out.image(Rect::new(r[0], r[1] + lift, r[2], r[3]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_buttons_sit_inside_the_safe_area_and_apart() {
        let screen = [800.0, 360.0];
        let (e, s) = (photo_exit(screen), photo_shoot(screen));
        for r in [e, s] {
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen[0] && r.bottom() <= screen[1]);
        }
        assert!(!e.contains(s.center()) && !s.contains(e.center()));
    }

    #[test]
    fn the_spark_walks_the_whole_edge_and_wraps() {
        let r = Rect::new(2.0, 2.0, 10.0, 4.0);
        assert_eq!(edge_point(r, 0.0), [2.0, 2.0]);
        assert_eq!(edge_point(r, 12.0), [12.0, 4.0]);
        assert_eq!(edge_point(r, 17.0), [9.0, 6.0]);
        assert_eq!(edge_point(r, 28.0), edge_point(r, 0.0));
        assert_eq!(edge_point(r, -1.0), [2.0, 3.0]);
    }

    #[test]
    fn the_prompt_slides_down_when_wanted_and_back_up_when_not() {
        let mut p = PromptSlide::default();
        let t = || Some(["SHOP".to_string(), "GARAGE".to_string(), "Tap here".to_string()]);
        p.tick(t(), 0.1);
        assert!(p.texts().is_some() && p.eased() < 1.0);
        p.tick(t(), 1.0);
        assert_eq!(p.eased(), 1.0);
        p.tick(None, 0.1);
        assert!(p.texts().is_some(), "keeps its words while sliding out");
        p.tick(None, 1.0);
        assert!(p.texts().is_none());
    }

    #[test]
    fn pause_button_sits_in_the_top_right_corner() {
        let screen = [1280.0, 720.0];
        let r = pause_button(screen);
        assert!(r.contains([r.x + 1.0, r.y + 1.0]));
        assert!(!r.contains([10.0, 10.0]));
        assert!(r.right() <= screen[0] && r.y >= 0.0);
    }
}

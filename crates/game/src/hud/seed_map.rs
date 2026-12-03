//! The farm's trading map, for buying seed or selling a crop: only the farm and the road to it from each place on offer, fitted to the screen; picking one starts its delivery.

use super::map::{self, MapView, V};
use super::map_page::MapInput;
use crate::world_systems::deliveries::line_km;
use crate::world_systems::seeds::{sell_price, Offer};
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

const ROUTE: Color = [0.4, 0.85, 1.0, 1.0];
const MARGIN_PX: f32 = 90.0;
const DOT_PX: f32 = 4.0;

#[derive(Debug, PartialEq)]
pub enum SeedOut {
    Pick,
    Cancel,
}

pub struct SeedMap {
    pub farm: usize,
    pub plot: usize,
    pub name: String,
    pub at: V,
    pub offers: Vec<Offer>,
    /// Selling a grown crop rather than buying seed.
    pub selling: bool,
    pub sel: usize,
    /// A press seen on this map, so the release of the click that opened it picks nothing.
    pressed: bool,
}

impl SeedMap {
    pub fn new(farm: usize, plot: usize, name: String, at: V, offers: Vec<Offer>) -> SeedMap {
        SeedMap { farm, plot, name, at, offers, selling: false, sel: 0, pressed: false }
    }

    /// The view that fits the farm and every route.
    pub fn view(&self, size: V, size_m: f32) -> MapView {
        let pts: Vec<V> = std::iter::once(self.at).chain(self.offers.iter().flat_map(|o| o.line.iter().copied().chain([o.at]))).collect();
        let [x0, y0, w, h] = map::box_of(&pts);
        let zoom = ((size[0] - 2.0 * MARGIN_PX) / w.max(1.0)).min((size[1] - 2.0 * MARGIN_PX) / h.max(1.0));
        MapView { size, center: [x0 + w / 2.0, y0 + h / 2.0], zoom, size_m }
    }

    pub fn step(&mut self, by: isize) {
        let n = self.offers.len().max(1) as isize;
        self.sel = (self.sel as isize + by).rem_euclid(n) as usize;
    }

    fn hovered(&self, v: &MapView, s: V) -> Option<usize> {
        let spots: Vec<V> = self.offers.iter().map(|o| o.at).collect();
        v.hovered(&spots, s).and_then(|p| spots.iter().position(|&q| q == p))
    }

    pub fn input(&mut self, ev: MapInput, size: V, size_m: f32) -> Option<SeedOut> {
        let v = self.view(size, size_m);
        match ev {
            MapInput::Toggle | MapInput::Cancel => return Some(SeedOut::Cancel),
            MapInput::Accept => return (!self.offers.is_empty()).then_some(SeedOut::Pick),
            MapInput::Move(p) => self.sel = self.hovered(&v, p).unwrap_or(self.sel),
            MapInput::Down(p) if super::chrome::map_close(size).contains(p) => return Some(SeedOut::Cancel),
            MapInput::Down(p) => {
                self.pressed = true;
                self.sel = self.hovered(&v, p).unwrap_or(self.sel);
            }
            MapInput::Up(p) if std::mem::take(&mut self.pressed) => {
                let hit = self.hovered(&v, p)?;
                self.sel = hit;
                return Some(SeedOut::Pick);
            }
            _ => {}
        }
        None
    }

    /// The routes, markers and names, over the already drawn ground.
    pub fn paint(&self, v: &MapView, font: &FontMetrics, out: &mut DrawList) {
        let others = (0..self.offers.len()).filter(|&i| i != self.sel);
        for i in others.chain((self.sel < self.offers.len()).then_some(self.sel)) {
            let color = if i == self.sel { theme::GOLD } else { ROUTE };
            for w in self.offers[i].line.windows(2) {
                let (a, b) = (v.to_screen(w[0]), v.to_screen(w[1]));
                let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / DOT_PX).ceil().max(1.0) as usize;
                for k in 0..n {
                    let t = k as f32 / n as f32;
                    out.disc([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], 2.0, color);
                }
            }
        }
        let marks: Vec<V> = self.offers.iter().map(|o| o.at).chain([self.at]).collect();
        let label = |o: &Offer| if self.selling { format!("{:.1} km - \u{a3}{}", line_km(&o.line), sell_price(o.crop)) } else { format!("{} - {:.1} km", o.crop, line_km(&o.line)) };
        let names: Vec<String> = self.offers.iter().map(label).chain([self.name.clone()]).collect();
        let anchors: Vec<V> = marks.iter().map(|&p| v.to_screen(p)).collect();
        for (i, &c) in anchors.iter().enumerate() {
            out.disc(c, if i == self.sel { 9.0 } else { 6.0 }, if i == self.sel || i == self.offers.len() { theme::GOLD } else { ROUTE });
        }
        let widths: Vec<f32> = names.iter().map(|n| font.width(n, theme::BODY)).collect();
        let boxes = map::place_names(&anchors, &widths, font.height(theme::BODY), [0.0, 0.0, v.size[0], v.size[1]], Some(self.sel));
        for (i, r) in boxes.iter().enumerate() {
            let Some(r) = r else { continue };
            let pad = map::NAME_PAD_PX;
            out.solid(Rect::new(r[0] - pad, r[1] - pad, r[2] + 2.0 * pad, r[3] + 2.0 * pad), theme::PANEL_DIM);
            out.shadowed_text(font, &names[i], r[0], r[1], theme::BODY, if i == self.sel { theme::GOLD } else { theme::INK });
        }
        let title = match self.offers.first() {
            Some(o) if self.selling => format!("Sell {} for \u{a3}{}", o.crop.to_lowercase(), sell_price(o.crop)),
            _ => "Choose where to buy seed".to_string(),
        };
        let w = font.width(&title, theme::BODY);
        out.shadowed_text(font, &title, ((v.size[0] - w) / 2.0).round(), 18.0, theme::BODY, theme::INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: V = [800.0, 600.0];

    fn two() -> SeedMap {
        let offer = |at: V| Offer { crop: "Wheat", from: "A".into(), at, line: vec![at, [0.0, 0.0]] };
        SeedMap::new(0, 0, "Farm".into(), [0.0, 0.0], vec![offer([1000.0, 0.0]), offer([0.0, 700.0])])
    }

    #[test]
    fn everything_fits_on_screen_and_only_a_press_and_release_on_a_seller_picks_it() {
        let mut m = two();
        let v = m.view(SCREEN, 5000.0);
        for p in [[0.0, 0.0], [1000.0, 0.0], [0.0, 700.0]] {
            let s = v.to_screen(p);
            assert!(s[0] >= 0.0 && s[0] <= SCREEN[0] && s[1] >= 0.0 && s[1] <= SCREEN[1]);
        }
        let second = v.to_screen([0.0, 700.0]);
        assert_eq!(m.input(MapInput::Up(second), SCREEN, 5000.0), None, "the click that opened the map");
        m.input(MapInput::Down(second), SCREEN, 5000.0);
        assert_eq!(m.input(MapInput::Up(second), SCREEN, 5000.0), Some(SeedOut::Pick));
        assert_eq!(m.sel, 1);
        m.step(1);
        assert_eq!(m.sel, 0);
    }
}

//! Everything the playing HUD needs beyond the gauges: the live minimap, the full map page, the sat nav, discovery fog and delivery banners.

use super::banner::DeliveryWatch;
use super::map::{self, MapView, V};
use super::map_page::{MapInput, MapPage, Picked};
use super::minimap::{self, Frame, Minimap, MinimapCfg};
use super::minimap_paint::{self, MapData};
use super::nav::Nav;
use super::{chrome, discovery::Discovery};
use crate::Game;
use serde_json::Value;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

pub const SEEN_KEY: &str = "level_map_seen";
const HUD_GAP: f32 = 18.0;
const SAVE_EVERY_S: f32 = 30.0;
const SHOP_NAME: Color = [0.97, 0.85, 0.55, 1.0];
const TELEPORT: Color = [0.4, 0.85, 1.0, 1.0];

/// What a pick on the map asks the host to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapOut {
    Teleport(V),
    Shop(usize),
}

pub struct LiveHud {
    data: MapData,
    pub disc: Discovery,
    mini: Minimap,
    cfg: MinimapCfg,
    revealed_at: Option<V>,
    reveal_t: f32,
    picture: Vec<[f32; 3]>,
    pub image: Option<(Vec<u8>, u32)>,
    pub nav: Nav,
    pub page: MapPage,
    watch: DeliveryWatch,
    confirm: Option<V>,
    save_t: f32,
    /// How far up (negative) the minimap sits to clear the touch controls.
    pub lift: f32,
}

fn car_of(game: &Game) -> (V, V) {
    let t = &game.car.vehicle.transform;
    ([t.origin.x, t.origin.z], [-t.basis.column(2).x, -t.basis.column(2).z])
}

fn name_at(json: Option<&Value>, key: &str, p: V) -> String {
    let at = |t: &Value| [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32] == p;
    json.and_then(|j| j[key].as_array()).and_then(|a| a.iter().find(|t| at(t))).and_then(|t| t["name"].as_str()).unwrap_or("").to_string()
}

/// The map picture's side in pixels: even, and covering the screen's longer edge.
pub fn map_side(screen: V) -> f32 {
    ((screen[0].max(screen[1]) / 2.0).ceil() * 2.0).max(2.0)
}

/// Where the map picture's top-left sits on the screen: centred, so its middle texel is the view's centre.
pub fn map_origin(screen: V) -> V {
    let side = map_side(screen);
    [(screen[0] - side) / 2.0, (screen[1] - side) / 2.0]
}

fn rgba(pic: &[[f32; 3]]) -> Vec<u8> {
    pic.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).into_iter().chain([255])).collect()
}

impl LiveHud {
    pub fn new(game: &Game) -> Option<LiveHud> {
        let (level, streamer) = (game.level.as_ref()?, game.streamer.as_ref()?);
        let data = MapData::new(&streamer.terrain.bake.raw, &level.json, &level.cover);
        let disc = Discovery::new(data.size_m as f64, map::REVEAL_CELL_M);
        Some(LiveHud { data, disc, mini: Minimap::default(), cfg: MinimapCfg::default(), revealed_at: None, reveal_t: 0.0, picture: vec![], image: None, nav: Nav::default(), page: MapPage::default(), watch: DeliveryWatch::default(), confirm: None, save_t: 0.0, lift: 0.0 })
    }

    /// Shows the whole map and queues it for saving at once.
    pub fn reveal_all(&mut self) {
        self.disc.reveal_all();
        self.save_t = SAVE_EVERY_S;
    }

    pub fn load_save(&mut self, saved: &Value, level: &str) {
        self.disc.load_save(saved, level);
        self.revealed_at = None;
    }

    /// The fog to store when it changed and it has been a while since the last store; the host writes it to `SEEN_KEY`.
    pub fn take_save(&mut self, level: &str) -> Option<Value> {
        if !self.disc.changed || self.save_t < SAVE_EVERY_S {
            return None;
        }
        self.disc.changed = false;
        self.save_t = 0.0;
        Some(self.disc.to_save(level))
    }

    /// Steps discovery, the sat nav and the delivery watcher; returns a banner (title, subtitle) when a delivery starts or ends.
    pub fn update(&mut self, game: &Game, dt: f32) -> Option<(String, String)> {
        self.save_t += dt;
        self.reveal_t += dt;
        let (pos, _) = car_of(game);
        if self.reveal_t >= map::REVEAL_TICK_S || map::reveal_now(self.revealed_at, pos) {
            self.reveal_t = 0.0;
            map::reveal_at_car(&mut self.disc, &mut self.revealed_at, pos);
        }
        self.nav.update(game, dt);
        self.watch.update(&game.trace_state.delivery, game.profile.money, game.car.damage.hp as f32)
    }

    fn paint_minimap_image(&mut self, game: &Game, screen: V) {
        let (pos, fwd) = car_of(game);
        let d = minimap::home_rect(screen, self.cfg.size_frac, HUD_GAP)[2];
        let to = Nav::target(game).to_string();
        let due = self.mini.route_due(&self.cfg, pos, &to);
        let frame = self.mini.refresh(&self.cfg, pos, fwd, due);
        if frame.redraw {
            self.picture = minimap_paint::paint_picture(&self.data, Some(&self.disc), &self.cfg, &frame, pos, d, &self.nav.line);
        }
        self.image = Some((minimap_paint::warp(&self.picture, &self.cfg, &frame, d as usize), d as u32));
    }

    /// The picture is as many texels as it has screen pixels (the image quad reads one texel per pixel), so it lines up with `MapView::to_screen`.
    fn map_picture(&mut self, screen: V) {
        let side = map_side(screen);
        let cfg = MinimapCfg { texture_px: side as i32, ..self.cfg };
        let pic_m = side / self.page.zoom;
        let frame = Frame { redraw: true, car_uv: [0.5; 2], pic_m, turn: 0.0, car_depth: 0.0, xf: [self.page.zoom, 0.0, 0.0] };
        let pic = minimap_paint::paint_picture(&self.data, Some(&self.disc), &cfg, &frame, self.page.center, side * 0.7 * cfg.view_m / pic_m, &self.nav.line);
        self.image = Some((rgba(&pic), side as u32));
        self.page.dirty = false;
    }

    fn view(&self, screen: V) -> MapView {
        self.page.view(screen, self.data.size_m)
    }

    pub fn paint(&mut self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) {
        let to = Nav::target(game);
        if !to.is_empty() && !self.page.open {
            let cargo = game.trace_state.delivery.get("cargo").and_then(Value::as_str).unwrap_or("");
            let text = if cargo.is_empty() { format!("Drive to {to}") } else { format!("Deliver {} to {to}", cargo.to_lowercase()) };
            chrome::paint_delivery_label(screen, &text, font, out);
        }
        if !self.page.open {
            self.paint_minimap_image(game, screen);
            chrome::paint_minimap_lifted(screen, self.lift, out);
            return;
        }
        if self.page.dirty || self.image.is_none() {
            self.map_picture(screen);
        }
        let (side, at) = (map_side(screen), map_origin(screen));
        out.image(Rect::new(at[0], at[1], side, side));
        let v = self.view(screen);
        let (teleports, shops) = (map::known(&self.disc, &self.data.teleports), map::known(&self.disc, &self.data.shops));
        let (car, _) = car_of(game);
        out.disc(v.to_screen(car), 5.0, theme::RED);
        let at = self.page.cursor.unwrap_or([screen[0] / 2.0, screen[1] / 2.0]);
        let json = game.level.as_ref().map(|l| &l.json);
        let hover = v.hovered(&teleports, at);
        let first = hover.and_then(|h| teleports.iter().position(|&t| t == h));
        if let Some(h) = hover {
            let c = v.to_screen(h);
            for i in 0..24 {
                let a = i as f32 * std::f32::consts::TAU / 24.0;
                out.disc([(c[0] + 12.0 * a.cos()).round(), (c[1] + 12.0 * a.sin()).round()], 1.5, theme::INK);
            }
        }
        if self.page.cursor.is_none() {
            let (x, y) = ((screen[0] / 2.0).round(), (screen[1] / 2.0).round());
            out.solid(Rect::new(x - 8.0, y - 1.0, 16.0, 2.0), theme::INK);
            out.solid(Rect::new(x - 1.0, y - 8.0, 2.0, 16.0), theme::INK);
        }
        let marks: Vec<V> = teleports.iter().chain(&shops).copied().collect();
        let names: Vec<String> = teleports.iter().map(|&p| name_at(json, "teleports", p)).chain(shops.iter().map(|&p| name_at(json, "shops", p))).collect();
        let anchors: Vec<V> = marks.iter().map(|&p| v.to_screen(p)).collect();
        let widths: Vec<f32> = names.iter().map(|n| if n.is_empty() { 0.0 } else { font.width(n, theme::BODY) }).collect();
        let boxes = map::place_names(&anchors, &widths, font.height(theme::BODY), [0.0, 0.0, screen[0], screen[1]], first);
        for (i, r) in boxes.iter().enumerate() {
            let Some(r) = r else { continue };
            let pad = map::NAME_PAD_PX;
            out.solid(Rect::new(r[0] - pad, r[1] - pad, r[2] + 2.0 * pad, r[3] + 2.0 * pad), theme::PANEL_DIM);
            let color = if Some(i) == first { TELEPORT } else if i >= teleports.len() { SHOP_NAME } else { theme::INK };
            out.shadowed_text(font, &names[i], r[0], r[1], theme::BODY, color);
        }
        if hover.is_some() && self.confirm.is_some() {
            let label = "Teleporting drops your cargo. Pick again to confirm";
            let pad = theme::px(4.0) as f32;
            let w = font.width(label, theme::BODY) + 2.0 * pad;
            let r = Rect::new(((screen[0] - w) / 2.0).round(), screen[1] - 90.0, w, font.height(theme::BODY) + 2.0 * pad);
            out.solid(r, theme::BLACK);
            out.shadowed_text(font, label, (r.x + pad).round(), (r.y + pad).round(), theme::BODY, theme::INK);
        }
        chrome::paint_money(screen, game.profile.money, font, out);
        chrome::paint_map_close(screen, font, out);
    }

    /// Opens the map on the car; the host calls this for the map key or the pause page's Map row.
    pub fn open(&mut self, game: &Game, screen: V) {
        let (car, _) = car_of(game);
        self.confirm = None;
        self.page.open_at(car, screen, self.data.size_m);
    }

    /// Applies map input while it is open; a pick that teleports or opens a shop comes back for the host to carry out.
    pub fn input(&mut self, ev: MapInput, game: &Game, screen: V) -> Option<MapOut> {
        if !self.page.open {
            if ev == MapInput::Toggle {
                self.open(game, screen);
            }
            return None;
        }
        let known = (map::known(&self.disc, &self.data.teleports), map::known(&self.disc, &self.data.shops));
        let pick = self.page.input(ev, screen, self.data.size_m, &known.0, &known.1)?;
        match pick {
            Picked::Teleport(p) => {
                let busy = game.trace_state.delivery.get("cargo").is_some();
                if busy && self.confirm != Some(p) {
                    self.confirm = Some(p);
                    return None;
                }
                self.page.open = false;
                Some(MapOut::Teleport(p))
            }
            Picked::Shop(p) => {
                self.page.open = false;
                self.data.shops.iter().position(|&s| s == p).map(MapOut::Shop)
            }
        }
    }
}


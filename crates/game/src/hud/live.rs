//! Everything the playing HUD needs beyond the gauges: the live minimap, the full map page, the sat nav, discovery fog and delivery banners.

use super::banner::DeliveryWatch;
use super::map::{self, MapView, V};
use super::map_page::{MapInput, MapPage, Picked};
use super::minimap::{self, Frame, Minimap, MinimapCfg};
use super::minimap_paint::{self, MapData};
use super::nav::Nav;
use super::seed_map::{SeedMap, SeedOut};
use super::{chrome, discovery::Discovery};
use crate::Game;
use serde_json::Value;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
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
    data: Arc<MapData>,
    pub disc: Discovery,
    mini: Minimap,
    cfg: MinimapCfg,
    revealed_at: Option<V>,
    reveal_t: f32,
    picture: Picture,
    painting_mini: Option<Receiver<Picture>>,
    mini_due: bool,
    /// A picture not yet uploaded, and its side; the host takes it.
    pub image: Option<(Vec<u8>, u32)>,
    /// What the uploaded map picture shows; `None` until the map has one.
    shot: Option<MapShot>,
    painting: Option<(MapShot, Receiver<Vec<u8>>)>,
    job: Option<Box<dyn FnOnce() + Send>>,
    last_view: Option<(V, f32)>,
    pub nav: Nav,
    pub page: MapPage,
    /// The seed-buying map while it is up, and whether its ground still needs painting.
    pub seed: Option<SeedMap>,
    seed_stale: bool,
    watch: DeliveryWatch,
    confirm: Option<V>,
    save_t: f32,
    /// How far up (negative) the minimap sits to clear the touch controls.
    pub lift: f32,
}

fn car_arrow_dir(fwd: V) -> V {
    let len = fwd[0].hypot(fwd[1]).max(1e-6);
    [fwd[0] / len, fwd[1] / len]
}

fn car_of(game: &Game) -> (V, V) {
    let t = &game.car.vehicle.transform;
    ([t.origin.x, t.origin.z], [-t.basis.column(2).x, -t.basis.column(2).z])
}

fn name_at(json: Option<&Value>, key: &str, p: V) -> String {
    let at = |t: &Value| [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32] == p;
    let named = |key: &str| json.and_then(|j| j[key].as_array()).and_then(|a| a.iter().find(|t| at(t))).and_then(|t| t["name"].as_str()).map(str::to_string);
    named(key).or_else(|| if key == "teleports" { named("farmSites") } else { None }).unwrap_or_default()
}

/// How far the painted map reaches past the screen on each side, so it can slide that far before a new picture is needed.
const MAP_MARGIN: f32 = 128.0;
/// A new picture is started while the old one still reaches this far past the screen.
const MAP_LEAD: f32 = 64.0;
/// How much the painted map may be enlarged before a sharper one is needed.
const MAP_STRETCH: f32 = 1.25;

/// The map picture's side in pixels: even, and covering the screen's longer edge and the margin.
pub fn map_side(screen: V) -> f32 {
    ((screen[0].max(screen[1]) / 2.0).ceil() * 2.0).max(2.0) + 2.0 * MAP_MARGIN
}

/// What a painted map picture shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapShot {
    pub center: V,
    pub zoom: f32,
    pub side: f32,
}

impl MapShot {
    /// Where the picture goes on the screen for `view`, and its texels per pixel.
    pub fn place(&self, view: &MapView) -> (Rect, f32) {
        let k = view.zoom / self.zoom;
        let c = view.to_screen(self.center);
        let w = self.side * k;
        (Rect::new(c[0] - w / 2.0, c[1] - w / 2.0, w, w), 1.0 / k)
    }

    /// Whether the picture nearly fails to cover `view`, is stretched too far, or `view` has come to rest (`still`) at another zoom.
    pub fn stale(&self, view: &MapView, still: bool) -> bool {
        let (r, scale) = self.place(view);
        let covers = r.x <= -MAP_LEAD && r.y <= -MAP_LEAD && r.right() >= view.size[0] + MAP_LEAD && r.bottom() >= view.size[1] + MAP_LEAD;
        self.side != map_side(view.size) || !covers || scale * MAP_STRETCH < 1.0 || (still && scale != 1.0)
    }
}

/// A painted minimap picture and the ground it shows: its middle and width in metres.
#[derive(Default)]
struct Picture {
    pix: Vec<[f32; 3]>,
    at: V,
    pic_m: f32,
}

/// Everything needed to paint one map picture away from the main thread.
struct MapPaint {
    data: Arc<MapData>,
    disc: Option<Discovery>,
    cfg: MinimapCfg,
    shot: MapShot,
    route: Vec<V>,
}

impl MapPaint {
    /// One texel per screen pixel at the shot's zoom, so it lines up with `MapView::to_screen`.
    fn run(self) -> Vec<u8> {
        let MapShot { center, zoom, side } = self.shot;
        let cfg = MinimapCfg { texture_px: side as i32, ..self.cfg };
        let pic_m = side / zoom;
        let frame = Frame { redraw: true, car_uv: [0.5; 2], pic_m, turn: 0.0, car_depth: 0.0, xf: [zoom, 0.0, 0.0] };
        let mut out = rgba(&minimap_paint::paint_picture(&self.data, self.disc.as_ref(), &cfg, &frame, center, side * 0.7 * cfg.view_m / pic_m, &self.route));
        clear_outside(&mut out, &self.shot, self.data.size_m);
        out
    }
}

/// Makes the picture see-through past the level's edge, so the game shows behind the map there.
fn clear_outside(rgba: &mut [u8], shot: &MapShot, size_m: f32) {
    let side = shot.side as usize;
    let off = |i: usize, c: f32| (c + (i as f32 + 0.5 - shot.side / 2.0) / shot.zoom).abs() > size_m / 2.0;
    for (i, texel) in rgba.chunks_exact_mut(4).enumerate() {
        if off(i % side, shot.center[0]) || off(i / side, shot.center[1]) {
            texel.fill(0);
        }
    }
}

fn rgba(pic: &[[f32; 3]]) -> Vec<u8> {
    pic.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).into_iter().chain([255])).collect()
}

impl LiveHud {
    pub fn new(game: &Game) -> Option<LiveHud> {
        let (level, streamer) = (game.level.as_ref()?, game.streamer.as_ref()?);
        let data = MapData::new(&streamer.terrain.bake.raw, &level.json, &level.cover);
        let disc = Discovery::new(data.size_m as f64, map::REVEAL_CELL_M);
        Some(LiveHud::with_data(data, disc))
    }

    fn with_data(data: MapData, disc: Discovery) -> LiveHud {
        LiveHud { data: Arc::new(data), disc, mini: Minimap::default(), cfg: MinimapCfg::default(), revealed_at: None, reveal_t: 0.0, picture: Picture::default(), painting_mini: None, mini_due: false, image: None, shot: None, painting: None, job: None, last_view: None, nav: Nav::default(), page: MapPage::default(), seed: None, seed_stale: false, watch: DeliveryWatch::default(), confirm: None, save_t: 0.0, lift: 0.0 }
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
        self.watch.update(&game.trace_state.delivery, game.profile.money - game.systems.stunts.earned, game.car.damage.hp as f32)
    }

    fn paint_minimap_image(&mut self, game: &Game, screen: V) {
        let (pos, fwd) = car_of(game);
        // The map turns with the camera, so in a drift only the car's arrow swings.
        let look = game.view().map(|v| v.transform.basis.column(2)).map(|z| [-z.x, -z.z]).filter(|l| l[0].hypot(l[1]) > 0.1).unwrap_or(fwd);
        let d = minimap::home_rect(screen, self.cfg.size_frac, HUD_GAP)[2];
        let to = Nav::target(game).to_string();
        let due = self.mini.route_due(&self.cfg, pos, &to);
        let frame = self.mini.refresh(&self.cfg, pos, look, due);
        self.repaint_minimap(frame, pos, d);
        // The picture on screen may be older than the one `frame` asks for, so the car is placed on what it shows.
        let Picture { pix, at, pic_m } = &self.picture;
        let car_uv = [0.5 + (pos[0] - at[0]) / pic_m, 0.5 + (pos[1] - at[1]) / pic_m];
        let frame = Frame { car_uv, pic_m: *pic_m, ..frame };
        self.image = Some((minimap_paint::warp(pix, &self.cfg, &frame, d as usize, minimap::on_map(car_arrow_dir(fwd), frame.turn)), d as u32));
    }

    /// Painting takes several frames' time, so only the first picture is painted here; later ones go to `take_job`.
    fn repaint_minimap(&mut self, frame: Frame, pos: V, d: f32) {
        self.mini_due |= frame.redraw;
        if let Some(rx) = &self.painting_mini {
            match rx.try_recv() {
                Ok(picture) => self.picture = picture,
                Err(TryRecvError::Empty) => return,
                // Opening the full map throws away a job that had not started.
                Err(TryRecvError::Disconnected) => self.mini_due = true,
            }
            self.painting_mini = None;
        }
        if !self.mini_due {
            return;
        }
        self.mini_due = false;
        let (data, disc, cfg, route) = (self.data.clone(), self.disc.clone(), self.cfg, self.nav.line.clone());
        let paint = move || Picture { pix: minimap_paint::paint_picture(&data, Some(&disc), &cfg, &frame, pos, d, &route), at: pos, pic_m: frame.pic_m };
        if self.picture.pix.is_empty() {
            self.picture = paint();
            return;
        }
        let (tx, rx) = channel();
        self.painting_mini = Some(rx);
        self.job = Some(Box::new(move || {
            let _ = tx.send(paint());
        }));
    }

    /// Keeps the map picture up to date: the first one at once, later ones painted by `take_job` while the old one is slid and scaled.
    fn map_picture(&mut self, screen: V) {
        let view = self.view(screen);
        if let Some((shot, rx)) = &self.painting {
            if let Ok(rgba) = rx.try_recv() {
                self.image = Some((rgba, shot.side as u32));
                self.shot = Some(*shot);
                self.painting = None;
            }
        }
        let now = (view.center, view.zoom);
        let still = self.last_view.replace(now) == Some(now);
        if self.painting.is_some() || self.shot.is_some_and(|s| !s.stale(&view, still)) {
            return;
        }
        let shot = MapShot { center: view.center, zoom: view.zoom, side: map_side(screen) };
        let paint = MapPaint { data: self.data.clone(), disc: Some(self.disc.clone()), cfg: self.cfg, shot, route: self.nav.line.clone() };
        if self.shot.is_none() {
            self.image = Some((paint.run(), shot.side as u32));
            self.shot = Some(shot);
            return;
        }
        let (tx, rx) = channel();
        self.painting = Some((shot, rx));
        self.job = Some(Box::new(move || {
            let _ = tx.send(paint.run());
        }));
    }

    /// Map painting for the host to run on a worker.
    pub fn take_job(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        self.job.take()
    }

    fn view(&self, screen: V) -> MapView {
        self.page.view(screen, self.data.size_m)
    }

    pub fn open_seeds(&mut self, seeds: SeedMap) {
        (self.shot, self.painting, self.job) = (None, None, None);
        self.seed = Some(seeds);
        self.seed_stale = true;
    }

    /// Applies map input to the seed map, closing it once something is picked or it is cancelled; a pick hands the map back.
    pub fn seed_input(&mut self, ev: MapInput, screen: V) -> Option<SeedMap> {
        let size_m = self.data.size_m;
        match self.seed.as_mut()?.input(ev, screen, size_m)? {
            SeedOut::Pick => self.seed.take(),
            SeedOut::Cancel => {
                self.seed = None;
                None
            }
        }
    }

    fn paint_seeds(&mut self, screen: V, font: &FontMetrics, out: &mut DrawList) {
        let Some(seeds) = &self.seed else { return };
        let v = seeds.view(screen, self.data.size_m);
        let shot = MapShot { center: v.center, zoom: v.zoom, side: map_side(screen) };
        if std::mem::take(&mut self.seed_stale) || self.shot != Some(shot) {
            let paint = MapPaint { data: self.data.clone(), disc: None, cfg: MinimapCfg { marks: false, ..self.cfg }, shot, route: Vec::new() };
            self.image = Some((paint.run(), shot.side as u32));
            self.shot = Some(shot);
        }
        out.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), theme::PANEL_DIM);
        let (r, scale) = shot.place(&v);
        out.image_scaled(r, scale);
        seeds.paint(&v, font, out);
        chrome::paint_map_close(screen, font, out);
    }

    pub fn paint(&mut self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) {
        if self.seed.is_some() {
            return self.paint_seeds(screen, font, out);
        }
        let to = Nav::target(game);
        let mut y = 18.0;
        let c = &game.config;
        let warning = chrome::off_road_text(game.systems.off_road_s, c.f64("off_road_warning_after_s"), c.f64("off_road_reset_timeout_s"));
        if let Some(text) = warning.filter(|_| !self.page.open) {
            y = chrome::paint_top_label(screen, y, &text, font, out) + 9.0;
        }
        if !to.is_empty() && !self.page.open {
            let cargo = game.trace_state.delivery.get("cargo").and_then(Value::as_str).unwrap_or("");
            let text = if cargo.is_empty() { format!("Drive to {to}") } else { format!("Deliver {} to {to}", cargo.to_lowercase()) };
            chrome::paint_top_label(screen, y, &text, font, out);
        }
        if !self.page.open {
            self.paint_minimap_image(game, screen);
            chrome::paint_minimap_lifted(screen, self.lift, out);
            let readout = if to.is_empty() {
                Some((chrome::money_text(game.profile.money), theme::GOLD))
            } else {
                self.nav.left_m.map(|m| (chrome::distance_text(m), theme::INK))
            };
            if let Some((text, color)) = readout {
                chrome::paint_minimap_readout(screen, self.lift, &text, color, font, out);
            }
            if let Some(text) = game.systems.stunts.message() {
                chrome::paint_stunt(screen, self.lift, text, font, out);
            }
            return;
        }
        self.map_picture(screen);
        out.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), theme::PANEL_DIM);
        let v = self.view(screen);
        if let Some(shot) = &self.shot {
            let (r, scale) = shot.place(&v);
            out.image_scaled(r, scale);
        }
        let (teleports, shops) = (map::known(&self.disc, &self.data.teleports), map::known(&self.disc, &self.data.shops));
        let (car, fwd) = car_of(game);
        let len = fwd[0].hypot(fwd[1]).max(1e-6);
        let d = minimap::home_rect(screen, self.cfg.size_frac, HUD_GAP)[2];
        out.triangle(minimap_paint::car_arrow(v.to_screen(car), [fwd[0] / len, fwd[1] / len], d), [1.0; 4]);
        let at = self.page.cursor.unwrap_or([screen[0] / 2.0, screen[1] / 2.0]);
        let json = game.level.as_ref().map(|l| &l.json);
        let picked = self.page.pick(screen, self.data.size_m, &teleports, &shops, at);
        let (hover, first) = match picked {
            Some(Picked::Teleport(p)) => (Some(p), teleports.iter().position(|&t| t == p)),
            Some(Picked::Shop(p)) => (Some(p), shops.iter().position(|&t| t == p).map(|i| teleports.len() + i)),
            None => (None, None),
        };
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
        if matches!(picked, Some(Picked::Teleport(_))) && self.confirm.is_some() {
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
        (self.shot, self.painting, self.job) = (None, None, None);
        self.page.open_at(car, screen, self.data.size_m);
    }

    /// Applies map input while it is open; a pick that teleports or opens a shop comes back for the host to carry out. The map stays open behind a shop.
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
                if busy && !self.page.anywhere && self.confirm != Some(p) {
                    self.confirm = Some(p);
                    return None;
                }
                self.page.open = false;
                Some(MapOut::Teleport(p))
            }
            Picked::Shop(p) => {
                self.data.shops.iter().position(|&s| s == p).map(MapOut::Shop)
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_minimap_picture_is_painted_on_the_calling_thread() {
        let data = minimap_paint::tests::blank();
        let disc = Discovery::new(data.size_m as f64, map::REVEAL_CELL_M);
        let mut hud = LiveHud::with_data(data, disc);
        hud.cfg.texture_px = 16;
        let drive = |hud: &mut LiveHud, x: f32| {
            let frame = hud.mini.refresh(&hud.cfg, [x, 0.0], [0.0, -1.0], false);
            hud.repaint_minimap(frame, [x, 0.0], 16.0);
        };
        drive(&mut hud, 0.0);
        assert!(hud.take_job().is_none() && hud.picture.at == [0.0, 0.0]);
        drive(&mut hud, 100.0);
        let job = hud.take_job().expect("a repaint job");
        assert_eq!(hud.picture.at, [0.0, 0.0], "the old picture stays up meanwhile");
        job();
        drive(&mut hud, 101.0);
        assert_eq!(hud.picture.at, [100.0, 0.0]);
        drive(&mut hud, 200.0);
        drop(hud.take_job());
        drive(&mut hud, 201.0);
        assert!(hud.take_job().is_some(), "a thrown-away job is painted again");
    }

    const SCREEN: V = [1280.0, 720.0];

    fn view(center: V, zoom: f32) -> MapView {
        MapView { size: SCREEN, center, zoom, size_m: 5000.0 }
    }

    #[test]
    fn only_the_ground_past_the_level_edge_is_see_through() {
        let shot = MapShot { center: [0.0; 2], zoom: 1.0, side: 8.0 };
        let mut pix = vec![255u8; 8 * 8 * 4];
        clear_outside(&mut pix, &shot, 4.0);
        let alpha = |x: usize, y: usize| pix[(y * 8 + x) * 4 + 3];
        assert_eq!((alpha(4, 4), alpha(0, 4), alpha(4, 7)), (255, 0, 0));
    }

    #[test]
    fn the_slid_and_scaled_picture_lines_up_with_the_view() {
        let shot = MapShot { center: [100.0, 50.0], zoom: 2.0, side: map_side(SCREEN) };
        for v in [view([100.0, 50.0], 2.0), view([120.0, 40.0], 2.0), view([90.0, 60.0], 2.3)] {
            let (r, scale) = shot.place(&v);
            for spot in [[100.0, 50.0], [300.0, -20.0]] {
                let texel = [0, 1].map(|i| shot.side / 2.0 + (spot[i] - shot.center[i]) * shot.zoom);
                let on_screen = v.to_screen(spot);
                assert!((r.x + texel[0] / scale - on_screen[0]).abs() < 0.01 && (r.y + texel[1] / scale - on_screen[1]).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_picture_that_is_not_stale_always_covers_the_screen() {
        let shot = MapShot { center: [0.0; 2], zoom: 1.0, side: map_side(SCREEN) };
        for step in -300..300 {
            for zoom in [0.8f32, 0.9, 0.95, 1.0, 1.2, 1.4] {
                let v = view([step as f32, -step as f32], zoom);
                if shot.stale(&v, false) {
                    continue;
                }
                let (r, _) = shot.place(&v);
                assert!(r.x <= 0.0 && r.y <= 0.0 && r.right() >= SCREEN[0] && r.bottom() >= SCREEN[1], "gap at {step} {zoom}");
            }
        }
        assert!(shot.stale(&view([0.0; 2], 1.1), true), "a resting view is repainted sharp");
        assert!(!shot.stale(&view([0.0; 2], 1.1), false), "a moving zoom is not");
        assert!(!shot.stale(&view([0.0; 2], 1.0), true));
    }
}

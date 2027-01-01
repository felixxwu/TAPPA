//! Everything the playing HUD needs beyond the gauges: the live minimap, the full-screen map and the sat nav.

use super::map::{MapView, V};
use super::map_page::{MapInput, MapPage};
use super::minimap::{self, Frame, Minimap, MinimapCfg};
use super::minimap_paint::{self, Lens, MapData};
use super::nav::Nav;
use super::{chrome, gap, header, trap};
use crate::Game;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

const HUD_GAP: f32 = 18.0;
pub const TOP_LABEL_GAP: f32 = 9.0;
pub const TOP_LABEL_MARGIN: f32 = 18.0;

const COUNTDOWN_SCALE: u32 = 8;

pub const TELEPORT_ANYWHERE_KEY: &str = "dev_teleport_anywhere";

const AIM_DOTS: usize = 40;
const AIM_R: f32 = 17.0;

pub fn teleport_anywhere(game: &Game) -> bool {
    game.profile.get_setting(TELEPORT_ANYWHERE_KEY).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

pub fn mirror_shown_state(menu_up: bool, paused: bool, replay: bool, spectate: bool, flyover: bool, wrecked: bool) -> bool {
    !menu_up && !paused && !replay && !spectate && !flyover && !wrecked
}

pub const MIRROR_KEY: &str = "rear_view_mirror";

pub fn mirror_setting(v: Option<&serde_json::Value>) -> bool {
    v.and_then(serde_json::Value::as_bool).unwrap_or(false)
}

pub fn mirror_on(game: &Game) -> bool {
    mirror_setting(game.profile.get_setting(MIRROR_KEY))
}

pub fn mirror_shown(game: &Game) -> bool {
    mirror_on(game) && mirror_shown_state(game.menu_up, game.paused, game.replaying(), game.systems.spectating().is_some(), game.flyover_wanted(), game.systems.wrecked())
}

pub fn mirror_rect(screen: [f32; 2], c: &config::Config, presented_stretch: f32) -> [f32; 4] {
    let aspect = c.f64("mirror_aspect") as f32 * presented_stretch;
    ui::stretch::mirror_inset(screen, c.f64("mirror_width_frac") as f32, aspect, c.f64("mirror_top_frac") as f32)
}

pub fn top_label_start(mirror_bottom: Option<f32>) -> f32 {
    mirror_bottom.map_or(TOP_LABEL_MARGIN, |b| (b + TOP_LABEL_GAP).max(TOP_LABEL_MARGIN))
}

pub enum TopItem {
    Gap(f64),
    Trap(trap::TrapPanel),
    Note(String),
    Warning(String),
    Money(String),
}

fn top_items(game: &Game) -> Vec<TopItem> {
    let mut items = vec![];
    if let Some((label, wait)) = game.spectate_hud() {
        items.push(TopItem::Note(label));
        items.extend(game.spectate_delta().map(TopItem::Gap));
        items.extend(wait.map(TopItem::Note));
    }
    if let Some(panel) = game.trap_hud() {
        items.push(TopItem::Trap(panel));
    } else if let Some((delta, _, penalty)) = game.run_hud() {
        items.push(TopItem::Gap(delta));
        items.extend(penalty.map(TopItem::Warning));
        items.extend(game.systems.run().and_then(|r| r.lap()).map(|[lap, laps]| TopItem::Note(format!("Lap {lap}/{laps}"))));
    }
    items.extend(game.off_road_hud().map(TopItem::Note));
    items.extend(game.lobby_wreck_hud().map(TopItem::Warning));
    items.extend(game.lobby_wait_hud().map(TopItem::Note));
    items
}

pub fn paint_top_stack(screen: V, start: f32, items: &[TopItem], font: &FontMetrics, out: &mut DrawList) -> f32 {
    items.iter().fold(start, |y, item| {
        TOP_LABEL_GAP
            + match item {
                TopItem::Gap(delta) => gap::paint(screen, y, *delta, font, out),
                TopItem::Trap(panel) => trap::paint(screen, y, panel, font, out),
                TopItem::Note(text) => chrome::paint_top_label_in(screen, y, text, theme::INK, font, out),
                TopItem::Money(text) => chrome::paint_top_label_in(screen, y, text, theme::MONEY, font, out),
                TopItem::Warning(text) => chrome::paint_top_label_in(screen, y, text, theme::RED, font, out),
            }
    })
}

pub fn paint_top_labels(screen: V, mirror: Option<Rect>, items: &[TopItem], font: &FontMetrics, out: &mut DrawList) -> f32 {
    if minimap::upright(screen) {
        return paint_upright_top(screen, mirror, header::corners_bottom(screen, false), items, font, out);
    }
    items.iter().fold(top_label_start(mirror.map(|m| m.bottom())), |y, item| match (item, mirror) {
        (TopItem::Gap(delta), Some(m)) if gap::paint_beside(screen, m, *delta, font, out) => y,
        (TopItem::Trap(panel), Some(m)) if trap::paint_beside(screen, m, panel, font, out) => y,
        _ => paint_top_stack(screen, y, std::slice::from_ref(item), font, out),
    })
}

fn paint_upright_top(screen: V, mirror: Option<Rect>, corners: f32, items: &[TopItem], font: &FontMetrics, out: &mut DrawList) -> f32 {
    let block = header::block(screen, mirror);
    let mut below = corners;
    for item in items {
        match item {
            TopItem::Gap(delta) => header::paint_gap(block, *delta, font, out),
            TopItem::Trap(panel) => header::paint_trap(block, panel, font, out),
            _ => continue,
        }
        below = below.max(block.bottom());
    }
    let below = below.max(mirror.map_or(0.0, |m| m.bottom())) + TOP_LABEL_GAP;
    items.iter().filter(|i| !matches!(i, TopItem::Gap(_) | TopItem::Trap(_))).fold(below, |y, item| paint_top_stack(screen, y, std::slice::from_ref(item), font, out))
}

const MAP_MARGIN: f32 = 128.0;
const MAP_LEAD: f32 = 64.0;
const MAP_STRETCH: f32 = 1.25;

pub fn map_side(screen: V) -> f32 {
    ((screen[0].max(screen[1]) / 2.0).ceil() * 2.0).max(2.0) + 2.0 * MAP_MARGIN
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapShot {
    pub center: V,
    pub zoom: f32,
    pub side: f32,
}

impl MapShot {
    pub fn place(&self, view: &MapView) -> (Rect, f32) {
        let k = view.zoom / self.zoom;
        let c = view.to_screen(self.center);
        let w = self.side * k;
        (Rect::new(c[0] - w / 2.0, c[1] - w / 2.0, w, w), 1.0 / k)
    }

    pub fn stale(&self, view: &MapView, still: bool) -> bool {
        let (r, scale) = self.place(view);
        let covers = r.x <= -MAP_LEAD && r.y <= -MAP_LEAD && r.right() >= view.size[0] + MAP_LEAD && r.bottom() >= view.size[1] + MAP_LEAD;
        self.side != map_side(view.size) || !covers || scale * MAP_STRETCH < 1.0 || (still && scale != 1.0)
    }
}

struct MapPaint {
    data: Arc<MapData>,
    cfg: MinimapCfg,
    shot: MapShot,
}

impl MapPaint {
    fn run(self) -> Vec<u8> {
        let MapShot { center, zoom, side } = self.shot;
        let cfg = MinimapCfg { texture_px: side as i32, ..self.cfg };
        let pic_m = side / zoom;
        let frame = Frame { redraw: true, car_uv: [0.5; 2], pic_m, turn: 0.0, car_depth: 0.0, xf: [zoom, 0.0, 0.0] };
        let mut out = rgba(&minimap_paint::paint_picture(&self.data, &cfg, &frame, center, side * 0.7 * cfg.view_m / pic_m, &[]));
        clear_outside(&mut out, &self.shot, self.data.size_m);
        out
    }
}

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

pub enum MapOut {
    Teleport(V),
}

pub struct LiveHud {
    data: Arc<MapData>,
    mini: Minimap,
    cfg: MinimapCfg,
    lens: Option<Lens>,
    picture: Picture,
    painting_mini: Option<Receiver<Picture>>,
    mini_due: bool,
    pub image: Option<(Vec<u8>, u32)>,
    job: Option<Box<dyn FnOnce() + Send>>,
    shot: Option<MapShot>,
    painting: Option<(MapShot, Receiver<Vec<u8>>)>,
    map_job: Option<Box<dyn FnOnce() + Send>>,
    last_view: Option<(V, f32)>,
    pub page: MapPage,
    pub nav: Nav,
    pub lift: f32,
    pub mirror: Option<Rect>,
    pub warning: String,
    pub landscape_button: bool,
}

fn car_arrow_dir(fwd: V) -> V {
    let len = fwd[0].hypot(fwd[1]).max(1e-6);
    [fwd[0] / len, fwd[1] / len]
}

fn car_of(game: &Game) -> (V, V) {
    let t = game.shown_car().body.transform;
    ([t.origin.x, t.origin.z], [-t.basis.column(2).x, -t.basis.column(2).z])
}

fn lens_of<'a>(kept: &'a mut Option<Lens>, cfg: &MinimapCfg, side: usize, shape: minimap::Shape) -> &'a Lens {
    if kept.as_ref().is_none_or(|l| !l.is(side, shape)) {
        *kept = Some(Lens::new(cfg, side, shape));
    }
    kept.as_ref().unwrap()
}

#[derive(Default)]
struct Picture {
    pix: Vec<[f32; 3]>,
    at: V,
    pic_m: f32,
}

impl LiveHud {
    pub fn new(game: &Game) -> Option<LiveHud> {
        let (level, streamer) = (game.level.as_ref()?, game.streamer.as_ref()?);
        let data = MapData::new(&streamer.terrain.bake.raw, &level.json, level.cover.clone(), &level.building_footprints);
        Some(LiveHud::with_data(data))
    }

    pub fn with_data(data: MapData) -> LiveHud {
        LiveHud { data: Arc::new(data), mini: Minimap::default(), cfg: MinimapCfg::default(), lens: None, picture: Picture::default(), painting_mini: None, mini_due: false, image: None, job: None, shot: None, painting: None, map_job: None, last_view: None, page: MapPage::default(), nav: Nav::default(), lift: 0.0, mirror: None, warning: String::new(), landscape_button: false }
    }

    pub fn update(&mut self, game: &Game, dt: f32) {
        self.nav.update(game, dt);
        self.page.anywhere = teleport_anywhere(game);
        let snow = game.world_snow();
        if snow != self.data.snow {
            let mut data = (*self.data).clone();
            data.snow = snow;
            self.data = Arc::new(data);
            (self.picture, self.painting_mini, self.mini_due) = (Picture::default(), None, true);
            (self.shot, self.painting, self.map_job, self.last_view) = (None, None, None, None);
        }
    }

    fn paint_minimap_image(&mut self, game: &Game, screen: V) {
        let (pos, fwd) = car_of(game);
        let look = game.view().map(|v| v.transform.basis.column(2)).map(|z| [-z.x, -z.z]).filter(|l| l[0].hypot(l[1]) > 0.1).unwrap_or(fwd);
        let d = minimap::home_rect(screen, self.cfg.size_frac, HUD_GAP)[2];
        let to = self.nav.to.clone();
        let due = self.mini.route_due(&self.cfg, pos, &to);
        let frame = self.mini.refresh(&self.cfg, pos, look, due);
        self.repaint_minimap(frame, pos, d);
        let Picture { pix, at, pic_m } = &self.picture;
        let car_uv = [0.5 + (pos[0] - at[0]) / pic_m, 0.5 + (pos[1] - at[1]) / pic_m];
        let frame = Frame { car_uv, pic_m: *pic_m, ..frame };
        let ghost = crate::world_systems::run::game::ghost_motion(game).map(|(_, m)| ([m.at[0] - pos[0], m.at[1] - pos[1]], minimap::on_map([-m.yaw.sin(), -m.yaw.cos()], frame.turn)));
        let players = game.systems.lobby().into_iter().flat_map(|l| l.poses()).filter(|p| game.systems.spectating() != Some(p.id.as_str())).map(|p| {
            let z = physics::vehicle::basis_from_quat(p.rot).column(2);
            ([p.pos[0] - pos[0], p.pos[2] - pos[1]], minimap::on_map(car_arrow_dir([-z.x, -z.z]), frame.turn))
        });
        let opponents: Vec<(V, V)> = ghost.into_iter().chain(players).collect();
        let traps: Vec<(V, theme::Color)> = game.systems.run().and_then(|r| r.traps.as_ref()).map_or(vec![], |c| c.traps.iter().map(|t| ([t.at[0] - pos[0], t.at[1] - pos[1]], trap::map_color(t))).collect());
        let lens = lens_of(&mut self.lens, &self.cfg, d as usize, minimap::shape(screen));
        let image = lens.warp(pix, &self.cfg, &frame, minimap::on_map(car_arrow_dir(fwd), frame.turn), &traps, &opponents);
        self.image = Some((image, d as u32));
    }

    fn repaint_minimap(&mut self, frame: Frame, pos: V, d: f32) {
        self.mini_due |= frame.redraw;
        if let Some(rx) = &self.painting_mini {
            match rx.try_recv() {
                Ok(picture) => self.picture = picture,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.mini_due = true,
            }
            self.painting_mini = None;
        }
        if !self.mini_due {
            return;
        }
        self.mini_due = false;
        let (data, cfg, route) = (self.data.clone(), self.cfg, self.nav.line.clone());
        let at = minimap_paint::pixel_centre(pos, frame.xf[0]);
        let paint = move || Picture { pix: minimap_paint::paint_picture(&data, &cfg, &frame, at, d, &route), at, pic_m: frame.pic_m };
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

    fn map_picture(&mut self, screen: V) {
        let view = self.view(screen);
        if let Some((shot, rx)) = &self.painting {
            match rx.try_recv() {
                Ok(rgba) => {
                    self.image = Some((rgba, shot.side as u32));
                    self.shot = Some(*shot);
                    self.painting = None;
                }
                Err(TryRecvError::Disconnected) => self.painting = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let now = (view.center, view.zoom);
        let still = self.last_view.replace(now) == Some(now);
        if self.painting.is_some() || self.shot.is_some_and(|s| !s.stale(&view, still)) {
            return;
        }
        let shot = MapShot { center: view.center, zoom: view.zoom, side: map_side(screen) };
        let paint = MapPaint { data: self.data.clone(), cfg: self.cfg, shot };
        if self.shot.is_none() {
            self.image = Some((paint.run(), shot.side as u32));
            self.shot = Some(shot);
            return;
        }
        let (tx, rx) = channel();
        self.painting = Some((shot, rx));
        self.map_job = Some(Box::new(move || {
            let _ = tx.send(paint.run());
        }));
    }

    pub fn take_job(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        self.job.take().or_else(|| self.map_job.take())
    }

    fn view(&self, screen: V) -> MapView {
        self.page.view(screen, self.data.size_m)
    }

    pub fn map_tick(&mut self, pan: V, zoom: f32, dt: f32, screen: V) {
        let size_m = self.data.size_m;
        self.page.pan_held(pan, dt);
        self.page.zoom_held(zoom, dt, screen, size_m);
    }

    pub fn open_at(&mut self, car: V, screen: V) {
        (self.shot, self.painting, self.map_job, self.last_view) = (None, None, None, None);
        self.page.open_at(car, screen, self.data.size_m);
    }

    pub fn input(&mut self, ev: MapInput, screen: V) -> Option<MapOut> {
        if !self.page.open {
            return None;
        }
        let aim = self.page.input(ev, screen, self.data.size_m)?;
        let target = if self.page.anywhere { aim } else { self.data.snap_road(aim) };
        self.page.open = false;
        Some(MapOut::Teleport(target))
    }

    pub fn paint_map(&mut self, (car, fwd): (V, V), screen: V, font: &FontMetrics, out: &mut DrawList) {
        self.map_picture(screen);
        out.solid(chrome::past_edges(screen), theme::BLACK);
        let v = self.view(screen);
        if let Some(shot) = &self.shot {
            let (r, scale) = shot.place(&v);
            out.image_scaled(r, scale);
        }
        let d = minimap::home_rect(screen, self.cfg.size_frac, HUD_GAP)[2];
        out.triangle(minimap_paint::car_arrow(v.to_screen(car), car_arrow_dir(fwd), d), minimap_paint::PLAYER);
        let aim = self.page.aim(screen);
        let aim_world = v.to_world(aim);
        let target = v.to_screen(if self.page.anywhere { aim_world } else { self.data.snap_road(aim_world) });
        for i in 0..AIM_DOTS {
            let a = i as f32 * std::f32::consts::TAU / AIM_DOTS as f32;
            out.solid(Rect::new((target[0] + AIM_R * a.cos()).round() - 1.0, (target[1] + AIM_R * a.sin()).round() - 1.0, 3.0, 3.0), theme::GREEN);
        }
        let reach = AIM_R + 9.0;
        out.brackets(Rect::new((target[0] - reach).round(), (target[1] - reach).round(), 2.0 * reach, 2.0 * reach), theme::CORNER, theme::GREEN);
        if self.page.cursor.is_none() {
            let (x, y) = (aim[0].round(), aim[1].round());
            out.solid(Rect::new(x - 8.0, y - 1.0, 16.0, 2.0), theme::INK);
            out.solid(Rect::new(x - 1.0, y - 8.0, 2.0, 16.0), theme::INK);
        } else if (aim[0] - target[0]).hypot(aim[1] - target[1]) > 3.0 {
            out.disc([aim[0].round(), aim[1].round()], 2.5, theme::INK);
        }
        chrome::paint_map_frame(screen, if self.page.anywhere { "Pick a spot to teleport to" } else { "Pick a road to teleport to" }, font, out);
    }

    pub fn paint_top(&self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) -> f32 {
        if self.page.open {
            return 0.0;
        }
        let mut items = top_items(game);
        if minimap::upright(screen) {
            items.extend(Some(&self.warning).filter(|w| !w.is_empty()).cloned().map(TopItem::Warning));
            items.extend(game.systems.stunts.message().map(|m| TopItem::Money(m.to_string())));
        }
        if minimap::upright(screen) {
            return paint_upright_top(screen, self.mirror, header::corners_bottom(screen, self.landscape_button), &items, font, out);
        }
        paint_top_labels(screen, self.mirror, &items, font, out)
    }

    pub fn paint_countdown(&self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) {
        if let Some(n) = game.run_countdown().filter(|_| !self.page.open && !game.run_launching()) {
            let (text, size) = (n.max(1).to_string(), theme::BODY * COUNTDOWN_SCALE);
            let (w, h) = (font.width(&text, size), font.height(size));
            out.shadowed_text(font, &text, ((screen[0] - w) * 0.5).round(), ((screen[1] - h) * 0.4).round(), size, theme::GOLD);
        }
    }

    pub fn paint(&mut self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) {
        if self.page.open {
            self.paint_map(car_of(game), screen, font, out);
            return;
        }
        let run = game.run_hud();
        self.paint_minimap_image(game, screen);
        chrome::paint_minimap_lifted(screen, self.lift, out);
        if let Some((_, left, _)) = run {
            chrome::paint_minimap_readout(screen, self.lift, &chrome::distance_text(left as f32), theme::INK, font, out);
        }
        if let Some(text) = game.systems.stunts.message().filter(|_| !minimap::upright(screen)) {
            chrome::paint_stunt(screen, self.lift, text, font, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_minimap_picture_is_painted_on_the_calling_thread() {
        let data = minimap_paint::tests::blank();
        let mut hud = LiveHud::with_data(data);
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
        assert!((hud.picture.at[0] - 100.0).abs() < 10.0, "the new picture is centred near the car");
        drive(&mut hud, 200.0);
        drop(hud.take_job());
        drive(&mut hud, 201.0);
        assert!(hud.take_job().is_some(), "a thrown-away job is painted again");
    }

    #[test]
    fn the_trap_rail_sits_beside_the_mirror_and_leaves_the_top_stack_alone() {
        let font = ui::text::test_font(8.0);
        let screen = [1280.0, 720.0];
        let trap = |passed| {
            TopItem::Trap(trap::TrapPanel { shown: 0, target_mph: 57, speed_mph: 48, passed, left_m: 120.0, marks: Vec::new() })
        };
        let mirror = Rect::new(400.0, 20.0, 300.0, 110.0);
        let start = top_label_start(Some(mirror.bottom()));
        let mut out = DrawList::default();
        let items = [trap(None)];
        assert_eq!(paint_top_labels(screen, Some(mirror), &items, &font, &mut out), start);
        assert!(!out.quads.is_empty() && out.quads.iter().all(|q| q.rect[0] >= mirror.right() - 0.5));
        let mut out = DrawList::default();
        assert!(paint_top_labels(screen, None, &items, &font, &mut out) > top_label_start(None));
        let mut out = DrawList::default();
        let items = [trap(Some(crate::world_systems::run::speed_traps::Passed::At(57)))];
        assert_eq!(paint_top_labels(screen, Some(mirror), &items, &font, &mut out), start);
        assert!(!out.quads.is_empty() && out.quads.iter().all(|q| q.rect[0] >= mirror.right() - 0.5));
        let mut out = DrawList::default();
        let past_the_buttons = Rect::new(1000.0, 20.0, 300.0, 110.0);
        assert!(paint_top_labels(screen, Some(past_the_buttons), &[trap(None)], &font, &mut out) > top_label_start(Some(past_the_buttons.bottom())));
        assert!(!out.quads.is_empty(), "a rail that does not fit falls back to the top stack");
    }

    #[test]
    fn the_minimap_lens_follows_the_size_of_the_minimap() {
        let cfg = MinimapCfg::default();
        let mut kept = None;
        for (side, shape) in [(16, minimap::Shape::Round), (24, minimap::Shape::Round), (24, minimap::Shape::Square)] {
            assert!(lens_of(&mut kept, &cfg, side, shape).is(side, shape));
        }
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
    fn the_map_picture_is_repainted_at_screen_resolution_when_the_view_moves_or_zooms() {
        let screen = [1280.0, 720.0];
        let mut view = MapView { size: screen, center: [0.0, 0.0], zoom: 720.0 / 2000.0, size_m: 2000.0 };
        let shot = MapShot { center: view.center, zoom: view.zoom, side: map_side(screen) };
        assert!(!shot.stale(&view, false), "a fresh shot the size of the screen and its margin is sharp enough");
        view.center[0] += 200.0;
        assert!(shot.stale(&view, false), "panning off the margin starts a new picture");
        view.center[0] -= 200.0;
        view.zoom *= 1.4;
        assert!(shot.stale(&view, false), "zooming in past the stretch limit starts a new picture");
        view.zoom /= 1.4;
        view.zoom *= 1.1;
        assert!(!shot.stale(&view, false), "a small zoom is still sharp enough while moving");
        assert!(shot.stale(&view, true), "coming to rest at another zoom sharpens it");
        assert_eq!(map_side(screen) % 2.0, 0.0, "the picture's side is even");
    }

    #[test]
    fn the_map_picture_is_painted_at_screen_resolution_and_uploaded() {
        let mut hud = LiveHud::with_data(minimap_paint::tests::blank());
        let screen = [800.0, 400.0];
        hud.open_at([0.0, 0.0], screen);
        hud.map_picture(screen);
        let (pix, side) = hud.image.take().expect("the first map picture is painted at once");
        assert_eq!(side as f32, map_side(screen));
        assert_eq!(pix.len(), (side * side * 4) as usize);
        assert_eq!(hud.shot, Some(MapShot { center: [0.0, 0.0], zoom: hud.page.zoom, side: map_side(screen) }));
    }

    #[test]
    fn the_map_hides_the_drive_beside_a_notch() {
        let Some(bytes) = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn") else { return };
        let font = FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap();
        let mut hud = LiveHud::with_data(minimap_paint::tests::blank());
        let (screen, notch) = ([800.0, 400.0], 60.0);
        hud.open_at([0.0, 0.0], screen);
        let mut out = DrawList::default();
        hud.paint_map(([0.0, 0.0], [0.0, -1.0]), screen, &font, &mut out);
        let q = &out.quads[0];
        assert_eq!(q.color, theme::BLACK);
        assert!(q.rect[0] <= -notch && q.rect[0] + q.rect[2] >= screen[0] + notch, "{:?}", q.rect);
    }

    #[test]
    fn a_teleport_lands_on_the_nearest_road_unless_teleport_anywhere_is_on() {
        let mut hud = LiveHud::with_data(minimap_paint::tests::blank());
        let screen = [800.0, 400.0];
        hud.open_at([0.0, 0.0], screen);
        hud.page.anywhere = false;
        let _ = hud.input(MapInput::Move([500.0, 100.0]), screen);
        let _ = hud.input(MapInput::Down([500.0, 100.0]), screen);
        match hud.input(MapInput::Up([500.0, 100.0]), screen) {
            Some(MapOut::Teleport(p)) => assert_eq!(p, [0.0, 0.0], "the click snaps to the nearest road point"),
            None => panic!("a click teleports"),
        }
        assert!(!hud.page.open, "teleporting closes the map");
        hud.open_at([0.0, 0.0], screen);
        hud.page.anywhere = true;
        let _ = hud.input(MapInput::Move([600.0, 200.0]), screen);
        let expected = hud.page.view(screen, 1000.0).to_world([600.0, 200.0]);
        match hud.input(MapInput::Accept, screen) {
            Some(MapOut::Teleport(p)) => assert!((p[0] - expected[0]).abs() < 1e-3 && (p[1] - expected[1]).abs() < 1e-3, "anywhere lands exactly under the pointer"),
            None => panic!("accept teleports"),
        }
    }

    #[test]
    fn top_labels_clear_the_mirror_and_the_inset_is_centred_at_the_top() {
        let c = config::Config::defaults();
        let screen = [1280.0, 720.0];
        let r = mirror_rect(screen, &c, c.f64("horizontal_stretch") as f32);
        assert!(((r[0] + r[2] * 0.5) - screen[0] * 0.5).abs() <= 1.0, "not centred: {r:?}");
        assert_eq!(r[1], (screen[1] * c.f64("mirror_top_frac") as f32).round());
        let aspect = r[2] / r[3] / c.f64("horizontal_stretch") as f32;
        assert!((aspect - c.f64("mirror_aspect") as f32).abs() <= 0.2, "aspect {aspect}");
        assert_eq!(top_label_start(None), TOP_LABEL_MARGIN);
        let bottom = r[1] + r[3];
        assert!(top_label_start(Some(bottom)) >= bottom, "labels overlap the mirror");
        assert!(!mirror_shown_state(true, false, false, false, false, false));
        assert!(!mirror_shown_state(false, true, false, false, false, false));
        assert!(!mirror_shown_state(false, false, true, false, false, false));
        assert!(!mirror_shown_state(false, false, false, true, false, false));
        assert!(!mirror_shown_state(false, false, false, false, true, false));
        assert!(!mirror_shown_state(false, false, false, false, false, true));
        assert!(mirror_shown_state(false, false, false, false, false, false));
        assert!(!mirror_setting(None), "the mirror is off unless turned on");
        assert!(!mirror_setting(Some(&serde_json::json!(false))));
        assert!(mirror_setting(Some(&serde_json::json!(true))));
    }
}

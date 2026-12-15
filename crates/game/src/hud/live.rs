//! Everything the playing HUD needs beyond the gauges: the live minimap and the sat nav.

use super::map::V;
use super::minimap::{self, Frame, Minimap, MinimapCfg};
use super::minimap_paint::{self, MapData};
use super::nav::Nav;
use super::chrome;
use crate::Game;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use ui::theme;
use ui::{DrawList, FontMetrics};

const HUD_GAP: f32 = 18.0;
pub const TOP_LABEL_GAP: f32 = 9.0;
pub const TOP_LABEL_MARGIN: f32 = 18.0;

const COUNTDOWN_SCALE: u32 = 8;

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
    mirror_on(game) && mirror_shown_state(game.menu_up, game.paused, game.systems.playback.is_some(), game.systems.spectate.is_some(), game.flyover_wanted(), game.systems.wrecked)
}

pub fn mirror_rect(screen: [f32; 2], c: &config::Config, presented_stretch: f32) -> [f32; 4] {
    let aspect = c.f64("mirror_aspect") as f32 * presented_stretch;
    ui::stretch::mirror_inset(screen, c.f64("mirror_width_frac") as f32, aspect, c.f64("mirror_top_frac") as f32)
}

pub fn top_label_start(mirror_bottom: Option<f32>) -> f32 {
    mirror_bottom.map_or(TOP_LABEL_MARGIN, |b| (b + TOP_LABEL_GAP).max(TOP_LABEL_MARGIN))
}

pub struct LiveHud {
    data: Arc<MapData>,
    mini: Minimap,
    cfg: MinimapCfg,
    picture: Picture,
    painting_mini: Option<Receiver<Picture>>,
    mini_due: bool,
    pub image: Option<(Vec<u8>, u32)>,
    job: Option<Box<dyn FnOnce() + Send>>,
    pub nav: Nav,
    pub lift: f32,
    pub mirror_bottom: Option<f32>,
    level: Option<Arc<(Vec<u8>, u32)>>,
    painting_level: Option<Receiver<(Vec<u8>, u32)>>,
    level_job: Option<Box<dyn FnOnce() + Send>>,
}

pub const LEVEL_PICTURE_PX: usize = 2048;

fn car_arrow_dir(fwd: V) -> V {
    let len = fwd[0].hypot(fwd[1]).max(1e-6);
    [fwd[0] / len, fwd[1] / len]
}

fn car_of(game: &Game) -> (V, V) {
    let t = &game.car.vehicle.transform;
    ([t.origin.x, t.origin.z], [-t.basis.column(2).x, -t.basis.column(2).z])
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
        let data = MapData::new(&streamer.terrain.bake.raw, &level.json, &level.cover);
        Some(LiveHud::with_data(data))
    }

    fn with_data(data: MapData) -> LiveHud {
        LiveHud { data: Arc::new(data), mini: Minimap::default(), cfg: MinimapCfg::default(), picture: Picture::default(), painting_mini: None, mini_due: false, image: None, job: None, nav: Nav::default(), lift: 0.0, mirror_bottom: None, level: None, painting_level: None, level_job: None }
    }

    pub fn update(&mut self, game: &Game, dt: f32) {
        self.nav.update(game, dt);
        let snow = game.world_snow();
        if snow != self.data.snow {
            let mut data = (*self.data).clone();
            data.snow = snow;
            self.data = Arc::new(data);
            (self.picture, self.painting_mini, self.mini_due) = (Picture::default(), None, true);
            (self.level, self.painting_level, self.level_job) = (None, None, None);
        }
    }

    fn paint_minimap_image(&mut self, game: &Game, screen: V) {
        let (pos, fwd) = game.spectate_ground().unwrap_or_else(|| car_of(game));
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
        let mut image = minimap_paint::warp(pix, &self.cfg, &frame, d as usize, minimap::on_map(car_arrow_dir(fwd), frame.turn), ghost);
        let players: Vec<(V, V)> = game
            .systems
            .lobby
            .iter()
            .flat_map(|l| l.poses())
            .filter(|p| game.systems.spectate.as_ref() != Some(&p.id))
            .map(|p| {
                let z = physics::vehicle::basis_from_quat(p.rot).column(2);
                ([p.pos[0] - pos[0], p.pos[2] - pos[1]], minimap::on_map(car_arrow_dir([-z.x, -z.z]), frame.turn))
            })
            .collect();
        minimap_paint::paint_players(&mut image, &self.cfg, &frame, d as usize, &players);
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
        let paint = move || Picture { pix: minimap_paint::paint_picture(&data, &cfg, &frame, pos, d, &route), at: pos, pic_m: frame.pic_m };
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

    pub fn level_picture(&mut self) -> Option<Arc<(Vec<u8>, u32)>> {
        if let Some(rx) = &self.painting_level {
            if let Ok(p) = rx.try_recv() {
                self.level = Some(Arc::new(p));
                self.painting_level = None;
            }
        }
        if self.level.is_none() && self.painting_level.is_none() {
            let (tx, rx) = channel();
            let data = self.data.clone();
            let job: Box<dyn FnOnce() + Send> = Box::new(move || {
                let _ = tx.send((minimap_paint::paint_level(&data, LEVEL_PICTURE_PX), LEVEL_PICTURE_PX as u32));
            });
            self.level_job = Some(job);
            self.painting_level = Some(rx);
        }
        self.level.clone()
    }

    pub fn take_job(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        self.job.take().or_else(|| self.level_job.take())
    }

    pub fn paint(&mut self, game: &Game, screen: V, font: &FontMetrics, out: &mut DrawList) {
        let mut y = top_label_start(self.mirror_bottom);
        let c = &game.config;
        let warning = chrome::off_road_text(game.systems.off_road_s, c.f64("off_road_warning_after_s"), c.f64("off_road_reset_timeout_s"));
        if let Some(text) = warning {
            y = chrome::paint_top_label(screen, y, &text, font, out) + TOP_LABEL_GAP;
        }
        if let Some((label, wait)) = game.spectate_hud() {
            y = chrome::paint_top_label(screen, y, &label, font, out) + TOP_LABEL_GAP;
            if let Some((delta, ahead)) = game.spectate_delta() {
                y = chrome::paint_top_label_in(screen, y, &delta, if ahead { theme::GREEN } else { theme::RED }, font, out) + TOP_LABEL_GAP;
            }
            if let Some(wait) = wait {
                y = chrome::paint_top_label(screen, y, &wait, font, out) + TOP_LABEL_GAP;
            }
        }
        if let Some(text) = game.lobby_wreck_hud() {
            y = chrome::paint_top_label_in(screen, y, &text, theme::RED, font, out) + TOP_LABEL_GAP;
        }
        if let Some(text) = game.lobby_wait_hud() {
            y = chrome::paint_top_label(screen, y, &text, font, out) + TOP_LABEL_GAP;
        }
        let run = game.run_hud();
        if let Some((delta, ahead, _, penalty)) = &run {
            let below = chrome::paint_top_label_in(screen, y, delta, if *ahead { theme::GREEN } else { theme::RED }, font, out);
            if let Some(text) = penalty {
                chrome::paint_top_label_in(screen, below, text, theme::RED, font, out);
            }
        }
        if let Some(n) = game.run_countdown().filter(|_| run.is_none()) {
            let (text, size) = (n.max(1).to_string(), theme::BODY * COUNTDOWN_SCALE);
            let (w, h) = (font.width(&text, size), font.height(size));
            out.shadowed_text(font, &text, ((screen[0] - w) * 0.5).round(), ((screen[1] - h) * 0.4).round(), size, theme::GOLD);
        }
        self.paint_minimap_image(game, screen);
        chrome::paint_minimap_lifted(screen, self.lift, out);
        if let Some((_, _, left, _)) = run {
            chrome::paint_minimap_readout(screen, self.lift, &chrome::distance_text(left as f32), theme::INK, font, out);
        }
        if let Some(text) = game.systems.stunts.message() {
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

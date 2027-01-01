//! Paints the driving screen: dial, banner, sat nav, buttons and the debug readouts.

use super::perf_overlay::Perf;
use super::{fullscreen_rect, shift_quads, Shell};
use game::hud::chrome;
use game::hud::{dash, dial};
use game::hud::hud::{boost_text, corner_index, gear_text, seed_text};
use game::hud::live::LiveHud;
use game::{DebugOverlay, Game};
use ui::Rect;

const HUD_GAP: f32 = 18.0;
const TYRE_PLOT_FULL_SCALE_N_PER_KG: f64 = 7.5;

impl Shell {
    pub(super) fn paint_hud(&mut self, game: &Game, screen: [f32; 2], dt: f32, seconds: f32) {
        let shutter_s = if self.menus.is_open() { 0.0 } else { self.list.shutter_s };
        self.hud.update_health(game, dt);
        self.hud.update_gauges(game);
        let covered = self.menus.is_open() || self.photo.is_some() || self.live.as_ref().is_some_and(|l| l.page.open);
        self.touch.configure(game::touch::scheme_from_setting(game.profile.get_setting(game::touch::SETTING_KEY)), screen, game.car.drivetrain.engine.config.has_nitrous(), game::touch::Params::from_config(&game.config));
        if covered {
            self.touch.clear();
        }
        let deck = self.touch.deck().filter(|_| !covered);
        let upright = game::hud::minimap::upright(screen);
        let lift = if let Some(d) = deck { d.y - screen[1] } else if self.touch.active && !covered { game::touch::bottom_band_lift(&self.touch.layout().button_rects(), screen, HUD_GAP) } else { 0.0 };
        let mut r = dial::home_rect(screen, HUD_GAP);
        r[1] += lift;
        self.hud.camera_flash = game.trap_flash();
        self.hud.paint_flash(screen, &mut self.list);
        if game.debug_overlay != DebugOverlay::Off {
            self.paint_debug(game);
            chrome::paint_yaw(screen, lift, &game.car.yaw, &self.font, &mut self.list);
        }
        let wrong = game.wrong_way();
        if let Some(why) = wrong.filter(|_| wrong != self.wrong_way) {
            self.banner.show("Wrong way", why.advice());
        }
        self.wrong_way = wrong;
        self.banner.tick(dt);
        let mirror = (game::hud::live::mirror_shown(game) && !self.eye_set && self.photo.is_none() && self.loading.is_none()).then(|| {
            let r = game::hud::live::mirror_rect(self.screen, &game.config, self.frame_stretch);
            ui::Rect::new(r[0] - self.inset[0][0], r[1] - self.inset[0][1], r[2], r[3])
        });
        let ready_gone = self.leaving.is_none();
        if ready_gone && !self.menus.is_open() {
            self.arrivals.controls.step(dt);
            if mirror.is_some() {
                self.arrivals.mirror.step(dt);
            }
        }
        if self.live.is_none() {
            self.live = LiveHud::new(game);
        }
        let mut top_bottom = 0.0;
        if let Some(live) = &mut self.live {
            live.lift = game::hud::minimap::lift(screen, lift);
            live.landscape_button = self.menus.model.can_landscape;
            live.warning = if deck.is_some() { self.hud.cooling_text.clone() } else { String::new() };
            live.mirror = mirror;
            live.update(game, dt);
            if !self.menus.is_open() {
                let from = self.list.quads.len();
                top_bottom = live.paint_top(game, screen, &self.font, &mut self.list);
                self.perf.top_quads = self.list.quads.len() - from;
                if ready_gone && self.list.quads.len() > from {
                    self.arrivals.labels.step(dt);
                }
                self.arrivals.labels.from_top(&mut self.list.quads[from..], self.inset[0][1], shutter_s);
                live.paint_countdown(game, screen, &self.font, &mut self.list);
            }
        }
        let clear = game::hud::minimap::clear_of(screen, game::hud::minimap::MinimapCfg::default().size_frac, HUD_GAP);
        self.banner.paint(screen, top_bottom.max(clear), &self.font, &mut self.list);
        let low_from = self.list.quads.len();
        if !covered && deck.is_none() {
            self.hud.paint_dial(r, &self.font, seconds, &mut self.list);
        }
        self.arrivals.controls.from_bottom(&mut self.list.quads[low_from..], screen[1], self.inset[1][1], shutter_s);
        let (pan, zoom) = (self.map_touch.pan_dir(), self.map_touch.zoom_dir());
        let Some(live) = &mut self.live else { return };
        let map_open = live.page.open;
        if !self.menus.is_open() {
            live.map_tick(pan, zoom, dt, screen);
        }
        let buttons_from = self.list.quads.len();
        if !game.systems.wrecked() {
            if !self.menus.is_open() && !map_open {
                chrome::paint_pause_button(screen, &mut self.list);
            }
            if self.menus.model.can_fullscreen && !self.menus.is_open() && !map_open {
                chrome::paint_fullscreen_button(chrome::fullscreen_button(screen), &mut self.list);
            }
            if self.menus.model.can_landscape && !self.menus.is_open() && !map_open {
                chrome::paint_landscape_button(chrome::landscape_button(screen, false), &mut self.list);
            }
        }
        self.arrivals.controls.from_top(&mut self.list.quads[buttons_from..], self.inset[0][1], shutter_s);
        let mut low_from = self.list.quads.len();
        if !self.menus.is_open() {
            live.paint(game, screen, &self.font, &mut self.list);
            if map_open && self.menus.model.can_fullscreen {
                chrome::paint_fullscreen_button(fullscreen_rect(true, screen), &mut self.list);
            }
            if map_open && self.menus.model.can_landscape {
                chrome::paint_landscape_button(chrome::landscape_button(screen, true), &mut self.list);
            }
        }
        if upright && !map_open {
            self.arrivals.controls.from_top(&mut self.list.quads[low_from..], self.inset[0][1], shutter_s);
            low_from = self.list.quads.len();
        }
        if let Some(d) = deck {
            dash::paint(d, screen, &self.hud.dial, &self.font, seconds, &mut self.list);
        }
        if !covered {
            self.touch.paint(&self.font, &mut self.list);
        }
        if !map_open {
            self.arrivals.controls.from_bottom(&mut self.list.quads[low_from..], screen[1], self.inset[1][1], shutter_s);
        }
    }

    pub(super) fn paint_menu_corner(&mut self, game: &Game, screen: [f32; 2], start: [f32; 2]) {
        let from = self.list.quads.len();
        if self.menus.model.can_fullscreen && !game.systems.wrecked() {
            chrome::paint_fullscreen_button(fullscreen_rect(true, screen), &mut self.list);
        }
        let mut corner = chrome::menu_corner(screen);
        if self.menus.model.can_landscape && !game.systems.wrecked() {
            corner = chrome::landscape_button(screen, true);
            chrome::paint_landscape_button(corner, &mut self.list);
        }
        let lobby = game.systems.lobby().map(|l| (l.code(), l.count()));
        let counting = self.menus.painted().and_then(|(p, _)| p.results.as_ref()).map(|r| r.purse_at(self.painted_t));
        let left = chrome::paint_money(corner, self.menus.shows_money().then(|| counting.unwrap_or(game.profile.money)), lobby, &self.font, &mut self.list);
        self.menus.tree.corner = [screen[0] - left, chrome::menu_corner(screen).bottom()];
        shift_quads(&mut self.list.quads[from..], start);
    }

    fn paint_debug(&mut self, game: &Game) {
        let (d, e) = (&game.car.drivetrain, &game.car.drivetrain.engine);
        let step = self.font.height(1) + ui::theme::LINE_SPACING;
        let lines = [
            format!("{} km/h", (game.car.vehicle.linear_velocity.length() * 3.6).round()),
            gear_text(e.gear),
            format!("{} rpm", ui::number::grouped(e.rpm().round() as i64)),
            boost_text(e.config.has_forced_induction(), e.boost_reading() as f32),
            seed_text(game.config.f64("track_seed") as i64),
        ];
        let mut y = 8.0;
        for line in &lines {
            self.list.shadowed_text(&self.font, line, 8.0, y, 1, ui::theme::INK);
            y += step;
        }
        let mut tyres = [None; 4];
        let t = &game.car.vehicle.transform;
        for &i in d.live_contacts() {
            let local_x = (d.contacts[i].cp - t.origin).dot(t.basis.column(0));
            let c = &d.contacts[i];
            tyres[corner_index(d.specs[i].use_as_traction, local_x)] = Some(chrome::TyreCurve {
                slip_peak: c.slip_peak,
                slide_ratio: c.slide_ratio,
                fall_span: c.fall_span,
                grip_n: c.mu * c.n_force,
                slip: d.wheel_grip_usage(i) * c.slip_peak,
                slip_angle_rad: c.slip_angle,
            });
        }
        self.paint_ffb(8.0 + (chrome::TYRE_PLOT[0] + 8.0) * 2.0, y);
        chrome::paint_tyre_curves([8.0, y], game.car.vehicle.mass as f64 * TYRE_PLOT_FULL_SCALE_N_PER_KG, &tyres, &self.font, &mut self.list);
        let dm = &game.car.damage;
        y += (step + chrome::TYRE_PLOT[1] + 8.0) * 2.0;
        for (i, corner) in ["FL", "FR", "RL", "RR"].iter().enumerate() {
            let line = format!("{corner} wheel {:+.1} deg {:.0} cm, damper -{:.1}%", dm.wheel_toe[i].to_degrees(), dm.mounts[i].moved.length() * 100.0, dm.damper_wear[i] * 100.0);
            self.list.shadowed_text(&self.font, &line, 8.0, y, 1, ui::theme::INK);
            y += step;
        }
    }

    fn paint_ffb(&mut self, x: f32, y: f32) {
        let half = Perf::BAR_MAX_PX / 2.0;
        self.list.solid(Rect::new(x, y, Perf::BARS as f32, Perf::BAR_MAX_PX), [0.0, 0.0, 0.0, 0.35]);
        self.list.solid(Rect::new(x, y + half, Perf::BARS as f32, 1.0), [1.0, 1.0, 1.0, 0.3]);
        let at = |v: f32| (y + half - v.clamp(-1.0, 1.0) * half).round();
        let mut prev = None;
        for (i, &v) in self.perf.ffb.iter().enumerate() {
            let b = at(v);
            let a = prev.unwrap_or(b);
            self.list.solid(Rect::new(x + i as f32, a.min(b), 1.0, (a - b).abs().max(1.0)), [0.3, 1.0, 0.4, 1.0]);
            prev = Some(b);
        }
    }
}

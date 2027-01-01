//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

mod effects;
mod hud_paint;
mod keys;
mod perf_overlay;
mod photo;

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::live::{teleport_anywhere, LiveHud, MapOut};
use game::hud::arrival::Arrival;
use game::hud::map_page::MapInput;
use game::hud::hud::Hud;
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::menu_sound::{Gate, MenuSound};
use game::pages::menus::{caret_visible, Menus};
use game::pages::ready::Leaving;
use game::pages::settings::TextKey;
use game::shell::orbit::{FlyIn, IdleOrbit, Orbit};
use game::Game;
use gdcompat::Vec3;
use platform::input::{Button, DeviceEvent, PadAxis, PadButton, TouchKind};
use platform::soft_keyboard::TextKind;
use render::{FrameStats, Gpu, Renderer, UiPass};
use ui::nav::Action;
use ui::{paint, DrawList, FontMetrics, Quad, Rect, Tree};

use keys::{action, event_from_device, is_press, is_toggle, stick_push};
use perf_overlay::Perf;
use photo::Photo;

const DEV_MODE_KEY: &str = "dev_mode";
fn probe_devices() -> Vec<game::pages::settings::DeviceReport> {
    Some(platform::dinput::reports()).filter(|d| !d.is_empty()).unwrap_or_else(platform::pads::reports).into_iter().map(|r| game::pages::settings::DeviceReport { name: r.name, lines: r.lines }).collect()
}

fn dev_mode(game: &Game) -> bool {
    game.profile.get_setting(DEV_MODE_KEY).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

const FONT: &str = "fonts/Jersey10.ttf.tapn";
const RENDER_HEIGHT: f32 = 720.0;

pub enum Screen {
    Hud,
    Pause,
    Loading,
}

use game::pages::common::CARD_ICONS;

pub async fn load_font(assets: &str) -> Result<FontMetrics, String> {
    let paths: Vec<String> = std::iter::once(format!("{assets}/{FONT}")).chain(CARD_ICONS.iter().map(|n| format!("{assets}/icons/cards/{n}.png.tapn"))).collect();
    let mut got = platform::load_many(&paths).await.into_iter();
    let mut font = FontMetrics::from_font(&assets::font::Font::load(&got.next().unwrap()?)?)?;
    for (name, bytes) in CARD_ICONS.into_iter().zip(got) {
        let bytes = bytes?;
        let t = assets::texture::Texture::load(&bytes)?;
        let (w, h) = (t.width as usize, t.height as usize);
        let step = t.pixels.len() / (w * h).max(1);
        let alpha: Vec<u8> = t.pixels.chunks_exact(step.max(1)).map(|p| if step == 4 { p[3] } else { p[0] }).collect();
        font.add_icon(name, w as u32, h as u32, &alpha);
    }
    Ok(font)
}

#[derive(Default)]
struct Arrivals {
    controls: Arrival,
    labels: Arrival,
    mirror: Arrival,
}

pub struct Shell {
    pub ffb_retry: bool,
    pub wheel_off: bool,
    pub wheel_config: Option<String>,
    fullscreen_request: Option<bool>,
    landscape_request: bool,
    safe_px: [i32; 4],
    menu_safe_px: [i32; 4],
    inset: [[f32; 2]; 2],
    font: FontMetrics,
    pass: UiPass,
    on_surface: bool,
    frame_stretch: f32,
    list: DrawList,
    tree: Tree,
    loading: Option<(Loading, LoadingPage)>,
    menus: Menus,
    menu_gate: Gate,
    shown_bindings: Option<serde_json::Value>,
    pub touch: game::touch::Controls,
    stick: [i8; 2],
    command: bool,
    alt: bool,
    pub banner: Banner,
    wrong_way: Option<game::world_systems::run::WrongWay>,
    hud: Hud,
    live: Option<LiveHud>,
    mouse: [f32; 2],
    pub(crate) window: (u32, u32),
    screen: [f32; 2],
    perf: Perf,
    photo: Option<Photo>,
    eye_set: bool,
    signs_key: Option<(usize, Vec<game::world::LinePose>, Option<String>)>,
    line_signs: LineSigns,
    intro_cam: Option<IntroCam>,
    fly_in: Option<FlyIn>,
    idle: IdleOrbit,
    previews: Option<render::CarPreview>,
    run_rev: u64,
    painted: String,
    painted_t: f32,
    ticked_t: f32,
    count_tick: bool,
    ready_quads: Option<std::ops::Range<usize>>,
    leaving: Option<Leaving>,
    arrivals: Arrivals,
    pub map_touch: crate::map_input::MapTouch,
}

const IDLE_SPEED_MPS: f32 = 0.5;
const FLY_IN_REACH_M: f32 = 3.0;

struct IntroCam {
    orbit: Orbit,
    fov: f32,
}

fn car_centre(game: &Game) -> gdcompat::Vec3 {
    game.car.vehicle.transform.origin + gdcompat::Vec3::UP
}

fn pick(len: usize) -> usize {
    platform::now_ms() as usize % len.max(1)
}

fn spectate_key(ev: &DeviceEvent) -> Option<&'static str> {
    match ev {
        DeviceEvent::Key { code, pressed: true } if code == "ArrowLeft" || code == "KeyA" => Some("spec:prev"),
        DeviceEvent::Key { code, pressed: true } if code == "ArrowRight" || code == "KeyD" => Some("spec:next"),
        DeviceEvent::PadButton { button: PadButton::DPadLeft, pressed: true, .. } => Some("spec:prev"),
        DeviceEvent::PadButton { button: PadButton::DPadRight, pressed: true, .. } => Some("spec:next"),
        _ => None,
    }
}

impl Shell {
    pub async fn load(gpu: &Gpu, assets: &str) -> Result<Shell, String> {
        Ok(Shell::with_font(gpu, load_font(assets).await?))
    }

    pub fn with_font(gpu: &Gpu, font: FontMetrics) -> Shell {
        let a = &font.atlas;
        let pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
        Shell { ffb_retry: false, wheel_off: false, wheel_config: None, fullscreen_request: None, landscape_request: false, safe_px: [0; 4], menu_safe_px: [0; 4], inset: [[0.0; 2]; 2], font, pass, on_surface: false, frame_stretch: 1.0, list: DrawList::default(), tree: Tree::new(), loading: None, menus: { let mut m = Menus::default(); m.probe = Some(probe_devices); m }, menu_gate: Gate::default(), shown_bindings: None, touch: game::touch::Controls::new(game::touch::Params::from_config(&config::Config::defaults())), stick: [0; 2], command: false, alt: false, banner: Banner::default(), wrong_way: None, hud: Hud::default(), live: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default(), photo: None, eye_set: false, signs_key: None, line_signs: LineSigns::default(), intro_cam: None, fly_in: None, idle: Default::default(), previews: None, run_rev: 0, painted: String::new(), painted_t: 0.0, ticked_t: 0.0, count_tick: false, ready_quads: None, leaving: None, arrivals: Arrivals::default(), map_touch: Default::default() }
    }

    pub fn lay_out_for_window(&mut self, size: (u32, u32)) {
        self.on_surface = true;
        self.set_window(size);
    }

    pub fn show_photos(&mut self, gpu: &Gpu, taken: &[bool], sheet: Option<&wgpu::TextureView>) {
        if self.list.photos == taken {
            return;
        }
        self.list.photos = taken.to_vec();
        if let Some(sheet) = sheet {
            self.pass.set_photos(&gpu.device, sheet);
        }
    }

    pub fn missing_previews(&self) -> Vec<String> {
        self.list.preview_cells.iter().filter(|id| !self.list.preview_ready.contains(id)).cloned().collect()
    }

    pub fn add_preview(&mut self, gpu: &Gpu, id: &str, source: &render::CarSource) -> Result<(), String> {
        let strip = self.previews.get_or_insert_with(|| {
            let strip = render::CarPreview::new(&gpu.device, (ui::PREVIEW_SHEET[0] as u32, ui::PREVIEW_SHEET[1] as u32));
            self.pass.set_preview(&gpu.device, strip.view());
            strip
        });
        strip.add(&gpu.device, &gpu.queue, id, source)
    }

    fn render_previews(&mut self, gpu: &Gpu, seconds: f32) {
        let Some(strip) = self.previews.as_mut().filter(|_| !self.list.preview_cells.is_empty()) else { return };
        let c = config::Config::defaults();
        let yaw = (c.f64("card_carousel_car_spin_deg_per_s") as f32 * seconds).to_radians();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        strip.render(&gpu.queue, &mut enc, &self.list.preview_cells, &self.list.preview_spots(), self.list.preview_px, yaw, c.f64("card_carousel_car_preview_fov_deg") as f32, c.f64(if self.menus.painted().is_some() { "panel_car_preview_frame_margin" } else { "card_carousel_car_preview_frame_margin" }) as f32);
        gpu.queue.submit([enc.finish()]);
    }

    pub fn attach_surface(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) {
        let a = &self.font.atlas;
        self.pass = UiPass::new(&gpu.device, &gpu.queue, format, a.width, a.height, &a.coverage);
        self.on_surface = true;
    }

    pub fn perf_wants_stats(&self) -> bool {
        self.perf.wants_stats()
    }

    pub fn wheel_setup_takes_button(&self, pressed: bool) -> bool {
        self.menus.wheel_setup_takes_button(pressed)
    }

    pub fn wheel_axis(&mut self, code: &str, value: f32) {
        self.menus.wheel_axis(code, value);
    }

    pub fn wheel_press(&mut self, code: &str, game: &mut Game) {
        let fx = self.menus.wheel_press(code);
        self.apply(fx, game);
    }

    pub fn dismiss_ffb_failed(&mut self) {
        self.menus.dismiss_ffb_failed();
    }

    pub fn show_ffb_failed(&mut self, error: &str) -> bool {
        self.menus.show_ffb_failed(error)
    }

    pub fn feed_ffb(&mut self, force: f32) {
        self.perf.push_ffb(force);
    }

    pub fn feed_perf(&mut self, gpu: Option<FrameStats>, building: Option<usize>, scenery: (usize, usize)) {
        self.perf.feed(gpu, building, scenery);
    }

    pub fn feed_period(&mut self, period_s: f32) {
        self.perf.tick(period_s);
    }

    pub fn feed_busy(&mut self, ms: f32) {
        self.perf.push_busy(ms);
    }

    pub fn screen(&self) -> Screen {
        if self.loading.is_some() {
            Screen::Loading
        } else if self.menus.is_open() {
            Screen::Pause
        } else {
            Screen::Hud
        }
    }

    pub fn arrow_rows(&self, game: &Game) -> Option<[f32; 12]> {
        let live = self.live.as_ref().filter(|l| !l.page.open)?;
        let o = game.view()?.transform.origin;
        live.nav.arrow_rows([o.x, o.y, o.z])
    }

    pub fn beam(&self) -> Option<[f32; 3]> {
        self.live.as_ref().filter(|l| !l.page.open)?.nav.beam
    }

    fn offer_dev(&mut self, game: &Game) {
        self.menus.set_weathers(game.dev_weather_ids(), &game.systems.forced_weather);
        self.menus.model.dev = true;
        self.menus.model.dev_mode = dev_mode(game);
        self.menus.model.dev_teleport_anywhere = teleport_anywhere(game);
    }

    pub fn preview_run_page(&mut self, page: game::pages::run::RunPage) {
        self.painted = page.id.clone();
        self.painted_t = 10.0;
        self.menus.open_run(page);
    }

    fn load_tuning(&mut self, game: &Game) {
        self.menus.tune = game::fitting::tuning_of(&game.catalogue, &game.profile.owned);
        self.menus.tune_default = game::fitting::tuning_default_of(&game.catalogue, &game.profile.owned);
        self.menus.tune_aero = game::fitting::makes_downforce(&game.fitted);
        self.menus.tune_split = if game.car.drivetrain.drive_mode != engine_sim::drivetrain::DriveMode::Awd {
            game::pages::tune::Split::Hidden
        } else if game::fitting::gearbox_upgraded(&game.profile.owned) {
            game::pages::tune::Split::Open(game.config.f64("diff_center_split_front") as f32)
        } else {
            game::pages::tune::Split::Locked
        };
    }

    pub fn open_pause(&mut self, game: &mut Game) {
        if game.systems.wrecked() {
            return;
        }
        self.offer_dev(game);
        self.menus.pause_model = game.pause_model();
        self.load_tuning(game);
        if !self.menus.is_open() {
            self.menus.toggle();
        }
        self.hold(game);
    }

    pub fn reboot(&mut self) {
        self.menus.close();
        self.live = None;
        self.run_rev = 0;
        self.begin_loading();
    }

    pub fn begin_loading(&mut self) {
        let l = Loading::new(&mut pick);
        self.tree = Tree::new();
        let p = loading::build(&mut self.tree, &l);
        self.loading = Some((l, p));
    }

    pub fn quads(&self) -> &[ui::draw::Quad] {
        &self.list.quads
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn end_loading(&mut self) {
        self.loading = None;
        self.tree = Tree::new();
    }

    pub fn input(&mut self, ev: &DeviceEvent, game: &mut Game) {
        if is_press(ev) {
            self.idle.reset();
        }
        self.map_touch.track(ev);
        let stick_pressed = self.track_held(ev);
        let k = [self.screen[0] / self.window.0.max(1) as f32, self.screen[1] / self.window.1.max(1) as f32];
        let finger = self.map_touch.feed(ev, k, self.inset[0]);
        if self.loading.is_some() {
            return;
        }
        if self.menus.busy_visible() {
            return;
        }
        if self.photo.is_some() {
            if self.photo_input(ev) {
                self.photo = None;
                self.menus.open_at("Photo Mode");
                self.menus.went_back();
                self.hold(game);
            }
            return;
        }
        if self.menus.is_capturing() {
            if let DeviceEvent::Key { code, pressed: true } = ev {
                if code == "Escape" {
                    self.menus.cancel_capture();
                    self.menus.went_back();
                    return;
                }
            }
            if let Some(e) = event_from_device(ev) {
                let fx = self.menus.capture(e);
                let for_the_other_device = self.menus.is_capturing();
                if for_the_other_device && (is_toggle(ev) || action(ev) == Some(Action::Back)) {
                    self.menus.cancel_capture();
                    self.menus.went_back();
                }
                self.apply(fx, game);
                return;
            }
        }
        if game.systems.run_screen == game::world_systems::run::game::Screen::Waiting && !self.menus.is_open() {
            if let Some(k) = spectate_key(ev) {
                game.run_key(k);
                return;
            }
        }
        if let (DeviceEvent::Text(t), game::world_systems::run::game::Screen::JoinCode) = (ev, game.systems.run_screen) {
            let shortcut = self.shortcut();
            for c in t.chars().filter(|c| c.is_ascii_alphabetic() && !shortcut) {
                self.type_code(game, &format!("type:{}", c.to_ascii_lowercase()));
            }
            return;
        }
        if let DeviceEvent::Key { code, pressed: true } = ev {
            if game.systems.run_screen == game::world_systems::run::game::Screen::JoinCode {
                if code == "Backspace" {
                    self.type_code(game, "type:back");
                    return;
                }
                if code.starts_with("Key") || code == "Space" {
                    return;
                }
            }
        }
        if self.typed(ev) {
            return;
        }
        if !self.menus.is_open() && self.live.as_ref().is_some_and(|l| l.page.open || !game.systems.wrecked()) {
            let resizing = match ev {
                DeviceEvent::MouseButton { button: Button::Left, pressed: true } => self.resize_button_hit(self.mouse),
                DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => self.resize_button_hit([*x, *y]),
                _ => false,
            };
            if let Some(m) = finger.or_else(|| crate::map_input::map_input(ev, self.hud_logical(self.mouse))).filter(|_| !resizing) {
                let screen = self.safe_size();
                let live = self.live.as_mut().unwrap();
                let was_open = live.page.open;
                live.page.anywhere = teleport_anywhere(game);
                if !was_open {
                    if m == MapInput::Toggle && game.can_open_map() {
                        let t = &game.car.vehicle.transform;
                        live.open_at([t.origin.x, t.origin.z], screen);
                    }
                } else if let Some(MapOut::Teleport(p)) = live.input(m, screen) {
                    game.teleport_to(p);
                }
                let open = live.page.open;
                self.hold(game);
                if was_open || open {
                    return;
                }
            }
        }
        let fx = match ev {
            DeviceEvent::Key { code, pressed: true } if code == "KeyH" => {
                game.debug_overlay = game.debug_overlay.next();
                vec![]
            }
            DeviceEvent::Key { code, pressed: true } if code == "KeyP" => {
                self.perf.toggle();
                vec![]
            }
            DeviceEvent::MouseMove { .. } => {
                let p = self.logical(self.mouse);
                self.menus.pointer_move(p)
            }
            DeviceEvent::Wheel { dy, .. } if self.menus.is_open() => {
                self.menus.wheel(-*dy);
                vec![]
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } if self.pause_button_hit(self.mouse) => {
                self.open_pause(game);
                return;
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } if self.fullscreen_button_hit(self.mouse) => {
                self.fullscreen_request = Some(!self.menus.model.fullscreen);
                return;
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } if self.landscape_button_hit(self.mouse) => {
                self.landscape_request = true;
                return;
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } => {
                let p = self.logical(self.mouse);
                self.menus.pointer_down(p)
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: false } => {
                let p = self.logical(self.mouse);
                self.menus.pointer_up(p)
            }
            DeviceEvent::Touch { kind: TouchKind::Move, x, y, .. } => {
                let p = self.logical([*x, *y]);
                self.menus.pointer_move(p)
            }
            DeviceEvent::Touch { kind: TouchKind::Up, x, y, .. } => {
                self.menus.model.touch = true;
                let p = self.logical([*x, *y]);
                self.menus.pointer_up(p)
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } if self.pause_button_hit([*x, *y]) => {
                self.open_pause(game);
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } if self.fullscreen_button_hit([*x, *y]) => {
                self.fullscreen_request = Some(!self.menus.model.fullscreen);
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } if self.landscape_button_hit([*x, *y]) => {
                self.landscape_request = true;
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => {
                self.menus.model.touch = true;
                let p = self.logical([*x, *y]);
                self.menus.pointer_down(p)
            }
            DeviceEvent::PadAxis { axis: PadAxis::LeftX | PadAxis::LeftY, .. } => stick_pressed.map_or_else(Vec::new, |a| self.menus.press(a)),
            DeviceEvent::Key { code, pressed: true } if code == "KeyF" && !self.menus.is_open() && dev_mode(game) => {
                game.dev_finish_stage();
                vec![]
            }
            DeviceEvent::Key { code, pressed: true } if code == "KeyF" && dev_mode(game) => {
                if let Some(card) = self.menus.highlighted_run_key() {
                    game.dev_win_rally(&card);
                }
                vec![]
            }
            DeviceEvent::SoftDone if self.menus.is_typing() => self.menus.press(Action::Accept),
            DeviceEvent::SoftCancel if self.menus.is_typing() => self.menus.press(Action::Back),
            _ if is_toggle(ev) && !self.menus.is_open() => {
                self.open_pause(game);
                return;
            }
            _ if is_toggle(ev) => self.menus.toggle(),
            _ => match action(ev) {
                Some(a) => self.menus.press(a),
                None => vec![],
            },
        };
        self.apply(fx, game);
    }

    fn type_code(&mut self, game: &mut Game, key: &str) {
        let before = game.systems.join_code.clone();
        game.run_key(key);
        if game.systems.join_code != before {
            self.menus.code_typed();
        }
    }

    fn track_held(&mut self, ev: &DeviceEvent) -> Option<Action> {
        match ev {
            DeviceEvent::MouseMove { x, y } => self.mouse = [*x, *y],
            DeviceEvent::Key { code, pressed } => match code.as_str() {
                "AltLeft" | "AltRight" => self.alt = *pressed,
                "ControlLeft" | "ControlRight" | "MetaLeft" | "MetaRight" => self.command = *pressed,
                _ => {}
            },
            DeviceEvent::PadAxis { axis: PadAxis::LeftX | PadAxis::LeftY, .. } => return self.stick_action(ev),
            _ => {}
        }
        None
    }

    fn shortcut(&self) -> bool {
        self.command && !self.alt
    }

    fn typed(&mut self, ev: &DeviceEvent) -> bool {
        if let DeviceEvent::Text(t) = ev {
            if !self.shortcut() {
                self.menus.type_if_editing(t);
            }
            return true;
        }
        if let DeviceEvent::SoftText(t) = ev {
            self.menus.set_typed(t);
            return true;
        }
        let DeviceEvent::Key { code, pressed } = ev else { return false };
        if !self.menus.is_typing() || code == "Enter" || code == "Escape" {
            return false;
        }
        if *pressed {
            match code.as_str() {
                "Backspace" => self.menus.backspace(),
                "KeyV" if self.shortcut() => {
                    if let Some(t) = platform::clipboard::get_text() {
                        self.menus.type_text(t.trim());
                    }
                }
                _ => {}
            }
        }
        true
    }

    pub fn drive_cloud(&mut self, game: &mut Game, persist: &mut game::persist::Persist) {
        game::pages::account::drive(&mut self.menus, game, persist);
        if std::mem::take(&mut persist.wiped) {
            self.live = None;
        }
        self.hold(game);
        self.run_step(game);
        self.wreck_step(game);
    }

    pub fn menu_open(&self) -> bool {
        self.menus.is_open()
    }

    fn play_menu_sounds(&mut self, game: &mut Game) {
        if std::mem::take(&mut self.count_tick) {
            game.audio.play_shared("count_tick");
        }
        let level_db = game.config.f64("sfx_gearbox_volume_db");
        for sound in self.menu_gate.pass(self.menus.take_sounds(), platform::now_ms() / 1000.0) {
            if let MenuSound::Reel(cue) = sound {
                let (hz, sec, db) = cue.beep();
                game.audio.play_beep(hz, sec, db);
            } else if let Some(row) = sound.row() {
                game.audio.play(row, level_db, 0.0);
            }
        }
    }

    pub fn run_step(&mut self, game: &mut Game) {
        self.play_menu_sounds(game);
        if self.photo.is_some() {
            return;
        }
        game.run_menu_boot();
        if self.run_rev == game.systems.run_rev {
            return;
        }
        self.run_rev = game.systems.run_rev;
        match game.run_page() {
            Some(page) => {
                self.fly_in = None;
                self.leaving = None;
                if page.replay || page.flying() || game.flyover_wanted() {
                    self.intro_cam = None;
                } else {
                    let radius_key = if page.ready.is_some() { "level_damage_orbit_m" } else { "level_shop_orbit_m" };
                    self.start_car_orbit(game, radius_key);
                }
                self.offer_dev(game);
                self.load_tuning(game);
                self.menus.open_run(page);
            }
            None => {
                self.leaving = None;
                if game.run_countdown().is_some() {
                    self.swap_ready_for_driving();
                }
                self.menus.close_run();
                let beside = |c: &IntroCam| (c.orbit.centre - car_centre(game)).length() < FLY_IN_REACH_M;
                self.fly_in = self.intro_cam.take().filter(|c| game.run_countdown().is_some() && beside(c)).map(|c| FlyIn::new(&game.config, c.orbit, c.fov, platform::now_ms() / 1000.0));
            }
        }
        self.hold(game);
    }

    pub fn mirror_away(&self) -> f32 {
        self.arrivals.mirror.away()
    }

    fn swap_ready_for_driving(&mut self) {
        self.leaving = self.leave_ready();
        if self.leaving.is_some() {
            self.arrivals = Arrivals { controls: Arrival::waiting(), labels: Arrival::waiting(), mirror: Arrival::waiting() };
        }
    }

    fn leave_ready(&self) -> Option<Leaving> {
        let quads = self.list.quads.get(self.ready_quads.clone()?)?.to_vec();
        let (page, area) = self.menus.painted()?;
        Some(Leaving::new(page.ready.as_ref()?, area, self.screen, quads))
    }

    fn start_car_orbit(&mut self, game: &Game, radius_key: &str) {
        let Some(v) = game.view() else { return };
        let centre = car_centre(game);
        let radius_m = game.config.f64(radius_key);
        if self.intro_cam.as_ref().is_some_and(|c| c.orbit.is_for(centre) && c.orbit.radius_m() == radius_m) {
            return;
        }
        let orbit = Orbit::start_at(&game.config, centre, v.transform.origin, platform::now_ms() / 1000.0, radius_m);
        self.intro_cam = Some(IntroCam { orbit, fov: v.fov as f32 });
    }

    fn wreck_step(&mut self, game: &Game) {
        if self.menus.wreck_up() {
            if !game.systems.wrecked() {
                self.menus.close();
            }
        } else if game.driverless() && !self.menus.is_open() && !self.holds_input() && self.loading.is_none() {
            self.menus.open_wreck();
        }
    }

    fn holds_input(&self) -> bool {
        self.menus.pauses() || self.photo.is_some() || self.live.as_ref().is_some_and(|l| l.page.open)
    }

    fn hold(&self, game: &mut Game) {
        game.hold_for_menu(self.holds_input());
        game.paused |= self.photo.is_some();
    }

    fn stick_action(&mut self, ev: &DeviceEvent) -> Option<Action> {
        let DeviceEvent::PadAxis { axis, value, .. } = ev else { return None };
        let (i, now) = stick_push(*axis, *value);
        let was = std::mem::replace(&mut self.stick[i], now);
        let (neg, pos) = if i == 0 { (Action::Left, Action::Right) } else { (Action::Up, Action::Down) };
        match now {
            1 if was != 1 => Some(pos),
            -1 if was != -1 => Some(neg),
            _ => None,
        }
    }

    pub fn set_away(&mut self, away: bool) {
        self.idle.set_away(away);
        if away {
            self.let_go_of_keys();
        }
    }

    pub fn let_go_of_keys(&mut self) {
        (self.command, self.alt) = (false, false);
        self.map_touch.let_go();
        if let Some(p) = &mut self.photo {
            p.let_go();
        }
    }

    pub fn photo_eye(&mut self, game: &Game, clip: [f32; 2]) -> Option<Option<[f32; 15]>> {
        let Some(p) = &self.photo else {
            let now = platform::now_ms() / 1000.0;
            let car = &game.car.vehicle;
            let parked = self.loading.is_none() && !game.menu_up && self.intro_cam.is_none() && self.fly_in.is_none() && game.spectate_pose().is_none() && car.linear_velocity.length() < IDLE_SPEED_MPS;
            let idle = match game.view().filter(|_| parked) {
                Some(v) => self.idle.step(&game.config, car.transform.origin, &v, now).map(|t| (t, v.fov as f32)),
                None => {
                    self.idle.reset();
                    None
                }
            };
            let flying = self.fly_in.as_mut().and_then(|f| f.step(&game.view()?, now)).map(|v| (v.transform, v.fov));
            if flying.is_none() {
                self.fly_in = None;
            }
            let Some((t, fov)) = self.intro_cam.as_ref().map(|c| (c.orbit.transform(now), c.fov)).or(flying).or(idle) else { return std::mem::take(&mut self.eye_set).then_some(None) };
            self.eye_set = true;
            return Some(Some(eye_row(&t.basis, t.origin, fov, clip)));
        };
        self.eye_set = true;
        Some(Some(p.eye(clip)))
    }

    pub fn take_photo_shot(&mut self) -> bool {
        self.photo.as_mut().is_some_and(Photo::take_shot)
    }

    pub fn logical(&self, p: [f32; 2]) -> [f32; 2] {
        window_to_logical(p, self.window, self.screen)
    }

    pub fn hud_logical(&self, p: [f32; 2]) -> [f32; 2] {
        let l = self.logical(p);
        [l[0] - self.inset[0][0], l[1] - self.inset[0][1]]
    }

    fn safe_size(&self) -> [f32; 2] {
        [(self.screen[0] - self.inset[0][0] - self.inset[1][0]).max(1.0), (self.screen[1] - self.inset[0][1] - self.inset[1][1]).max(1.0)]
    }

    pub fn set_safe_areas(&mut self, safe: platform::window::SafeAreas) {
        (self.safe_px, self.menu_safe_px) = (safe.hud, safe.menu);
    }

    pub fn pause_button_hit(&self, p: [f32; 2]) -> bool {
        !self.menus.is_open() && self.photo.is_none() && self.loading.is_none() && !self.live.as_ref().is_some_and(|l| l.page.open) && chrome::pause_button(self.safe_size()).contains(self.hud_logical(p))
    }

    pub fn softens_world(&self) -> bool {
        self.menus.pauses() && !self.menus.shows_world()
    }

    pub fn fullscreen_button_hit(&self, p: [f32; 2]) -> bool {
        self.menus.model.can_fullscreen && self.corner_hit(fullscreen_rect(self.corner_in_menu(), self.safe_size()), p)
    }

    pub fn landscape_button_hit(&self, p: [f32; 2]) -> bool {
        self.menus.model.can_landscape && self.corner_hit(chrome::landscape_button(self.safe_size(), self.corner_in_menu()), p)
    }

    pub fn resize_button_hit(&self, p: [f32; 2]) -> bool {
        self.fullscreen_button_hit(p) || self.landscape_button_hit(p)
    }

    fn corner_in_menu(&self) -> bool {
        self.menus.is_open() || self.live.as_ref().is_some_and(|l| l.page.open)
    }

    fn corner_hit(&self, r: Rect, p: [f32; 2]) -> bool {
        self.photo.is_none() && self.loading.is_none() && !self.menus.popup_up() && r.contains(self.hud_logical(p))
    }

    pub fn pedal_click(&self, p: [f32; 2]) -> bool {
        !self.menus.is_open() && self.photo.is_none() && self.loading.is_none() && !self.pause_button_hit(p) && !self.resize_button_hit(p)
    }

    pub fn take_fullscreen_request(&mut self) -> Option<bool> {
        self.fullscreen_request.take()
    }

    pub fn take_landscape_request(&mut self) -> bool {
        std::mem::take(&mut self.landscape_request)
    }

    pub fn wants_keyboard(&self) -> bool {
        self.menus.is_typing()
    }

    pub fn typed_text(&self) -> Option<(TextKind, &str)> {
        let (key, text) = self.menus.typed_text()?;
        let kind = match key {
            TextKey::Email => TextKind::Email,
            TextKey::Code => TextKind::Code,
        };
        Some((kind, text))
    }

    pub fn poll_paste(&mut self) {
        if let Some(t) = platform::clipboard::take_pasted() {
            if self.menus.is_typing() {
                self.menus.type_text(t.trim());
            }
        }
    }

    pub fn sync_fullscreen(&mut self, on: bool) {
        self.menus.model.fullscreen = on;
        self.menus.model.can_fullscreen = platform::window::can_fullscreen();
        self.menus.model.can_landscape = platform::window::can_lock_landscape() && game::hud::minimap::upright(self.safe_size());
    }

    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    pub fn prepare(&mut self, gpu: &Gpu, game: Option<&Game>, size: (u32, u32), dt: f32, seconds: f32) {
        if let Some(game) = game {
            self.show_saved_settings(game);
        }
        let (screen, uniform) = if self.on_surface {
            let (screen, uniform, _) = ui::stretch::pixel_frame([self.window.0, self.window.1], RENDER_HEIGHT);
            (screen, uniform)
        } else {
            let logical = ui::stretch::logical_size([size.0 as i32, size.1 as i32], 1.0, RENDER_HEIGHT);
            let screen = [logical[0] as f32, logical[1] as f32];
            (screen, screen)
        };
        self.screen = screen;
        self.frame_stretch = ui::stretch::frame_stretch(screen, [size.0 as f32, size.1 as f32]);
        self.inset = ui::stretch::safe_insets([self.window.0 as i32, self.window.1 as i32], self.safe_px, [screen[0] as i32, screen[1] as i32]);
        let (start, safe) = (self.inset[0], self.safe_size());
        let [lo, hi] = ui::stretch::safe_insets([self.window.0 as i32, self.window.1 as i32], self.menu_safe_px, [screen[0] as i32, screen[1] as i32]);
        let area = Rect::new(lo[0], lo[1], (screen[0] - lo[0] - hi[0]).max(1.0), (screen[1] - lo[1] - hi[1]).max(1.0));
        self.list.quads.clear();
        self.perf.top_quads = 0;
        self.ready_quads = None;
        self.list.preview_cells.clear();
        self.list.preview_px = ui::PREVIEW_PX;
        self.list.time = seconds;
        self.list.shutter_s = game.filter(|_| dt > 0.0).map_or(0.0, |g| g.config.f64("motion_blur_shutter_s") as f32);
        self.list.preview_ready = self.previews.as_ref().map_or_else(Vec::new, |p| p.ids());
        self.menus.tick_busy(seconds as f64);
        if let Some(p) = &mut self.photo {
            p.step(dt);
        }
        if let Some((l, p)) = &mut self.loading {
            l.tick(dt, &mut pick);
            loading::sync(&mut self.tree, p, l);
            let root = p.page.root;
            self.tree.layout(root, area, &self.font);
            self.tree.bleed_backdrops(root, Rect::new(0.0, 0.0, screen[0], screen[1]));
            paint(&self.tree, root, &self.font, &mut self.list);
        } else {
            self.menus.glide_tick(dt);
            self.menus.spin_tick(dt);
            if let (Some(g), None, false) = (game, &self.photo, self.menus.replay_up()) {
                let from = self.list.quads.len();
                self.paint_hud(g, safe, dt, seconds);
                shift_quads(&mut self.list.quads[from..], start);
            }
            self.leaving = self.leaving.take().filter(|_| !self.menus.is_open() && self.photo.is_none());
            self.leaving.take_if(|l| !l.step(dt));
            if let Some(l) = &self.leaving {
                l.paint(&mut self.list);
            }
            let menu_from = self.list.quads.len();
            self.menus.set_size([area.w, area.h]);
            self.menus.update();
            for root in self.menus.roots() {
                self.menus.tree.layout(root, area, &self.font);
            }
            self.menus.measure_speeds(dt);
            for (layer, root) in self.menus.roots().into_iter().enumerate() {
                self.menus.tree.bleed_backdrops(root, Rect::new(0.0, 0.0, screen[0], screen[1]));
                paint(&self.menus.tree, root, &self.font, &mut self.list);
                if let (0, Some(g), None, false, true) = (layer, game, &self.photo, self.menus.replay_up(), self.menus.is_open()) {
                    self.paint_menu_corner(g, safe, start);
                }
            }
            if let Some((page, field)) = self.menus.painted() {
                let same = self.painted == page.id;
                let was = self.painted_t;
                self.painted_t = if same { was + dt } else { 0.0 };
                self.ticked_t = if same { self.ticked_t } else { 0.0 };
                if let Some((r, g)) = page.results.as_ref().zip(game).filter(|_| same) {
                    if self.painted_t - self.ticked_t >= g.config.f64("sfx_count_gap_s") as f32 && r.counted_on(was, self.painted_t) {
                        (self.ticked_t, self.count_tick) = (self.painted_t, true);
                    }
                }
                self.painted.clone_from(&page.id);
                page.paint(self.painted_t, field, &self.font, &mut self.list);
                self.ready_quads = page.ready.is_some().then(|| menu_from..self.list.quads.len());
            } else if !self.menus.over_run_page() {
                self.painted.clear();
            }
        }
        self.paint_caret(seconds);
        if let Some(g) = game.filter(|_| self.menus.pause_up()) {
            if let Some(title) = g.audio.music.song_title().map(|t| format!("WUFO - {t}")) {
                let title = title.as_str();
                if let Some([x, y]) = self.menus.song_spot([self.font.width(title, 1), self.font.height(1)], screen[0]) {
                    self.list.shadowed_text(&self.font, title, x, y, 1, ui::theme::INK);
                }
            }
        }
        if let Some(p) = &self.photo {
            self.banner.tick(dt);
            if p.framing() {
                p.paint(self.touch.active, safe, start, &self.font, &mut self.list);
                let from = self.list.quads.len();
                self.banner.paint(safe, 0.0, &self.font, &mut self.list);
                shift_quads(&mut self.list.quads[from..], start);
            }
        }
        if self.menus.busy_visible() {
            self.list.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), [0.0, 0.0, 0.0, 0.6]);
            let (text, detail) = self.menus.busy_text();
            let w = self.font.width(text, 2);
            let y = ((screen[1] - self.font.height(2)) / 2.0).round();
            self.list.shadowed_text(&self.font, text, ((screen[0] - w) / 2.0).round(), y, 2, ui::theme::GREEN);
            let w = self.font.width(detail, 1);
            self.list.shadowed_text(&self.font, detail, ((screen[0] - w) / 2.0).round(), y + self.font.height(2) + ui::theme::LINE_SPACING, 1, ui::theme::GREEN);
        }
        self.perf.paint(screen[0], self.softens_world(), &self.font, &mut self.list);
        if let Some(live) = &mut self.live {
            if let Some((rgba, d)) = live.image.take() {
                self.pass.set_image(&gpu.device, &gpu.queue, d, d, &rgba);
            }
            if let Some(job) = live.take_job() {
                platform::Workers::spawn(job);
            }
        }
        self.render_previews(gpu, seconds);
        self.pass.prepare(&gpu.device, &gpu.queue, &self.list.quads, uniform);
    }

    fn paint_caret(&mut self, seconds: f32) {
        let Some(f) = self.menus.tree.focus.filter(|_| self.menus.is_typing() && caret_visible(seconds as f64)) else { return };
        let n = self.menus.tree.n(f);
        let ui::Kind::TextField { text, .. } = &n.kind else { return };
        let x = ui::draw::field_text_x(&self.menus.tree, f, &self.font) + self.font.width(text, 1);
        let y = n.rect.y + ((n.rect.h - self.font.height(1)) / 2.0).floor();
        self.list.solid(Rect::new(x.round(), y, ui::draw::CARET_W, self.font.height(1)), n.color);
    }

    pub fn sync_signs(&mut self, game: &Game, world: &mut crate::viewer::World) {
        let Some(level) = &game.level else { return };
        let clock = game.start_clock_text();
        let key = (level.shop_labels.len(), level.active.clone(), clock.clone());
        if self.signs_key.as_ref() == Some(&key) {
            return;
        }
        let car = game.car.vehicle.transform.origin;
        let labels = game.streamer.as_ref().map_or(Vec::new(), |s| self.line_signs.labels(&level.active, &|x, z| s.terrain.bake.height(x, z), [car.x as f64, car.z as f64], clock.as_deref()));
        let signs: Vec<render::Sign> = labels.iter().chain(&level.shop_labels).map(|l| render::Sign { text: l.text.clone(), color: l.color, pos: l.pos, normal: l.normal, w: l.w, h: l.h }).collect();
        world.set_signs(&self.font, &signs);
        self.signs_key = Some(key);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.pass.draw(pass);
    }

    pub fn overlay(&mut self, gpu: &Gpu, renderer: &Renderer, game: &Game, size: (u32, u32)) {
        self.prepare(gpu, Some(game), size, 0.0, 0.0);
        self.draw_prepared(gpu, renderer);
    }

    pub fn draw_prepared(&self, gpu: &Gpu, renderer: &Renderer) {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw_over(&mut enc, &mut |p| self.draw(p));
        gpu.queue.submit([enc.finish()]);
    }
}

#[derive(Default)]
struct LineSigns {
    built: Vec<(game::world::LinePose, Vec<game::world_systems::rallies::Label>)>,
}

impl LineSigns {
    fn labels(&mut self, active: &[game::world::LinePose], height: &dyn Fn(f64, f64) -> f64, car: [f64; 2], clock: Option<&str>) -> Vec<game::world_systems::rallies::Label> {
        if !self.built.iter().map(|b| &b.0).eq(active) {
            self.built = active.iter().map(|p| (p.clone(), game::world::line_signs(p, height))).collect();
        }
        let away = |p: &game::world::LinePose| (p.x - car[0]).hypot(p.z - car[1]);
        let nearest = (0..self.built.len()).min_by(|&a, &b| away(&self.built[a].0).total_cmp(&away(&self.built[b].0)));
        let mut out = Vec::new();
        for (i, (_, labels)) in self.built.iter().enumerate() {
            let face = clock.filter(|_| nearest == Some(i));
            out.extend(labels.iter().cloned().map(|mut l| {
                if let (Some(face), true) = (face, l.text == models::start_lines::START_CLOCK_TEXT) {
                    l.text = face.into();
                }
                l
            }));
        }
        out
    }
}

fn fullscreen_rect(in_menu: bool, screen: [f32; 2]) -> Rect {
    if in_menu { chrome::menu_corner(screen) } else { chrome::fullscreen_button(screen) }
}

fn eye_row(b: &gdcompat::Basis, at: Vec3, fov: f32, clip: [f32; 2]) -> [f32; 15] {
    let (x, y, z) = (b.column(0), b.column(1), b.column(2));
    [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, at.x, at.y, at.z, fov, clip[0], clip[1]]
}

fn shift_quads(quads: &mut [Quad], by: [f32; 2]) {
    for q in quads {
        q.rect[0] += by[0];
        q.rect[1] += by[1];
    }
}

pub fn window_to_logical(p: [f32; 2], window: (u32, u32), screen: [f32; 2]) -> [f32; 2] {
    [p[0] * screen[0] / window.0.max(1) as f32, p[1] * screen[1] / window.1.max(1) as f32]
}

#[cfg(test)]
mod tests {
    #[test]
    fn either_half_of_a_shared_keyboard_can_switch_who_it_watches() {
        let way = |code: &str| spectate_key(&DeviceEvent::Key { code: code.into(), pressed: true });
        assert_eq!(["KeyA", "ArrowLeft"].map(way), [Some("spec:prev"); 2]);
        assert_eq!(["KeyD", "ArrowRight"].map(way), [Some("spec:next"); 2]);
        assert_eq!(way("KeyW"), None);
    }

    #[test]
    fn window_points_scale_per_axis() {
        assert_eq!(window_to_logical([1000.0, 200.0], (2000, 400), [1280.0, 720.0]), [640.0, 360.0]);
        assert_eq!(window_to_logical([1000.0, 200.0], (2000, 1000), [1000.0, 500.0]), [500.0, 100.0]);
        assert_eq!(window_to_logical([5.0, 5.0], (0, 0), [10.0, 10.0]), [50.0, 50.0]);
    }

    use super::*;

    pub(super) fn shell() -> Option<(Gpu, Shell)> {
        let font = assets::testing::or_skip(pollster::block_on(load_font(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral"))))?;
        let gpu = assets::testing::or_skip(pollster::block_on(Gpu::new(false)))?;
        let shell = Shell::with_font(&gpu, font);
        Some((gpu, shell))
    }

    #[test]
    fn starting_the_stage_slides_the_ready_screen_away_and_then_it_is_gone() {
        let Some((gpu, mut shell)) = shell() else { return };
        let game = game();
        shell.menus.open_run(crate::ui_shot::ready_page());
        shell.prepare(&gpu, Some(&game), (1280, 720), 0.0, 0.0);
        let ready = shell.ready_quads.clone().expect("the ready screen is up").len();
        shell.swap_ready_for_driving();
        assert!(shell.leaving.is_some());
        shell.menus.close_run();
        shell.prepare(&gpu, Some(&game), (1280, 720), game::pages::ready::LEAVE_S * 0.5, 0.0);
        assert!(shell.leaving.is_some());
        let sliding = shell.list.quads.len();
        assert!(shell.leave_ready().is_none(), "only a ready screen on show can leave");
        shell.prepare(&gpu, Some(&game), (1280, 720), game::pages::ready::LEAVE_S, 0.0);
        assert!(shell.leaving.is_none());
        assert_eq!(shell.list.quads.len() + ready, sliding, "only the driving screen is left");
    }

    #[test]
    fn the_driving_screen_waits_off_its_edges_for_the_ready_screen_then_slides_in() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        game.menu_up = false;
        game.profile.set_setting(game::hud::live::MIRROR_KEY, true.into(), 0.0);
        let on_screen = |s: &Shell, y: std::ops::Range<f32>| s.list.quads.iter().filter(|q| q.rect[1] < y.end && q.rect[1] + q.rect[3] > y.start).count();
        let step = |s: &mut Shell, dt: f32| s.prepare(&gpu, Some(&game), (1280, 720), dt, 0.0);
        let all = 0.0..720.0;
        step(&mut shell, 0.0);
        let settled: Vec<_> = shell.list.quads.iter().map(|q| q.rect).collect();
        assert!(on_screen(&shell, all.clone()) > 0 && shell.mirror_away() == 0.0);
        shell.menus.open_run(crate::ui_shot::ready_page());
        step(&mut shell, 0.0);
        shell.swap_ready_for_driving();
        shell.menus.close_run();
        shell.leaving.as_mut().unwrap().step(game::pages::ready::LEAVE_S * 0.9);
        step(&mut shell, 0.0);
        let old = shell.leaving.as_ref().map(|l| { let mut d = DrawList::default(); l.paint(&mut d); d.quads.len() }).unwrap();
        let from = shell.list.quads.len() - old;
        let showing: Vec<_> = shell.list.quads[..from].iter().filter(|q| q.rect[1] < 720.0 && q.rect[1] + q.rect[3] > 0.0).map(|q| (q.rect, q.uv)).collect();
        assert!(showing.is_empty(), "nothing of the driving screen shows yet: {showing:?}");
        assert_eq!(shell.mirror_away(), 1.0);
        step(&mut shell, game::pages::ready::LEAVE_S * 0.2);
        assert_eq!(shell.mirror_away(), 1.0, "it sets off only once the ready screen is gone");
        step(&mut shell, game::pages::ready::LEAVE_S * 0.8);
        assert!(on_screen(&shell, all) > 0 && shell.mirror_away() < 1.0);
        assert_ne!(shell.list.quads.iter().map(|q| q.rect).collect::<Vec<_>>(), settled);
        step(&mut shell, game::pages::ready::LEAVE_S);
        assert_eq!(shell.list.quads.iter().map(|q| q.rect).collect::<Vec<_>>(), settled);
        assert_eq!(shell.mirror_away(), 0.0);
    }

    #[test]
    fn a_popup_lies_over_the_money_and_fullscreen_boxes_and_keeps_taps_from_them() {
        let Some((gpu, mut shell)) = shell() else { return };
        let game = game();
        shell.menus.model.can_fullscreen = true;
        shell.menus.open();
        shell.prepare(&gpu, Some(&game), (400, 720), 0.0, 0.0);
        let corner = chrome::menu_corner(shell.safe_size());
        shell.set_window((400, 720));
        assert!(shell.fullscreen_button_hit(corner.center()));
        shell.menus.show_notice("Not yet");
        shell.prepare(&gpu, Some(&game), (400, 720), 0.0, 0.0);
        let last = |want: &dyn Fn(&Quad) -> bool| shell.list.quads.iter().rposition(|q| want(q)).unwrap();
        let button = last(&|q| q.rect[0] == corner.x && q.rect[1] == corner.y);
        let dim = last(&|q| q.color == ui::theme::MODAL_DIM);
        assert!(button < dim, "the box is quad {button}, the popup's dimming quad {dim}");
        assert!(!shell.fullscreen_button_hit(corner.center()));
    }

    #[test]
    fn counting_money_ticks_now_and_then_until_it_has_landed() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        game.audio = game::audio::Audio::new(&game.config, 0, false, false);
        game.config.set("sfx_count_gap_s", config::Value::Float(0.2)).unwrap();
        shell.loading = None;
        let page = |id: &str| game::pages::run::RunPage {
            id: id.into(),
            results: Some(game::pages::results::Results { stage: 1, stages: 3, time_s: Some(50.0), penalty_s: 0.0, target_s: 55.0, lines: vec![("a", 1000), ("b", 500)], purse: 4000, graph: Default::default(), tickets: None }),
            entries: vec![game::pages::common::Entry::new("continue", "Continue")],
            ..Default::default()
        };
        let tick = game::audio::sounds::shot("count_tick").expect("a row").parts;
        let ticks = |shell: &mut Shell, game: &mut Game, dt: f32, frames: usize| {
            let mut heard = 0;
            for _ in 0..frames {
                shell.prepare(&gpu, Some(game), (1280, 720), dt, 0.0);
                shell.play_menu_sounds(game);
                heard += game.audio.take_commands().into_iter().filter(|c| matches!(c, synth::mix::Command::Shot(s) if s.parts == tick)).count();
            }
            heard
        };
        shell.menus.open_run(page("a"));
        let counted = ticks(&mut shell, &mut game, 1.0 / 60.0, 240);
        assert!((3..=21).contains(&counted), "{counted} ticks in four seconds, at most one each 0.2 s");
        assert_eq!(ticks(&mut shell, &mut game, 1.0 / 60.0, 120), 0, "all of it has landed");
        shell.preview_run_page(page("b"));
        assert_eq!(ticks(&mut shell, &mut game, 1.0 / 60.0, 30), 0, "a page shown already settled");
        shell.menus.open_run(page("c"));
        ticks(&mut shell, &mut game, 0.0, 1);
        assert_eq!(ticks(&mut shell, &mut game, 10.0, 2), 0, "skipped to its end");
        game.audio.seat = true;
        shell.menus.open_run(page("d"));
        assert_eq!(ticks(&mut shell, &mut game, 1.0 / 60.0, 240), 0, "only the first player's screen ticks");
    }

    pub(super) fn game() -> Game {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut world = physics::world::GameWorld::new();
        world.add_static(&physics::Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = physics::car::Car::spawn(&mut world, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        Game::new(world, car)
    }

    #[test]
    fn the_impact_flash_reaches_every_window_edge_past_a_notch() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        game.menu_up = false;
        shell.loading = None;
        shell.set_window((1280, 720));
        let safe = [60, 10, 1180, 690];
        shell.set_safe_areas(platform::window::SafeAreas { hud: safe, menu: safe });
        shell.hud.impact_flash = 0.5;
        shell.prepare(&gpu, Some(&game), (1280, 720), 0.0, 0.0);
        let r = shell.list.quads[0].rect;
        assert!(r[0] <= 0.0 && r[1] <= 0.0 && r[0] + r[2] >= 1280.0 && r[1] + r[3] >= 720.0, "{r:?}");
    }

    #[test]
    fn a_modifier_held_while_the_window_loses_focus_is_let_go() {
        let Some((_gpu, mut shell)) = shell() else { return };
        for code in ["MetaLeft", "AltLeft"] {
            shell.track_held(&DeviceEvent::Key { code: code.into(), pressed: true });
        }
        assert!(shell.command && shell.alt);
        shell.set_away(true);
        assert!(!shell.command && !shell.alt);
    }

    fn press(shell: &mut Shell, game: &mut Game, code: &str, text: &str) {
        shell.input(&DeviceEvent::Text(text.into()), game);
        shell.input(&DeviceEvent::Key { code: code.into(), pressed: true }, game);
        shell.input(&DeviceEvent::Key { code: code.into(), pressed: false }, game);
    }

    fn hold(shell: &mut Shell, game: &mut Game, code: &str, pressed: bool) {
        shell.input(&DeviceEvent::Key { code: code.into(), pressed }, game);
    }

    #[test]
    fn an_email_is_typed_as_the_players_keyboard_layout_spells_it() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        shell.menus.open_at("Settings");
        for card in ["Settings", "account", "email"] {
            if let Some(n) = shell.menus.page.as_ref().unwrap().node(card) {
                shell.menus.tree.focus = Some(n);
                shell.menus.press(Action::Accept);
            }
        }
        assert!(shell.menus.is_typing());
        press(&mut shell, &mut game, "KeyQ", "a");
        press(&mut shell, &mut game, "Quote", "'");
        hold(&mut shell, &mut game, "ControlLeft", true);
        hold(&mut shell, &mut game, "AltRight", true);
        press(&mut shell, &mut game, "KeyQ", "@");
        hold(&mut shell, &mut game, "AltRight", false);
        press(&mut shell, &mut game, "KeyC", "c");
        hold(&mut shell, &mut game, "ControlLeft", false);
        press(&mut shell, &mut game, "Numpad1", "1");
        assert_eq!(shell.menus.model.account.email, "a'@1");
    }

    #[test]
    fn a_touch_on_the_email_opens_its_page_and_the_phone_keyboard_fills_it() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        shell.menus.open_at("Settings");
        for card in ["Settings", "account"] {
            if let Some(n) = shell.menus.page.as_ref().unwrap().node(card) {
                shell.menus.tree.focus = Some(n);
                shell.menus.press(Action::Accept);
            }
        }
        let open = |shell: &mut Shell| {
            shell.menus.model.touch = true;
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node("email");
            shell.menus.press(Action::Accept);
            assert!(shell.menus.text_page_up());
        };
        open(&mut shell);
        assert_eq!(shell.typed_text(), Some((TextKind::Email, "")));
        shell.input(&DeviceEvent::SoftText("a@b.co".into()), &mut game);
        assert_eq!(shell.typed_text(), Some((TextKind::Email, "a@b.co")));
        shell.input(&DeviceEvent::SoftDone, &mut game);
        assert!(shell.typed_text().is_none() && !shell.menus.text_page_up());
        open(&mut shell);
        shell.input(&DeviceEvent::SoftText("wrong".into()), &mut game);
        shell.input(&DeviceEvent::SoftCancel, &mut game);
        assert!(!shell.menus.text_page_up());
        shell.input(&DeviceEvent::SoftText("late".into()), &mut game);
        assert_eq!(shell.menus.model.account.email, "a@b.co");
    }

    #[test]
    fn the_email_opens_by_touch_again_after_the_keyboard_closed_it() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        shell.set_window((740, 360));
        shell.menus.model.touch = true;
        shell.menus.open_at("Settings");
        for card in ["Settings", "account"] {
            if let Some(n) = shell.menus.page.as_ref().unwrap().node(card) {
                shell.menus.tree.focus = Some(n);
                shell.menus.press(Action::Accept);
            }
        }
        let tap = |shell: &mut Shell, game: &mut Game, key: &str| {
            shell.prepare(&gpu, Some(game), (740, 360), 0.016, 0.0);
            let n = shell.menus.page.as_ref().unwrap().node(key).unwrap();
            let r = shell.menus.tree.n(n).rect;
            let k = 740.0 / shell.screen[0];
            let (x, y) = ((r.x + 20.0) * k, (r.y + 10.0) * k);
            for kind in [TouchKind::Down, TouchKind::Up] {
                shell.input(&DeviceEvent::Touch { id: 1, kind, x, y }, game);
                shell.prepare(&gpu, Some(game), (740, 360), 0.016, 0.0);
            }
        };
        for how in [DeviceEvent::SoftDone, DeviceEvent::SoftCancel] {
            tap(&mut shell, &mut game, "email");
            if !shell.menus.text_page_up() {
                tap(&mut shell, &mut game, "email");
            }
            assert!(shell.menus.text_page_up(), "{how:?}");
            shell.input(&DeviceEvent::SoftText("a@b.co".into()), &mut game);
            shell.input(&how, &mut game);
            assert!(!shell.menus.text_page_up());
        }
        tap(&mut shell, &mut game, "email");
        assert!(shell.menus.text_page_up());
    }

    #[test]
    fn f_on_a_highlighted_rally_wins_its_pay_and_car_only_in_dev_mode() {
        use game::world_systems::run::{game::Screen, Params};
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        game.profile.cars.clear();
        game.systems.run_screen = Screen::Opponents;
        game.systems.run_opponent = game.opponents()[1].clone();
        shell.menus.open_run(game.run_page().unwrap());
        let prize = game.opponents()[1].clone();
        let before = game.profile.money;
        press(&mut shell, &mut game, "KeyF", "f");
        assert!(game.profile.money == before && !game.owns(&prize), "dev mode is off");

        game.profile.set_setting(DEV_MODE_KEY, true.into(), 0.0);
        let pay = Params::from_config(&game.config).rally_pay(game.opponent_pay_mult(&prize));
        for wins in 1..=2 {
            press(&mut shell, &mut game, "KeyF", "f");
            assert_eq!(game.profile.money, before + wins * pay);
            assert_eq!(game.profile.cars, [serde_json::json!(prize)], "the car is given once");
            shell.menus.open_run(game.run_page().unwrap());
        }
        assert_eq!(game.systems.run_screen, Screen::Opponents);
    }

    #[test]
    fn a_room_code_takes_the_typed_letter_and_the_key_does_nothing_else() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        game.systems.run_screen = game::world_systems::run::game::Screen::JoinCode;
        let debug = game.debug_overlay;
        press(&mut shell, &mut game, "KeyQ", "a");
        press(&mut shell, &mut game, "KeyH", "h");
        press(&mut shell, &mut game, "KeyE", "e");
        assert_eq!(game.systems.join_code, "AHE ");
        assert!(game.debug_overlay == debug && game.systems.run_screen == game::world_systems::run::game::Screen::JoinCode);
    }

    #[test]
    fn the_start_clock_counts_on_the_nearest_line_without_building_the_lines_again() {
        let pose = |x: f64| game::world::LinePose { seed: models::start_lines::SEEDS[0] as i64, x, y: 0.0, z: 0.0, yaw: 0.0, stage: None };
        let (near, far) = (pose(0.0), pose(900.0));
        let asked = std::cell::Cell::new(0);
        let height = |_: f64, _: f64| { asked.set(asked.get() + 1); 0.0 };
        let mut signs = LineSigns::default();
        let faces = |labels: &[game::world_systems::rallies::Label], text: &str| labels.iter().filter(|l| l.text == text).map(|l| l.pos[0] > 450.0).collect::<Vec<_>>();
        let baked = signs.labels(&[near.clone(), far.clone()], &height, [1.0, 0.0], None);
        assert_eq!(faces(&baked, models::start_lines::START_CLOCK_TEXT), [false, true]);
        let built = asked.get();
        for face in ["00:03", "00:02", "GO"] {
            let shown = signs.labels(&[near.clone(), far.clone()], &height, [1.0, 0.0], Some(face));
            assert_eq!(faces(&shown, face), [false]);
            assert_eq!(faces(&shown, models::start_lines::START_CLOCK_TEXT), [true]);
        }
        assert_eq!(asked.get(), built, "a new clock face reads no ground");
        assert!(faces(&signs.labels(&[far], &height, [1.0, 0.0], None), models::start_lines::START_CLOCK_TEXT) == [true]);
        assert!(asked.get() > built, "another set of lines is built");
    }

}

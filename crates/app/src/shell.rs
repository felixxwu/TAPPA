//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use std::collections::VecDeque;
use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::dial;
use game::hud::live::{teleport_anywhere, LiveHud, MapOut};
use game::hud::map_page::MapInput;
use game::DebugOverlay;
use game::hud::hud::{boost_text, corner_index, gear_text, seed_text, Hud};
use game::input::remap::SETTING_KEY as BINDINGS_KEY;
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::menus::{caret_visible, Effect, Menus};
use game::shell::orbit::{IdleOrbit, Orbit};
use game::shell::photo::{pad_move, PhotoCamera, PhotoParams, STICK_DEADZONE};
use game::Game;
use gdcompat::Vec3;
use platform::input::{Button, DeviceEvent, PadAxis, PadButton, TouchKind};
use render::stats::Row;
use render::{FrameStats, Gpu, Renderer, UiPass};
use ui::nav::Action;
use ui::{paint, DrawList, FontMetrics, Quad, Rect, Tree};

const DEV_MODE_KEY: &str = "dev_mode";
fn probe_devices() -> Vec<game::pages::settings::DeviceReport> {
    Some(platform::dinput::reports()).filter(|d| !d.is_empty()).unwrap_or_else(platform::pads::reports).into_iter().map(|r| game::pages::settings::DeviceReport { name: r.name, lines: r.lines }).collect()
}

fn dev_mode(game: &Game) -> bool {
    game.profile.get_setting(DEV_MODE_KEY).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

fn stick_push(axis: PadAxis, value: f32) -> (usize, i8) {
    let (i, v) = match axis {
        PadAxis::LeftX => (0, value),
        _ => (1, -value),
    };
    (i, if v > 0.5 { 1 } else if v < -0.5 { -1 } else { 0 })
}

const FONT: &str = "fonts/Jersey10.ttf.tapn";
const RENDER_HEIGHT: f32 = 720.0;
const HUD_GAP: f32 = 18.0;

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

const TYRE_PLOT_FULL_SCALE_N_PER_KG: f64 = 7.5;

pub struct Shell {
    pub ffb_retry: bool,
    pub wheel_off: bool,
    pub wheel_config: Option<String>,
    fullscreen_request: Option<bool>,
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
    pub touch: game::touch::Controls,
    stick: [i8; 2],
    mods: [bool; 2],
    pub banner: Banner,
    wrong_way: bool,
    hud: Hud,
    live: Option<LiveHud>,
    mouse: [f32; 2],
    window: (u32, u32),
    screen: [f32; 2],
    perf: Perf,
    photo: Option<Photo>,
    eye_set: bool,
    signs_key: Option<(usize, Vec<game::world::LinePose>, Option<String>)>,
    intro_cam: Option<IntroCam>,
    idle: IdleOrbit,
    previews: Option<render::CarPreview>,
    run_rev: u64,
    results_t: f32,
    roadmap_t: f32,
    gift_t: f32,
    damage_t: f32,
    pub map_touch: crate::map_input::MapTouch,
}

const IDLE_SPEED_MPS: f32 = 0.5;

fn is_press(ev: &DeviceEvent) -> bool {
    match ev {
        DeviceEvent::MouseMove { .. } => false,
        DeviceEvent::PadAxis { value, .. } => value.abs() >= STICK_DEADZONE,
        _ => true,
    }
}

struct IntroCam {
    orbit: Orbit,
    fov: f32,
}

struct Photo {
    cam: PhotoCamera,
    held: std::collections::HashSet<String>,
    pad: [f32; 6],
    drag: Option<[f32; 2]>,
    look: [f64; 2],
    legend: bool,
    shot: Shot,
}

#[derive(PartialEq)]
enum Shot {
    Idle,
    Asked,
    Ready,
}

const PHOTO_LEGEND: [&str; 2] = ["Photo mode   WASD move   Shift / Ctrl up / down   drag look   wheel zoom   B boost", "P photo   H hide this   Esc exit        Pad: sticks move and look, triggers up / down, X photo, Start exit"];

#[derive(Default)]
struct Perf {
    page: PerfPage,
    accum: f32,
    count: u32,
    worst: f32,
    feed: PerfFeed,
    text: String,
    busy: VecDeque<f32>,
    frame: VecDeque<f32>,
    memory: VecDeque<f32>,
    ffb: VecDeque<f32>,
    memory_s: f32,
    workers: [VecDeque<f32>; platform::worker_load::MAX],
    worker_ms: [f32; platform::worker_load::MAX],
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum PerfPage {
    #[default]
    Off,
    Stats,
    Adaptive,
}

#[derive(Default, Clone)]
struct PerfFeed {
    gpu: Option<FrameStats>,
    building: Option<usize>,
    trees_packed: usize,
    cover_tiles: usize,
    low_fps: f32,
    workers: ([f32; platform::worker_load::MAX], usize),
}

impl Perf {
    const REFRESH_S: f32 = 0.25;
    const BARS: usize = 240;
    const PX_PER_MS: f32 = 2.0;
    const BAR_MAX_PX: f32 = 80.0;

    const MEMORY_EVERY_S: f32 = 1.0;
    const WORKER_BOX_PX: f32 = 40.0;

    fn push(history: &mut VecDeque<f32>, value: f32) {
        if history.len() == Self::BARS {
            history.pop_front();
        }
        history.push_back(value);
    }

    fn low_fps(frame_ms: &VecDeque<f32>) -> f32 {
        let mut sorted: Vec<f32> = frame_ms.iter().copied().collect();
        sorted.sort_by(|a, b| b.total_cmp(a));
        sorted.get(sorted.len() / 100).filter(|ms| **ms > 0.0).map_or(0.0, |ms| 1000.0 / ms)
    }

    fn push_busy(&mut self, ms: f32) {
        Self::push(&mut self.busy, ms);
    }

    fn sample_memory(&mut self, dt: f32) {
        self.memory_s -= dt;
        if self.memory_s > 0.0 {
            return;
        }
        self.memory_s = Self::MEMORY_EVERY_S;
        if let Some(bytes) = platform::memory::used_bytes() {
            Self::push(&mut self.memory, bytes as f32 / 1e6);
        }
    }

    fn memory_scale(&self) -> f32 {
        Self::BAR_MAX_PX / self.memory.iter().fold(1.0, |a: f32, b| a.max(*b))
    }

    fn bars(history: &VecDeque<f32>, px_per_unit: f32, x: f32, y: f32, height: f32) -> impl Iterator<Item = Rect> + '_ {
        history.iter().enumerate().map(move |(i, v)| {
            let h = (v * px_per_unit).round().clamp(1.0, height);
            Rect::new(x + i as f32, y + height - h, 1.0, h)
        })
    }

    fn tick(&mut self, dt: f32) {
        self.sample_memory(dt);
        Self::push(&mut self.frame, dt * 1000.0);
        let (ms, count) = platform::worker_load::take();
        for i in 0..count {
            Self::push(&mut self.workers[i], ms[i]);
            self.worker_ms[i] += ms[i];
        }
        self.feed.workers.1 = count;
        if self.page == PerfPage::Off {
            self.worker_ms = Default::default();
            return;
        }
        self.accum += dt;
        self.count += 1;
        self.worst = self.worst.max(dt);
        if self.accum >= Self::REFRESH_S {
            let frame = (self.accum / self.count as f32, self.worst);
            self.feed.low_fps = Self::low_fps(&self.frame);
            self.feed.workers.0 = std::mem::take(&mut self.worker_ms).map(|ms| ms / (self.accum * 1000.0));
            self.text = if self.page == PerfPage::Adaptive { adaptive_text() } else { perf_text(frame, &self.feed) };
            self.accum = 0.0;
            self.count = 0;
            self.worst = 0.0;
        }
    }

    fn cycle(&mut self) {
        let page = match self.page {
            PerfPage::Off => PerfPage::Stats,
            PerfPage::Stats => PerfPage::Adaptive,
            PerfPage::Adaptive => PerfPage::Off,
        };
        *self = Perf { page, busy: std::mem::take(&mut self.busy), frame: std::mem::take(&mut self.frame), memory: std::mem::take(&mut self.memory), ffb: std::mem::take(&mut self.ffb), memory_s: self.memory_s, workers: std::mem::take(&mut self.workers), ..Perf::default() };
    }
}

fn kilo(n: u64) -> String {
    if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

fn perf_text((avg, worst): (f32, f32), f: &PerfFeed) -> String {
    let low = if f.low_fps > 0.0 { format!("  1% low {:>3} fps", f.low_fps.round()) } else { String::new() };
    let mut lines = vec![format!("{:>3} fps  avg {:>5.1} ms  worst {:>5.1} ms{low}", (1.0 / avg).round(), avg * 1000.0, worst * 1000.0)];
    if let Some(g) = &f.gpu {
        lines.push(format!("tris {:>6}  draws {:>4} ({:>4} drew)  objects {:>6}", kilo(g.tris), g.draws, g.drew, g.objects));
    }
    lines.push(match f.building {
        Some(n) => format!("threads on  {n:>3} chunks building"),
        None => "threads off".into(),
    });
    let (busy, count) = f.workers;
    if count > 0 {
        let each: Vec<String> = busy[..count].iter().map(|b| format!("{:>3.0}%", b * 100.0)).collect();
        lines.push(format!("workers busy {}", each.join("  ")));
    }
    if let Some(g) = &f.gpu {
        lines.push(format!("trees {:>6} drawn ({:>6} packed)  tris {:>6}", g.trees[0], f.trees_packed, kilo(g.trees[1])));
        lines.push(format!("cover {:>3} tiles  {:>6} tufts drawn  tris {:>6}", f.cover_tiles, g.cover[0], kilo(g.cover[1])));
    }
    lines.join("\n")
}

const CELL_PX: f32 = 44.0;

fn table_head(lods: usize) -> Vec<String> {
    let mut cells = vec![String::new(), "count".into()];
    cells.extend((0..lods).map(|i| format!("lod{i}")));
    cells.extend(["tris".into(), "draws".into()]);
    cells
}

fn table_row(r: &Row, lods: usize) -> Vec<String> {
    let mut cells = vec![r.name.to_string(), kilo(r.count)];
    cells.extend((0..lods).map(|i| r.lods.get(i).map_or(String::new(), |n| kilo(*n))));
    cells.extend([kilo(r.tris), r.draws.to_string()]);
    cells
}

fn steady_text(list: &mut DrawList, font: &FontMetrics, text: &str, mut x: f32, y: f32) {
    let digit = ('0'..='9').map(|c| font.advance(c, 1)).fold(0.0, f32::max);
    for c in text.chars() {
        let fixed = c.is_ascii_digit() || c == ' ';
        let own = font.advance(c, 1);
        if c != ' ' {
            let centred = if fixed { ((digit - own) / 2.0).round() } else { 0.0 };
            list.shadowed_text(font, c.encode_utf8(&mut [0; 4]), x + centred, y, 1, ui::theme::GREEN);
        }
        x += if fixed { digit } else { own };
    }
}

fn adaptive_text() -> String {
    "adaptive graphics: not running".into()
}

fn pick(len: usize) -> usize {
    platform::now_ms() as usize % len.max(1)
}

impl Shell {
    pub async fn load(gpu: &Gpu, assets: &str) -> Result<Shell, String> {
        Ok(Shell::with_font(gpu, load_font(assets).await?))
    }

    pub fn with_font(gpu: &Gpu, font: FontMetrics) -> Shell {
        let a = &font.atlas;
        let pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
        Shell { ffb_retry: false, wheel_off: false, wheel_config: None, fullscreen_request: None, safe_px: [0; 4], menu_safe_px: [0; 4], inset: [[0.0; 2]; 2], font, pass, on_surface: false, frame_stretch: 1.0, list: DrawList::default(), tree: Tree::new(), loading: None, menus: { let mut m = Menus::default(); m.probe = Some(probe_devices); m }, touch: game::touch::Controls::new(game::touch::Params::from_config(&config::Config::defaults())), stick: [0; 2], mods: [false; 2], banner: Banner::default(), wrong_way: false, hud: Hud::default(), live: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default(), photo: None, eye_set: false, signs_key: None, intro_cam: None, idle: Default::default(), previews: None, run_rev: 0, results_t: 0.0, roadmap_t: 0.0, gift_t: 0.0, damage_t: 0.0, map_touch: Default::default() }
    }

    pub fn missing_previews(&self) -> Vec<String> {
        self.list.preview_cells.iter().filter(|id| !self.list.preview_ready.contains(id)).cloned().collect()
    }

    pub fn add_preview(&mut self, gpu: &Gpu, id: &str, source: &render::CarSource) -> Result<(), String> {
        let strip = self.previews.get_or_insert_with(|| {
            let strip = render::CarPreview::new(&gpu.device, ui::PREVIEW_CELLS as u32, ui::PREVIEW_PX as u32);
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
        strip.render(&gpu.queue, &mut enc, &self.list.preview_cells, yaw, c.f64("card_carousel_car_preview_fov_deg") as f32, c.f64("card_carousel_car_preview_frame_margin") as f32);
        gpu.queue.submit([enc.finish()]);
    }

    pub fn attach_surface(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) {
        let a = &self.font.atlas;
        self.pass = UiPass::new(&gpu.device, &gpu.queue, format, a.width, a.height, &a.coverage);
        self.on_surface = true;
    }

    pub fn perf_wants_stats(&self) -> bool {
        self.perf.page == PerfPage::Stats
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
        Perf::push(&mut self.perf.ffb, force);
    }

    pub fn feed_perf(&mut self, gpu: Option<FrameStats>, building: Option<usize>, (trees_packed, cover_tiles): (usize, usize)) {
        let gpu = gpu.or(self.perf.feed.gpu.take());
        self.perf.feed = PerfFeed { gpu, building, trees_packed, cover_tiles, low_fps: self.perf.feed.low_fps, workers: self.perf.feed.workers };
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
        self.damage_t = 10.0;
        self.menus.open_run(page);
    }

    pub fn open_pause(&mut self, game: &mut Game) {
        if game.systems.wrecked {
            return;
        }
        self.offer_dev(game);
        self.menus.model.scheme = game::touch::scheme_from_setting(game.profile.get_setting(game::touch::SETTING_KEY));
        self.menus.model.touch = self.touch.active;
        if let Some(v) = game.profile.get_setting(BINDINGS_KEY) {
            self.menus.set_bindings(v);
        }
        self.menus.pause_model = game.pause_model();
        self.menus.tune = game::fitting::tuning_of(&game.catalogue, &game.profile.owned);
        self.menus.tune_default = game::fitting::tuning_default_of(&game.catalogue, &game.profile.owned);
        self.menus.tune_split = if game.car.drivetrain.drive_mode != engine_sim::drivetrain::DriveMode::Awd {
            game::pages::tune::Split::Hidden
        } else if game::fitting::gearbox_upgraded(&game.profile.owned) {
            game::pages::tune::Split::Open(game.config.f64("diff_center_split_front") as f32)
        } else {
            game::pages::tune::Split::Locked
        };
        self.menus.open();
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
                self.hold(game);
            }
            return;
        }
        if self.menus.is_capturing() {
            if let DeviceEvent::Key { code, pressed: true } = ev {
                if code == "Escape" {
                    self.menus.cancel_capture();
                    return;
                }
            }
            if let Some(e) = event_from_device(ev) {
                let fx = self.menus.capture(e);
                self.apply(fx, game);
                return;
            }
        }
        if game.systems.run_screen == game::world_systems::run::game::Screen::Waiting && !self.menus.is_open() {
            let way = match ev {
                DeviceEvent::Key { code, pressed: true } if code == "ArrowLeft" => Some("spec:prev"),
                DeviceEvent::Key { code, pressed: true } if code == "ArrowRight" => Some("spec:next"),
                DeviceEvent::PadButton { button: PadButton::DPadLeft, pressed: true, .. } => Some("spec:prev"),
                DeviceEvent::PadButton { button: PadButton::DPadRight, pressed: true, .. } => Some("spec:next"),
                _ => None,
            };
            if let Some(k) = way {
                game.run_key(k);
                return;
            }
        }
        if let (DeviceEvent::Text(t), game::world_systems::run::game::Screen::JoinCode) = (ev, game.systems.run_screen) {
            for c in t.chars().filter(char::is_ascii_alphanumeric) {
                game.run_key(&format!("type:{}", c.to_ascii_lowercase()));
            }
            return;
        }
        if let DeviceEvent::Key { code, pressed: true } = ev {
            if game.systems.run_screen == game::world_systems::run::game::Screen::JoinCode {
                let letters = !cfg!(target_os = "android");
                let key = if code == "Backspace" { Some("back".to_string()) } else { key_char(code, false).filter(|_| letters).map(String::from) };
                if let Some(k) = key {
                    game.run_key(&format!("type:{k}"));
                    return;
                }
            }
        }
        if self.typed(ev) {
            return;
        }
        if let DeviceEvent::MouseMove { x, y } = ev {
            self.mouse = [*x, *y];
        }
        if !self.menus.is_open() && self.live.as_ref().is_some_and(|l| l.page.open || !game.systems.wrecked) {
            if let Some(m) = finger.or_else(|| crate::map_input::map_input(ev, self.hud_logical(self.mouse))) {
                let screen = self.safe_size();
                let live = self.live.as_mut().unwrap();
                let was_open = live.page.open;
                live.page.anywhere = teleport_anywhere(game);
                if !was_open {
                    if m == MapInput::Toggle {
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
                self.perf.cycle();
                vec![]
            }
            DeviceEvent::MouseMove { x, y } => {
                self.mouse = [*x, *y];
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
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => {
                let p = self.logical([*x, *y]);
                self.menus.pointer_down(p)
            }
            DeviceEvent::PadAxis { axis: PadAxis::LeftX | PadAxis::LeftY, .. } => match self.stick_action(ev) {
                Some(a) => self.menus.press(a),
                None => vec![],
            },
            DeviceEvent::Key { code, pressed: true } if code == "KeyF" && !self.menus.is_open() && dev_mode(game) => {
                game.dev_finish_stage();
                vec![]
            }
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

    fn typed(&mut self, ev: &DeviceEvent) -> bool {
        if let DeviceEvent::Text(t) = ev {
            return self.menus.type_if_editing(t);
        }
        let DeviceEvent::Key { code, pressed } = ev else { return false };
        match code.as_str() {
            "ShiftLeft" | "ShiftRight" => self.mods[0] = *pressed,
            "ControlLeft" | "ControlRight" | "MetaLeft" | "MetaRight" => self.mods[1] = *pressed,
            _ => {}
        }
        if !self.menus.is_typing() || code == "Enter" || code == "Escape" {
            return false;
        }
        if *pressed {
            match code.as_str() {
                "Backspace" => self.menus.backspace(),
                "KeyV" if self.mods[1] => {
                    if let Some(t) = platform::clipboard::get_text() {
                        self.menus.type_text(t.trim());
                    }
                }
                c if cfg!(target_os = "android") => {
                    let _ = c;
                }
                c => {
                    if let Some(ch) = key_char(c, self.mods[0]) {
                        self.menus.type_text(&ch.to_string());
                    }
                }
            }
        }
        true
    }

    pub fn drive_cloud(&mut self, game: &mut Game, persist: &mut game::persist::Persist) {
        game::pages::account::drive(&mut self.menus, game, persist);
        if std::mem::take(&mut persist.wiped) {
            self.live = None;
            game.hold_for_menu(false);
        }
        self.run_step(game);
        self.wreck_step(game);
    }

    pub fn menu_open(&self) -> bool {
        self.menus.is_open()
    }

    pub fn run_step(&mut self, game: &mut Game) {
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
                if page.replay || game.flyover_wanted() {
                    self.intro_cam = None;
                } else {
                    let radius_key = if page.damage.is_some() { "level_damage_orbit_m" } else { "level_shop_orbit_m" };
                    self.start_car_orbit(game, radius_key);
                }
                self.offer_dev(game);
                self.menus.open_run(page);
            }
            None => {
                if self.menus.run_up() {
                    self.menus.close();
                }
                self.intro_cam = None;
            }
        }
        self.hold(game);
    }

    fn start_car_orbit(&mut self, game: &Game, radius_key: &str) {
        let Some(v) = game.view() else { return };
        let centre = game.car.vehicle.transform.origin + gdcompat::Vec3::new(0.0, 1.0, 0.0);
        let radius_m = game.config.f64(radius_key);
        if self.intro_cam.as_ref().is_some_and(|c| c.orbit.is_for(centre) && c.orbit.radius_m() == radius_m) {
            return;
        }
        let orbit = Orbit::start_at(&game.config, centre, v.transform.origin, platform::now_ms() / 1000.0, radius_m);
        self.intro_cam = Some(IntroCam { orbit, fov: v.fov as f32 });
    }

    fn wreck_step(&mut self, game: &Game) {
        if self.menus.wreck_up() {
            if !game.systems.wrecked {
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

    fn apply(&mut self, fx: Vec<Effect>, game: &mut Game) {
        for e in fx {
            match e {
                Effect::ResetToRoad => game.reset_to_road(),
                Effect::Respawn => game.respawn(),
                Effect::Tune(key, v) => game::fitting::set_tuning(game, &key, v as f64),
                Effect::FfbRetry => self.ffb_retry = true,
                Effect::FfbWheelOff => self.wheel_off = true,
                Effect::WheelConfig(json) => self.wheel_config = Some(json),
                Effect::RunKey(k) => game.run_key(&k),
                Effect::QuitRun => game.run_quit(),
                Effect::DevMode(on) => {
                    game.profile.set_setting(DEV_MODE_KEY, on.into(), platform::now_ms() / 1000.0);
                    if on {
                        game.dev_own_all_cars();
                    }
                }
                Effect::DevMoney => game.dev_add_money(game::pages::settings::DEV_MONEY_GRANT),
                Effect::DevWeather(id) => game.dev_force_weather(&id),
                Effect::OpenMap => {
                    let screen = self.safe_size();
                    if let Some(l) = &mut self.live {
                        let t = &game.car.vehicle.transform;
                        l.page.anywhere = teleport_anywhere(game);
                        l.open_at([t.origin.x, t.origin.z], screen);
                    }
                }
                Effect::DevTeleportAnywhere(on) => game.profile.set_setting(game::hud::live::TELEPORT_ANYWHERE_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::Master(v) => {
                    game.audio.set_master_volume(v as f64);
                    game.profile.set_setting(game::audio::MASTER_VOLUME_KEY, (v as f64).into(), platform::now_ms() / 1000.0);
                }
                Effect::FfbScale(v) => game.profile.set_setting(game::persist::FFB_SCALE_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::FfbInvert(on) => game.profile.set_setting(game::persist::FFB_INVERT_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::WheelLock(v) => game.profile.set_setting(game::persist::WHEEL_LOCK_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::WheelDeadzone(v) => game.profile.set_setting(game::persist::WHEEL_DEADZONE_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::PedalDeadzone(v) => game.profile.set_setting(game::persist::PEDAL_DEADZONE_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::WheelLinearity(v) => game.profile.set_setting(game::persist::WHEEL_LINEARITY_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::FfbRumble(v) => game.profile.set_setting(game::persist::FFB_RUMBLE_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::FfbDamper(v) => game.profile.set_setting(game::persist::FFB_DAMPER_KEY, (v as f64).into(), platform::now_ms() / 1000.0),
                Effect::Music(v) => {
                    game.audio.set_music_volume(v as f64);
                    game.profile.set_setting(game::audio::MUSIC_VOLUME_KEY, (v as f64).into(), platform::now_ms() / 1000.0);
                }
                Effect::Camera(m) => {
                    if game.cameras.as_mut().is_some_and(|c| c.set_mode(m)) {
                        game.profile.set_setting(game::camera::manager::SETTING_KEY, m.into(), platform::now_ms() / 1000.0);
                    }
                }
                Effect::Fps(v) => game.profile.set_setting(game::shell::fps::SETTING_KEY, v.into(), platform::now_ms() / 1000.0),
                Effect::Bindings(v) => game.profile.set_setting(BINDINGS_KEY, v, platform::now_ms() / 1000.0),
                Effect::PhotoMode => {
                    if let Some(v) = game.view() {
                        let cam = PhotoCamera::enter(PhotoParams::from_config(&game.config), &v.transform, v.fov as f64);
                        self.photo = Some(Photo { cam, held: Default::default(), pad: [0.0; 6], drag: None, look: [game.config.f64("photo_look_sensitivity"), game.config.f64("photo_touch_look_sensitivity")], legend: true, shot: Shot::Idle });
                    }
                }
                Effect::Scheme(v) => game.profile.set_setting(game::touch::SETTING_KEY, v.into(), platform::now_ms() / 1000.0),
                Effect::Fullscreen(on) => self.fullscreen_request = Some(on),
                Effect::RacingLine(on) => game.profile.set_setting(game::world_systems::run::game::RACING_LINE_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::Mirror(on) => game.profile.set_setting(game::hud::live::MIRROR_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::SteerAssist(on) => game.profile.set_setting(game::tick::STEER_ASSIST_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::ManualGearbox(on) => game.profile.set_setting(game::tick::MANUAL_GEARBOX_KEY, on.into(), platform::now_ms() / 1000.0),
                Effect::WipeProgress => {}
            }
        }
        self.hold(game);
    }

    fn photo_input(&mut self, ev: &DeviceEvent) -> bool {
        if let DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } = ev {
            if self.touch.active && self.photo.is_some() {
                let (safe, at) = (self.safe_size(), self.hud_logical([*x, *y]));
                if chrome::photo_exit(safe).contains(at) {
                    return true;
                }
                if chrome::photo_shoot(safe).contains(at) {
                    if let Some(p) = &mut self.photo {
                        p.shot = Shot::Asked;
                    }
                    return false;
                }
            }
        }
        let Some(p) = &mut self.photo else { return false };
        let look = |p: &mut Photo, to: [f32; 2], k: f64| {
            if let Some(from) = p.drag.replace(to) {
                p.cam.look_by(-(to[0] - from[0]) as f64 * k, -(to[1] - from[1]) as f64 * k);
            }
        };
        match ev {
            DeviceEvent::Key { code, pressed } => {
                if *pressed {
                    p.held.insert(code.clone());
                } else {
                    p.held.remove(code);
                }
                match (code.as_str(), *pressed) {
                    ("Escape", true) => return true,
                    ("KeyP", true) => p.shot = Shot::Asked,
                    ("KeyH", true) => p.legend = !p.legend,
                    ("KeyB", _) => p.cam.boost = *pressed,
                    _ => {}
                }
            }
            DeviceEvent::PadButton { button, pressed, .. } => match (button, *pressed) {
                (PadButton::Start, true) => return true,
                (PadButton::West, true) => p.shot = Shot::Asked,
                (PadButton::LeftStick, b) => p.cam.boost = b,
                _ => {}
            },
            DeviceEvent::PadAxis { axis, value, .. } => p.pad[*axis as usize] = *value,
            DeviceEvent::Wheel { dy, .. } => p.cam.wheel(*dy > 0.0),
            DeviceEvent::MouseButton { button: Button::Left, pressed } if !*pressed => p.drag = None,
            DeviceEvent::MouseButton { button: Button::Left, .. } => p.drag = Some(self.mouse),
            DeviceEvent::MouseMove { x, y } => {
                self.mouse = [*x, *y];
                if p.drag.is_some() {
                    let k = p.look[0];
                    look(p, [*x, *y], k);
                }
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => p.drag = Some([*x, *y]),
            DeviceEvent::Touch { kind: TouchKind::Move, x, y, .. } => {
                let k = p.look[1];
                look(p, [*x, *y], k);
            }
            DeviceEvent::Touch { kind: TouchKind::Up | TouchKind::Cancel, .. } => p.drag = None,
            _ => {}
        }
        false
    }

    fn photo_step(&mut self, dt: f32) {
        let Some(p) = &mut self.photo else { return };
        let dead = |v: f32| if v.abs() < STICK_DEADZONE { 0.0 } else { v };
        let k = |c: &str| p.held.contains(c) as u8 as f32;
        let held = Vec3::new(k("KeyD") - k("KeyA"), k("ShiftLeft") - k("ControlLeft"), k("KeyW") - k("KeyS"));
        let [lx, ly, rx, ry, lt, rt] = p.pad;
        let a = pad_move(dead(lx), -dead(ly), lt, rt);
        p.cam.apply_move(Vec3::new(a.x + held.x, a.y + held.y, a.z + held.z), dt as f64);
        p.cam.look_stick(dead(rx), -dead(ry), dt as f64);
        if p.shot == Shot::Asked {
            p.shot = Shot::Ready;
        }
    }

    pub fn set_away(&mut self, away: bool) {
        self.idle.set_away(away);
        if away {
            self.mods = [false; 2];
            if let Some(p) = &mut self.photo {
                p.held.clear();
                p.drag = None;
                p.cam.boost = false;
            }
        }
    }

    pub fn photo_eye(&mut self, game: &Game, clip: [f32; 2]) -> Option<Option<[f32; 15]>> {
        let Some(p) = &self.photo else {
            let now = platform::now_ms() / 1000.0;
            let car = &game.car.vehicle;
            let parked = self.loading.is_none() && !game.menu_up && self.intro_cam.is_none() && game.spectate_pose().is_none() && car.linear_velocity.length() < IDLE_SPEED_MPS;
            let idle = match game.view().filter(|_| parked) {
                Some(v) => self.idle.step(&game.config, car.transform.origin, &v, now).map(|t| (t, v.fov as f32)),
                None => {
                    self.idle.reset();
                    None
                }
            };
            let Some((t, fov)) = self.intro_cam.as_ref().map(|c| (c.orbit.transform(now), c.fov)).or(idle) else { return std::mem::take(&mut self.eye_set).then_some(None) };
            self.eye_set = true;
            let (b, o) = (|i| t.basis.column(i), t.origin);
            return Some(Some([b(0).x, b(0).y, b(0).z, b(1).x, b(1).y, b(1).z, b(2).x, b(2).y, b(2).z, o.x, o.y, o.z, fov, clip[0], clip[1]]));
        };
        self.eye_set = true;
        let (t, o) = (p.cam.transform(), p.cam.position);
        let c = |i| t.basis.column(i);
        Some(Some([c(0).x, c(0).y, c(0).z, c(1).x, c(1).y, c(1).z, c(2).x, c(2).y, c(2).z, o.x, o.y, o.z, p.cam.fov as f32, clip[0], clip[1]]))
    }

    pub fn take_photo_shot(&mut self) -> bool {
        match &mut self.photo {
            Some(p) if p.shot == Shot::Ready => {
                p.shot = Shot::Idle;
                true
            }
            _ => false,
        }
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

    pub fn fullscreen_button_hit(&self, p: [f32; 2]) -> bool {
        self.photo.is_none() && self.loading.is_none() && !self.live.as_ref().is_some_and(|l| l.page.open) && self.menus.model.can_fullscreen && fullscreen_rect(self.menus.is_open(), self.safe_size()).contains(self.hud_logical(p))
    }

    pub fn pedal_click(&self, p: [f32; 2]) -> bool {
        !self.menus.is_open() && self.photo.is_none() && self.loading.is_none() && !self.pause_button_hit(p) && !self.fullscreen_button_hit(p)
    }

    pub fn take_fullscreen_request(&mut self) -> Option<bool> {
        self.fullscreen_request.take()
    }

    pub fn wants_keyboard(&self) -> bool {
        self.menus.is_typing()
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
    }

    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    pub fn prepare(&mut self, gpu: &Gpu, game: Option<&Game>, size: (u32, u32), dt: f32, seconds: f32) {
        if let Some(game) = game {
            self.menus.model.racing_line = game::world_systems::run::game::racing_line_on(game);
            self.menus.model.mirror = game::hud::live::mirror_on(game);
            self.menus.model.steer_assist = game::tick::steer_assist_on(game);
            self.menus.model.manual_gearbox = game::tick::manual_gearbox_on(game);
            let (master, music) = game::persist::saved_volumes(game);
            self.menus.model.master = master as f32;
            self.menus.model.music = music as f32;
            self.menus.model.ffb = game::persist::saved_ffb_slider(game) as f32;
            self.menus.model.ffb_damper = game::persist::saved_ffb_damper(game) as f32;
            self.menus.model.ffb_rumble = game::persist::saved_ffb_rumble(game) as f32;
            self.menus.model.ffb_invert = game::persist::saved_ffb_invert(game);
            let wheel = &self.menus.model;
            let (lock, dead, lin) = (wheel.wheel_lock, wheel.wheel_deadzone, wheel.wheel_linearity);
            self.menus.model.wheel_lock = game::persist::saved_wheel_feel(game, game::persist::WHEEL_LOCK_KEY).unwrap_or(lock);
            self.menus.model.wheel_deadzone = game::persist::saved_wheel_feel(game, game::persist::WHEEL_DEADZONE_KEY).unwrap_or(dead);
            self.menus.model.wheel_linearity = game::persist::saved_wheel_feel(game, game::persist::WHEEL_LINEARITY_KEY).unwrap_or(lin);
            self.menus.model.pedal_deadzone = game::persist::saved_wheel_feel(game, game::persist::PEDAL_DEADZONE_KEY).unwrap_or(self.menus.model.pedal_deadzone);
            self.menus.model.fps = game::shell::fps::saved_or_default(&game.profile, &game.config, self.touch.active);
            if let Some(c) = &game.cameras {
                self.menus.model.camera = c.mode() as i64;
            }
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
        self.list.preview_cells.clear();
        self.list.preview_ready = self.previews.as_ref().map_or_else(Vec::new, |p| p.ids());
        self.perf.tick(dt);
        self.menus.tick_busy(seconds as f64);
        self.photo_step(dt);
        if let Some((l, p)) = &mut self.loading {
            l.tick(dt, &mut pick);
            loading::sync(&mut self.tree, p, l);
            let root = p.page.root;
            self.tree.layout(root, area, &self.font);
            self.tree.bleed_backdrops(root, Rect::new(0.0, 0.0, screen[0], screen[1]));
            paint(&self.tree, root, &self.font, &mut self.list);
        } else {
            self.menus.glide_tick(dt);
            if let (Some(g), None, false) = (game, &self.photo, self.menus.replay_up()) {
                let from = self.list.quads.len();
                self.paint_hud(g, safe, dt, seconds);
                shift_quads(&mut self.list.quads[from..], start);
            }
            self.menus.update();
            for root in self.menus.roots() {
                self.menus.tree.layout(root, area, &self.font);
                self.menus.tree.bleed_backdrops(root, Rect::new(0.0, 0.0, screen[0], screen[1]));
                paint(&self.menus.tree, root, &self.font, &mut self.list);
            }
            if let (Some(g), None, false, true) = (game, &self.photo, self.menus.replay_up(), self.menus.is_open()) {
                self.paint_menu_corner(g, safe, start);
            }
            match self.menus.results() {
                Some(r) => {
                    self.results_t += dt;
                    game::pages::results::paint(r, self.results_t, area, &self.font, &mut self.list);
                }
                None => self.results_t = 0.0,
            }
            match self.menus.gift() {
                Some(m) => {
                    self.gift_t += dt;
                    game::pages::gift::paint(m, self.gift_t, area, &self.font, &mut self.list);
                }
                None => self.gift_t = 0.0,
            }
            match self.menus.roadmap() {
                Some(m) => {
                    self.roadmap_t += dt;
                    game::pages::roadmap::paint(m, self.roadmap_t, area, &self.font, &mut self.list);
                }
                None => self.roadmap_t = 0.0,
            }
            match self.menus.damage() {
                Some(m) => {
                    self.damage_t += dt;
                    game::pages::damage::paint(m, self.damage_t, area, &self.font, &mut self.list);
                }
                None => self.damage_t = 0.0,
            }
        }
        self.paint_caret(seconds);
        if let Some(g) = game.filter(|_| self.menus.pause_up()) {
            if let Some(title) = g.audio.music.song_title().map(|t| format!("WUFO - {t}")) {
                let title = title.as_str();
                let w = self.font.width(title, 1);
                let y = start[1] + safe[1] - self.font.height(1) - 8.0;
                self.list.shadowed_text(&self.font, title, (start[0] + (safe[0] - w) / 2.0).round(), y.round(), 1, ui::theme::INK);
            }
        }
        if self.touch.active && self.photo.as_ref().is_some_and(|p| p.shot == Shot::Idle) {
            let from = self.list.quads.len();
            chrome::paint_photo_buttons(safe, &self.font, &mut self.list);
            shift_quads(&mut self.list.quads[from..], start);
        }
        if !self.touch.active && self.photo.as_ref().is_some_and(|p| p.legend && p.shot == Shot::Idle) {
            for (i, line) in PHOTO_LEGEND.iter().enumerate() {
                self.list.shadowed_text(&self.font, line, 18.0, 18.0 + i as f32 * (self.font.height(1) + ui::theme::LINE_SPACING), 1, ui::theme::GREEN);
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
        if self.perf.page == PerfPage::Stats {
            if let Some(g) = &self.perf.feed.gpu {
                let quads = self.list.quads.len() as u64;
                let hud = Row { name: "HUD + menus", count: quads, lods: Vec::new(), tris: quads * 2, draws: 1 };
                let step = self.font.height(1);
                let lods = g.rows.iter().map(|r| r.lods.len()).max().unwrap_or(0);
                let name_px = g.rows.iter().chain([&hud]).map(|r| self.font.width(r.name, 1)).fold(0.0, f32::max) + 8.0;
                let left = (screen[0] - 4.0 - name_px - CELL_PX * (lods + 3) as f32).round();
                for (i, cells) in std::iter::once(table_head(lods)).chain(g.rows.iter().chain([&hud]).map(|r| table_row(r, lods))).enumerate() {
                    let y = 4.0 + (i + self.perf.text.lines().count()) as f32 * step;
                    self.list.shadowed_text(&self.font, &cells[0], left, y, 1, ui::theme::GREEN);
                    for (k, cell) in cells.iter().enumerate().skip(1) {
                        let x = (left + name_px + CELL_PX * k as f32 - self.font.width(cell, 1)).round();
                        self.list.shadowed_text(&self.font, cell, x, y, 1, ui::theme::GREEN);
                    }
                }
            }
        }
        if self.perf.page != PerfPage::Off {
            let step = self.font.height(1) + ui::theme::LINE_SPACING;
            for (i, line) in self.perf.text.lines().enumerate() {
                steady_text(&mut self.list, &self.font, line, 4.0, 4.0 + i as f32 * step);
            }
            let mut top = (8.0 + self.perf.text.lines().count() as f32 * step).round();
            let label = self.perf.memory.back().map(|mb| format!("memory {mb:.0} MB"));
            let graphs = [
                (&self.perf.frame, Perf::PX_PER_MS, Some("frame time (2 px per ms, all of it)".to_string())),
                (&self.perf.busy, Perf::PX_PER_MS, Some("cpu busy (without the waits)".to_string())),
                (&self.perf.memory, self.perf.memory_scale(), label),
            ];
            for (history, scale, label) in graphs {
                self.list.solid(Rect::new(4.0, top, Perf::BARS as f32, Perf::BAR_MAX_PX), [0.0, 0.0, 0.0, 0.6]);
                for bar in Perf::bars(history, scale, 4.0, top, Perf::BAR_MAX_PX) {
                    self.list.solid(bar, ui::theme::GREEN);
                }
                top += Perf::BAR_MAX_PX + 4.0;
                if let Some(label) = label {
                    self.list.shadowed_text(&self.font, &label, 4.0, top, 1, ui::theme::GREEN);
                    top += step;
                }
            }
            let (x, mut y) = (4.0, (top + step).round());
            for (i, history) in self.perf.workers[..self.perf.feed.workers.1].iter().enumerate() {
                self.list.solid(Rect::new(x, y, Perf::BARS as f32, Perf::WORKER_BOX_PX), [0.0, 0.0, 0.0, 0.6]);
                for bar in Perf::bars(history, Perf::PX_PER_MS, x, y, Perf::WORKER_BOX_PX) {
                    self.list.solid(bar, ui::theme::GREEN);
                }
                self.list.shadowed_text(&self.font, &format!("worker {}", i + 1), x + 2.0, y, 1, ui::theme::GREEN);
                y += Perf::WORKER_BOX_PX + 4.0;
            }
        }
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
        let ui::Kind::TextField { text } = &n.kind else { return };
        let x = n.rect.x + ui::theme::btn_box(ui::theme::BLACK, false).margin[0] + self.font.width(text, 1);
        let y = n.rect.y + ((n.rect.h - self.font.height(1)) / 2.0).floor();
        self.list.solid(Rect::new(x.round(), y, 2.0, self.font.height(1)), n.color);
    }

    pub fn sync_signs(&mut self, game: &Game, world: &mut crate::viewer::World) {
        let Some(level) = &game.level else { return };
        let clock = game.start_clock_text();
        let key = (level.shop_labels.len(), level.active.clone(), clock.clone());
        if self.signs_key.as_ref() == Some(&key) {
            return;
        }
        let car = game.car.vehicle.transform.origin;
        let nearest = level.active.iter().map(|p| (p.x - car.x as f64).hypot(p.z - car.z as f64)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
        let mut labels = Vec::new();
        for (i, pose) in level.active.iter().enumerate() {
            let Some(terrain) = game.streamer.as_ref().map(|s| &s.terrain) else { continue };
            let mut lines = game::world::line_signs(pose, &|x, z| terrain.bake.height(x, z));
            if let (Some(face), Some(true)) = (&clock, nearest.map(|j| j == i)) {
                for l in lines.iter_mut().filter(|l| l.text == models::start_lines::START_CLOCK_TEXT) {
                    l.text = face.clone();
                }
            }
            labels.extend(lines);
        }
        let signs: Vec<render::Sign> = labels.iter().chain(&level.shop_labels).map(|l| render::Sign { text: l.text.clone(), color: l.color, pos: l.pos, normal: l.normal, w: l.w, h: l.h }).collect();
        world.set_signs(&self.font, &signs);
        self.signs_key = Some(key);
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
            let line = format!("{corner} wheel {:+.1} deg, damper -{:.1}%", dm.wheel_toe[i].to_degrees(), dm.damper_wear[i] * 100.0);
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

    fn paint_menu_corner(&mut self, game: &Game, screen: [f32; 2], start: [f32; 2]) {
        let from = self.list.quads.len();
        if self.menus.model.can_fullscreen && !game.systems.wrecked {
            chrome::paint_fullscreen_button(fullscreen_rect(true, screen), &mut self.list);
        }
        let lobby = game.systems.lobby.as_ref().map(|l| (l.code(), l.count()));
        chrome::paint_money(screen, game.profile.money, lobby, &self.font, &mut self.list);
        shift_quads(&mut self.list.quads[from..], start);
    }

    fn paint_hud(&mut self, game: &Game, screen: [f32; 2], dt: f32, seconds: f32) {
        let e = &game.car.drivetrain.engine;
        self.hud.update_health(game, dt);
        self.hud.update_revs(game);
        let d = &mut self.hud.dial;
        d.speed_mph = game.car.vehicle.linear_velocity.length() * 2.236_936;
        d.boost = if e.config.has_forced_induction() { e.boost_reading().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous = if e.config.has_nitrous() { e.nitrous_fraction().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous_on = e.nitrous_delivering;
        d.abs = game.car.drivetrain.abs_light();
        if let Some(p) = game.spectate_pose() {
            d.speed_mph = p.speed * 2.236_936;
            (d.boost, d.nitrous, d.nitrous_on, d.abs) = (-1.0, -1.0, false, None);
        }
        let covered = self.menus.is_open() || self.photo.is_some() || self.live.as_ref().is_some_and(|l| l.page.open);
        self.touch.configure(game::touch::scheme_from_setting(game.profile.get_setting(game::touch::SETTING_KEY)), screen, e.config.has_nitrous(), game::touch::Params::from_config(&game.config));
        if covered {
            self.touch.clear();
        }
        let lift = if self.touch.active && !covered { game::touch::bottom_band_lift(&self.touch.layout().button_rects(), screen, HUD_GAP) } else { 0.0 };
        let mut r = dial::home_rect(screen, HUD_GAP);
        r[1] += lift;
        if self.hud.impact_flash > 0.0 {
            self.list.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), [1.0, 0.15, 0.1, self.hud.impact_flash]);
        }
        if !covered {
            self.hud.dial.paint([r[0], r[1]], r[2], &self.font, seconds, &mut self.list);
        }
        if game.debug_overlay != DebugOverlay::Off {
            self.paint_debug(game);
            chrome::paint_yaw(screen, lift, &game.car.yaw, &self.font, &mut self.list);
        }
        if !covered && !self.hud.cooling_text.is_empty() {
            let w = self.font.width(&self.hud.cooling_text, 1);
            self.list.shadowed_text(&self.font, &self.hud.cooling_text, (r[0] + r[2] - w).round(), r[1] - self.font.height(1), 1, [1.0, 0.35, 0.25, 1.0]);
        }
        let wrong = game.wrong_way();
        if wrong && !self.wrong_way {
            self.banner.show("Wrong way", "This road is closed");
        }
        self.wrong_way = wrong;
        self.banner.tick(dt);
        self.banner.paint(screen, &self.font, &mut self.list);
        let mirror_bottom = (game::hud::live::mirror_shown(game) && !self.eye_set && self.photo.is_none() && self.loading.is_none()).then(|| {
            let r = game::hud::live::mirror_rect(self.screen, &game.config, self.frame_stretch);
            r[1] + r[3] - self.inset[0][1]
        });
        if self.live.is_none() {
            self.live = LiveHud::new(game);
        }
        let (pan, zoom) = (self.map_touch.pan_dir(), self.map_touch.zoom_dir());
        let Some(live) = &mut self.live else { return };
        let map_open = live.page.open;
        live.lift = lift;
        live.mirror_bottom = mirror_bottom;
        live.update(game, dt);
        if !self.menus.is_open() {
            live.map_tick(pan, zoom, dt, screen);
        }
        if !game.systems.wrecked {
            if !self.menus.is_open() && !map_open {
                chrome::paint_pause_button(screen, &mut self.list);
            }
            if self.menus.model.can_fullscreen && !self.menus.is_open() && !map_open {
                chrome::paint_fullscreen_button(chrome::fullscreen_button(screen), &mut self.list);
            }
        }
        if !self.menus.is_open() {
            live.paint(game, screen, &self.font, &mut self.list);
        }
        if !covered {
            self.touch.paint(&self.font, &mut self.list);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.pass.draw(pass);
    }

    pub fn overlay(&mut self, gpu: &Gpu, renderer: &Renderer, game: &Game, size: (u32, u32)) {
        self.prepare(gpu, Some(game), size, 0.0, 0.0);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw_over(&mut enc, &mut |p| self.draw(p));
        gpu.queue.submit([enc.finish()]);
    }
}

fn event_from_device(ev: &DeviceEvent) -> Option<game::input::actions::Ev> {
    use game::input::actions::Ev;
    use game::input::bindings::{code_to_godot_key, pad_axis_to_godot, pad_button_to_godot};
    match ev {
        DeviceEvent::Key { code, pressed: true } => code_to_godot_key(code).map(Ev::Key),
        DeviceEvent::PadButton { button, pressed: true, .. } => pad_button_to_godot(&format!("{button:?}")).map(Ev::Button),
        DeviceEvent::PadAxis { axis, value, .. } if value.abs() > 0.6 => {
            let (axis, sign) = pad_axis_to_godot(&format!("{axis:?}"))?;
            Some(Ev::Motion { axis, value: value.signum() * sign })
        }
        _ => None,
    }
}

fn key_char(code: &str, shift: bool) -> Option<char> {
    let c = if let Some(l) = code.strip_prefix("Key") {
        let l = l.chars().next()?.to_ascii_lowercase();
        if shift { l.to_ascii_uppercase() } else { l }
    } else if let Some(d) = code.strip_prefix("Digit") {
        let d = d.chars().next()?;
        if shift { ")!@#$%^&*(".chars().nth(d.to_digit(10)? as usize)? } else { d }
    } else {
        match (code, shift) {
            ("Period", false) => '.',
            ("Period", true) => '>',
            ("Comma", false) => ',',
            ("Comma", true) => '<',
            ("Minus", false) => '-',
            ("Minus", true) => '_',
            ("Equal", false) => '=',
            ("Equal", true) => '+',
            ("Slash", false) => '/',
            ("Slash", true) => '?',
            ("Space", _) => ' ',
            _ => return None,
        }
    };
    Some(c)
}

fn fullscreen_rect(in_menu: bool, screen: [f32; 2]) -> Rect {
    if in_menu { chrome::pause_button(screen) } else { chrome::fullscreen_button(screen) }
}

fn shift_quads(quads: &mut [Quad], by: [f32; 2]) {
    for q in quads {
        q.rect[0] += by[0];
        q.rect[1] += by[1];
    }
}

fn is_toggle(ev: &DeviceEvent) -> bool {
    matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape") || matches!(ev, DeviceEvent::PadButton { button: PadButton::Start, pressed: true, .. })
}

fn action(ev: &DeviceEvent) -> Option<Action> {
    match ev {
        DeviceEvent::Key { code, pressed: true } => Some(match code.as_str() {
            "ArrowUp" | "KeyW" => Action::Up,
            "ArrowDown" | "KeyS" => Action::Down,
            "ArrowLeft" | "KeyA" => Action::Left,
            "ArrowRight" | "KeyD" => Action::Right,
            "Enter" | "NumpadEnter" | "Space" => Action::Accept,
            "Backspace" | "KeyE" => Action::Back,
            _ => return None,
        }),
        DeviceEvent::PadButton { button, pressed: true, .. } => Some(match button {
            PadButton::DPadUp => Action::Up,
            PadButton::DPadDown => Action::Down,
            PadButton::DPadLeft => Action::Left,
            PadButton::DPadRight => Action::Right,
            PadButton::South => Action::Accept,
            PadButton::East => Action::Back,
            _ => return None,
        }),
        _ => None,
    }
}

pub fn window_to_logical(p: [f32; 2], window: (u32, u32), screen: [f32; 2]) -> [f32; 2] {
    [p[0] * screen[0] / window.0.max(1) as f32, p[1] * screen[1] / window.1.max(1) as f32]
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_points_scale_per_axis() {
        assert_eq!(window_to_logical([1000.0, 200.0], (2000, 400), [1280.0, 720.0]), [640.0, 360.0]);
        assert_eq!(window_to_logical([1000.0, 200.0], (2000, 1000), [1000.0, 500.0]), [500.0, 100.0]);
        assert_eq!(window_to_logical([5.0, 5.0], (0, 0), [10.0, 10.0]), [50.0, 50.0]);
    }

    use super::*;

    #[test]
    fn keys_type_letters_digits_and_the_at_sign() {
        assert_eq!(key_char("KeyA", false), Some('a'));
        assert_eq!(key_char("KeyA", true), Some('A'));
        assert_eq!(key_char("Digit2", true), Some('@'));
        assert_eq!(key_char("Digit7", false), Some('7'));
        assert_eq!(key_char("Enter", false), None);
    }

    #[test]
    fn a_modifier_held_while_the_window_loses_focus_is_let_go() {
        let Ok(font) = pollster::block_on(load_font(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral"))) else { return };
        let Ok(gpu) = pollster::block_on(Gpu::new(false)) else { return };
        let mut shell = Shell::with_font(&gpu, font);
        for code in ["MetaLeft", "ShiftLeft"] {
            shell.typed(&DeviceEvent::Key { code: code.into(), pressed: true });
        }
        assert_eq!(shell.mods, [true, true]);
        shell.set_away(true);
        assert_eq!(shell.mods, [false, false]);
    }

    #[test]
    fn the_photo_camera_stops_when_the_window_loses_focus_with_keys_and_mouse_held() {
        let Ok(font) = pollster::block_on(load_font(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral"))) else { return };
        let Ok(gpu) = pollster::block_on(Gpu::new(false)) else { return };
        let mut shell = Shell::with_font(&gpu, font);
        let params = PhotoParams { move_speed: 10.0, boost_multiplier: 3.0, fov_min: 10.0, fov_max: 90.0, wheel_zoom_step: 5.0, look_stick_speed_deg: 90.0 };
        let cam = PhotoCamera::enter(params, &gdcompat::Transform3D::IDENTITY, 60.0);
        shell.photo = Some(Photo { cam, held: Default::default(), pad: [0.0; 6], drag: None, look: [0.01; 2], legend: true, shot: Shot::Idle });
        for code in ["KeyW", "KeyB"] {
            shell.photo_input(&DeviceEvent::Key { code: code.into(), pressed: true });
        }
        shell.photo_input(&DeviceEvent::MouseButton { button: Button::Left, pressed: true });
        shell.photo_step(0.1);
        let pose = |s: &Shell| s.photo.as_ref().map(|p| (p.cam.position, p.cam.yaw(), p.cam.boost)).unwrap();
        let before = pose(&shell);
        assert!(before.0.length() > 0.0 && before.2);
        shell.set_away(true);
        shell.photo_step(0.1);
        shell.photo_input(&DeviceEvent::MouseMove { x: 300.0, y: 0.0 });
        assert_eq!(pose(&shell), (before.0, before.1, false));
    }

    #[test]
    fn escape_and_start_toggle_but_enter_does_not() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        assert!(is_toggle(&key("Escape")));
        assert!(is_toggle(&DeviceEvent::PadButton { pad: 0, button: PadButton::Start, pressed: true }));
        assert!(!is_toggle(&key("Enter")));
    }

    #[test]
    fn stick_up_is_up_for_menus_and_left_and_right_keep_their_sign() {
        assert_eq!(stick_push(PadAxis::LeftY, 1.0), (1, -1), "stick up reads positive from the pad, which is the negative (up) direction");
        assert_eq!(stick_push(PadAxis::LeftY, -1.0), (1, 1));
        assert_eq!(stick_push(PadAxis::LeftX, 1.0), (0, 1), "right is positive");
        assert_eq!(stick_push(PadAxis::LeftX, -1.0), (0, -1));
    }

    #[test]
    fn keys_and_pad_map_to_the_same_actions() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let pad = |b| DeviceEvent::PadButton { pad: 0, button: b, pressed: true };
        assert_eq!(action(&key("ArrowDown")), action(&pad(PadButton::DPadDown)));
        assert_eq!(action(&key("Enter")), action(&pad(PadButton::South)));
        assert_eq!(action(&key("KeyQ")), None);
        assert_eq!(action(&key("KeyE")), Some(Action::Back));
        assert_eq!(action(&DeviceEvent::Key { code: "Enter".into(), pressed: false }), None);
    }

    #[test]
    fn p_cycles_off_perf_adaptive_off() {
        let mut p = Perf::default();
        let mut seen = vec![];
        for _ in 0..4 {
            p.cycle();
            seen.push(p.page);
        }
        assert_eq!(seen, [PerfPage::Stats, PerfPage::Adaptive, PerfPage::Off, PerfPage::Stats]);
    }

    #[test]
    fn busy_bars_hold_one_pixel_per_frame_drop_the_oldest_and_grow_with_the_time() {
        let mut p = Perf::default();
        for i in 0..Perf::BARS + 5 {
            p.push_busy(if i == Perf::BARS + 4 { 10.0 } else { 1.0 });
        }
        let bars: Vec<Rect> = Perf::bars(&p.busy, 1.0, 0.0, 0.0, Perf::BAR_MAX_PX).collect();
        assert_eq!(bars.len(), Perf::BARS);
        assert!(bars.iter().enumerate().all(|(i, b)| b.x == i as f32 && b.w == 1.0 && b.y + b.h == Perf::BAR_MAX_PX));
        assert!(bars[Perf::BARS - 1].h > bars[0].h);
        p.push_busy(1e6);
        assert_eq!(Perf::bars(&p.busy, 1.0, 0.0, 0.0, Perf::BAR_MAX_PX).last().unwrap().h, Perf::BAR_MAX_PX);
        p.cycle();
        assert_eq!(p.busy.len(), Perf::BARS, "changing page keeps the history");
    }

    #[test]
    fn frame_times_are_kept_while_the_overlay_is_off_so_opening_it_shows_the_latest_frames() {
        let mut p = Perf::default();
        p.tick(0.016);
        p.tick(0.032);
        assert_eq!(p.frame, [16.0, 32.0]);
    }

    #[test]
    fn memory_is_sampled_once_per_interval_and_its_peak_fills_the_box() {
        let mut p = Perf::default();
        p.sample_memory(0.0);
        p.sample_memory(Perf::MEMORY_EVERY_S * 0.5);
        assert_eq!(p.memory.len(), 1);
        p.sample_memory(Perf::MEMORY_EVERY_S);
        assert_eq!(p.memory.len(), 2);
        p.memory = [10.0, 40.0].into();
        let bars: Vec<Rect> = Perf::bars(&p.memory, p.memory_scale(), 0.0, 0.0, Perf::BAR_MAX_PX).collect();
        assert!(bars[0].h < bars[1].h && bars[1].h == Perf::BAR_MAX_PX);
    }

    #[test]
    fn one_percent_low_is_the_frame_rate_of_the_slow_tail_so_uneven_frames_show_even_when_the_average_is_fine() {
        let steady: VecDeque<f32> = (0..200).map(|_| 16.0).collect();
        let uneven: VecDeque<f32> = (0..200).map(|i| if i % 2 == 0 { 2.0 } else { 30.0 }).collect();
        assert!((Perf::low_fps(&steady) - 62.5).abs() < 0.5);
        assert!(Perf::low_fps(&uneven) < 40.0, "the same average, a much lower tail");
        assert_eq!(Perf::low_fps(&VecDeque::new()), 0.0);
        let mut f = PerfFeed::default();
        f.low_fps = 45.0;
        assert!(perf_text((0.016, 0.03), &f).contains("1% low  45 fps"));
    }

    #[test]
    fn perf_page_shows_draws_threads_and_scenery_once_the_read_back_lands() {
        let mut f = PerfFeed { gpu: None, building: None, trees_packed: 40, cover_tiles: 6, low_fps: 0.0, workers: Default::default() };
        let squash = |s: String| s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let before = squash(perf_text((0.01, 0.02), &f));
        assert_eq!(before, "100 fps avg 10.0 ms worst 20.0 ms\nthreads off");
        f.gpu = Some(FrameStats { rows: Vec::new(), draws: 12, drew: 7, tris: 25_000, objects: 300, trees: [30, 900], cover: [200, 2400] });
        f.building = Some(2);
        let text = squash(perf_text((0.01, 0.02), &f));
        for want in ["tris 25.0k draws 12 ( 7 drew) objects 300", "threads on 2 chunks building", "trees 30 drawn ( 40 packed) tris 900", "cover 6 tiles 200 tufts drawn tris 2400"] {
            assert!(text.contains(want), "{want} in {text}");
        }
    }
}

//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use std::collections::VecDeque;
use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::dial;
use game::hud::live::{LiveHud, MapOut, SEEN_KEY};
use game::hud::seed_map::SeedMap;
use game::hud::map_page::MapInput;
use game::hud::hud::{boost_text, corner_index, gear_text, grip_color, grip_text, seed_text, Damage as HudDamage, Hud, GRIP_CORNERS};
use game::input::remap::SETTING_KEY as BINDINGS_KEY;
use game::pages::deliveries;
use game::pages::npc_dialogue::{self, Dialogue, DialoguePage};
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::menus::{caret_visible, Effect, Menus};
use game::shell::farm_view::{ground_hit, project, Flight, Plots};
use game::shell::orbit::{IdleOrbit, Orbit};
use game::shell::photo::{pad_move, PhotoCamera, PhotoParams, STICK_DEADZONE};
use game::pages::store;
use game::world_systems::rallies;
use game::world_systems::talk::Speaker;
use game::Game;
use gdcompat::Vec3;
use platform::input::{Button, DeviceEvent, PadAxis, PadButton, TouchKind};
use render::stats::Row;
use render::{FrameStats, Gpu, Renderer, UiPass};
use ui::nav::Action;
use ui::{paint, DrawList, FontMetrics, Rect, Tree};

const DEV_MODE_KEY: &str = "dev_mode";
fn dev_mode(game: &Game) -> bool {
    game.profile.get_setting(DEV_MODE_KEY).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

/// How far one press of F in the farm view moves the crops on.
const SKIP_GROWTH_S: f64 = 30.0;
const FONT: &str = "fonts/Jersey10.ttf.tapn";
/// `GameConfig.render_height`: the UI is laid out in a frame this tall (sizes are authored at 400 and scaled by `theme::UI_SCALE`).
const RENDER_HEIGHT: f32 = 720.0;
const LEVEL: &str = "res://tools/levels/hafren_5km.json";
const HUD_GAP: f32 = 18.0;

/// Which full-screen UI is up besides the HUD.
pub enum Screen {
    Hud,
    Pause,
    Loading,
}

use game::pages::common::CARD_ICONS;

/// The Jersey 10 metrics with the card icons packed under the glyph atlas, ready for `UiPass::new`.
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

/// Each speaker's portrait from `textures/npc/`, shrunk to the size it is drawn at; one that fails to load just shows no picture.
async fn load_portraits(assets: &str) -> Vec<(&'static str, Vec<u8>)> {
    let names = [Speaker::Tutor, Speaker::Dispatcher, Speaker::Recipient].map(Speaker::portrait);
    let paths: Vec<String> = names.iter().map(|n| format!("{assets}/textures/npc/{n}.webp.tapn")).collect();
    let loaded = platform::load_many(&paths).await;
    let px = npc_dialogue::PORTRAIT_PX as usize;
    let mut out = vec![];
    for (name, bytes) in names.into_iter().zip(loaded) {
        let Some(t) = bytes.ok().and_then(|b| assets::texture::Texture::load(&b).ok()) else { continue };
        let (w, h) = (t.width as usize, t.height as usize);
        if t.pixels.len() == w * h * 4 {
            out.push((name, npc_dialogue::fit_square(&t.pixels, w, h, px)));
        }
    }
    out
}

pub struct Shell {
    fullscreen_request: Option<bool>,
    /// The OS safe area in window pixels (x, y, w, h); empty means the whole window is safe.
    safe_px: [i32; 4],
    /// Logical-pixel gaps at the left/top and right/bottom that notches and system bars cover.
    inset: [[f32; 2]; 2],
    font: FontMetrics,
    pass: UiPass,
    on_surface: bool,
    list: DrawList,
    tree: Tree,
    loading: Option<(Loading, LoadingPage)>,
    menus: Menus,
    map_touch: crate::map_input::MapTouch,
    /// The on-screen touch controls; the app feeds them fingers and reads what they hold.
    pub touch: game::touch::Controls,
    stick: [i8; 2],
    mods: [bool; 2],
    pub banner: Banner,
    prompt: chrome::PromptSlide,
    hud: Hud,
    live: Option<LiveHud>,
    seen: Option<serde_json::Value>,
    mouse: [f32; 2],
    window: (u32, u32),
    screen: [f32; 2],
    perf: Perf,
    photo: Option<Photo>,
    eye_set: bool,
    signs_key: Option<(usize, Vec<game::world::LinePose>)>,
    talk: Option<Talking>,
    portraits: Vec<(&'static str, Vec<u8>)>,
    portrait_up: Option<&'static str>,
    intro_cam: Option<IntroCam>,
    farm_flight: Option<Flight>,
    farm_plots: Plots,
    /// The farm site whose top-down view is up.
    farm_site: usize,
    farm_outline: Vec<[f32; 3]>,
    idle: IdleOrbit,
    shop: Option<OpenShop>,
    service: Option<usize>,
    previews: Option<render::CarPreview>,
}

/// Slower than this the car counts as left standing.
const IDLE_SPEED_MPS: f32 = 0.5;

/// A key, button, click, touch or pushed stick; a resting mouse or drifting stick doesn't count.
fn is_press(ev: &DeviceEvent) -> bool {
    match ev {
        DeviceEvent::MouseMove { .. } => false,
        DeviceEvent::PadAxis { value, .. } => value.abs() >= STICK_DEADZONE,
        _ => true,
    }
}

/// The camera circling a shop while its stock is open (`LevelView._start_orbit`).
struct IntroCam {
    orbit: Orbit,
    fov: f32,
}

/// The shop whose stock is up: `remote` when picked on the map (the car is not there); `paused` while Esc has the pause menu over it; `swap` a car bought from the map, driven once the shop closes.
struct OpenShop {
    i: usize,
    remote: bool,
    paused: bool,
    swap: Option<String>,
}

/// A character speaking over the paused game.
struct Talking {
    d: Dialogue,
    p: DialoguePage,
    tree: Tree,
    who: Speaker,
}

/// Photo mode's free camera and the keys, sticks and drag that steer it (`photo_mode.gd`).
struct Photo {
    cam: PhotoCamera,
    held: std::collections::HashSet<String>,
    pad: [f32; 6],
    drag: Option<[f32; 2]>,
    look: [f64; 2],
    legend: bool,
    shot: Shot,
}

/// A photo asked for, then the frame drawn without the legend, then handed to the app to save.
#[derive(PartialEq)]
enum Shot {
    Idle,
    Asked,
    Ready,
}

const PHOTO_LEGEND: [&str; 2] = ["Photo mode   WASD move   Shift / Ctrl up / down   drag look   wheel zoom   B boost", "P photo   H hide this   Esc exit        Pad: sticks move and look, triggers up / down, X photo, Start exit"];

/// The P overlay, cycled off, perf page, adaptive page like `level_stats.gd`: frame times, what the renderer drew and how the terrain streams.
#[derive(Default)]
struct Perf {
    page: PerfPage,
    accum: f32,
    count: u32,
    worst: f32,
    feed: PerfFeed,
    text: String,
    /// Each recent frame's working time in ms, oldest first, for the histogram.
    busy: VecDeque<f32>,
    /// Memory in use in MB, one value a second, oldest first.
    memory: VecDeque<f32>,
    memory_s: f32,
    /// Each worker's working time in ms, one value a frame, and its total since the last text refresh.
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

/// What the perf page shows besides frame times: the last GPU read-back, terrain jobs in flight (`None` when terrain builds on the frame thread) and the trees packed and cover tiles around the camera.
#[derive(Default, Clone)]
struct PerfFeed {
    gpu: Option<FrameStats>,
    building: Option<usize>,
    trees_packed: usize,
    cover_tiles: usize,
    /// Share of the last refresh each worker spent working, and how many there are.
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

    /// Pixels per MB: the history's peak reaches the top of its box.
    fn memory_scale(&self) -> f32 {
        Self::BAR_MAX_PX / self.memory.iter().fold(1.0, |a: f32, b| a.max(*b))
    }

    /// One pixel-wide bar per value, standing on the bottom of the box whose top-left corner is `(x, y)`.
    fn bars(history: &VecDeque<f32>, px_per_unit: f32, x: f32, y: f32, height: f32) -> impl Iterator<Item = Rect> + '_ {
        history.iter().enumerate().map(move |(i, v)| {
            let h = (v * px_per_unit).round().clamp(1.0, height);
            Rect::new(x + i as f32, y + height - h, 1.0, h)
        })
    }

    fn tick(&mut self, dt: f32) {
        self.sample_memory(dt);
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
        *self = Perf { page, busy: std::mem::take(&mut self.busy), memory: std::mem::take(&mut self.memory), memory_s: self.memory_s, workers: std::mem::take(&mut self.workers), ..Perf::default() };
    }
}

fn kilo(n: u64) -> String {
    if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

/// The perf page from one refresh's mean and worst frame time (seconds) and the latest feed.
fn perf_text((avg, worst): (f32, f32), f: &PerfFeed) -> String {
    let mut lines = vec![format!("{:>3} fps  avg {:>5.1} ms  worst {:>5.1} ms", (1.0 / avg).round(), avg * 1000.0, worst * 1000.0)];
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

/// The right-hand list: the name, then numbers (count, each level of detail in use, triangles, draw calls).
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

/// Draws `text` with every digit and space as wide as the widest digit, so a changing number doesn't shift what follows it.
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

/// `LevelStats.adaptive_text` with no controller: the app does not run adaptive graphics yet.
fn adaptive_text() -> String {
    "adaptive graphics: not running".into()
}

fn pick(len: usize) -> usize {
    platform::now_ms() as usize % len.max(1)
}

impl Shell {
    pub async fn load(gpu: &Gpu, assets: &str) -> Result<Shell, String> {
        let font = load_font(assets).await?;
        let a = &font.atlas;
        let pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
        let portraits = load_portraits(assets).await;
        Ok(Shell { fullscreen_request: None, safe_px: [0; 4], inset: [[0.0; 2]; 2], font, pass, on_surface: false, list: DrawList::default(), tree: Tree::new(), loading: None, menus: Menus::default(), map_touch: Default::default(), touch: game::touch::Controls::new(game::touch::Params::from_config(&config::Config::defaults())), stick: [0; 2], mods: [false; 2], banner: Banner::default(), prompt: Default::default(), hud: Hud::default(), live: None, seen: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default(), photo: None, eye_set: false, signs_key: None, talk: None, portraits, portrait_up: None, intro_cam: None, farm_flight: None, farm_plots: Plots::default(), farm_site: 0, farm_outline: Vec::new(), idle: Default::default(), shop: None, service: None, previews: None })
    }

    /// The car pictures the page on screen asks for that are not drawable yet, for the host to load and hand to `add_preview`.
    pub fn missing_previews(&self) -> Vec<String> {
        self.list.preview_cells.iter().filter(|id| !self.list.preview_ready.contains(id)).cloned().collect()
    }

    /// Makes car `id` (its loaded mesh) drawable on the cards that show it.
    pub fn add_preview(&mut self, gpu: &Gpu, id: &str, source: &render::CarSource) -> Result<(), String> {
        let strip = self.previews.get_or_insert_with(|| {
            let strip = render::CarPreview::new(&gpu.device, ui::PREVIEW_CELLS as u32, ui::PREVIEW_PX as u32);
            self.pass.set_preview(&gpu.device, strip.view());
            strip
        });
        strip.add(&gpu.device, &gpu.queue, id, source)
    }

    /// Draws this frame's car cards into the strip: one pass, only while a page asks for a car.
    fn render_previews(&mut self, gpu: &Gpu, seconds: f32) {
        let Some(strip) = self.previews.as_mut().filter(|_| !self.list.preview_cells.is_empty()) else { return };
        let c = config::Config::defaults();
        let yaw = (c.f64("card_carousel_car_spin_deg_per_s") as f32 * seconds).to_radians();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        strip.render(&gpu.queue, &mut enc, &self.list.preview_cells, yaw, c.f64("card_carousel_car_preview_fov_deg") as f32, c.f64("card_carousel_car_preview_frame_margin") as f32);
        gpu.queue.submit([enc.finish()]);
    }

    /// Draws the UI straight onto a window surface of `format` at an integer scale of the window's own pixels, rather than inside the (stretched) scene frame.
    pub fn attach_surface(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) {
        let a = &self.font.atlas;
        self.pass = UiPass::new(&gpu.device, &gpu.queue, format, a.width, a.height, &a.coverage);
        self.on_surface = true;
        self.portrait_up = None;
    }

    /// Whether the perf page is up, so the renderer should read back its draw counts.
    pub fn perf_wants_stats(&self) -> bool {
        self.perf.page == PerfPage::Stats
    }

    /// Hands the perf page its numbers; a `None` read-back keeps the last one.
    pub fn feed_perf(&mut self, gpu: Option<FrameStats>, building: Option<usize>, (trees_packed, cover_tiles): (usize, usize)) {
        let gpu = gpu.or(self.perf.feed.gpu.take());
        self.perf.feed = PerfFeed { gpu, building, trees_packed, cover_tiles, workers: self.perf.feed.workers };
    }

    /// Hands the histogram one frame's working time, not counting the wait for the screen.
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

    /// Instance rows for the 3D sat-nav arrow, seen from the game camera; `None` when there is none to show or the map is open.
    pub fn arrow_rows(&self, game: &Game) -> Option<[f32; 12]> {
        let live = self.live.as_ref().filter(|l| !l.page.open)?;
        let o = game.view()?.transform.origin;
        live.nav.arrow_rows([o.x, o.y, o.z])
    }

    /// Where the column of light over the sat nav's destination stands, if there is one.
    pub fn beam(&self) -> Option<[f32; 3]> {
        self.live.as_ref()?.nav.beam
    }

    /// The glowing outline of the crop plot picked in the farm view, as ground points (empty when none).
    pub fn highlight(&self) -> &[[f32; 3]] {
        &self.farm_outline
    }

    fn refresh_outline(&mut self, game: &Game) {
        self.farm_outline = self.farm_plots.outline(&|x, z| game.ground_height(x, z), 2.0, 0.3);
    }

    /// The farm view's controls: the mouse or arrows / d-pad / stick pick a plot, Esc, Backspace or B leave, and a click or tap away from every plot leaves.
    fn farm_input(&mut self, ev: &DeviceEvent, game: &mut Game) {
        let now = platform::now_ms() / 1000.0;
        let Some(v) = game.view() else { return };
        let live = (v.transform, v.fov as f32);
        let leave = matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape" || code == "Backspace")
            || matches!(ev, DeviceEvent::PadButton { button: PadButton::East, pressed: true, .. });
        if matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "KeyF") && dev_mode(game) {
            game.skip_growth(SKIP_GROWTH_S);
        }
        let (pointer, click) = match ev {
            DeviceEvent::MouseMove { x, y } => {
                self.mouse = [*x, *y];
                (Some(self.mouse), false)
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } => (Some(self.mouse), true),
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => (Some([*x, *y]), true),
            _ => (None, false),
        };
        let mut done = leave;
        let mut picked = None;
        if let (Some(p), Some(f)) = (pointer, &self.farm_flight) {
            let l = self.logical(p);
            let ndc = (l[0] / self.screen[0] * 2.0 - 1.0, 1.0 - l[1] / self.screen[1] * 2.0);
            let (eye, _) = f.eye(&live, now);
            let hit = ground_hit(&eye, ndc, self.screen[0] / self.screen[1], &|x, z| game.ground_height(x, z)).and_then(|(x, z)| self.farm_plots.at(x, z));
            match hit {
                Some(i) => {
                    self.farm_plots.sel = Some(i);
                    picked = click.then_some(i);
                }
                None => done |= click,
            }
        }
        let (up, right) = match &self.farm_flight {
            Some(f) => {
                let t = f.eye(&live, now).0 .0;
                let flat = |c: Vec3| (c.x as f64, c.z as f64);
                (flat(t.basis.column(1)), flat(t.basis.column(0)))
            }
            None => return,
        };
        let stick = self.stick_action(ev);
        let step = match stick.or_else(|| action(ev)) {
            Some(Action::Up) => Some((up.0, up.1)),
            Some(Action::Down) => Some((-up.0, -up.1)),
            Some(Action::Left) => Some((-right.0, -right.1)),
            Some(Action::Right) => Some(right),
            _ => None,
        };
        if stick.or_else(|| action(ev)) == Some(Action::Accept) {
            picked = self.farm_plots.sel;
        }
        if let Some(i) = picked {
            self.open_plot_map(self.farm_plots.ids[i], game);
        }
        if let Some((dx, dz)) = step {
            self.farm_plots.step(dx, dz);
        }
        self.refresh_outline(game);
        if done {
            if let Some(f) = &mut self.farm_flight {
                f.leave(&live, now);
            }
            self.farm_plots = Plots::default();
            self.farm_outline.clear();
        }
    }

    /// Each plot's crop, drawn flat over where the plot shows in the farm view.
    fn paint_plot_labels(&mut self, game: &Game) {
        let (Some(f), Some(v)) = (&self.farm_flight, game.view()) else { return };
        let (eye, _) = f.eye(&(v.transform, v.fov as f32), platform::now_ms() / 1000.0);
        let (w, h) = (self.screen[0], self.screen[1]);
        for (i, &plot) in self.farm_plots.ids.iter().enumerate() {
            let (x, z) = self.farm_plots.centre(i);
            let at = Vec3::new(x as f32, game.ground_height(x, z) as f32, z as f32);
            let Some((u, v)) = project(&eye, at, w / h) else { continue };
            let text = game.plot_label(plot);
            let (tw, th) = (self.font.width(&text, 1), self.font.height(1));
            let (left, top) = (((u + 1.0) / 2.0 * w - tw / 2.0).round(), ((1.0 - v) / 2.0 * h - th / 2.0).round());
            self.list.solid(Rect::new(left - 6.0, top - 3.0, tw + 12.0, th + 6.0), ui::theme::BLACK);
            self.list.shadowed_text(&self.font, &text, left, top, 1, ui::theme::INK);
        }
    }

    /// Flies up to farm site `i`'s top-down view.
    fn open_farm(&mut self, i: usize, game: &Game) -> bool {
        let (Some(to), Some(v)) = (game.farm_camera(i), game.view()) else { return false };
        self.farm_plots = game.farm_plots(i);
        self.farm_site = i;
        self.refresh_outline(game);
        self.farm_flight = Some(Flight::start((v.transform, v.fov as f32), to, platform::now_ms() / 1000.0));
        true
    }

    /// Puts up the trading map for level plot `plot`: seed sellers if it is empty, buyers if its crop is grown.
    fn open_plot_map(&mut self, plot: usize, game: &mut Game) {
        let grown = game.sown(plot).filter(|s| s.left_s == 0.0).map(|s| s.crop.to_string());
        let offers = match &grown {
            Some(crop) => game.buyers(self.farm_site, crop),
            None if game.plot_is_empty(plot) => game.seed_offers(self.farm_site),
            None => return,
        };
        let Some(farm) = game.level.as_ref().map(|l| l.json["farmSites"][self.farm_site].clone()) else { return };
        let at = [farm["x"].as_f64().unwrap_or(0.0) as f32, farm["z"].as_f64().unwrap_or(0.0) as f32];
        if let Some(live) = &mut self.live {
            let mut map = SeedMap::new(self.farm_site, plot, farm["name"].as_str().unwrap_or("").to_string(), at, offers);
            map.selling = grown.is_some();
            live.open_seeds(map);
        }
    }

    /// The seed map's controls: arrows / d-pad / stick or the pointer choose a seller, Accept or a click buys, Back returns to the farm view.
    fn seed_input(&mut self, ev: &DeviceEvent, finger: Option<MapInput>, game: &mut Game) {
        if let DeviceEvent::MouseMove { x, y } = ev {
            self.mouse = [*x, *y];
        }
        let step = match self.stick_action(ev).or_else(|| action(ev)) {
            Some(Action::Up | Action::Left) => -1,
            Some(Action::Down | Action::Right) => 1,
            _ => 0,
        };
        let screen = self.safe_size();
        let input = finger.or_else(|| crate::map_input::map_input(ev, self.hud_logical(self.mouse)));
        let input = if action(ev) == Some(Action::Back) { Some(MapInput::Cancel) } else { input };
        let Some(live) = &mut self.live else { return };
        if step != 0 {
            if let Some(s) = &mut live.seed {
                s.step(step);
            }
            return;
        }
        let Some(seeds) = input.and_then(|m| live.seed_input(m, screen)) else { return };
        let offer = &seeds.offers[seeds.sel];
        if seeds.selling {
            game.sell_crop(seeds.farm, seeds.plot, offer);
        } else {
            game.buy_seed(seeds.farm, seeds.plot, offer);
        }
        self.farm_flight = None;
        self.farm_plots = Plots::default();
        self.farm_outline.clear();
        game.paused = self.holds_pause();
    }

    /// Hands the menus the car being driven and the parts bought for it, for the Parts page.
    fn sync_parts(&mut self, game: &Game) {
        self.menus.set_parts(game::fitting::garage(game));
        self.menus.set_cars(game::fitting::garage_cars(game));
        let t = &game.profile.owned["tuning"];
        self.menus.set_tune(["grip_balance", "brake_bias", "aero_balance"].map(|k| t[k].as_f64().unwrap_or(0.0) as f32));
    }

    /// Hands the menus the jobs for the Deliveries page.
    fn sync_deliveries(&mut self, game: &mut Game) {
        if let Some(l) = &self.live {
            let rows = deliveries::rows(game, &l.disc);
            self.menus.set_deliveries(rows);
        }
    }

    pub fn open_pause(&mut self, game: &mut Game) {
        if game.systems.wrecked {
            return;
        }
        self.sync_parts(game);
        let names = game.level.as_ref().map(|l| game::world::rally_names(&l.json)).unwrap_or_default();
        self.menus.set_rallies(names, &game.trace_state.rally);
        self.menus.set_weathers(game.dev_weather_ids(), &game.systems.forced_weather);
        self.menus.model.dev = true;
        self.menus.model.dev_mode = dev_mode(game);
        self.menus.model.scheme = game::touch::scheme_from_setting(game.profile.get_setting(game::touch::SETTING_KEY));
        self.menus.model.touch = self.touch.active;
        self.sync_deliveries(game);
        if let Some(v) = game.profile.get_setting(BINDINGS_KEY) {
            self.menus.set_bindings(v);
        }
        self.menus.open();
        game.paused = self.holds_pause();
    }

    /// Back to the loading page with the menus shut, as a fresh launch starts.
    pub fn reboot(&mut self) {
        self.menus.close();
        self.live = None;
        self.seen = None;
        self.talk = None;
        self.begin_loading();
    }

    pub fn begin_loading(&mut self) {
        let l = Loading::new(&mut pick);
        self.tree = Tree::new();
        let p = loading::build(&mut self.tree, &l);
        self.loading = Some((l, p));
    }

    pub fn end_loading(&mut self) {
        self.loading = None;
        self.tree = Tree::new();
    }

    /// Esc, Start and Backspace/East go back or open the menu; arrows, WASD, D-pad, stick, Enter, Space and A move and press; the mouse and touch click, drag and tap.
    pub fn input(&mut self, ev: &DeviceEvent, game: &mut Game) {
        // Fingers are followed even while the map can't use them, or a lift it misses leaves one stuck down.
        self.map_touch.track(ev);
        let k = [self.screen[0] / self.window.0.max(1) as f32, self.screen[1] / self.window.1.max(1) as f32];
        let finger = self.map_touch.feed(ev, k, self.inset[0]);
        if is_press(ev) {
            self.idle.reset();
        }
        if self.loading.is_some() {
            return;
        }
        if self.menus.busy_visible() {
            return;
        }
        if self.farm_flight.is_some() {
            if self.live.as_ref().is_some_and(|l| l.seed.is_some()) {
                self.seed_input(ev, finger, game);
                return;
            }
            self.farm_input(ev, game);
            return;
        }
        if let Some(t) = &mut self.talk {
            if dialogue_go(ev) && t.d.advance() {
                self.end_talk(game);
            }
            return;
        }
        if self.photo.is_some() {
            if self.photo_input(ev) {
                self.photo = None;
                self.sync_parts(game);
                self.menus.open_at("Photo Mode");
                game.paused = true;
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
                live.page.anywhere = dev_mode(game);
                if live.page.anywhere && game.profile.doc.get("used_teleport_anywhere") != Some(&serde_json::json!(true)) {
                    game.profile.doc.insert("used_teleport_anywhere".into(), serde_json::json!(true));
                    game.profile.save(true, platform::now_ms() / 1000.0);
                }
                match live.input(m, game, screen) {
                    Some(MapOut::Teleport(p)) => {
                        // The dev teleport carries the cargo along; a normal one drops it.
                        if !dev_mode(game) {
                            game.trace_state.delivery = serde_json::json!({});
                        }
                        game.place_car_on([p[0] as f64, p[1] as f64]);
                    }
                    Some(MapOut::Shop(i)) => {
                        self.open_shop(game, i, true);
                    }
                    None => {}
                }
                game.paused = self.menus.is_open() || self.live.as_ref().is_some_and(|l| l.page.open);
                if was_open || self.live.as_ref().is_some_and(|l| l.page.open) {
                    return;
                }
            }
        }
        if !self.menus.is_open() && self.live.as_ref().is_some_and(|l| !l.page.open) && (opens_service(ev) || self.prompt_tapped(ev, game)) {
            if let Some(i) = game.service_at() {
                self.sync_parts(game);
                self.menus.open_service(game.offered_rows(i));
                self.service = Some(i);
                game.paused = true;
                return;
            }
            if let Some(i) = game.shop_at() {
                self.open_shop(game, i, false);
                return;
            }
            if let Some(i) = game.farm_at() {
                if self.open_farm(i, game) {
                    game.paused = true;
                }
                return;
            }
        }
        let fx = match ev {
            DeviceEvent::Key { code, pressed: true } if code == "KeyH" => {
                game.debug_overlay = !game.debug_overlay;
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
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => {
                let p = self.logical([*x, *y]);
                self.menus.pointer_down(p)
            }
            DeviceEvent::PadAxis { axis: PadAxis::LeftX | PadAxis::LeftY, .. } => match self.stick_action(ev) {
                Some(a) => self.menus.press(a),
                None => vec![],
            },
            _ if is_toggle(ev) && self.menus.store_up() && self.shop.is_some() => {
                self.menus.close();
                if let Some(s) = self.shop.as_mut().filter(|s| !s.remote) {
                    s.paused = true;
                    self.open_pause(game);
                }
                return;
            }
            _ if is_toggle(ev) && self.menus.service_up() => {
                self.menus.close();
                self.service_step(game);
                self.open_pause(game);
                return;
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

    /// Feeds keys to the text field being edited; Enter and Esc fall through so they end the edit.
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

    /// Runs the account page's cloud requests; call once a frame with the game's save and cloud.
    pub fn drive_cloud(&mut self, game: &mut Game, persist: &mut game::persist::Persist) {
        game::pages::account::drive(&mut self.menus, game, persist);
        if std::mem::take(&mut persist.wiped) {
            self.live = None;
            self.seen = None;
            self.talk = None;
            game.paused = false;
            self.sync_parts(game);
        }
        if let Some(v) = self.seen.take() {
            game.profile.set_setting(SEEN_KEY, v, platform::now_ms() / 1000.0);
        }
        game.paused |= self.live.as_ref().is_some_and(|l| l.page.open);
        self.drive_tutorial(game);
        self.wreck_step(game);
    }

    /// Puts the Wrecked page up once the wreck has had its moment, and away if the wreck rolls onto a point that mends it.
    fn wreck_step(&mut self, game: &Game) {
        if self.menus.wreck_up() {
            if !game.systems.wrecked {
                self.menus.close();
            }
        } else if game.driverless() && !self.menus.is_open() && !self.holds_pause() && self.loading.is_none() {
            self.menus.open_wreck(game.respawn_name());
        }
    }

    /// Starts the next queued conversation  once nothing else is up, and keeps the game paused while one is.
    fn drive_tutorial(&mut self, game: &mut Game) {
        if self.loading.is_some() || self.photo.is_some() {
            return;
        }
        if self.talk.is_none() {
            self.shop_step(game);
            self.service_step(game);
        }
        if self.talk.is_none() && !self.menus.is_open() {
            if let Some(t) = game.next_talk() {
                let mut tree = Tree::new();
                let p = npc_dialogue::build(&mut tree);
                let d = Dialogue::new(t.pages, game.config.f64("npc_text_chars_per_s") as f32);
                self.talk = Some(Talking { d, p, tree, who: t.who });
            }
        }
        if self.talk.is_none() && !self.menus.is_open() && self.shop.is_none() {
            self.intro_cam = None;
        }
        // A planted seed shows itself: the game keeps running so the car can stop on its handbrake under the view.
        if let Some(i) = game.systems.planted_at.take() {
            if self.open_farm(i, game) {
                game.car.controls_locked = true;
                self.banner.show("Seed planted", "Your plot is sown");
            }
        }
        if self.farm_flight.is_none() {
            game.car.controls_locked = false;
        }
        if self.farm_flight.as_ref().is_some_and(|f| f.landed(platform::now_ms() / 1000.0)) {
            self.farm_flight = None;
            self.farm_plots = Plots::default();
            self.farm_outline.clear();
            game.paused = self.holds_pause();
        }
        game.paused |= self.talk.is_some();
    }

    /// Whether anything on screen should keep the game paused: a menu, photo mode, the map or a conversation.
    fn holds_pause(&self) -> bool {
        self.menus.pauses() || self.photo.is_some() || self.talk.is_some() || self.farm_flight.is_some() || self.live.as_ref().is_some_and(|l| l.page.open)
    }

    /// The last page was dismissed: the game runs on.
    fn end_talk(&mut self, game: &mut Game) {
        self.talk = None;
        game.paused = self.holds_pause();
    }

    /// The camera circles shop `i` while its stock is up; the HUD is hidden too while the player has no car.
    fn start_orbit(&mut self, game: &Game, i: usize) {
        if self.intro_cam.is_some() {
            return;
        }
        if let (Some(centre), Some(v)) = (game.shop_centre(i), game.view()) {
            let orbit = Orbit::start(&game.config, centre, v.transform.origin, platform::now_ms() / 1000.0);
            self.intro_cam = Some(IntroCam { orbit, fov: v.fov as f32 });
        }
    }

    /// `LevelView.open_store`: opens shop `i`'s stock. One pulled up at (not `remote`, from the map) circles the camera.
    fn open_shop(&mut self, game: &mut Game, i: usize, remote: bool) {
        if !remote {
            self.start_orbit(game, i);
        }
        self.sync_parts(game);
        if let Some(m) = store::model_for(game, i, remote) {
            self.menus.open_store(m);
        }
        self.shop = Some(OpenShop { i, remote, paused: false, swap: self.shop.take().and_then(|s| s.swap) });
        game.paused = self.menus.is_open();
    }

    /// Once the stock page is gone: with no car (or Esc during the first drive's shopping) it comes back, as in Godot; otherwise the shop is done: one picked on the map leaves the map showing (driving any car just bought), else the car is put back at the shop.
    fn shop_step(&mut self, game: &mut Game) {
        let Some(s) = &mut self.shop else { return };
        if self.menus.is_open() {
            return;
        }
        let (i, remote) = (s.i, s.remote);
        let swap = s.swap.take();
        self.shop = None;
        if remote {
            if let Some(id) = swap {
                game::fitting::drive(game, &id);
                self.sync_parts(game);
            }
        } else {
            game.park_at_shop(i);
        }
        game.paused = self.holds_pause();
    }

    /// Once the delivery point's menu is gone the car stands on the point (`close_service_state`).
    fn service_step(&mut self, game: &mut Game) {
        if self.service.is_none() || self.menus.is_open() {
            return;
        }
        if let Some(p) = self.service.take().and_then(|i| game.systems.points.get(i).copied()) {
            game.place_car_on(p);
        }
    }

    /// The left stick as a direction press when it crosses the half-way mark (once per push).
    fn stick_action(&mut self, ev: &DeviceEvent) -> Option<Action> {
        let DeviceEvent::PadAxis { axis, value, .. } = ev else { return None };
        let (i, neg, pos) = match axis {
            PadAxis::LeftX => (0, Action::Left, Action::Right),
            _ => (1, Action::Up, Action::Down),
        };
        let now = if *value > 0.5 { 1 } else if *value < -0.5 { -1 } else { 0 };
        let was = std::mem::replace(&mut self.stick[i], now);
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
                Effect::Rally(name) => game.set_rally(&name),
                Effect::DevMode(on) => {
                    game.profile.set_setting(DEV_MODE_KEY, on.into(), platform::now_ms() / 1000.0);
                    if on {
                        game.dev_own_all_cars();
                        self.sync_parts(game);
                    }
                }
                Effect::DevMoney => game.dev_add_money(game::pages::settings::DEV_MONEY_GRANT),
                Effect::DevUnlock => {
                    if let Some(l) = &mut self.live {
                        l.reveal_all();
                    }
                }
                Effect::DevWeather(id) => game.dev_force_weather(&id),
                Effect::OpenMap => {
                    let screen = self.safe_size();
                    if let Some(l) = &mut self.live {
                        l.open(game, screen);
                    }
                }
                Effect::Master(v) => {
                    game.audio.set_master_volume(v as f64);
                }
                Effect::Music(v) => {
                    game.audio.set_music_volume(v as f64);
                }
                Effect::Camera(m) => {
                    if let Some(c) = game.cameras.as_mut() {
                        c.set_mode(m);
                    }
                }
                Effect::Buy(row) => {
                    let first = game.profile.cars.is_empty();
                    let mut bought_locked = false;
                    if store::buy_in_game(game, &row) && row.item == store::Item::Car && !first {
                        match &mut self.shop {
                            Some(s) if s.remote => s.swap = Some(row.id.clone()),
                            _ if game.cargo_aboard() => bought_locked = true,
                            Some(_) => {
                                game::fitting::drive(game, &row.id);
                                self.sync_parts(game);
                                self.menus.close();
                                continue;
                            }
                            None => {}
                        }
                    }
                    if let Some(m) = self.menus.store.as_ref().and_then(|m| store::model_for(game, m.shop, self.shop.as_ref().is_some_and(|s| s.remote))) {
                        self.sync_parts(game);
                        self.menus.open_store(m);
                    }
                    if bought_locked {
                        self.menus.show_cant_change_cars("Your new car is in the garage. You can drive it once the delivery is finished.");
                    }
                }
                Effect::Bindings(v) => game.profile.set_setting(BINDINGS_KEY, v, platform::now_ms() / 1000.0),
                Effect::StartDeliveryHere { teleport, delivery } => {
                    game.start_delivery_at(teleport, delivery);
                }
                Effect::StartDelivery { teleport, delivery } => {
                    let at = game.level.as_ref().map(|l| &l.json["teleports"][teleport]).map(|t| [t["x"].as_f64().unwrap_or(0.0), t["z"].as_f64().unwrap_or(0.0)]);
                    if let Some(p) = at {
                        game.trace_state.delivery = serde_json::json!({});
                        game.place_car_on(p);
                        game.start_delivery_at(teleport, delivery);
                    }
                }
                Effect::PhotoMode => {
                    if let Some(v) = game.view() {
                        let cam = PhotoCamera::enter(PhotoParams::from_config(&game.config), &v.transform, v.fov as f64);
                        self.photo = Some(Photo { cam, held: Default::default(), pad: [0.0; 6], drag: None, look: [game.config.f64("photo_look_sensitivity"), game.config.f64("photo_touch_look_sensitivity")], legend: true, shot: Shot::Idle });
                    }
                }
                Effect::TogglePart(i) => {
                    game::fitting::toggle(game, i);
                    self.sync_parts(game);
                }
                Effect::StockTires => {
                    game::fitting::stock_tires(game);
                    self.sync_parts(game);
                }
                Effect::Drive(id) => {
                    game::fitting::drive(game, &id);
                    self.sync_parts(game);
                }
                Effect::FitEngine(id) => {
                    game::fitting::fit_engine(game, &id);
                    self.sync_parts(game);
                }
                Effect::Tune(t) => {
                    game::fitting::tune(game, t);
                    self.sync_parts(game);
                }
                Effect::Scheme(v) => game.profile.set_setting(game::touch::SETTING_KEY, v.into(), platform::now_ms() / 1000.0),
                Effect::Fullscreen(on) => self.fullscreen_request = Some(on),
                Effect::Fps(_) | Effect::WipeProgress => {}
            }
        }
        game.paused = self.holds_pause();
    }

    /// One photo-mode event; true when the player left photo mode.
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
    }

    /// The renderer's eye while photo mode is up (`Some(Some)`), or an orbit is running, and one `Some(None)` when it ends so the game camera returns.
    pub fn photo_eye(&mut self, game: &Game, clip: [f32; 2]) -> Option<Option<[f32; 15]>> {
        let Some(p) = &self.photo else {
            let now = platform::now_ms() / 1000.0;
            if let (Some(f), Some(v)) = (&self.farm_flight, game.view()) {
                self.eye_set = true;
                let ((t, fov), _) = f.eye(&(v.transform, v.fov as f32), now);
                let (b, o) = (|i| t.basis.column(i), t.origin);
                return Some(Some([b(0).x, b(0).y, b(0).z, b(1).x, b(1).y, b(1).z, b(2).x, b(2).y, b(2).z, o.x, o.y, o.z, fov, clip[0], clip[1]]));
            }
            let car = &game.car.vehicle;
            let parked = self.loading.is_none() && !game.paused && self.intro_cam.is_none() && car.linear_velocity.length() < IDLE_SPEED_MPS;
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

    /// True once after a photo was asked for and a legend-free frame was drawn; the app then saves the picture.
    pub fn take_photo_shot(&mut self) -> bool {
        match &mut self.photo {
            Some(p) if p.shot == Shot::Ready => {
                p.shot = Shot::Idle;
                true
            }
            _ => false,
        }
    }

    /// A window-pixel point in the UI's logical space, scaling each axis by its own ratio.
    pub fn logical(&self, p: [f32; 2]) -> [f32; 2] {
        window_to_logical(p, self.window, self.screen)
    }

    /// Like `logical`, but measured from the safe area's corner, the space the HUD and touch controls are laid out in.
    pub fn hud_logical(&self, p: [f32; 2]) -> [f32; 2] {
        let l = self.logical(p);
        [l[0] - self.inset[0][0], l[1] - self.inset[0][1]]
    }

    /// The logical size left once the safe-area gaps are cut off.
    fn safe_size(&self) -> [f32; 2] {
        [(self.screen[0] - self.inset[0][0] - self.inset[1][0]).max(1.0), (self.screen[1] - self.inset[0][1] - self.inset[1][1]).max(1.0)]
    }

    /// Sets the OS safe area in window pixels (x, y, w, h); menus and the HUD keep inside it while the 3D picture stays edge to edge.
    pub fn set_safe_area(&mut self, safe: [i32; 4]) {
        self.safe_px = safe;
    }

    /// Whether window-pixel point `p` is on the drive screen's pause button (the menu being closed).
    /// The card shown at a delivery point or shop the car has stopped at; a tap on it opens that point.
    fn service_prompt(&self, game: &Game) -> Option<[String; 3]> {
        let json = game.level.as_ref().map(|l| &l.json)?;
        let at = |kind: &str, i: Option<usize>| Some(json[kind][i?]["name"].as_str()?.to_uppercase());
        let hint = if self.touch.active { "Tap here" } else { "Press Enter or A" }.to_string();
        if let Some(name) = at("teleports", game.service_at()) {
            Some(["DELIVERY POINT".into(), name, hint])
            } else if let Some(name) = at("shops", game.shop_at()) {
            Some(["SHOP".into(), name, hint])
        } else {
            Some(["FARM".into(), at("farmSites", game.farm_at())?, hint])
        }
    }

    fn service_prompt_hit(&self, game: &Game, p: [f32; 2]) -> bool {
        self.service_prompt(game).is_some() && self.prompt.rect(self.safe_size(), &self.font).is_some_and(|r| r.contains(self.hud_logical(p)))
    }

    fn prompt_tapped(&self, ev: &DeviceEvent, game: &Game) -> bool {
        match ev {
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => self.service_prompt_hit(game, [*x, *y]),
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } => self.service_prompt_hit(game, self.mouse),
            _ => false,
        }
    }

    pub fn pause_button_hit(&self, p: [f32; 2]) -> bool {
        !self.menus.is_open() && self.photo.is_none() && self.loading.is_none() && !self.live.as_ref().is_some_and(|l| l.page.open) && chrome::pause_button(self.safe_size()).contains(self.hud_logical(p))
    }

    /// The fullscreen state the settings button asked for since the last call.
    pub fn take_fullscreen_request(&mut self) -> Option<bool> {
        self.fullscreen_request.take()
    }

    /// Whether a text field has focus, so the phone's on-screen keyboard should be up.
    pub fn wants_keyboard(&self) -> bool {
        self.menus.is_typing()
    }

    /// Types in text the browser's async clipboard read delivered since the last call.
    pub fn poll_paste(&mut self) {
        if let Some(t) = platform::clipboard::take_pasted() {
            if self.menus.is_typing() {
                self.menus.type_text(t.trim());
            }
        }
    }

    /// Tells the Display page whether the window is fullscreen right now (F11 and Esc change it behind the menu's back).
    pub fn sync_fullscreen(&mut self, on: bool) {
        self.menus.model.fullscreen = on;
        self.menus.model.can_fullscreen = !cfg!(any(target_os = "ios", target_os = "android"));
    }

    /// The real window's pixel size, which pointer positions are in.
    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    /// Lays out and paints this frame's UI and uploads it; `ui_draw` then draws it inside `Renderer::draw_over`.
    pub fn prepare(&mut self, gpu: &Gpu, game: Option<&Game>, size: (u32, u32), dt: f32, seconds: f32) {
        let (screen, uniform) = if self.on_surface {
            let (screen, uniform, _) = ui::stretch::pixel_frame([self.window.0, self.window.1], RENDER_HEIGHT);
            (screen, uniform)
        } else {
            let logical = ui::stretch::logical_size([size.0 as i32, size.1 as i32], 1.0, RENDER_HEIGHT);
            let screen = [logical[0] as f32, logical[1] as f32];
            (screen, screen)
        };
        self.screen = screen;
        self.inset = ui::stretch::safe_insets([self.window.0 as i32, self.window.1 as i32], self.safe_px, [screen[0] as i32, screen[1] as i32]);
        let (start, safe) = (self.inset[0], self.safe_size());
        let area = Rect::new(start[0], start[1], safe[0], safe[1]);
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
            self.paint_tree(root, area);
        } else {
            self.menus.glide_tick(dt);
            if let (Some(g), None, None) = (game, &self.photo, &self.farm_flight) {
                let from = self.list.quads.len();
                self.paint_hud(g, safe, dt, seconds);
                for q in &mut self.list.quads[from..] {
                    q.rect[0] += start[0];
                    q.rect[1] += start[1];
                }
            }
            // The rest of the HUD is hidden in the farm view, but the seed map opens over it.
            if let (Some(g), Some(_), Some(live)) = (game, &self.farm_flight, self.live.as_mut().filter(|l| l.seed.is_some())) {
                let from = self.list.quads.len();
                live.paint(g, safe, &self.font, &mut self.list);
                for q in &mut self.list.quads[from..] {
                    q.rect[0] += start[0];
                    q.rect[1] += start[1];
                }
            }
            if let (Some(g), Some(_)) = (game, &self.farm_flight) {
                self.banner.tick(dt);
                self.banner.paint(self.screen, &self.font, &mut self.list);
                if self.live.as_ref().map_or(true, |l| l.seed.is_none()) {
                    self.paint_plot_labels(g);
                }
            }
            self.menus.update();
            for root in self.menus.roots() {
                self.menus.tree.layout(root, area, &self.font);
                paint(&self.menus.tree, root, &self.font, &mut self.list);
            }
            if let Some(t) = &mut self.talk {
                if let Some((_, px)) = self.portraits.iter().find(|(n, _)| *n == t.who.portrait()).filter(|_| self.portrait_up != Some(t.who.portrait())) {
                    let side = npc_dialogue::PORTRAIT_PX;
                    self.pass.set_portrait(&gpu.device, &gpu.queue, side, side, px);
                    self.portrait_up = Some(t.who.portrait());
                }
                if self.portrait_up == Some(t.who.portrait()) {
                    let mut r = npc_dialogue::portrait_rect(safe);
                    r.x += start[0];
                    r.y += start[1];
                    self.list.portrait(r);
                }
                t.d.tick(dt);
                npc_dialogue::sync(&mut t.tree, &t.p, &t.d);
                t.tree.layout(t.p.page.root, area, &self.font);
                paint(&t.tree, t.p.page.root, &self.font, &mut self.list);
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
            for q in &mut self.list.quads[from..] {
                q.rect[0] += start[0];
                q.rect[1] += start[1];
            }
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
                // The interface is one draw of two triangles a quad, counted before this list adds its own.
                let quads = self.list.quads.len() as u64;
                let hud = Row { name: "HUD + menus", count: quads, lods: Vec::new(), tris: quads * 2, draws: 1 };
                let step = self.font.height(1);
                let lods = g.rows.iter().map(|r| r.lods.len()).max().unwrap_or(0);
                let name_px = g.rows.iter().chain([&hud]).map(|r| self.font.width(r.name, 1)).fold(0.0, f32::max) + 8.0;
                let left = (screen[0] - 4.0 - name_px - CELL_PX * (lods + 3) as f32).round();
                for (i, cells) in std::iter::once(table_head(lods)).chain(g.rows.iter().chain([&hud]).map(|r| table_row(r, lods))).enumerate() {
                    // Starts under the frame text, which can reach this far across a narrow window.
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
            for (history, scale, label) in [(&self.perf.busy, Perf::PX_PER_MS, None), (&self.perf.memory, self.perf.memory_scale(), label)] {
                self.list.solid(Rect::new(4.0, top, Perf::BARS as f32, Perf::BAR_MAX_PX), [0.0, 0.0, 0.0, 0.6]);
                for bar in Perf::bars(history, scale, 4.0, top, Perf::BAR_MAX_PX) {
                    self.list.solid(bar, ui::theme::GREEN);
                }
                top += Perf::BAR_MAX_PX + 4.0;
                if let Some(label) = label {
                    self.list.shadowed_text(&self.font, &label, 4.0, top, 1, ui::theme::GREEN);
                }
            }
            // Under the memory graph and its label, clear of the right-hand list.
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

    /// A blinking caret at the end of the text field being edited.
    fn paint_caret(&mut self, seconds: f32) {
        let Some(f) = self.menus.tree.focus.filter(|_| self.menus.is_typing() && caret_visible(seconds as f64)) else { return };
        let n = self.menus.tree.n(f);
        let ui::Kind::TextField { text } = &n.kind else { return };
        let x = n.rect.x + ui::theme::btn_box(ui::theme::BLACK, false).margin[0] + self.font.width(text, 1);
        let y = n.rect.y + ((n.rect.h - self.font.height(1)) / 2.0).floor();
        self.list.solid(Rect::new(x.round(), y, 2.0, self.font.height(1)), n.color);
    }

    fn paint_tree(&mut self, root: ui::NodeId, area: Rect) {
        self.tree.layout(root, area, &self.font);
        paint(&self.tree, root, &self.font, &mut self.list);
    }

    /// Hands the renderer the sign text of every shop and of the shown rally's start lines as real text on the signs, whenever that set changes.
    pub fn sync_signs(&mut self, game: &Game, world: &mut crate::viewer::World) {
        let Some(level) = &game.level else { return };
        let key = (level.shop_labels.len(), level.active.clone());
        if self.signs_key.as_ref() == Some(&key) {
            return;
        }
        let mut labels = Vec::new();
        for pose in &level.active {
            let Some((_, texts)) = level.line_texts.iter().find(|t| t.0 == pose.seed) else { continue };
            labels.extend(rallies::line_labels(texts, pose.x, pose.y, pose.z, pose.yaw));
        }
        let signs: Vec<render::Sign> = labels.iter().chain(&level.shop_labels).map(|l| render::Sign { text: l.text.clone(), color: l.color, pos: l.pos, normal: l.normal, w: l.w, h: l.h }).collect();
        world.set_signs(&self.font, &signs);
        self.signs_key = Some(key);
    }

    /// The debug view's numbers, top left: car readouts, then each tyre's share of its grip in the car's plan view.
    fn paint_debug(&mut self, game: &Game) {
        let (d, e) = (&game.car.drivetrain, &game.car.drivetrain.engine);
        let step = self.font.height(1) + ui::theme::LINE_SPACING;
        let lines = [
            format!("{} km/h", (game.car.vehicle.linear_velocity.length() * 3.6).round()),
            gear_text(e.gear),
            format!("{} rpm", e.rpm().round()),
            boost_text(e.config.has_forced_induction(), e.boost_reading() as f32),
            seed_text(game.config.f64("track_seed") as i64),
        ];
        let mut y = 8.0;
        for line in &lines {
            self.list.shadowed_text(&self.font, line, 8.0, y, 1, ui::theme::INK);
            y += step;
        }
        let mut grip = [-1.0f32; 4];
        let t = &game.car.vehicle.transform;
        for &i in d.live_contacts() {
            let local_x = (d.contacts[i].cp - t.origin).dot(t.basis.column(0));
            grip[corner_index(d.specs[i].use_as_traction, local_x)] = d.wheel_grip_usage(i) as f32;
        }
        for (i, &fraction) in grip.iter().enumerate() {
            let at = [8.0 + (i % 2) as f32 * 100.0, y + (i / 2) as f32 * step];
            self.list.shadowed_text(&self.font, &grip_text(GRIP_CORNERS[i], fraction), at[0], at[1], 1, grip_color(fraction));
        }
        let dm = &game.car.damage;
        y += step * 2.0;
        for (i, corner) in ["FL", "FR", "RL", "RR"].iter().enumerate() {
            let line = format!("{corner} wheel {:+.1} deg, damper -{:.1}%", dm.wheel_toe[i].to_degrees(), dm.damper_wear[i] * 100.0);
            self.list.shadowed_text(&self.font, &line, 8.0, y, 1, ui::theme::INK);
            y += step;
        }
    }

    fn paint_hud(&mut self, game: &Game, screen: [f32; 2], dt: f32, seconds: f32) {
        let e = &game.car.drivetrain.engine;
        let redline = e.config.redline_rpm as f32;
        let (dm, dc) = (&game.car.damage, &game.car.dcfg);
        let dmg = HudDamage { hp: dm.hp as f32, max_hp: dm.max_hp as f32, thermal: dm.thermal, cooling_broken: dm.cooling_broken, temp_fraction: dm.temp_fraction(dc) as f32, overheating: dm.is_overheating(dc) };
        self.hud.update_damage(Some(dmg), game.config.bool("hud_hp_enabled"), game.config.f64("hud_low_hp_warn_frac") as f32, dt);
        let d = &mut self.hud.dial;
        d.rpm = e.rpm() as f32;
        d.scale_rpm = dial::scale_for(game.config.f64("redline_rpm") as f32);
        d.redline_rpm = redline;
        d.gear_text = gear_text(e.gear);
        d.speed_mph = game.car.vehicle.linear_velocity.length() * 2.236_936;
        d.boost = if e.config.has_forced_induction() { e.boost_reading().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous = if e.config.has_nitrous() { e.nitrous_fraction().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous_on = e.nitrous_delivering;
        let covered = self.menus.is_open() || self.photo.is_some() || self.talk.is_some() || self.live.as_ref().is_some_and(|l| l.page.open || l.seed.is_some());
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
        self.hud.dial.paint([r[0], r[1]], &self.font, seconds, &mut self.list);
        if game.debug_overlay {
            self.paint_debug(game);
        }
        if !self.hud.cooling_text.is_empty() {
            let w = self.font.width(&self.hud.cooling_text, 1);
            self.list.shadowed_text(&self.font, &self.hud.cooling_text, (r[0] + dial::SIZE - w).round(), r[1] - self.font.height(1), 1, [1.0, 0.35, 0.25, 1.0]);
        }
        self.banner.tick(dt);
        self.banner.paint(screen, &self.font, &mut self.list);
        if self.live.is_none() {
            self.live = LiveHud::new(game);
            if let Some(l) = &mut self.live {
                l.load_save(game.profile.get_setting(SEEN_KEY).unwrap_or(&serde_json::Value::Null), LEVEL);
            }
        }
        let prompt = self.service_prompt(game);
        let Some(live) = &mut self.live else { return };
        live.lift = lift;
        if let Some((t, s)) = live.update(game, dt) {
            self.banner.show(&t, &s);
        }
        if self.seen.is_none() {
            self.seen = live.take_save(LEVEL);
        }
        if !self.menus.is_open() {
            live.page.pan_held(self.map_touch.pan_dir(), dt);
        }
        if !live.page.open && live.seed.is_none() && !game.systems.wrecked {
            chrome::paint_pause_button(screen, &mut self.list);
        }
        let clear = self.talk.is_none() && self.farm_flight.is_none() && self.photo.is_none() && !self.menus.is_open() && !live.page.open && !self.banner.is_showing();
        self.prompt.tick(prompt.filter(|_| clear), dt);
        self.prompt.paint(screen, &self.font, &mut self.list);
        if !self.menus.is_open() || (self.shop.is_some() && live.page.open) {
            live.paint(game, screen, &self.font, &mut self.list);
        }
        if self.menus.is_open() {
            chrome::paint_money(screen, game.profile.money, &self.font, &mut self.list);
        }
        if !covered {
            self.touch.paint(&self.font, &mut self.list);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.pass.draw(pass);
    }

    /// For stills: prepares and draws the UI straight onto the renderer's last frame.
    pub fn overlay(&mut self, gpu: &Gpu, renderer: &Renderer, game: &Game, size: (u32, u32)) {
        self.prepare(gpu, Some(game), size, 0.0, 0.0);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw_over(&mut enc, &mut |p| self.draw(p));
        gpu.queue.submit([enc.finish()]);
    }
}

/// The binding a raw key, pad button or pushed stick or trigger stands for, in the saved Godot numbering.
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
            ("Comma", false) => ',',
            ("Minus", false) => '-',
            ("Minus", true) => '_',
            ("Equal", false) => '=',
            ("Equal", true) => '+',
            ("Slash", false) => '/',
            ("Space", _) => ' ',
            _ => return None,
        }
    };
    Some(c)
}

/// What turns a page of dialogue, as `npc_dialogue.gd`: Enter, Space, Esc, pad A or B, a click or a tap (not Backspace or Start).
fn dialogue_go(ev: &DeviceEvent) -> bool {
    matches!(ev, DeviceEvent::Key { code, pressed: true } if matches!(code.as_str(), "Enter" | "NumpadEnter" | "Space" | "Escape"))
        || matches!(ev, DeviceEvent::PadButton { button: PadButton::South | PadButton::East, pressed: true, .. })
        || matches!(ev, DeviceEvent::MouseButton { button: Button::Left, pressed: true } | DeviceEvent::Touch { kind: TouchKind::Down, .. })
}

fn is_toggle(ev: &DeviceEvent) -> bool {
    matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape") || matches!(ev, DeviceEvent::PadButton { button: PadButton::Start, pressed: true, .. })
}

/// Enter or the pad's A button: opens the jobs at the delivery point the car is stopped at.
fn opens_service(ev: &DeviceEvent) -> bool {
    matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Enter" || code == "NumpadEnter") || matches!(ev, DeviceEvent::PadButton { button: PadButton::South, pressed: true, .. })
}

fn action(ev: &DeviceEvent) -> Option<Action> {
    match ev {
        DeviceEvent::Key { code, pressed: true } => Some(match code.as_str() {
            "ArrowUp" | "KeyW" => Action::Up,
            "ArrowDown" | "KeyS" => Action::Down,
            "ArrowLeft" | "KeyA" => Action::Left,
            "ArrowRight" | "KeyD" => Action::Right,
            "Enter" | "NumpadEnter" | "Space" => Action::Accept,
            "Backspace" => Action::Back,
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

/// Scales a window-pixel point into the UI's logical space; each axis has its own ratio because the window need not match the logical aspect.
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

    #[test]
    fn dialogue_turns_on_accept_and_esc_but_not_start_or_backspace() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let pad = |b| DeviceEvent::PadButton { button: b, pressed: true, pad: 0 };
        for go in [key("Enter"), key("Space"), key("Escape"), pad(PadButton::South), pad(PadButton::East)] {
            assert!(dialogue_go(&go));
        }
        for stay in [key("Backspace"), key("KeyW"), pad(PadButton::Start)] {
            assert!(!dialogue_go(&stay));
        }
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
    fn escape_and_start_toggle_but_enter_does_not() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        assert!(is_toggle(&key("Escape")));
        assert!(is_toggle(&DeviceEvent::PadButton { pad: 0, button: PadButton::Start, pressed: true }));
        assert!(!is_toggle(&key("Enter")));
    }

    #[test]
    fn keys_and_pad_map_to_the_same_actions() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let pad = |b| DeviceEvent::PadButton { pad: 0, button: b, pressed: true };
        assert_eq!(action(&key("ArrowDown")), action(&pad(PadButton::DPadDown)));
        assert_eq!(action(&key("Enter")), action(&pad(PadButton::South)));
        assert_eq!(action(&key("KeyQ")), None);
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
    fn perf_page_shows_draws_threads_and_scenery_once_the_read_back_lands() {
        let mut f = PerfFeed { gpu: None, building: None, trees_packed: 40, cover_tiles: 6, workers: Default::default() };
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

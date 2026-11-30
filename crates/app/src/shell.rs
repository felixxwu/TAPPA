//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::dial;
use game::hud::live::{LiveHud, MapOut, SEEN_KEY};
use game::hud::hud::{gear_text, Damage as HudDamage, Hud};
use game::input::remap::SETTING_KEY as BINDINGS_KEY;
use game::pages::deliveries;
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::menus::{caret_visible, Effect, Menus};
use game::shell::photo::{pad_move, PhotoCamera, PhotoParams, STICK_DEADZONE};
use game::pages::store;
use game::Game;
use gdcompat::Vec3;
use platform::input::{Button, DeviceEvent, PadAxis, PadButton, TouchKind};
use render::{FrameStats, Gpu, Renderer, UiPass};
use ui::nav::Action;
use ui::{paint, DrawList, FontMetrics, Rect, Tree};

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

/// The `icons/cards/` names pages draw in their cards (`Entry::icon`).
const CARD_ICONS: [&str; 9] = ["generic", "resume_run", "map", "car", "parts", "tune", "reset_road", "photo", "settings"];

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

pub struct Shell {
    font: FontMetrics,
    pass: UiPass,
    list: DrawList,
    tree: Tree,
    loading: Option<(Loading, LoadingPage)>,
    menus: Menus,
    map_touch: crate::map_input::MapTouch,
    stick: [i8; 2],
    mods: [bool; 2],
    pub banner: Banner,
    hud: Hud,
    live: Option<LiveHud>,
    seen: Option<serde_json::Value>,
    mouse: [f32; 2],
    window: (u32, u32),
    screen: [f32; 2],
    perf: Perf,
    photo: Option<Photo>,
    eye_set: bool,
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
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum PerfPage {
    #[default]
    Off,
    Stats,
    Adaptive,
}

/// What the perf page shows besides frame times: the last GPU read-back, terrain jobs in flight (`None` when terrain builds on the frame thread) and the trees packed and cover tiles around the camera.
#[derive(Default, Clone, Copy)]
struct PerfFeed {
    gpu: Option<FrameStats>,
    building: Option<usize>,
    trees_packed: usize,
    cover_tiles: usize,
}

impl Perf {
    const REFRESH_S: f32 = 0.25;

    fn tick(&mut self, dt: f32) {
        if self.page == PerfPage::Off {
            return;
        }
        self.accum += dt;
        self.count += 1;
        self.worst = self.worst.max(dt);
        if self.accum >= Self::REFRESH_S {
            let frame = (self.accum / self.count as f32, self.worst);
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
        *self = Perf { page, ..Perf::default() };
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
    let mut lines = vec![format!("{} fps  avg {:.1} ms  worst {:.1} ms", (1.0 / avg).round(), avg * 1000.0, worst * 1000.0)];
    if let Some(g) = &f.gpu {
        lines.push(format!("tris {}  draws {} ({} drew)  objects {}", kilo(g.tris), g.draws, g.drew, g.objects));
    }
    lines.push(match f.building {
        Some(n) => format!("threads on  {n} chunks building"),
        None => "threads off".into(),
    });
    if let Some(g) = &f.gpu {
        lines.push(format!("trees {} drawn ({} packed)  tris {}", g.trees[0], f.trees_packed, kilo(g.trees[1])));
        lines.push(format!("cover {} tiles  {} tufts drawn  tris {}", f.cover_tiles, g.cover[0], kilo(g.cover[1])));
    }
    lines.join("\n")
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
        Ok(Shell { font, pass, list: DrawList::default(), tree: Tree::new(), loading: None, menus: Menus::default(), map_touch: Default::default(), stick: [0; 2], mods: [false; 2], banner: Banner::default(), hud: Hud::default(), live: None, seen: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default(), photo: None, eye_set: false })
    }

    /// Whether the perf page is up, so the renderer should read back its draw counts.
    pub fn perf_wants_stats(&self) -> bool {
        self.perf.page == PerfPage::Stats
    }

    /// Hands the perf page its numbers; a `None` read-back keeps the last one.
    pub fn feed_perf(&mut self, gpu: Option<FrameStats>, building: Option<usize>, (trees_packed, cover_tiles): (usize, usize)) {
        let gpu = gpu.or(self.perf.feed.gpu);
        self.perf.feed = PerfFeed { gpu, building, trees_packed, cover_tiles };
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

    /// Hands the menus the car being driven and the parts bought for it, for the Parts page.
    fn sync_parts(&mut self, game: &Game) {
        self.menus.set_parts(game::fitting::garage(game));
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
        self.sync_parts(game);
        self.sync_deliveries(game);
        if let Some(v) = game.profile.get_setting(BINDINGS_KEY) {
            self.menus.set_bindings(v);
        }
        self.menus.open();
        game.paused = self.menus.is_open() || self.live.as_ref().is_some_and(|l| l.page.open);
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
        if self.loading.is_some() {
            return;
        }
        if self.menus.busy_visible() {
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
        self.map_touch.track(ev);
        if !self.menus.is_open() && self.live.is_some() {
            let k = self.screen[0] / self.window.0.max(1) as f32;
            if let Some(m) = self.map_touch.feed(ev, k).or_else(|| crate::map_input::map_input(ev, self.logical(self.mouse))) {
                let screen = self.screen;
                let live = self.live.as_mut().unwrap();
                let was_open = live.page.open;
                match live.input(m, game, screen) {
                    Some(MapOut::Teleport(p)) => {
                        game.trace_state.delivery = serde_json::json!({});
                        game.place_car_on([p[0] as f64, p[1] as f64]);
                    }
                    Some(MapOut::Shop(i)) => {
                        self.sync_parts(game);
                        if let Some(m) = store::model_for(game, i) {
                            self.menus.open_store(m);
                        }
                    }
                    None => {}
                }
                game.paused = self.menus.is_open() || self.live.as_ref().is_some_and(|l| l.page.open);
                if was_open || self.live.as_ref().is_some_and(|l| l.page.open) {
                    return;
                }
            }
        }
        let fx = match ev {
            DeviceEvent::Key { code, pressed: true } if code == "KeyP" => {
                self.perf.cycle();
                vec![]
            }
            DeviceEvent::MouseMove { x, y } => {
                self.mouse = [*x, *y];
                let p = self.logical(self.mouse);
                self.menus.pointer_move(p)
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
        if let Some(v) = self.seen.take() {
            game.profile.set_setting(SEEN_KEY, v, platform::now_ms() / 1000.0);
        }
        game.paused |= self.live.as_ref().is_some_and(|l| l.page.open);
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
                Effect::OpenMap => {
                    let screen = self.screen;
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
                    store::buy_in_game(game, &row);
                    if let Some(m) = self.menus.store.as_ref().and_then(|m| store::model_for(game, m.shop)) {
                        self.sync_parts(game);
                        self.menus.open_store(m);
                    }
                }
                Effect::Bindings(v) => game.profile.set_setting(BINDINGS_KEY, v, platform::now_ms() / 1000.0),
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
                Effect::FitEngine(id) => {
                    game::fitting::fit_engine(game, &id);
                    self.sync_parts(game);
                }
                Effect::Tune(t) => {
                    game::fitting::tune(game, t);
                    self.sync_parts(game);
                }
                Effect::Fps(_) | Effect::Scheme(_) | Effect::WipeProgress => {}
            }
        }
        game.paused = self.menus.is_open() || self.photo.is_some();
    }

    /// One photo-mode event; true when the player left photo mode.
    fn photo_input(&mut self, ev: &DeviceEvent) -> bool {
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

    /// The renderer's eye while photo mode is up (`Some(Some)`), and one `Some(None)` when it ends so the game camera returns.
    pub fn photo_eye(&mut self, clip: [f32; 2]) -> Option<Option<[f32; 15]>> {
        let Some(p) = &self.photo else { return std::mem::take(&mut self.eye_set).then_some(None) };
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

    fn logical(&self, p: [f32; 2]) -> [f32; 2] {
        let k = self.screen[0] / self.window.0.max(1) as f32;
        [p[0] * k, p[1] * k]
    }

    /// Whether window-pixel point `p` is on the drive screen's pause button (the menu being closed).
    pub fn pause_button_hit(&self, p: [f32; 2]) -> bool {
        let k = self.screen[0] / self.window.0.max(1) as f32;
        !self.menus.is_open() && self.photo.is_none() && self.loading.is_none() && !self.live.as_ref().is_some_and(|l| l.page.open) && chrome::pause_button(self.screen).contains([p[0] * k, p[1] * k])
    }

    /// The real window's pixel size, which pointer positions are in.
    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    /// Lays out and paints this frame's UI and uploads it; `ui_draw` then draws it inside `Renderer::draw_over`.
    pub fn prepare(&mut self, gpu: &Gpu, game: Option<&Game>, size: (u32, u32), dt: f32, seconds: f32) {
        let logical = ui::stretch::logical_size([size.0 as i32, size.1 as i32], 1.0, RENDER_HEIGHT);
        let screen = [logical[0] as f32, logical[1] as f32];
        self.screen = screen;
        self.list.quads.clear();
        self.perf.tick(dt);
        self.menus.tick_busy(seconds as f64);
        self.photo_step(dt);
        if let Some((l, p)) = &mut self.loading {
            l.tick(dt, &mut pick);
            loading::sync(&mut self.tree, p, l);
            let root = p.page.root;
            self.paint_tree(root, screen);
        } else {
            self.menus.glide_tick(dt);
            if let (Some(g), None) = (game, &self.photo) {
                self.paint_hud(g, screen, dt, seconds);
            }
            self.menus.update();
            for root in self.menus.roots() {
                self.menus.tree.layout(root, Rect::new(0.0, 0.0, screen[0], screen[1]), &self.font);
                paint(&self.menus.tree, root, &self.font, &mut self.list);
            }
        }
        self.paint_caret(seconds);
        if self.photo.as_ref().is_some_and(|p| p.legend && p.shot == Shot::Idle) {
            for (i, line) in PHOTO_LEGEND.iter().enumerate() {
                self.list.shadowed_text(&self.font, line, 18.0, 18.0 + i as f32 * (self.font.height(1) + ui::theme::LINE_SPACING), 1, ui::theme::GREEN);
            }
        }
        if self.menus.busy_visible() {
            self.list.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), [0.0, 0.0, 0.0, 0.6]);
            let text = "Syncing your progress...";
            let w = self.font.width(text, 2);
            self.list.shadowed_text(&self.font, text, ((screen[0] - w) / 2.0).round(), ((screen[1] - self.font.height(2)) / 2.0).round(), 2, ui::theme::GREEN);
        }
        if self.perf.page != PerfPage::Off {
            let step = self.font.height(1) + ui::theme::LINE_SPACING;
            for (i, line) in self.perf.text.lines().enumerate() {
                self.list.shadowed_text(&self.font, line, 4.0, 4.0 + i as f32 * step, 1, ui::theme::GREEN);
            }
        }
        if let Some((rgba, d)) = self.live.as_ref().and_then(|m| m.image.as_ref()) {
            self.pass.set_image(&gpu.device, &gpu.queue, *d, *d, rgba);
        }
        self.pass.prepare(&gpu.device, &gpu.queue, &self.list.quads, screen);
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

    fn paint_tree(&mut self, root: ui::NodeId, screen: [f32; 2]) {
        self.tree.layout(root, Rect::new(0.0, 0.0, screen[0], screen[1]), &self.font);
        paint(&self.tree, root, &self.font, &mut self.list);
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
        d.boost = if e.config.has_forced_induction() { e.boost_reading().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous = if e.config.has_nitrous() { e.nitrous_fraction().clamp(0.0, 1.0) as f32 } else { -1.0 };
        d.nitrous_on = e.nitrous_delivering;
        let r = dial::home_rect(screen, HUD_GAP);
        if self.hud.impact_flash > 0.0 {
            self.list.solid(Rect::new(0.0, 0.0, screen[0], screen[1]), [1.0, 0.15, 0.1, self.hud.impact_flash]);
        }
        self.hud.dial.paint([r[0], r[1]], &self.font, seconds, &mut self.list);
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
        let Some(live) = &mut self.live else { return };
        if let Some((t, s)) = live.update(game, dt) {
            self.banner.show(&t, &s);
        }
        if self.seen.is_none() {
            self.seen = live.take_save(LEVEL);
        }
        if !self.menus.is_open() {
            live.page.pan_held(self.map_touch.pan_dir(), dt);
        }
        if !live.page.open {
            chrome::paint_pause_button(screen, &mut self.list);
        }
        if self.menus.is_open() {
            chrome::paint_money(screen, game.profile.money, &self.font, &mut self.list);
        } else {
            live.paint(game, screen, &self.font, &mut self.list);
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

#[cfg(test)]
mod tests {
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
    fn perf_page_shows_draws_threads_and_scenery_once_the_read_back_lands() {
        let mut f = PerfFeed { gpu: None, building: None, trees_packed: 40, cover_tiles: 6 };
        let before = perf_text((0.01, 0.02), &f);
        assert_eq!(before, "100 fps  avg 10.0 ms  worst 20.0 ms\nthreads off");
        f.gpu = Some(FrameStats { draws: 12, drew: 7, tris: 25_000, objects: 300, trees: [30, 900], cover: [200, 2400] });
        f.building = Some(2);
        let text = perf_text((0.01, 0.02), &f);
        for want in ["tris 25.0k  draws 12 (7 drew)  objects 300", "threads on  2 chunks building", "trees 30 drawn (40 packed)  tris 900", "cover 6 tiles  200 tufts drawn  tris 2400"] {
            assert!(text.contains(want), "{want} in {text}");
        }
    }
}

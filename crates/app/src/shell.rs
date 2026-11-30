//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::dial;
use game::hud::discovery::Discovery;
use game::hud::map;
use game::hud::minimap::{self, Minimap, MinimapCfg};
use game::hud::minimap_paint::{self, MapData};
use game::hud::hud::{gear_text, Damage as HudDamage, Hud};
use game::pages::common::{Glide, Intent, Page};
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::Game;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};
use render::{FrameStats, Gpu, Renderer, UiPass};
use ui::nav::{Action, Nav};
use ui::{paint, DrawList, FontMetrics, Rect, Tree};

const FONT: &str = "fonts/Jersey10.ttf.tapn";
/// `GameConfig.render_height`: the UI is laid out in a frame this tall (sizes are authored at 400 and scaled by `theme::UI_SCALE`).
const RENDER_HEIGHT: f32 = 720.0;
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

/// The live minimap's state: the level's drawable features, what the car has seen, and the last north-up picture.
struct MinimapState {
    data: MapData,
    discovery: Discovery,
    map: Minimap,
    cfg: MinimapCfg,
    revealed_at: Option<[f32; 2]>,
    picture: Vec<[f32; 3]>,
    image: Option<(Vec<u8>, u32)>,
}

pub struct Shell {
    font: FontMetrics,
    pass: UiPass,
    list: DrawList,
    tree: Tree,
    page: Option<Page>,
    loading: Option<(Loading, LoadingPage)>,
    pause: Pause,
    pub banner: Banner,
    hud: Hud,
    minimap: Option<MinimapState>,
    mouse: [f32; 2],
    window: (u32, u32),
    screen: [f32; 2],
    perf: Perf,
    drag: Option<Drag>,
    glide: Option<Glide>,
}

/// A pointer press on the pause page: where it began, and the card row's slide then.
struct Drag {
    start: [f32; 2],
    row_x: f32,
    moved: bool,
}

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
        let mut pause = Pause::default();
        pause.set_armed(true);
        Ok(Shell { font, pass, list: DrawList::default(), tree: Tree::new(), page: None, loading: None, pause, banner: Banner::default(), hud: Hud::default(), minimap: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default(), drag: None, glide: None })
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
        } else if self.pause.open {
            Screen::Pause
        } else {
            Screen::Hud
        }
    }

    pub fn open_pause(&mut self, game: &mut Game) {
        self.pause.open_menu();
        self.show_pause(game);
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

    fn show_pause(&mut self, game: &mut Game) {
        game.paused = self.pause.open;
        self.glide = None;
        self.tree = Tree::new();
        self.page = self.pause.open.then(|| pause::build(&mut self.tree, &PauseModel::level(), "Resume"));
    }

    /// Esc and Start toggle the pause menu; arrows, WASD, the D-pad, Enter and A move and press while it is open.
    pub fn input(&mut self, ev: &DeviceEvent, game: &mut Game) {
        if self.loading.is_some() {
            return;
        }
        match ev {
            DeviceEvent::Key { code, pressed: true } if code == "KeyP" => self.perf.cycle(),
            DeviceEvent::MouseMove { x, y } => {
                self.mouse = [*x, *y];
                self.pointer_move(self.mouse);
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } if self.pause_button_hit(self.mouse) => {
                self.open_pause(game);
                return;
            }
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } => self.pointer_down(self.mouse),
            DeviceEvent::MouseButton { button: Button::Left, pressed: false } => {
                if let Some(key) = self.pointer_up(self.mouse) {
                    let fx = self.pause.pick(&key);
                    self.apply(fx, game);
                }
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Move, x, y, .. } => self.pointer_move([*x, *y]),
            DeviceEvent::Touch { kind: TouchKind::Up, x, y, .. } => {
                if let Some(key) = self.pointer_up([*x, *y]) {
                    let fx = self.pause.pick(&key);
                    self.apply(fx, game);
                }
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } if self.pause_button_hit([*x, *y]) => {
                self.open_pause(game);
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } => self.pointer_down([*x, *y]),
            _ => {}
        }
        let toggle = matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape") || matches!(ev, DeviceEvent::PadButton { button: PadButton::Start, pressed: true, .. });
        let intent = if toggle {
            let fx = self.pause.input(PauseInput::Pause, false);
            self.apply(fx, game);
            return;
        } else if let (Some(a), Some(page)) = (action(ev), &self.page) {
            Nav::of(&self.tree, page.root).map(|n| {
                let out = Nav::handle(&mut self.tree, n, a);
                self.glide = page.glide_from(&self.tree);
                page.intent(out)
            })
        } else {
            None
        };
        match intent {
            Some(Intent::Press(key)) => {
                let fx = self.pause.pick(&key);
                self.apply(fx, game);
            }
            Some(Intent::Back) => {
                let fx = self.pause.input(PauseInput::Cancel, false);
                self.apply(fx, game);
            }
            _ => {}
        }
    }

    fn glide_tick(&mut self, dt: f32) {
        let (Some(g), Some(page)) = (&mut self.glide, &self.page) else { return };
        let (x, done) = g.step(dt);
        page.set_row_x(&mut self.tree, x);
        if done {
            self.glide = None;
        }
    }

    fn logical(&self, p: [f32; 2]) -> [f32; 2] {
        let k = self.screen[0] / self.window.0.max(1) as f32;
        [p[0] * k, p[1] * k]
    }

    /// A press on the open pause page starts a drag of the card row.
    fn pointer_down(&mut self, p: [f32; 2]) {
        self.drag = None;
        self.glide = None;
        if let (true, Some(page)) = (self.pause.open, &self.page) {
            self.drag = Some(Drag { start: self.logical(p), row_x: page.row_x(&self.tree), moved: false });
        }
    }

    fn pointer_move(&mut self, p: [f32; 2]) {
        let at = self.logical(p);
        let (Some(d), Some(page)) = (&mut self.drag, &self.page) else { return };
        let dx = at[0] - d.start[0];
        if d.moved || dx.abs() > 4.0 {
            d.moved = true;
            page.set_row_x(&mut self.tree, d.row_x + dx);
        }
    }

    /// A release ends the drag and snaps to a card; a release that never moved is a tap: it centres the card, or presses the centred one. Returns the card key to press.
    fn pointer_up(&mut self, p: [f32; 2]) -> Option<String> {
        let (d, page) = (self.drag.take()?, self.page.as_ref()?);
        let selected = page.selected_card(&self.tree);
        if d.moved {
            let x = page.row_x(&self.tree);
            page.end_drag(&mut self.tree, selected.unwrap_or(0), x);
            self.glide = page.glide_from(&self.tree);
            return None;
        }
        let i = page.card_at(&self.tree, self.logical(p))?;
        if Some(i) == selected {
            let f = self.tree.focus?;
            return page.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| k.clone());
        }
        page.select_card(&mut self.tree, i);
        self.glide = page.glide_from(&self.tree);
        None
    }

    /// Whether window-pixel point `p` is on the drive screen's pause button (the menu being closed).
    pub fn pause_button_hit(&self, p: [f32; 2]) -> bool {
        let k = self.screen[0] / self.window.0.max(1) as f32;
        !self.pause.open && self.loading.is_none() && chrome::pause_button(self.screen).contains([p[0] * k, p[1] * k])
    }

    /// Settings, photo mode and the extra pages have no native page yet, so they leave the menu where it is.
    fn apply(&mut self, fx: PauseEffect, game: &mut Game) {
        match fx {
            PauseEffect::ShowSettings => {
                self.pause.leave_settings();
            }
            PauseEffect::PhotoMode | PauseEffect::Extra(_) => self.pause.returned(),
            _ => {}
        }
        self.show_pause(game);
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
        if let Some((l, p)) = &mut self.loading {
            l.tick(dt, &mut pick);
            loading::sync(&mut self.tree, p, l);
            let root = p.page.root;
            self.paint_tree(root, screen);
        } else {
            self.glide_tick(dt);
            if let Some(g) = game {
                self.paint_hud(g, screen, dt, seconds);
            }
            if let Some(root) = self.page.as_ref().map(|p| p.root) {
                if let Some(n) = Nav::of(&self.tree, root) {
                    Nav::update(&mut self.tree, n);
                }
                self.paint_tree(root, screen);
            }
        }
        if self.perf.page != PerfPage::Off {
            let step = self.font.height(1) + ui::theme::LINE_SPACING;
            for (i, line) in self.perf.text.lines().enumerate() {
                self.list.shadowed_text(&self.font, line, 4.0, 4.0 + i as f32 * step, 1, ui::theme::GREEN);
            }
        }
        if let Some((rgba, d)) = self.minimap.as_ref().and_then(|m| m.image.as_ref()) {
            self.pass.set_image(&gpu.device, &gpu.queue, *d, *d, rgba);
        }
        self.pass.prepare(&gpu.device, &gpu.queue, &self.list.quads, screen);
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
        chrome::paint_pause_button(screen, &mut self.list);
        if self.pause.open {
            chrome::paint_money(screen, game.profile.money, &self.font, &mut self.list);
        } else {
            self.paint_minimap(game, screen);
        }
    }

    /// The round minimap: the picture is repainted when the car has moved far enough, the heading-up image every frame.
    fn paint_minimap(&mut self, game: &Game, screen: [f32; 2]) {
        let (Some(level), Some(streamer)) = (&game.level, &game.streamer) else { return };
        let st = self.minimap.get_or_insert_with(|| {
            let raw = &streamer.terrain.bake.raw;
            let data = MapData::new(raw, &level.json, &level.cover);
            MinimapState { discovery: Discovery::new(data.size_m as f64, map::REVEAL_CELL_M), data, map: Minimap::default(), cfg: MinimapCfg::default(), revealed_at: None, picture: vec![], image: None }
        });
        let t = &game.car.vehicle.transform;
        let (pos, fwd) = ([t.origin.x as f32, t.origin.z as f32], [-t.basis.column(2).x as f32, -t.basis.column(2).z as f32]);
        map::reveal_at_car(&mut st.discovery, &mut st.revealed_at, pos);
        let d = minimap::home_rect(screen, st.cfg.size_frac, HUD_GAP)[2];
        let frame = st.map.refresh(&st.cfg, pos, fwd, false);
        if frame.redraw {
            st.picture = minimap_paint::paint_picture(&st.data, Some(&st.discovery), &st.cfg, &frame, pos, d, &[]);
        }
        st.image = Some((minimap_paint::warp(&st.picture, &st.cfg, &frame, d as usize), d as u32));
        chrome::paint_minimap(screen, &mut self.list);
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

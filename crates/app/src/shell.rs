//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::dial;
use game::hud::discovery::Discovery;
use game::hud::map;
use game::hud::minimap::{self, Minimap, MinimapCfg};
use game::hud::minimap_paint::{self, MapData};
use game::hud::hud::{gear_text, Damage as HudDamage, Hud};
use game::pages::common::{Intent, Page};
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::Game;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};
use render::{Gpu, Renderer, UiPass};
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
    let bytes = platform::load(&format!("{assets}/{FONT}")).await?;
    let mut font = FontMetrics::from_font(&assets::font::Font::load(&bytes)?)?;
    for name in CARD_ICONS {
        let bytes = platform::load(&format!("{assets}/icons/cards/{name}.png.tapn")).await?;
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
}

/// The P overlay: fps, average and worst frame time over the last quarter second.
#[derive(Default)]
struct Perf {
    on: bool,
    accum: f32,
    count: u32,
    worst: f32,
    text: String,
}

impl Perf {
    const REFRESH_S: f32 = 0.25;

    fn tick(&mut self, dt: f32) {
        if !self.on {
            return;
        }
        self.accum += dt;
        self.count += 1;
        self.worst = self.worst.max(dt);
        if self.accum >= Self::REFRESH_S {
            let avg = self.accum / self.count as f32;
            self.text = format!("{} fps  avg {:.1} ms  worst {:.1} ms", (1.0 / avg).round(), avg * 1000.0, self.worst * 1000.0);
            self.accum = 0.0;
            self.count = 0;
            self.worst = 0.0;
        }
    }

    fn toggle(&mut self) {
        *self = Perf { on: !self.on, ..Perf::default() };
    }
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
        Ok(Shell { font, pass, list: DrawList::default(), tree: Tree::new(), page: None, loading: None, pause, banner: Banner::default(), hud: Hud::default(), minimap: None, mouse: [-1.0, -1.0], window: (1, 1), screen: [1.0, 1.0], perf: Perf::default() })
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
        self.tree = Tree::new();
        self.page = self.pause.open.then(|| pause::build(&mut self.tree, &PauseModel::level(), "Resume"));
    }

    /// Esc and Start toggle the pause menu; arrows, WASD, the D-pad, Enter and A move and press while it is open.
    pub fn input(&mut self, ev: &DeviceEvent, game: &mut Game) {
        if self.loading.is_some() {
            return;
        }
        match ev {
            DeviceEvent::Key { code, pressed: true } if code == "KeyP" => self.perf.toggle(),
            DeviceEvent::MouseMove { x, y } => self.mouse = [*x, *y],
            DeviceEvent::MouseButton { button: Button::Left, pressed: true } if self.pause_button_hit(self.mouse) => {
                self.open_pause(game);
                return;
            }
            DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } if self.pause_button_hit([*x, *y]) => {
                self.open_pause(game);
                return;
            }
            _ => {}
        }
        let toggle = matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape") || matches!(ev, DeviceEvent::PadButton { button: PadButton::Start, pressed: true, .. });
        let intent = if toggle {
            let fx = self.pause.input(PauseInput::Pause, false);
            self.apply(fx, game);
            return;
        } else if let (Some(a), Some(page)) = (action(ev), &self.page) {
            Nav::of(&self.tree, page.root).map(|n| page.intent(Nav::handle(&mut self.tree, n, a)))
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
        if self.perf.on {
            self.list.shadowed_text(&self.font, &self.perf.text, 4.0, 4.0, 1, ui::theme::GREEN);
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
}

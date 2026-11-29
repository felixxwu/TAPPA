//! The in-game UI on the native frame: HUD, pause menu and loading page painted as quads over the scene, steered by keyboard and gamepad.

use game::hud::banner::Banner;
use game::hud::dial::{self, Dial};
use game::hud::hud::gear_text;
use game::pages::common::{Intent, Page};
use game::pages::loading::{self, Loading, LoadingPage};
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::Game;
use platform::input::{DeviceEvent, PadButton};
use render::{Gpu, Renderer, UiPass};
use ui::nav::{Action, Nav};
use ui::{paint, DrawList, FontMetrics, Rect, Tree};

const FONT: &str = "fonts/Jersey10.ttf.tapn";
/// `GameConfig.render_height`: the UI is laid out in a frame this tall (sizes are authored at 400 and scaled by `theme::UI_SCALE`).
const RENDER_HEIGHT: f32 = 720.0;
const HUD_GAP: f32 = 16.0;

/// Which full-screen UI is up besides the HUD.
pub enum Screen {
    Hud,
    Pause,
    Loading,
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
}

fn pick(len: usize) -> usize {
    platform::now_ms() as usize % len.max(1)
}

impl Shell {
    pub async fn load(gpu: &Gpu, assets: &str) -> Result<Shell, String> {
        let bytes = platform::load(&format!("{assets}/{FONT}")).await?;
        let font = FontMetrics::from_font(&assets::font::Font::load(&bytes)?)?;
        let a = &font.atlas;
        let pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
        let mut pause = Pause::default();
        pause.set_armed(true);
        Ok(Shell { font, pass, list: DrawList::default(), tree: Tree::new(), page: None, loading: None, pause, banner: Banner::default() })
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

    /// Lays out and paints this frame's UI and uploads it; `ui_draw` then draws it inside `Renderer::draw_over`.
    pub fn prepare(&mut self, gpu: &Gpu, game: Option<&Game>, size: (u32, u32), dt: f32, seconds: f32) {
        let logical = ui::stretch::logical_size([size.0 as i32, size.1 as i32], 1.0, RENDER_HEIGHT);
        let screen = [logical[0] as f32, logical[1] as f32];
        self.list.quads.clear();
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
        self.pass.prepare(&gpu.device, &gpu.queue, &self.list.quads, screen);
    }

    fn paint_tree(&mut self, root: ui::NodeId, screen: [f32; 2]) {
        self.tree.layout(root, Rect::new(0.0, 0.0, screen[0], screen[1]), &self.font);
        paint(&self.tree, root, &self.font, &mut self.list);
    }

    fn paint_hud(&mut self, game: &Game, screen: [f32; 2], dt: f32, seconds: f32) {
        let e = &game.car.drivetrain.engine;
        let redline = e.config.redline_rpm as f32;
        let d = Dial { rpm: e.rpm() as f32, scale_rpm: dial::scale_for(redline), redline_rpm: redline, gear_text: gear_text(e.gear), ..Dial::default() };
        let r = dial::home_rect(screen, HUD_GAP);
        d.paint([r[0], r[1]], &self.font, seconds, &mut self.list);
        self.banner.tick(dt);
        self.banner.paint(screen, &self.font, &mut self.list);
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

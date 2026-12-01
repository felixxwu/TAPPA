//! The speech box: a typewriter over pages of text; any accept press finishes the page, then moves on.

use super::common::Page;
use ui::layout::{Align, Kind, Rect};
use ui::nav::{Action, Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

/// Side of the square the portrait is drawn in (`npc_dialogue.gd` `PORTRAIT_PX`).
pub const PORTRAIT_PX: u32 = 288;
/// The share of the portrait hidden behind the box, cutting the figure at the chest.
const PORTRAIT_TUCK: f32 = 0.2;

fn box_h() -> f32 {
    (theme::TITLE_FONT_SIZE * 3 + theme::PANEL_PAD * 2) as f32
}

/// Where the speaker's portrait goes: leaning out over the top-left of the box, painted before the box so it covers the tuck.
pub fn portrait_rect(screen: [f32; 2]) -> Rect {
    let m = theme::MARGIN as f32;
    let bottom = screen[1] - m - box_h() + (PORTRAIT_PX as f32 * PORTRAIT_TUCK).floor();
    Rect::new(m + theme::PANEL_PAD as f32, bottom - PORTRAIT_PX as f32, PORTRAIT_PX as f32, PORTRAIT_PX as f32)
}

/// A `w` x `h` RGBA picture shrunk (box-averaged, premultiplied so clear edges stay clean) to a `px` square, keeping its aspect and centring it.
pub fn fit_square(rgba: &[u8], w: usize, h: usize, px: usize) -> Vec<u8> {
    let mut out = vec![0u8; px * px * 4];
    if w == 0 || h == 0 || px == 0 || rgba.len() < w * h * 4 {
        return out;
    }
    let k = (w.max(h) as f32) / px as f32;
    let (ow, oh) = (((w as f32 / k).round() as usize).clamp(1, px), ((h as f32 / k).round() as usize).clamp(1, px));
    let (x0, y0) = ((px - ow) / 2, (px - oh) / 2);
    for y in 0..oh {
        for x in 0..ow {
            let (sx0, sx1) = ((x as f32 * k) as usize, (((x + 1) as f32 * k).ceil() as usize).clamp(1, w));
            let (sy0, sy1) = ((y as f32 * k) as usize, (((y + 1) as f32 * k).ceil() as usize).clamp(1, h));
            let mut acc = [0f32; 4];
            let mut n = 0f32;
            for sy in sy0..sy1.max(sy0 + 1).min(h) {
                for sx in sx0..sx1.max(sx0 + 1).min(w) {
                    let p = &rgba[(sy * w + sx) * 4..][..4];
                    let a = p[3] as f32;
                    acc[0] += p[0] as f32 * a;
                    acc[1] += p[1] as f32 * a;
                    acc[2] += p[2] as f32 * a;
                    acc[3] += a;
                    n += 1.0;
                }
            }
            let o = ((y0 + y) * px + x0 + x) * 4;
            if acc[3] > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]).round() as u8;
                }
                out[o + 3] = (acc[3] / n).round() as u8;
            }
        }
    }
    out
}

pub struct Dialogue {
    pub pages: Vec<String>,
    pub page: usize,
    shown: f32,
    chars_per_s: f32,
}

impl Dialogue {
    pub fn new(pages: Vec<String>, chars_per_s: f32) -> Dialogue {
        Dialogue { pages, page: 0, shown: 0.0, chars_per_s }
    }

    fn total(&self) -> usize {
        self.pages.get(self.page).map_or(0, |p| p.chars().count())
    }

    pub fn visible_chars(&self) -> usize {
        (self.shown as usize).min(self.total())
    }

    pub fn typing(&self) -> bool {
        self.visible_chars() < self.total()
    }

    pub fn tick(&mut self, dt: f32) {
        if self.typing() {
            self.shown += dt * self.chars_per_s;
        }
    }

    /// What is on screen: the typed part of the page.
    pub fn text(&self) -> String {
        self.pages.get(self.page).map(|p| p.chars().take(self.visible_chars()).collect()).unwrap_or_default()
    }

    /// The ">" shows once the page is fully typed.
    pub fn more(&self) -> bool {
        !self.typing()
    }

    /// Whether a press means "go on": accept, back and select all do.
    pub fn advances(a: Action) -> bool {
        matches!(a, Action::Accept | Action::Back)
    }

    /// Finishes the page, else turns it; `true` once the last page is done.
    pub fn advance(&mut self) -> bool {
        if self.typing() {
            self.shown = self.total() as f32;
            false
        } else if self.page + 1 < self.pages.len() {
            self.page += 1;
            self.shown = 0.0;
            false
        } else {
            true
        }
    }
}

pub struct DialoguePage {
    pub page: Page,
    pub text: NodeId,
    pub more: NodeId,
}

pub fn build(tree: &mut Tree) -> DialoguePage {
    let root = tree.add(None, Kind::Layer);
    tree.full_rect(root);
    let box_h = box_h();
    let margin = theme::MARGIN as f32;
    let panel = tree.add(Some(root), Kind::Panel);
    tree.m(panel).anchors = [0.0, 1.0, 1.0, 1.0];
    tree.m(panel).offsets = [margin, -margin - box_h, -margin, -margin];
    tree.m(panel).style = Some(theme::panel_box(1.0, theme::PANEL_PAD));
    let text = tree.title(panel, "");
    if let Kind::Label { wrap, center, .. } = &mut tree.m(text).kind {
        *wrap = true;
        *center = false;
    }
    let more = tree.title(panel, ">");
    tree.m(more).color = theme::role_color(Role::Dim);
    tree.m(more).h_align = Align::End;
    tree.m(more).v_align = Align::End;
    let mut page = Page::new(root);
    page.back_key = Some("advance".into());
    Nav::attach(tree, root, Opts { has_back: true, no_grab: true, ..Default::default() });
    DialoguePage { page, text, more }
}

pub fn sync(tree: &mut Tree, p: &DialoguePage, d: &Dialogue) {
    tree.set_text(p.text, &d.text());
    tree.set_visible(p.more, d.more());
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree).page.root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_sits_above_the_box_tucked_behind_it() {
        let r = portrait_rect([1280.0, 720.0]);
        let top = 720.0 - theme::MARGIN as f32 - box_h();
        assert_eq!((r.w, r.h), (PORTRAIT_PX as f32, PORTRAIT_PX as f32));
        assert!(r.bottom() > top && r.bottom() < top + r.h && r.x >= 0.0);
    }

    #[test]
    fn fit_square_shrinks_keeps_aspect_and_centres() {
        let (w, h) = (8, 4);
        let src: Vec<u8> = (0..w * h).flat_map(|_| [200, 100, 50, 255]).collect();
        let out = fit_square(&src, w, h, 4);
        assert_eq!(out.len(), 4 * 4 * 4);
        let a = |x: usize, y: usize| out[(y * 4 + x) * 4 + 3];
        assert_eq!((a(0, 0), a(0, 3)), (0, 0));
        assert_eq!((a(0, 1), a(3, 2)), (255, 255));
        assert_eq!(&out[(4 + 1) * 4..][..3], &[200, 100, 50]);
    }
}

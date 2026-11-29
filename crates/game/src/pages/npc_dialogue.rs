//! The speech box: a typewriter over pages of text; any accept press finishes the page, then moves on.

use super::common::Page;
use ui::layout::{Align, Kind};
use ui::nav::{Action, Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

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
    let box_h = (theme::TITLE_FONT_SIZE * 3 + theme::PANEL_PAD * 2) as f32;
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

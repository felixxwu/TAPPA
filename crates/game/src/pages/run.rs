//! The rally-run screens (main, car pick, shop, stage cleared, draft, result): one card list whose content the game supplies.

use super::common::{back_button, card_page, CardSpec, Entry, Page};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::{theme, NodeId, Tree};

/// What a run screen shows; `Game::run_page` builds it, the menus draw it and send each press back as `Effect::RunKey`.
#[derive(Clone, Debug, Default)]
pub struct RunPage {
    /// Which screen this is, so a refresh of the same screen keeps the cursor.
    pub id: String,
    pub title: String,
    pub header: Vec<String>,
    pub entries: Vec<Entry>,
    pub selected: usize,
    /// What Back means: a card key, or `None` for a screen that can't be left with Back.
    pub back_key: Option<String>,
    /// Set on the stage-cleared screen, which is painted by `results::paint` over a lone button instead of cards.
    pub results: Option<super::results::Results>,
    /// A popup over the page (the draft's broken-radiator warning); its keys come back as run keys.
    pub confirm: Option<super::confirm::ConfirmSpec>,
    /// Set on the gift screen after a won run, painted by `gift::paint` over a lone button.
    pub gift: Option<super::gift::Gift>,
    /// Set on the roadmap before a stage, painted by `roadmap::paint` over a lone button.
    pub roadmap: Option<super::roadmap::Roadmap>,
    /// The stage replay: the game plays on behind a lone button, with no dimming.
    pub replay: bool,
    /// Set on the skill tree, which is a panning map (`skills::build`) instead of cards.
    pub skills: Option<super::skills::SkillTree>,
    /// Set on free roam's teleport page: a map the host paints, with a cursor `Menus` moves.
    pub teleport: Option<crate::world_systems::run::game::roam::TeleportMap>,
}

/// Builds the screen; `pan` is where a skill tree map was panned to before a rebuild.
pub fn build(tree: &mut Tree, p: &RunPage, pan: Option<[f32; 2]>) -> Page {
    if let Some(m) = &p.skills {
        let (mut page, map) = super::skills::build(tree, m, &p.title, pan);
        page.map = Some(map);
        return page;
    }
    if p.teleport.is_some() {
        return super::teleport::build(tree, &p.title).0;
    }
    if p.results.is_some() || p.roadmap.is_some() || p.gift.is_some() || p.replay {
        return button_page(tree, p);
    }
    let selected = p.selected.min(p.entries.len().saturating_sub(1));
    card_page(tree, &CardSpec { title: p.title.clone(), header: p.header.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), backdrop: true })
}

/// The entries as buttons along the bottom of a dimmed screen.
fn button_page(tree: &mut Tree, p: &RunPage) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if !p.replay {
        let dim = tree.add(Some(root), Kind::ColorRect);
        tree.full_rect(dim);
        tree.m(dim).color = theme::PANEL_DIM;
    }
    let margin = tree.add(Some(root), Kind::Margin([24.0; 4]));
    tree.full_rect(margin);
    let col = tree.add(Some(margin), Kind::VBox { sep: 12.0 });
    for h in &p.header {
        let l = tree.label(col, h, theme::Role::Gold);
        if let Kind::Label { center, .. } = &mut tree.m(l).kind {
            *center = true;
        }
    }
    let spacer = tree.add(Some(col), Kind::Control);
    tree.m(spacer).v_expand = true;
    let mut page = Page::new(root);
    let mut order = vec![];
    for e in &p.entries {
        let b = back_button(tree, col, &e.title);
        page.key(b, &e.key);
        order.push(vec![b]);
    }
    Nav::attach(tree, root, Opts { first: None, has_back: false, no_grab: false, order });
    page
}

/// The main screen with a placeholder model, for the navigation check.
pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("new_run"), Entry::new("shop", "Car shop").icon("shop"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], entries, ..Default::default() }, None).root
}

//! The rally-run screens (main, car pick, garage, stage cleared, draft, result): cards or a list, whose content the game supplies.

use super::common::{back_button, card_page, list_page, CardSpec, Entry, ListSpec, Page};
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
    /// A popup over the page (the draft's before-and-after figures); its keys come back as run keys.
    pub confirm: Option<super::confirm::ConfirmSpec>,
    /// Set on the gift screen after a won run, painted by `gift::paint` over a lone button.
    pub gift: Option<super::gift::Gift>,
    /// Set on the roadmap before a stage, painted by `roadmap::paint` over a lone button.
    pub roadmap: Option<super::roadmap::Roadmap>,
    /// The stage replay: the game plays on behind a lone button, with no dimming.
    pub replay: bool,
    /// Drawn as a list (`entries` are its rows) instead of cards.
    pub list: bool,
    /// A list's header colours, in `header`'s order; plain where it has none.
    pub header_roles: Vec<theme::Role>,
    /// A list's buttons along the bottom.
    pub footer: Vec<Entry>,
    /// A card page's buttons beside Back.
    pub actions: Vec<Entry>,
    /// Set on free roam's teleport page: a map the host paints, with a cursor `Menus` moves.
    pub teleport: Option<crate::world_systems::run::game::roam::TeleportMap>,
}

pub fn build(tree: &mut Tree, p: &RunPage) -> Page {
    if p.teleport.is_some() {
        return super::teleport::build(tree, &p.title).0;
    }
    if p.results.is_some() || p.roadmap.is_some() || p.gift.is_some() || p.replay {
        return button_page(tree, p);
    }
    let selected = p.selected.min(p.entries.len().saturating_sub(1));
    if p.list {
        let header = p.header.iter().enumerate().map(|(i, h)| (h.clone(), p.header_roles.get(i).copied().unwrap_or(theme::Role::Ink))).collect();
        return list_page(tree, &ListSpec { title: p.title.clone(), header, rows: p.entries.clone(), selected, footer: p.footer.clone(), back_key: p.back_key.clone(), backdrop: true });
    }
    card_page(tree, &CardSpec { title: p.title.clone(), header: p.header.clone(), header_roles: p.header_roles.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), backdrop: true, actions: p.actions.clone() })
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
    // Boxed, because behind these lines is usually the sky.
    for h in &p.header {
        let panel = tree.add(Some(col), Kind::Panel);
        tree.m(panel).h_align = ui::layout::Align::Center;
        tree.label(panel, h, theme::Role::Gold);
    }
    let spacer = tree.add(Some(col), Kind::Control);
    tree.m(spacer).v_expand = true;
    let mut page = Page::new(root);
    let bar = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
    tree.m(bar).h_align = ui::layout::Align::Center;
    let buttons: Vec<NodeId> = p
        .entries
        .iter()
        .map(|e| {
            let b = back_button(tree, bar, &e.title);
            page.key(b, &e.key);
            b
        })
        .collect();
    Nav::attach(tree, root, Opts { first: None, has_back: false, no_grab: false, order: vec![buttons] });
    page
}

/// The main screen with a placeholder model, for the navigation check.
pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("race"), Entry::new("garage", "Garage").icon("garage"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], header_roles: vec![theme::Role::Money], entries, ..Default::default() }).root
}

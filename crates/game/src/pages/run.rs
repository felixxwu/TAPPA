//! The rally-run screens (main, car pick, shop, stage cleared, draft, result): one card list whose content the game supplies.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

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
}

pub fn build(tree: &mut Tree, p: &RunPage) -> Page {
    let selected = p.selected.min(p.entries.len().saturating_sub(1));
    card_page(tree, &CardSpec { title: p.title.clone(), header: p.header.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), backdrop: true })
}

/// The main screen with a placeholder model, for the navigation check.
pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("new_run"), Entry::new("shop", "Car shop").icon("shop"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], entries, ..Default::default() }).root
}

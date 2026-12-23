//! The rally-run screens (main, car pick, garage, stage cleared, draft, result): cards or a list, whose content the game supplies.

use super::common::{action_tile, back_button, card_page, grid_page, list_page, CardSpec, Entry, GridSpec, ListSpec, Page, TILE_W};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::{theme, NodeId, Tree};

#[derive(Clone, Debug, Default)]
pub struct RunPage {
    pub id: String,
    pub title: String,
    pub header: Vec<String>,
    pub entries: Vec<Entry>,
    pub keypad: Vec<Vec<Entry>>,
    pub selected: usize,
    pub back_key: Option<String>,
    pub results: Option<super::results::Results>,
    pub confirm: Option<super::confirm::ConfirmSpec>,
    pub gift: Option<super::gift::Gift>,
    pub roadmap: Option<super::roadmap::Roadmap>,
    pub damage: Option<super::damage::DamageReport>,
    pub ready: Option<super::ready::Ready>,
    pub replay: bool,
    pub list: bool,
    pub grid: bool,
    pub slots: Vec<Entry>,
    pub header_roles: Vec<theme::Role>,
    pub footer: Vec<Entry>,
    pub actions: Vec<Entry>,
}

pub fn build(tree: &mut Tree, p: &RunPage) -> Page {
    if p.results.is_some() || p.roadmap.is_some() || p.gift.is_some() || p.damage.is_some() || p.ready.is_some() || p.replay {
        return button_page(tree, p);
    }
    let selected = p.selected.min(p.entries.len().saturating_sub(1));
    if p.grid {
        return grid_page(tree, &GridSpec { title: p.title.clone(), slots: p.slots.clone(), cards: p.entries.clone(), selected, footer: p.footer.clone(), back_key: p.back_key.clone(), backdrop: true });
    }
    if p.list {
        let header = p.header.iter().enumerate().map(|(i, h)| (h.clone(), p.header_roles.get(i).copied().unwrap_or(theme::Role::Ink))).collect();
        return list_page(tree, &ListSpec { title: p.title.clone(), header, rows: p.entries.clone(), keypad: p.keypad.clone(), selected, footer: p.footer.clone(), back_key: p.back_key.clone(), backdrop: true });
    }
    card_page(tree, &CardSpec { title: p.title.clone(), header: p.header.clone(), header_roles: p.header_roles.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), backdrop: true, actions: p.actions.clone() })
}

fn button_page(tree: &mut Tree, p: &RunPage) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    if !p.replay && p.damage.is_none() && p.ready.is_none() {
        let dim = tree.add(Some(root), Kind::ColorRect);
        tree.full_rect(dim);
        tree.m(dim).color = theme::PANEL_DIM;
    }
    let margin = tree.add(Some(root), Kind::Margin([24.0, 24.0, 24.0, theme::PAGE_BOTTOM_MARGIN]));
    tree.full_rect(margin);
    let col = tree.add(Some(margin), Kind::VBox { sep: 12.0 });
    for h in &p.header {
        let panel = tree.add(Some(col), Kind::Panel);
        tree.m(panel).h_align = ui::layout::Align::Center;
        tree.label(panel, h, theme::Role::Gold);
    }
    let spacer = tree.add(Some(col), Kind::Control);
    tree.m(spacer).v_expand = true;
    let mut page = Page::new(root);
    let tiles = p.damage.is_some() || p.ready.is_some();
    let bar = tree.add(Some(col), Kind::HBox { sep: theme::GAP as f32 });
    if tiles {
        let n = p.entries.len() as f32;
        tree.m(bar).max_w = TILE_W * n + theme::GAP as f32 * (n - 1.0);
    } else {
        tree.m(bar).h_align = ui::layout::Align::Center;
    }
    let buttons: Vec<NodeId> = p
        .entries
        .iter()
        .map(|e| {
            let b = if tiles { action_tile(tree, bar, &e.title, tile_icon(&e.key), e.greyed) } else { back_button(tree, bar, &e.title) };
            page.key(b, &e.key);
            b
        })
        .collect();
    let enabled = |i: &usize| p.entries.get(*i).is_some_and(|e| !e.greyed);
    let first = Some(p.selected).filter(enabled).or_else(|| (0..buttons.len()).find(enabled)).map(|i| buttons[i]);
    Nav::attach(tree, root, Opts { first, has_back: false, no_grab: false, order: vec![buttons] });
    page
}

fn tile_icon(key: &str) -> &'static str {
    match key {
        "damage:upgrade" => "turbo",
        "damage:repair" => "repair",
        "go" => "race",
        crate::pages::ready::TUNE => "repair",
        _ => "generic",
    }
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("race"), Entry::new("garage", "Garage").icon("garage"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], header_roles: vec![theme::Role::Money], entries, ..Default::default() }).root
}

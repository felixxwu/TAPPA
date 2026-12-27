//! The rally-run screens (main, car pick, garage, stage cleared, draft, result): cards or a list, whose content the game supplies.

use super::common::{card_page, choice_card, frame, list_page, CardSpec, Entry, ListSpec, Page, Strip, PANEL_GAP};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::theme::Role;
use ui::{DrawList, FontMetrics, NodeId, Rect, Tree};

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
    pub finish: Option<super::finish::Finish>,
    pub replay: bool,
    pub strip: Option<Strip>,
    pub cells: Vec<(String, bool)>,
    pub list: bool,
    pub cards_centred: bool,
    pub slots: Vec<Entry>,
    pub slots_total: String,
    pub header_roles: Vec<Role>,
    pub footer: Vec<Entry>,
    pub actions: Vec<Entry>,
    pub reroll: Option<Entry>,
    pub deal: u64,
    pub reel: Vec<Entry>,
    pub gear: bool,
    pub next_weather: String,
}

impl RunPage {
    pub fn painted(&self) -> bool {
        self.results.is_some() || self.roadmap.is_some() || self.gift.is_some() || self.damage.is_some() || self.ready.is_some() || self.finish.is_some()
    }

    fn heading(&self) -> (String, Vec<(String, Role)>) {
        let stage = |n: usize, note: String| (format!("Stage {n}"), vec![(note, Role::Muted)]);
        if let Some(m) = &self.roadmap {
            stage(m.done + 1, format!("of {}", m.stages))
        } else if let Some(m) = &self.ready {
            stage(m.stage, "Ready".into())
        } else if let Some(m) = &self.results {
            stage(m.stage, "Cleared".into())
        } else if let Some(m) = &self.damage {
            stage(m.stage, "Damage".into())
        } else if let Some(m) = &self.gift {
            ("Victory".into(), vec![(m.beat.clone(), Role::Green)])
        } else {
            (String::new(), vec![])
        }
    }

    pub fn paint(&self, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
        if let Some(m) = &self.results {
            super::results::paint(m, t, area, font, out);
        }
        if let Some(m) = &self.gift {
            super::gift::paint(m, t, area, font, out);
        }
        if let Some(m) = &self.roadmap {
            super::roadmap::paint(m, t, area, font, out);
        }
        if let Some(m) = &self.damage {
            super::damage::paint(m, self.strip.map_or(m.stage, |s| s.stages), t, area, font, out);
        }
        if let Some(m) = &self.ready {
            super::ready::paint(m, t, area, font, out);
        }
        if let Some(m) = &self.finish {
            super::finish::paint(m, t, area, font, out);
        }
    }
}

pub fn build(tree: &mut Tree, p: &RunPage) -> Page {
    build_reels(tree, p, vec![])
}

pub fn build_reels(tree: &mut Tree, p: &RunPage, reels: Vec<Vec<Entry>>) -> Page {
    if p.painted() || p.replay {
        return button_page(tree, p);
    }
    let selected = p.selected.min(p.entries.len().saturating_sub(1));
    if p.list {
        let header = p.header.iter().enumerate().map(|(i, h)| (h.clone(), p.header_roles.get(i).copied().unwrap_or(Role::Ink))).collect();
        return list_page(tree, &ListSpec { title: p.title.clone(), header, rows: p.entries.clone(), cells: p.cells.clone(), keypad: p.keypad.clone(), slots: p.slots.clone(), slots_total: p.slots_total.clone(), selected, footer: p.footer.clone(), back_key: p.back_key.clone(), strip: p.strip, gear: p.gear, ..Default::default() });
    }
    card_page(tree, &CardSpec { title: p.title.clone(), header: p.header.clone(), header_roles: p.header_roles.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), actions: p.actions.clone(), under_cards: p.reroll.clone(), strip: p.strip, cards_centred: p.cards_centred, reels, gear: p.gear, next_weather: p.next_weather.clone() })
}

const CHOICES_STACK_BELOW: f32 = 640.0;

fn button_page(tree: &mut Tree, p: &RunPage) -> Page {
    let (title, notes) = p.heading();
    let f = frame(tree, &title, &notes, None, !p.replay && p.ready.is_none());
    let mut page = Page::new(f.root);
    let gear = p.gear.then(|| f.gear(tree, &mut page));
    f.next_weather(tree, &p.next_weather);
    let content = f.content(tree);
    let field = tree.add(Some(content), Kind::Control);
    tree.m(field).v_expand = true;
    page.area = Some(field);
    let choices: Vec<NodeId> = if p.damage.is_some() {
        let row = tree.add(Some(content), Kind::Split { sep: PANEL_GAP, stack_below: CHOICES_STACK_BELOW });
        p.entries.iter().map(|e| choice_card(tree, &mut page, row, e)).collect()
    } else {
        vec![]
    };
    let (order, first) = if p.damage.is_some() {
        let enabled = |i: &usize| p.entries.get(*i).is_some_and(|e| !e.greyed);
        let first = Some(p.selected).filter(enabled).or_else(|| (0..choices.len()).find(enabled)).map(|i| choices[i]);
        (choices, first)
    } else {
        let (main, lesser) = p.entries.split_at(p.entries.len().min(1));
        let main: Vec<Entry> = main.iter().cloned().map(Entry::main).collect();
        let order = f.actions(tree, &mut page, lesser, &main, !p.replay);
        let first = order.iter().rev().copied().find(|&b| !tree.n(b).disabled());
        (order, first)
    };
    Nav::attach(tree, f.root, Opts { first, has_back: false, no_grab: false, order: gear.map(|g| vec![g]).into_iter().chain([order]).collect(), landing: first });
    page
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("race"), Entry::new("garage", "Garage").icon("garage"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], header_roles: vec![Role::Money], entries, ..Default::default() }).root
}

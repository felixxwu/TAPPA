//! The rally-run screens (main, car pick, garage, stage cleared, upgrades, result): cards or a list, whose content the game supplies.

use super::common::{card_page, frame, list_page, CardSpec, Entry, ListSpec, Page, Strip};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::theme::Role;
use ui::{DrawList, FontMetrics, NodeId, Rect, Tree};

#[derive(Clone, Debug, Default)]
pub struct RunPage {
    pub id: String,
    pub title: String,
    pub narrow_heading: Option<(String, String)>,
    pub header: Vec<String>,
    pub tickets: Option<String>,
    pub entries: Vec<Entry>,
    pub keypad: Vec<Vec<Entry>>,
    pub selected: usize,
    pub back_key: Option<String>,
    pub results: Option<super::results::Results>,
    pub confirm: Option<super::confirm::ConfirmSpec>,
    pub gift: Option<super::gift::Gift>,
    pub roadmap: Option<super::roadmap::Roadmap>,
    pub ready: Option<super::ready::Ready>,
    pub finish: Option<super::finish::Finish>,
    pub replay: bool,
    pub intro: Option<super::intro::Intro>,
    pub strip: Option<Strip>,
    pub cells: Vec<(String, bool)>,
    pub list: bool,
    pub cards_centred: bool,
    pub slots: Vec<Entry>,
    pub slots_pi: String,
    pub slots_total: String,
    pub slots_note: Option<(String, Role)>,
    pub header_roles: Vec<Role>,
    pub footer: Vec<Entry>,
    pub actions: Vec<Entry>,
    pub gear: bool,
    pub next_weather: String,
    pub left_actions: Vec<Entry>,
    pub under_cards: Vec<Entry>,
    pub deal: u64,
    pub reel: Vec<Entry>,
}

impl RunPage {
    pub fn painted(&self) -> bool {
        self.results.is_some() || self.roadmap.is_some() || self.gift.is_some() || self.ready.is_some() || self.finish.is_some() || self.intro.is_some()
    }

    pub fn flying(&self) -> bool {
        self.intro.as_ref().is_some_and(super::intro::Intro::flying)
    }

    fn heading(&self) -> (String, Vec<(String, Role)>) {
        let stage = |n: usize, note: String| (format!("Stage {n}"), vec![(note, Role::Muted)]);
        if let Some(m) = &self.roadmap {
            let (title, mut notes) = stage(m.done + 1, format!("of {}", m.stages));
            notes.extend(m.is_race().then(|| ("Lap race".into(), Role::Red)));
            (title, notes)
        } else if let Some(m) = &self.ready {
            stage(m.stage, "Ready".into())
        } else if let Some(m) = &self.results {
            let (title, mut notes) = stage(m.stage, "Cleared".into());
            notes.extend(m.tickets.as_ref().map(|t| (super::tickets::count_text(t.won()), Role::Gold)));
            (title, notes)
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
        if let Some(m) = &self.intro {
            super::intro::paint(m, t, area, font, out);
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
    let mut p = std::borrow::Cow::Borrowed(p);
    if let Some((title, note)) = p.narrow_heading.clone().filter(|_| tree.narrow) {
        let own = p.to_mut();
        own.title = title;
        match own.header.first_mut() {
            Some(first) => *first = format!("{note}\n{first}"),
            None => own.header.push(note),
        }
    }
    let p = p.as_ref();
    if p.list {
        let header = p.header.iter().enumerate().map(|(i, h)| (h.clone(), p.header_roles.get(i).copied().unwrap_or(Role::Ink))).collect();
        return list_page(tree, &ListSpec { title: p.title.clone(), header, rows: p.entries.clone(), cells: p.cells.clone(), keypad: p.keypad.clone(), slots: p.slots.clone(), slots_pi: p.slots_pi.clone(), slots_total: p.slots_total.clone(), slots_note: p.slots_note.clone(), selected, footer: p.footer.clone(), back_key: p.back_key.clone(), strip: p.strip, gear: p.gear, ..Default::default() });
    }
    card_page(tree, &CardSpec { title: p.title.clone(), tickets: p.tickets.clone(), header: p.header.clone(), header_roles: p.header_roles.clone(), entries: p.entries.clone(), selected, back: p.back_key.as_ref().map(|_| "< Back".into()), back_key: p.back_key.clone(), actions: p.actions.clone(), strip: p.strip, cards_centred: p.cards_centred, gear: p.gear, next_weather: p.next_weather.clone(), left_actions: p.left_actions.clone(), under_cards: p.under_cards.clone(), reels })
}

fn button_page(tree: &mut Tree, p: &RunPage) -> Page {
    let (title, notes) = p.heading();
    let f = frame(tree, &title, &notes, None, !p.replay && !p.flying() && p.ready.is_none());
    let mut page = Page::new(f.root);
    if p.intro.is_some() {
        page.back_key = p.back_key.clone();
    }
    let gear = p.gear.then(|| f.gear(tree, &mut page));
    f.next_weather(tree, &p.next_weather);
    let content = f.content(tree);
    let field = tree.add(Some(content), Kind::Control);
    tree.m(field).v_expand = true;
    page.area = Some(field);
    let (main, lesser) = p.entries.split_at(p.entries.len().min(1));
    let main: Vec<Entry> = main.iter().cloned().map(Entry::main).collect();
    let order = f.actions(tree, &mut page, lesser, &main, !p.replay && !p.flying());
    let first = order.iter().rev().copied().find(|&b| !tree.n(b).disabled());
    Nav::attach(tree, f.root, Opts { first, has_back: p.intro.is_some(), no_grab: false, order: gear.map(|g| vec![g]).into_iter().chain([order]).collect(), landing: first });
    page
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let entries = vec![Entry::new("start", "Start run").icon("race"), Entry::new("garage", "Garage").icon("garage"), Entry::new("stats", "Stats").icon("stats"), Entry::new("settings", "Settings").icon("settings")];
    build(tree, &RunPage { title: "Rally".into(), header: vec!["£0".into()], header_roles: vec![Role::Money], entries, ..Default::default() }).root
}

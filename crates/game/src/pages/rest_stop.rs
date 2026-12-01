//! The rest-stop shop at an obelisk: shop, upgrades, tires, engine swaps and drivetrain as card pages, and where Back goes.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Tune,
    Shop,
    Upgrades,
    Tires,
    Engines,
    Drivetrains,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Upgrade,
    Tire,
    Drivetrain,
}

#[derive(Clone, Debug)]
pub struct PartRow {
    pub kind: PartKind,
    pub title: String,
    pub desc: String,
    pub on: bool,
}

#[derive(Clone, Debug)]
pub struct EngineRow {
    pub id: String,
    pub car_name: String,
    pub engine_name: String,
    pub fitted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RestStopModel {
    pub header: String,
    pub parts: Vec<PartRow>,
    pub engines: Vec<EngineRow>,
}

/// Where Back goes: out of the stop when the page is the one it opened on, else up to the shop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackTo {
    Close,
    Show(View),
}

pub fn back_target(view: View, root: View) -> BackTo {
    if view == root {
        BackTo::Close
    } else {
        BackTo::Show(View::Shop)
    }
}

fn applied(m: &RestStopModel, kind: PartKind) -> String {
    format!("{} applied", m.parts.iter().filter(|p| p.kind == kind && p.on).count())
}

pub fn spec(view: View, m: &RestStopModel, selected: usize) -> CardSpec {
    let (title, entries): (&str, Vec<Entry>) = match view {
        View::Shop => {
            let mut e = vec![
                Entry::new("view:upgrades", "Upgrades").icon("parts").sub(&applied(m, PartKind::Upgrade)),
                Entry::new("view:tires", "Tires").icon("tire").sub(&applied(m, PartKind::Tire)),
            ];
            if !m.engines.is_empty() {
                e.push(Entry::new("view:engines", "Engine swaps").icon("engine_swap"));
            }
            e.push(Entry::new("view:drivetrains", "Drivetrain").icon("drivetrain").sub(&applied(m, PartKind::Drivetrain)));
            ("Shop", e)
        }
        View::Upgrades => ("Upgrades", part_entries(m, PartKind::Upgrade, false)),
        View::Tires => ("Tires", part_entries(m, PartKind::Tire, true)),
        View::Drivetrains => ("Drivetrain", part_entries(m, PartKind::Drivetrain, false)),
        View::Engines => {
            let e = m
                .engines
                .iter()
                .map(|r| {
                    let key = if r.fitted { String::new() } else { format!("fit:{}", r.id) };
                    let e = Entry::new(&key, &r.car_name).desc(&r.engine_name).car(&r.id);
                    if r.fitted { e.extra("Fitted", false) } else { e }
                })
                .collect();
            ("Engine swaps", e)
        }
        View::Tune => ("Tune car", vec![]),
    };
    let header = if m.header.is_empty() { vec![] } else { vec![m.header.clone()] };
    CardSpec { title: title.into(), header, entries, selected, back: Some("< Back".into()), back_key: Some("back".into()), ..Default::default() }
}

fn part_entries(m: &RestStopModel, kind: PartKind, stock_first: bool) -> Vec<Entry> {
    let mut e = vec![];
    if stock_first {
        let none_on = !m.parts.iter().any(|p| p.kind == PartKind::Tire && p.on);
        e.push(Entry::new(if none_on { "" } else { "stock_tires" }, "Stock tires").icon("tire").desc("What it came with.").extra(if none_on { "On" } else { "Off" }, !none_on));
    }
    for (i, p) in m.parts.iter().enumerate().filter(|(_, p)| p.kind == kind) {
        e.push(Entry::new(&format!("toggle:{i}"), &p.title).desc(&p.desc).extra(if p.on { "On" } else { "Off" }, !p.on));
    }
    if e.is_empty() {
        e.push(Entry::new("", "No parts yet").icon("stash").sub("Buy some at a shop"));
    }
    e
}

pub fn build(tree: &mut Tree, view: View, m: &RestStopModel, selected: usize) -> Page {
    card_page(tree, &spec(view, m, selected))
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let m = RestStopModel {
        header: "Honcho Actus · 780 kg · 46 hp · AWD · 950 health".into(),
        parts: vec![PartRow { kind: PartKind::Upgrade, title: "Turbo".into(), desc: "Small".into(), on: true }],
        engines: vec![EngineRow { id: "a".into(), car_name: "Actus".into(), engine_name: "Stock engine".into(), fitted: false }],
    };
    build(tree, View::Shop, &m, 0).root
}

pub fn default_build_upgrades(tree: &mut Tree) -> NodeId {
    let m = RestStopModel {
        parts: vec![PartRow { kind: PartKind::Upgrade, title: "Turbo".into(), desc: "Small".into(), on: false }],
        ..Default::default()
    };
    build(tree, View::Upgrades, &m, 0).root
}

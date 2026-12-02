//! The garage car list: the cars the player owns as cards, with a stats line each.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

#[derive(Clone, Debug)]
pub struct CarRow {
    pub key: String,
    /// The catalogue id of the car, which the card draws in 3D.
    pub id: String,
    pub name: String,
    pub hp: f32,
    pub mass: f32,
    pub drive: String,
    pub current: bool,
    /// Can't be switched to, because cargo is aboard the driven car.
    pub locked: bool,
}

pub fn stats_line(hp: f32, mass: f32, drive: &str) -> String {
    format!("{} hp · {} kg · {}", hp.round() as i64, mass.round() as i64, drive)
}

pub fn build(tree: &mut Tree, cars: &[CarRow]) -> Page {
    let selected = cars.iter().position(|c| c.current).unwrap_or(0);
    let entries = cars
        .iter()
        .map(|c| {
            let e = Entry::new(&c.key, &c.name).icon("car").car(&c.id).sub(&stats_line(c.hp, c.mass, &c.drive));
            match (c.current, c.locked) {
                (true, _) => e.extra("Driving", false),
                (_, true) => e.extra("On a delivery", true).greyed(),
                _ => e,
            }
        })
        .collect();
    card_page(tree, &CardSpec { title: "Garage".into(), entries, selected, back: Some("< Back".into()), back_key: Some("back".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let cars = [CarRow { key: "car:0".into(), id: "actus".into(), name: "Actus".into(), hp: 46.0, mass: 780.0, drive: "AWD".into(), current: true, locked: false }];
    build(tree, &cars).root
}

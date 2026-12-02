//! A shop's stock page (`LevelView.open_store`): a card per car or part with its price, and the buy that spends `Profile.money`.

use super::common::{card_page, CardSpec, Entry, Page};
use super::confirm::{Action, ConfirmSpec};
use crate::profile::Profile;
use crate::Game;
use serde_json::{json, Value};
use ui::{NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Car,
    Part,
    /// A shop's free "fit an owned car's engine" card; it opens the engine page instead of buying.
    EngineSwap,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoreRow {
    pub item: Item,
    pub id: String,
    pub name: String,
    pub sub: String,
    pub price: i64,
    pub owned: bool,
    pub driving: bool,
    /// Can't be bought (the subtitle says why); its card is greyed out.
    pub blocked: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoreModel {
    pub shop: usize,
    pub title: String,
    pub money: i64,
    pub rows: Vec<StoreRow>,
    /// The player owns a car; until then the shop has no way out (the shell reopens it), so no button leaves it.
    pub has_car: bool,
}

/// "gravel" tires and "rwd" kits get readable names; any other part id is shown capitalised (the boost labels are not ported).
pub fn part_name(id: &str) -> String {
    let cap = |s: &str| {
        let s = s.replace('_', " ");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    };
    match id.split_once(':') {
        Some(("tire", k)) => format!("{} tires", cap(k)),
        Some(("drivetrain", m)) => format!("{} kit", m.to_uppercase()),
        _ => cap(id),
    }
}

pub fn part_icon(id: &str) -> &'static str {
    match id.split_once(':') {
        Some(("tire", _)) => "tire",
        Some(("drivetrain", _)) => "drivetrain",
        _ => "parts",
    }
}

pub fn spec(m: &StoreModel, selected: usize) -> CardSpec {
    let mut entries: Vec<Entry> = m
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if r.item == Item::EngineSwap {
                return Entry::new("engine", &r.name).icon("engine_swap").sub(&r.sub);
            }
            let key = if r.owned || r.blocked { String::new() } else { format!("buy:{i}") };
            let icon = if r.item == Item::Car { "car" } else { part_icon(&r.id) };
            let mut e = Entry::new(&key, &r.name).icon(icon).desc(&format!("£{}", r.price)).sub(&r.sub);
            if r.item == Item::Car {
                e = e.car(&r.id);
            }
            if r.blocked {
                e = e.greyed();
            }
            match (r.owned, r.driving) {
                (true, true) => e.extra("Driving", false),
                (true, false) => e.extra("Owned", false),
                _ => e,
            }
        })
        .collect();
    let header = if entries.is_empty() { vec![] } else { vec![format!("£{}", m.money)] };
    if entries.is_empty() {
        entries.push(Entry::new("", "Nothing for sale").icon("stash"));
    }
    CardSpec { title: m.title.clone(), header, entries, selected, back: m.has_car.then(|| "Drive".into()), back_key: m.has_car.then(|| "back".into()), ..Default::default() }
}

pub fn build(tree: &mut Tree, m: &StoreModel, selected: usize) -> Page {
    card_page(tree, &spec(m, selected))
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let row = |item, id: &str, name: &str, owned| StoreRow { item, id: id.into(), name: name.into(), sub: String::new(), price: 500, owned, driving: false, blocked: false };
    let m = StoreModel {
        shop: 0,
        title: "Shop".into(),
        money: 1000,
        rows: vec![row(Item::Car, "a", "Actus", false), row(Item::Part, "tire:gravel", "Gravel tires", false), row(Item::Part, "turbo", "Turbo", true)],
        has_car: true,
    };
    build(tree, &m, 0).root
}

/// The confirm popup for a row: "Can't afford it" when `money` is short, else a No / Yes (default Yes) buy question.
pub fn confirm_spec(r: &StoreRow, money: i64) -> ConfirmSpec {
    if money < r.price {
        return super::confirm::cant_afford(r.price, money);
    }
    ConfirmSpec {
        title: format!("Buy {} for £{}?", r.name, r.price),
        body: format!("You have £{money}."),
        actions: vec![Action::new("No", "no"), Action::new("Yes", "buy_yes")],
        default_index: 1,
        back_index: 0,
    }
}

fn has_part(profile: &Profile, car_id: &str, id: &str) -> bool {
    profile.parts.get(car_id).and_then(Value::as_array).is_some_and(|a| a.iter().any(|p| p.as_str() == Some(id)))
}

pub fn owns_car(profile: &Profile, id: &str) -> bool {
    profile.cars.iter().any(|c| c.as_str() == Some(id))
}

/// Shop `shop`'s stock from the level file: cars the catalogue (`car_name`) knows, and parts, each marked owned or driving by `profile`.
pub fn model(level: &Value, shop: usize, profile: &Profile, car_id: &str, car_name: &dyn Fn(&str) -> Option<String>) -> Option<StoreModel> {
    let s = level["shops"].get(shop)?;
    let mut rows = vec![];
    for it in s["stock"].as_array().into_iter().flatten() {
        let price = it["price"].as_i64().unwrap_or(0);
        if let Some(id) = it["car"].as_str() {
            let Some(name) = car_name(id) else { continue };
            let owned = owns_car(profile, id);
            rows.push(StoreRow { item: Item::Car, id: id.into(), name, sub: String::new(), price, owned, driving: owned && id == car_id, blocked: false });
        } else if it["engine_swap"].as_bool() == Some(true) {
            rows.push(StoreRow { item: Item::EngineSwap, id: String::new(), name: "Engine swap".into(), sub: "Fit an owned car's engine.".into(), price: 0, owned: false, driving: false, blocked: false });
        } else if let Some(id) = it["part"].as_str() {
            rows.push(StoreRow { item: Item::Part, id: id.into(), name: part_name(id), sub: String::new(), price, owned: has_part(profile, car_id, id), driving: false, blocked: false });
        }
    }
    Some(StoreModel { shop, title: s["name"].as_str().unwrap_or("Shop").into(), money: profile.money, rows, has_car: !profile.cars.is_empty() })
}

/// The shop's page for the running game: catalogue names and blurbs, tires and kits only for what the driven car can take, and why a part is no use to it. The engine swap needs a car and the shop pulled up at (not `remote`, from the map).
pub fn model_for(game: &Game, shop: usize, remote: bool) -> Option<StoreModel> {
    let car_id = crate::fitting::car_id(game);
    let cat = &game.catalogue;
    let name = |id: &str| config::Catalogue::by_id(&cat.cars, id).map(|c| c.get("name").and_then(|n| n.as_str()).unwrap_or(id).to_string());
    let mut m = model(&game.level.as_ref()?.json, shop, &game.profile, &car_id, &name)?;
    let swap_ok = !remote && !game.profile.cars.is_empty();
    m.rows.retain(|r| r.item != Item::EngineSwap || swap_ok);
    let pool: Vec<String> = crate::fitting::parts_for(cat, &car_id).iter().filter_map(|p| p["id"].as_str().map(String::from)).collect();
    m.rows.retain(|r| r.item == Item::Car || car_id.is_empty() || !(r.id.starts_with("tire:") || r.id.starts_with("drivetrain:")) || pool.contains(&r.id));
    for r in m.rows.iter_mut().filter(|r| r.item == Item::Part) {
        (r.name, r.sub) = crate::fitting::part_label(cat, &r.id);
        let why = part_block(game, &car_id, &r.id);
        if !why.is_empty() {
            r.sub = why;
            r.blocked = true;
        }
    }
    Some(m)
}

/// Why part `id` can't be bought for the driven car right now, or "" when it can. Before the first car there is nothing to fit it to.
fn part_block(game: &Game, car_id: &str, id: &str) -> String {
    if game.profile.cars.is_empty() {
        return "No car yet".into();
    }
    crate::fitting::block_reason(&game.catalogue, &json!({"model_id": car_id}), &json!({"id": id}))
}

/// Buys `r` for the running game: spends, then applies it the way `_got_car` / `_got_part` do (the first car bought is driven; a part for the driven car goes on).
pub fn buy_in_game(game: &mut Game, r: &StoreRow) -> bool {
    let car_id = crate::fitting::car_id(game);
    if r.item == Item::EngineSwap {
        return false;
    }
    if r.item == Item::Part && !part_block(game, &car_id, &r.id).is_empty() {
        return false;
    }
    let first = game.profile.cars.is_empty();
    if !buy(&mut game.profile, r, &car_id) {
        return false;
    }
    match r.item {
        Item::Car if first => {
            crate::fitting::drive(game, &r.id);
            game.tutor_first_car();
        }
        Item::Part => crate::fitting::got_part(game, &r.id),
        Item::Car | Item::EngineSwap => {}
    }
    true
}

/// `_confirm_spend` then `_got_car` / `_got_part`: spends the price and unlocks the item (a part for `car_id`); false and nothing changed when already owned or too dear.
pub fn buy(profile: &mut Profile, r: &StoreRow, car_id: &str) -> bool {
    let owned = match r.item {
        Item::Car => owns_car(profile, &r.id),
        Item::Part => has_part(profile, car_id, &r.id),
        Item::EngineSwap => return false,
    };
    if owned || profile.money < r.price {
        return false;
    }
    profile.money -= r.price;
    match r.item {
        Item::Car => profile.cars.push(json!(r.id)),
        Item::EngineSwap => {}
        Item::Part => {
            if !profile.parts.is_object() {
                profile.parts = json!({});
            }
            let list = &mut profile.parts[car_id];
            match list.as_array_mut() {
                Some(a) => a.push(json!(r.id)),
                None => *list = json!([r.id]),
            }
        }
    }
    true
}

/// The parts bought for `car_id`, in the order they were bought.
pub fn bought_parts(profile: &Profile, car_id: &str) -> Vec<String> {
    profile.parts.get(car_id).and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect()
}

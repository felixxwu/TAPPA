//! Farming's seed loop: each crop's seed is sold at one delivery point, is driven back to the farm, and is planted in the plot it was bought for.

use super::deliveries;
use crate::Game;
use gdcompat::streams::make_stream;
use models::crops::CROPS;
use serde_json::{json, Value};

const SEED_KG: f64 = 8.0;

/// Seconds from sowing to fully grown, in `kinds` order.
const GROW_S: [f64; 6] = [180.0, 240.0, 210.0, 150.0, 300.0, 270.0];

fn grow_s(crop: &str) -> f64 {
    kinds().iter().position(|c| *c == crop).map_or(0.0, |i| GROW_S[i])
}

/// Pounds a grown crop sells for, in `kinds` order.
const SELL_GBP: [i64; 6] = [2500, 3500, 3000, 2000, 4500, 4000];
const HARVEST_KG: f64 = 60.0;
/// How many delivery points offer to buy a harvest.
const BUYERS: usize = 3;

pub fn sell_price(crop: &str) -> i64 {
    kinds().iter().position(|c| *c == crop).map_or(0, |i| SELL_GBP[i])
}

/// Where a sown plot has got to.
#[derive(Debug, PartialEq)]
pub struct Sown<'a> {
    pub crop: &'a str,
    /// Seconds until it is fully grown; 0 once it is.
    pub left_s: f64,
}

/// The crops that come as seed: `CROPS` without its "Empty" and "Seeded" states.
pub fn kinds() -> &'static [&'static str] {
    &CROPS[..CROPS.len() - 2]
}

/// One place to buy seed: which crop, where, and the road line from there to the farm.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub crop: &'static str,
    pub from: String,
    pub at: [f32; 2],
    pub line: Vec<[f32; 2]>,
}

/// Gives every crop without a valid delivery point a random one no other crop has; `moved` is the crop that just sold, which must not stay put.
pub fn assign(sources: &mut Value, points: &[String], seed: i64, moved: Option<&str>) {
    if !sources.is_object() {
        *sources = json!({});
    }
    for (n, crop) in kinds().iter().enumerate() {
        let old = sources[*crop].as_str().map(str::to_string);
        if moved != Some(*crop) && old.as_ref().is_some_and(|o| points.contains(o)) {
            continue;
        }
        let free: Vec<&String> = points.iter().filter(|p| !kinds().iter().any(|c| sources[*c].as_str() == Some(p.as_str()))).collect();
        if let Some(p) = free.get(make_stream(seed, "seeds", n as i64).randi() as usize % free.len().max(1)) {
            sources[*crop] = json!(p);
        }
    }
}

fn spot(v: &Value) -> [f32; 2] {
    [v["x"].as_f64().unwrap_or(0.0) as f32, v["z"].as_f64().unwrap_or(0.0) as f32]
}

impl Game {
    fn seed_state(&mut self, moved: Option<&str>) {
        if !self.farm.is_object() {
            self.farm = json!({});
        }
        let seed = self.systems.weather_seed.wrapping_add(self.farm["sold"].as_i64().unwrap_or(0));
        assign(&mut self.farm["sources"], &self.systems.names, seed, moved);
    }

    /// Whether level plot `plot` has nothing growing in it.
    pub fn plot_is_empty(&self, plot: usize) -> bool {
        let authored = self.level.as_ref().and_then(|l| l.json["plots"][plot]["crop"].as_str());
        authored == Some("Empty") && self.farm["planted"][plot.to_string()].is_null()
    }

    /// What has been sown in level plot `plot`, if anything.
    pub fn sown(&self, plot: usize) -> Option<Sown<'_>> {
        let p = &self.farm["planted"][plot.to_string()];
        // A bare crop name is a save from before crops took time, so it counts as grown.
        let crop = p["crop"].as_str().or_else(|| p.as_str())?;
        Some(Sown { crop, left_s: (grow_s(crop) - (self.now_s - p["at"].as_f64().unwrap_or(0.0))).max(0.0) })
    }

    /// Brings everything sown `secs` closer to grown.
    pub fn skip_growth(&mut self, secs: f64) {
        for p in self.farm["planted"].as_object_mut().into_iter().flatten().map(|(_, p)| p) {
            if let Some(at) = p["at"].as_f64() {
                p["at"] = json!(at - secs);
            }
        }
    }

    /// The crop state level plot `plot` should be drawn in, when a seed has changed it from the level's.
    pub fn plot_look(&self, plot: usize) -> Option<&str> {
        self.sown(plot).map(|s| if s.left_s > 0.0 { "Seeded" } else { s.crop })
    }

    /// The words over level plot `plot` in the farm view: its crop, and the time left while it grows.
    pub fn plot_label(&self, plot: usize) -> String {
        match self.sown(plot) {
            Some(s) if s.left_s > 0.0 => {
                let left = s.left_s.ceil() as u64;
                format!("{} {}:{:02}", s.crop, left / 60, left % 60)
            }
            Some(s) => format!("{} - ready to sell", s.crop),
            None => self.level.as_ref().and_then(|l| l.json["plots"][plot]["crop"].as_str()).unwrap_or(CROPS[0]).to_string(),
        }
    }

    fn offer(&mut self, farm: usize, crop: &'static str, from: &str) -> Option<Offer> {
        let level = self.level.as_ref()?;
        let to = spot(&level.json["farmSites"][farm]);
        let at = spot(level.json["teleports"].as_array()?.iter().find(|t| t["name"] == from)?);
        let line = self.streamer.as_ref().map_or_else(Vec::new, |s| {
            let roads = &s.terrain.bake.roads;
            deliveries::route(roads, self.systems.graph.get_or_insert_with(|| deliveries::graph(roads)), at, to)
        });
        Some(Offer { crop, from: from.to_string(), at, line })
    }

    /// The delivery points that will buy `crop` from farm site `farm`; they change with every crop traded.
    pub fn buyers(&mut self, farm: usize, crop: &str) -> Vec<Offer> {
        let Some(&crop) = kinds().iter().find(|c| **c == crop) else { return Vec::new() };
        let mut names = self.systems.names.clone();
        let mut rng = make_stream(self.systems.weather_seed.wrapping_add(self.farm["sold"].as_i64().unwrap_or(0)), crop, farm as i64);
        let picked: Vec<String> = (0..BUYERS.min(names.len())).map(|_| names.swap_remove(rng.randi() as usize % names.len())).collect();
        picked.iter().filter_map(|n| self.offer(farm, crop, n)).collect()
    }

    /// Harvests plot `plot` and starts the drive from farm site `farm` to the buyer.
    pub fn sell_crop(&mut self, farm: usize, plot: usize, offer: &Offer) {
        if !self.sown(plot).is_some_and(|s| s.left_s == 0.0 && s.crop == offer.crop) {
            return;
        }
        let Some(name) = self.level.as_ref().and_then(|l| l.json["farmSites"][farm]["name"].as_str()).map(str::to_string) else { return };
        if let Some(planted) = self.farm["planted"].as_object_mut() {
            planted.remove(&plot.to_string());
        }
        self.farm["sold"] = json!(self.farm["sold"].as_i64().unwrap_or(0) + 1);
        self.trace_state.delivery = json!({
            "from": name, "to": offer.from, "cargo": offer.crop, "kg": HARVEST_KG, "cargo_hp": 100.0, "pay": sell_price(offer.crop),
        });
    }

    /// Where each seed can be bought for farm site `farm`, with the shortest road from there to it.
    pub fn seed_offers(&mut self, farm: usize) -> Vec<Offer> {
        self.seed_state(None);
        let sources: Vec<(&'static str, String)> = kinds().iter().filter_map(|&c| Some((c, self.farm["sources"][c].as_str()?.to_string()))).collect();
        sources.iter().filter_map(|(crop, from)| self.offer(farm, crop, from)).collect()
    }

    /// Teleports to the seller and starts the drive back to farm site `farm` with the seed for plot `plot`.
    pub fn buy_seed(&mut self, farm: usize, plot: usize, offer: &Offer) {
        let Some(name) = self.level.as_ref().and_then(|l| l.json["farmSites"][farm]["name"].as_str()).map(str::to_string) else { return };
        self.trace_state.delivery = json!({});
        self.place_car_on([offer.at[0] as f64, offer.at[1] as f64]);
        self.trace_state.delivery = json!({
            "from": offer.from, "to": name, "cargo": format!("{} seeds", offer.crop), "kg": SEED_KG, "cargo_hp": 100.0, "pay": 0,
            "seed": { "farm": farm, "plot": plot, "crop": offer.crop },
        });
    }

    /// Plants the seed aboard once the car is back at its farm, and moves that crop's seller elsewhere.
    pub(crate) fn check_seed_delivery(&mut self) {
        let seed = self.trace_state.delivery["seed"].clone();
        if self.near(&self.systems.farm_points).map(|i| i as u64) != seed["farm"].as_u64() {
            return;
        }
        let (Some(plot), Some(crop)) = (seed["plot"].as_u64(), seed["crop"].as_str()) else { return };
        self.trace_state.delivery = json!({});
        self.seed_state(None);
        if !self.farm["planted"].is_object() {
            self.farm["planted"] = json!({});
        }
        self.farm["planted"][plot.to_string()] = json!({ "crop": crop, "at": self.now_s });
        self.farm["sold"] = json!(self.farm["sold"].as_i64().unwrap_or(0) + 1);
        self.seed_state(Some(crop));
        self.systems.planted_at = seed["farm"].as_u64().map(|f| f as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_seed_takes_some_time_to_grow() {
        assert!(kinds().iter().all(|c| grow_s(c) > 0.0));
    }

    #[test]
    fn each_crop_gets_its_own_point_and_only_the_sold_one_moves() {
        let points: Vec<String> = (0..10).map(|i| format!("p{i}")).collect();
        let mut sources = Value::Null;
        assign(&mut sources, &points, 5, None);
        let all = |s: &Value| kinds().iter().map(|c| s[*c].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let first = all(&sources);
        assert_eq!(first.iter().collect::<std::collections::HashSet<_>>().len(), kinds().len());
        assign(&mut sources, &points, 6, Some(kinds()[2]));
        let second = all(&sources);
        for i in 0..first.len() {
            assert_eq!(first[i] != second[i], i == 2, "crop {i}");
        }
    }
}

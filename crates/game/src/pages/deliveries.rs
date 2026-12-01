//! The delivery job lists: every job from the points found so far, or the jobs on offer at one point.

use super::common::{card_page, CardSpec, Entry, Page};
use crate::hud::discovery::Discovery;
use crate::world_systems::deliveries::key;
use crate::Game;
use ui::{NodeId, Tree};

#[derive(Clone, Debug)]
pub struct Job {
    pub key: String,
    pub cargo: String,
    pub pay: i64,
    pub km: f32,
    pub kg: i64,
    pub driving: bool,
}

pub fn entry(j: &Job) -> Entry {
    Entry::new(&j.key, &j.cargo).desc(&format!("£{}", j.pay)).sub(&format!("{:.1} km · {} kg", j.km, j.kg)).extra(if j.driving { "Driving" } else { "" }, false)
}

/// The map's page lists every known job and says what to do when there are none; a point's page is the same list without that hint.
pub fn build(tree: &mut Tree, title: &str, jobs: &[Job], hint_when_empty: bool) -> Page {
    let header = if jobs.is_empty() && hint_when_empty { vec!["Find teleport points to see their deliveries".to_string()] } else { vec![] };
    card_page(tree, &CardSpec { title: title.into(), header, entries: jobs.iter().map(entry).collect(), back: Some("< Back".into()), back_key: Some("back".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let jobs = [Job { key: "job:0".into(), cargo: "Timber".into(), pay: 120, km: 2.4, kg: 300, driving: false }];
    build(tree, "All Delivery Jobs", &jobs, true).root
}

/// A job and where it comes from in the level's teleport list, so picking it can start it.
#[derive(Clone, Debug)]
pub struct Row {
    pub job: Job,
    pub teleport: usize,
    pub delivery: usize,
}

/// The jobs not yet done at teleport point `at` alone, in the level's order.
pub fn rows_at(game: &mut Game, at: usize) -> Vec<Row> {
    let Some(t) = game.level.as_ref().and_then(|l| l.json["teleports"].get(at).cloned()) else { return vec![] };
    let driving = game.trace_state.delivery["key"].clone();
    let mut out = vec![];
    for (di, m) in t["deliveries"].as_array().into_iter().flatten().enumerate() {
        let k = key(&t, m);
        if game.trace_state.done.iter().any(|d| d.as_str() == Some(&k)) {
            continue;
        }
        let info = game.delivery_info(&t, m);
        let job = Job { key: format!("job:{}", out.len()), cargo: info["cargo"].as_str().unwrap_or("").into(), pay: info["pay"].as_i64().unwrap_or(0), km: info["km"].as_f64().unwrap_or(0.0) as f32, kg: info["kg"].as_f64().unwrap_or(0.0) as i64, driving: driving.as_str() == Some(&k) };
        out.push(Row { job, teleport: at, delivery: di });
    }
    out.sort_by(|a, b| a.job.km.total_cmp(&b.job.km));
    for (i, r) in out.iter_mut().enumerate() {
        r.job.key = format!("job:{i}");
    }
    out
}

/// The jobs not yet done from the teleport points found so far; those ending at a point not found yet come first, shortest first.
pub fn rows(game: &mut Game, disc: &Discovery) -> Vec<Row> {
    let Some(points) = game.level.as_ref().and_then(|l| l.json["teleports"].as_array().cloned()) else { return vec![] };
    let at = |t: &serde_json::Value| [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32];
    let known = |name: &serde_json::Value| points.iter().any(|p| p["name"] == *name && disc.shown(at(p)) > 0.0);
    let driving = game.trace_state.delivery["key"].clone();
    let (mut fresh, mut seen) = (vec![], vec![]);
    for (ti, t) in points.iter().enumerate().filter(|(_, t)| disc.shown(at(t)) > 0.0) {
        for (di, m) in t["deliveries"].as_array().into_iter().flatten().enumerate() {
            let k = key(t, m);
            if game.trace_state.done.iter().any(|d| d.as_str() == Some(&k)) {
                continue;
            }
            let info = game.delivery_info(t, m);
            let job = Job { key: String::new(), cargo: info["cargo"].as_str().unwrap_or("").into(), pay: info["pay"].as_i64().unwrap_or(0), km: info["km"].as_f64().unwrap_or(0.0) as f32, kg: info["kg"].as_f64().unwrap_or(0.0) as i64, driving: driving.as_str() == Some(&k) };
            (if known(&m["to"]) { &mut seen } else { &mut fresh }).push(Row { job, teleport: ti, delivery: di });
        }
    }
    fresh.sort_by(|a, b| a.job.km.total_cmp(&b.job.km));
    fresh.extend(seen);
    for (i, r) in fresh.iter_mut().enumerate() {
        r.job.key = format!("job:{i}");
    }
    fresh
}

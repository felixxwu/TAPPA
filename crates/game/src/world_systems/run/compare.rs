//! A car's full figures, run through the same speed model as the ghost: before and after a part for a confirmation, and side by side on the garage's cards.

use super::game::{nitrous_hold_s, nitrous_share, sim_fielded};
use crate::fitting;
use crate::pages::common::CardStat;
use crate::Game;
use serde_json::Value;

const MPH: f64 = 0.44704;
const PERFORMANCE: &str = "Performance";
const NITROUS: &str = "Nitrous";
const NOT_FITTED: &str = "-";

#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub name: String,
    pub before: String,
    pub after: String,
    pub better: Option<bool>,
}

pub fn durability(max_hp: f64, hp_per_point: f64) -> i64 {
    (max_hp / hp_per_point).round().clamp(1.0, 10.0) as i64
}

pub fn health_percent(share: f64) -> i64 {
    if share >= 1.0 { 100 } else { ((share * 100.0).round() as i64).clamp(1, 99) }
}

fn nitrous_figure(hp: &str, hold_s: f64) -> String {
    if hold_s.is_finite() { format!("+{hp} hp for {hold_s:.0} s") } else { format!("+{hp} hp") }
}

fn figures(g: &Game, owned: &Value) -> Vec<(&'static str, f64, String, bool)> {
    let Some(f) = fitting::field(&g.catalogue, &g.authored, &g.config, owned) else { return Vec::new() };
    let car = sim_fielded(&g.config, &f.cfg);
    let hp = fitting::power_w(&f.cfg) / fitting::W_PER_HP;
    let top = car.top_mps / MPH;
    let sprint = car.sprint_s(60.0 * MPH).unwrap_or(f64::INFINITY);
    let stop = car.stopping_m(60.0 * MPH).unwrap_or(f64::INFINITY);
    let grip = |mph: f64| car.tyre_accel(mph * MPH, 1.0) / 9.81;
    let tough = if f.invulnerable { (f64::INFINITY, "Indestructible".into()) } else { (f.max_hp, durability(f.max_hp, g.config.f64("durability_hp_per_point")).to_string()) };
    let shift = car.shift_s * 1000.0;
    let g_at = |name, mph| (name, grip(mph), format!("{:.2} g", grip(mph)), true);
    let pi = super::perf::score(&car, g.perf_benchmark(), super::perf::Scale::from_config(&g.config)) as f64;
    let n = |x: f64| ui::number::grouped(x.round() as i64);
    let nos = hp * f.cfg.f64("nitrous_boost_gain");
    vec![
        (PERFORMANCE, pi, format!("PI {pi:.0}"), true),
        ("Power", hp, format!("{} hp", n(hp)), true),
        ("Weight", car.mass_kg, format!("{} kg", n(car.mass_kg)), false),
        ("Top speed", top, format!("{top:.0} mph"), true),
        ("0-60 mph", sprint, if sprint.is_finite() { format!("{sprint:.1} s") } else { "-".into() }, false),
        ("60-0 braking", stop, if stop.is_finite() { format!("{stop:.0} m") } else { "-".into() }, false),
        g_at("Grip at 30 mph", 30.0),
        g_at("Grip at 90 mph", 90.0),
        ("Durability", tough.0, tough.1, true),
        ("Gear change", shift, format!("{shift:.0} ms"), false),
        (NITROUS, nos * nitrous_share(&g.config, &f.cfg), if nos > 0.0 { nitrous_figure(&n(nos), nitrous_hold_s(&g.config, &f.cfg)) } else { NOT_FITTED.into() }, true),
    ]
}

pub fn sheet(g: &Game, before: &Value, after: &Value) -> Vec<Stat> {
    figures(g, before)
        .into_iter()
        .zip(figures(g, after))
        .map(|((name, a, before, more_is_good), (_, b, after, _))| Stat { name: name.into(), better: (before != after && a != b).then_some((b > a) == more_is_good), before, after })
        .filter(|s| s.name != NITROUS || s.before != NOT_FITTED || s.after != NOT_FITTED)
        .collect()
}

pub fn duel(g: &Game, run: &super::Run) -> Vec<Stat> {
    let them = super::game::stock_car(&g.catalogue, &g.authored, &g.config, &run.opponent, "").zip(g.rival_effort(run)).map(|(car, effort)| super::perf::eased(&car, effort));
    let you = fitting::field(&g.catalogue, &g.authored, &g.config, &g.profile.owned).map(|f| sim_fielded(&g.config, &f.cfg));
    let Some((them, you)) = them.zip(you) else { return Vec::new() };
    let rows = |car: &super::target::Car| {
        let pi = super::perf::score(car, g.perf_benchmark(), super::perf::Scale::from_config(&g.config));
        let sprint = car.sprint_s(60.0 * MPH);
        let grip = car.tyre_accel(30.0 * MPH, 1.0) / 9.81;
        [
            (PERFORMANCE, format!("PI {pi}"), pi as f64),
            ("0-60 mph", sprint.map_or("-".into(), |s| format!("{s:.1} s")), -sprint.unwrap_or(f64::INFINITY)),
            ("Top speed", format!("{:.0} mph", car.top_mps / MPH), car.top_mps),
            ("Grip at 30 mph", format!("{grip:.2} g"), grip),
        ]
    };
    rows(&them).into_iter().zip(rows(&you)).map(|((name, before, theirs), (_, after, yours))| Stat { name: name.into(), better: (before != after).then_some(yours > theirs), before, after }).collect()
}

pub fn garage_stats(g: &Game, cars: &[Value]) -> Vec<Vec<CardStat>> {
    let sheets: Vec<_> = cars.iter().map(|c| figures(g, c)).collect();
    let best = |name: &str| {
        let column = || sheets.iter().flatten().filter(move |f| f.0 == name);
        let top = column().max_by(|a, b| if a.3 { a.1.total_cmp(&b.1) } else { b.1.total_cmp(&a.1) })?;
        column().any(|f| f.2 != top.2).then(|| top.2.clone())
    };
    sheets
        .iter()
        .map(|sheet| {
            let shown = sheet.iter().filter(|f| f.0 != PERFORMANCE && (f.0 != NITROUS || f.2 != NOT_FITTED));
            shown.map(|(name, _, value, _)| CardStat { name: name.to_string(), value: value.clone(), best: best(name).as_ref() == Some(value) }).collect()
        })
        .collect()
}

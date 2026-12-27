//! A car's full figures, run through the same speed model as the ghost: before and after a part for a confirmation, and side by side on the garage's cards.

use super::game::{nitrous_share, sim_fielded};
use crate::fitting;
use crate::pages::common::CardStat;
use crate::Game;
use physics::damage::Damage;
use serde_json::Value;

const MPH: f64 = 0.44704;
const CRASH_MPH: f64 = 15.0;
const PERFORMANCE: &str = "Performance";
const CRASH_DAMAGE: &str = "15 mph crash damage";
const NITROUS: &str = "Nitrous";
const NOT_FITTED: &str = "-";

#[derive(Clone, Debug)]
pub struct Stat {
    pub name: String,
    pub before: String,
    pub after: String,
    pub better: Option<bool>,
}

fn nitrous_figure(cfg: &config::Config, hp: String) -> String {
    let mut text = format!("+{hp} hp");
    if cfg.bool("nitrous_heatless") {
        text.push_str(", no engine heat");
    }
    if cfg.bool("nitrous_unlimited") {
        text.push_str(", unlimited, auto");
    }
    text
}

fn figures(g: &Game, owned: &Value) -> Vec<(&'static str, f64, String, bool)> {
    let Some(f) = fitting::field(&g.catalogue, &g.authored, &g.config, owned) else { return Vec::new() };
    let car = sim_fielded(&g.config, &f.cfg);
    let hp = fitting::power_w(&f.cfg) / fitting::W_PER_HP;
    let top = car.top_mps / MPH;
    let sprint = car.sprint_s(60.0 * MPH).unwrap_or(f64::INFINITY);
    let stop = car.stopping_m(60.0 * MPH).unwrap_or(f64::INFINITY);
    let grip = |mph: f64| car.tyre_accel(mph * MPH, 1.0) / 9.81;
    let dcfg = &g.car.dcfg;
    let crash = if f.invulnerable { 0.0 } else { 100.0 } * Damage::hp_loss_for_speed(CRASH_MPH * MPH, dcfg).min(dcfg.impact_max_loss) / f.max_hp;
    let shift = car.shift_s * 1000.0;
    let g_at = |name, mph| (name, grip(mph), format!("{:.2} g", grip(mph)), true);
    let pi = super::perf::score(&car, g.perf_benchmark(), super::perf::Scale::from_config(&g.config)) as f64;
    let n = |x: f64| ui::number::grouped(x.round() as i64);
    let nos = if f.cfg.f64("nitrous_tank_seconds") > 0.0 { hp * f.cfg.f64("nitrous_boost_gain") } else { 0.0 };
    vec![
        (PERFORMANCE, pi, format!("PI {pi:.0}"), true),
        ("Power", hp, format!("{} hp", n(hp)), true),
        ("Weight", car.mass_kg, format!("{} kg", n(car.mass_kg)), false),
        ("Top speed", top, format!("{top:.0} mph"), true),
        ("0-60 mph", sprint, if sprint.is_finite() { format!("{sprint:.1} s") } else { "-".into() }, false),
        ("60-0 braking", stop, if stop.is_finite() { format!("{stop:.0} m") } else { "-".into() }, false),
        g_at("Grip at 30 mph", 30.0),
        g_at("Grip at 90 mph", 90.0),
        if f.invulnerable { ("Health", f64::INFINITY, "Indestructible".into(), true) } else { ("Health", f.max_hp, n(f.max_hp), true) },
        (CRASH_DAMAGE, crash, format!("{crash:.0}%"), false),
        ("Gear change", shift, format!("{shift:.0} ms"), false),
        (NITROUS, nos * nitrous_share(&g.config, &f.cfg), if nos > 0.0 { nitrous_figure(&f.cfg, n(nos)) } else { NOT_FITTED.into() }, true),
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
            let shown = sheet.iter().filter(|f| ![PERFORMANCE, CRASH_DAMAGE].contains(&f.0) && (f.0 != NITROUS || f.2 != NOT_FITTED));
            shown.map(|(name, _, value, _)| CardStat { name: name.to_string(), value: value.clone(), best: best(name).as_ref() == Some(value) }).collect()
        })
        .collect()
}

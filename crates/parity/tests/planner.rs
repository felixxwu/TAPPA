//! The streaming planner: its wanted sets against Godot's live streamer (`tools/parity/planner.gd` -> build/parity/planner.jsonl), and its logic on bare synthetic state.

use serde_json::Value;
use std::collections::BTreeSet;
use terrain::planner::{Change, Coord, PlanSettings, Planner, Rush};
use terrain::Level;

type Set = BTreeSet<Coord>;

fn pairs(v: &Value) -> Set {
    v.as_array().unwrap().iter().map(|p| [p[0].as_i64().unwrap(), p[1].as_i64().unwrap()]).collect()
}

fn chunks_with(p: &Planner, f: impl Fn(&terrain::planner::ChunkState) -> bool) -> Set {
    p.chunks.iter().filter(|(_, s)| f(s)).map(|(c, _)| *c).collect()
}

#[test]
fn wanted_sets_match_the_live_streamer_along_the_replay_path() {
    let Some(path) = parity::reference("planner.jsonl") else { return };
    let mut planner = Planner::new(PlanSettings::default());
    let mut bad = Vec::new();
    let text = std::fs::read_to_string(path).unwrap();
    for (n, line) in text.lines().enumerate() {
        let row: Value = serde_json::from_str(line).unwrap();
        let here = [row["pos"][0].as_f64().unwrap(), row["pos"][1].as_f64().unwrap()];
        let now = row["clock_us"].as_i64().unwrap();
        planner.plan(here, [0.0, 0.0], now);
        planner.settle();
        let wanted: Set = planner.wanted_near_tiles(here, [0.0, 0.0]).keys().copied().collect();
        let bodies: BTreeSet<(Coord, i64)> = planner.tiles.iter().filter_map(|(t, s)| s.body.map(|l| (*t, l as i64))).collect();
        let want_bodies: BTreeSet<(Coord, i64)> =
            row["bodies"].as_array().unwrap().iter().map(|b| ([b[0].as_i64().unwrap(), b[1].as_i64().unwrap()], b[2].as_i64().unwrap())).collect();
        let horizon: Set = planner.horizon.iter().filter(|(_, s)| s.mesh).map(|(b, _)| *b).collect();
        for (name, got, want) in [
            ("wanted", wanted, pairs(&row["wanted"])),
            ("far", chunks_with(&planner, |s| s.far_mesh), pairs(&row["far"])),
            ("mid", chunks_with(&planner, |s| s.mid_mesh), pairs(&row["mid"])),
            ("near", planner.tiles.iter().filter(|(_, s)| s.near_mesh).map(|(t, _)| *t).collect(), pairs(&row["near"])),
            ("horizon", horizon, pairs(&row["horizon"])),
        ] {
            if got != want {
                bad.push(format!("sample {n} at {here:?}: {name} only in rust {:?}, only in godot {:?}", got.difference(&want).take(4).collect::<Vec<_>>(), want.difference(&got).take(4).collect::<Vec<_>>()));
            }
        }
        if bodies != want_bodies {
            bad.push(format!("sample {n} at {here:?}: collision bodies differ ({} vs {})", bodies.len(), want_bodies.len()));
        }
    }
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

fn settled(here: [f64; 2]) -> Planner {
    let mut p = Planner::new(PlanSettings::default());
    p.plan(here, [0.0, 0.0], 1);
    p.settle();
    p
}

fn chebyshev(a: Coord, b: Coord) -> i64 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

#[test]
fn a_car_at_rest_wants_exactly_the_tiles_within_reach() {
    let p = Planner::new(PlanSettings::default());
    let here = [100.3, -40.7];
    let wanted = p.wanted_near_tiles(here, [0.0, 0.0]);
    assert!(wanted.contains_key(&p.tile_of(here)));
    assert_eq!(wanted[&p.tile_of(here)], 0.0);
    let reach = p.settings.near_reach();
    let tm = p.settings.base.near_tile_m;
    for tz in -20..20 {
        for tx in -20..20 {
            let t = [tx, tz];
            let near = (here[0].clamp(tx as f64 * tm, (tx + 1) as f64 * tm) - here[0]).hypot(here[1].clamp(tz as f64 * tm, (tz + 1) as f64 * tm) - here[1]) <= reach;
            assert_eq!(wanted.contains_key(&t), near, "tile {t:?}");
        }
    }
}

#[test]
fn a_moving_car_also_wants_the_corridor_ahead_with_rising_eta() {
    let p = Planner::new(PlanSettings::default());
    let (here, vel) = ([0.0, 0.0], [30.0, 0.0]);
    let wanted = p.wanted_near_tiles(here, vel);
    let rest = p.wanted_near_tiles(here, [0.0, 0.0]);
    let ahead: Vec<Coord> = wanted.keys().filter(|t| !rest.contains_key(*t)).copied().collect();
    assert!(!ahead.is_empty());
    assert!(ahead.iter().all(|t| t[0] > 0));
    let eta = |x: i64| wanted[&[x, 0]].min(wanted[&[x, -1]]);
    assert!(eta(2).is_finite() && eta(3).is_finite());
    assert!(eta(3) > eta(2));
    assert!(wanted.values().all(|e| *e >= 0.0));
}

#[test]
fn the_collision_block_is_the_four_chunks_round_the_nearest_corner() {
    let p = Planner::new(PlanSettings::default());
    let cm = p.settings.base.chunk_m;
    let [x0, z0, w, h] = p.collision_block_of([cm * 0.9, cm * 2.1]);
    assert_eq!((w, h), (2, 2));
    assert_eq!([x0, z0], [0, 1]);
    for here in [[cm * 0.1, cm * 0.1], [-cm * 0.4, cm * 3.6], [cm * 5.5, -cm * 2.5]] {
        let b = p.collision_block_of(here);
        let c = p.chunk_of(here);
        assert!(c[0] >= b[0] && c[0] < b[0] + 2 && c[1] >= b[1] && c[1] < b[1] + 2);
    }
}

#[test]
fn settling_builds_far_everywhere_in_the_ring_and_collision_under_the_car() {
    let here = [10.0, 10.0];
    let p = settled(here);
    let pc = p.chunk_of(here);
    let r = p.settings.far_radius;
    for (c, s) in &p.chunks {
        if chebyshev(*c, pc) <= r - 1 {
            assert!(s.far_mesh, "far mesh missing at {c:?}");
        }
    }
    let t = p.tile_of(here);
    assert!(p.tiles[&t].near_mesh);
    assert!(p.tiles[&t].body.is_some());
    let block = p.collision_block_of(here);
    for dz in 0..block[3] {
        for dx in 0..block[2] {
            for t in p.tiles_of_chunk([block[0] + dx, block[1] + dz]) {
                assert!(p.tiles[&t].body.is_some(), "no collision at tile {t:?}");
            }
        }
    }
    assert!(p.queue.is_empty());
}

#[test]
fn near_tiles_have_full_detail_collision_and_mid_tiles_have_mid() {
    let p = settled([0.0, 0.0]);
    for (t, s) in &p.tiles {
        if let Some(body) = s.body {
            assert_eq!(body == Level::Near, s.near_mesh, "tile {t:?}");
        }
    }
}

#[test]
fn a_jump_across_the_map_drops_everything_left_behind() {
    let mut p = settled([0.0, 0.0]);
    p.changes.clear();
    let far = [50_000.0, 50_000.0];
    p.plan(far, [0.0, 0.0], 5_000_000);
    assert!(p.chunks.keys().all(|c| chebyshev(*c, p.chunk_of(far)) <= p.settings.far_radius + 2));
    assert!(p.tiles.values().all(|t| !t.near_mesh && t.body.is_none()));
    assert!(p.changes.iter().any(|c| matches!(c, Change::DropBody(_))));
    assert!(p.changes.iter().any(|c| matches!(c, Change::DropNear(_))));
    assert!(p.changes.iter().any(|c| matches!(c, Change::DropFar(_))));
    assert!(p.queue.iter().all(|id| !p.jobs[id].cancelled));
}

#[test]
fn a_chunk_keeps_its_mid_mesh_until_well_outside_the_mid_band() {
    let mut p = settled([0.0, 0.0]);
    let cm = p.settings.base.chunk_m;
    let mid_before = chunks_with(&p, |s| s.mid_mesh);
    assert!(!mid_before.is_empty());
    let step = [cm * 0.5, 0.0];
    p.plan(step, [0.0, 0.0], 2_000_000);
    let kept = chunks_with(&p, |s| s.mid_mesh);
    assert!(mid_before.iter().filter(|c| c[0] <= 0 && c[0] >= -1).all(|c| kept.contains(c)));
    p.plan([cm * 20.0, 0.0], [0.0, 0.0], 3_000_000);
    assert!(chunks_with(&p, |s| s.mid_mesh).is_empty());
}

#[test]
fn a_tile_that_stops_being_wanted_is_held_for_a_moment_before_it_goes() {
    let mut p = settled([0.0, 0.0]);
    let reach = p.settings.near_reach();
    let here = [reach + p.settings.base.near_tile_m * 1.5, 0.0];
    let old = p.tile_of([-p.settings.base.near_tile_m * 0.5, 0.0]);
    p.plan(here, [0.0, 0.0], 1 + 200_000);
    let held = p.tiles.get(&old).is_some_and(|t| t.near_mesh);
    p.plan(here, [0.0, 0.0], 1 + 10_000_000);
    let later = p.tiles.get(&old).is_some_and(|t| t.near_mesh);
    assert!(held);
    assert!(!later);
}

#[test]
fn stopping_a_job_that_was_dropped_while_building_leaves_nothing_behind() {
    let mut p = Planner::new(PlanSettings::default());
    p.plan([0.0, 0.0], [0.0, 0.0], 1);
    let ids: Vec<_> = p.queue.clone();
    p.plan([80_000.0, 0.0], [0.0, 0.0], 2);
    for id in ids {
        let done = p.complete(id);
        assert!(done.attached.is_none() && done.bodies.is_empty());
    }
    assert!(p.tiles.values().all(|t| !t.near_mesh && t.body.is_none()));
}

#[test]
fn the_rush_builds_collision_from_a_grid_already_there_and_queues_the_chunk_otherwise() {
    let mut p = Planner::new(PlanSettings::default());
    let t = [3, 3];
    let id = match p.rush_collision(t) {
        Rush::Needs(id) => id,
        other => panic!("expected a chunk build, got {other:?}"),
    };
    assert!(p.jobs[&id].with_collision);
    assert_eq!(p.queue.first(), Some(&id));
    let done = p.complete(id);
    assert!(done.bodies.iter().any(|(b, l)| *b == t && *l == Level::Mid));
    assert_eq!(p.rush_collision(t), Rush::Have);
    let sibling = [t[0] - 1, t[1]];
    assert!(p.tiles.get(&sibling).is_some_and(|s| s.body.is_some()) || p.settings.base.chunk_of_tile(sibling) != p.settings.base.chunk_of_tile(t));
}

#[test]
fn the_guard_covers_the_tile_the_car_reaches_within_the_rush_time() {
    let mut p = Planner::new(PlanSettings::default());
    let vel = [200.0, 0.0];
    let rushed = p.guard_collision([0.0, 0.0], vel);
    assert_eq!(rushed.len(), 2);
    assert_eq!(rushed[0].0, p.tile_of([0.0, 0.0]));
    assert_eq!(rushed[1].0, p.tile_of([vel[0] * p.settings.collision_rush_s, 0.0]));
}

#[test]
fn shrinking_the_rings_frees_what_falls_outside_at_once() {
    let mut p = settled([0.0, 0.0]);
    let before = p.chunks.len();
    p.changes.clear();
    let (mid, far) = (p.settings.mid_radius, p.settings.far_radius - 4);
    p.apply_rings(mid, far, [0.0, 0.0], [0.0, 0.0]);
    assert!(p.chunks.len() < before);
    assert!(p.chunks.keys().all(|c| chebyshev(*c, [0, 0]) <= far + 1));
    assert!(p.changes.iter().any(|c| matches!(c, Change::DropFar(_))));
    let grown = p.chunks.len();
    p.apply_rings(mid, far + 4, [0.0, 0.0], [0.0, 0.0]);
    assert_eq!(p.chunks.len(), grown);
    assert_eq!(p.plan_timer, 0.0);
}

#[test]
fn the_budget_is_a_share_of_spare_time_but_never_below_the_floor_share_of_a_frame() {
    let s = PlanSettings::default();
    let frame = 1.0 / 60.0;
    assert!(s.budget_us(frame, 1e9) > s.budget_us(frame, 0.0));
    assert!(s.budget_us(frame, 0.0) > 0);
    assert_eq!(s.budget_us(frame, 0.0), s.budget_us(1.0, 0.0));
    assert!(s.budget_us(frame, 4000.0) >= s.budget_us(frame, 2000.0));
}

#[test]
fn horizon_blocks_are_cut_where_a_chunk_draws_its_own_mesh() {
    let mut p = settled([0.0, 0.0]);
    let b = p.horizon_block_of_chunk([0, 0]);
    let cut = p.horizon_cut(b);
    let nb = p.settings.base.horizon_blocks();
    assert_eq!(cut.len() as i64, nb * nb);
    for (i, v) in cut.iter().enumerate() {
        let c = [b[0] * nb + i as i64 % nb, b[1] * nb + i as i64 / nb];
        assert_eq!(*v == 1, p.chunks.get(&c).is_some_and(|s| s.far_mesh || s.mid_mesh), "cell {c:?}");
    }
    assert!(p.cut_horizon(b).is_none(), "settling already recut it");
}

#[test]
fn near_tile_edges_stitch_only_toward_neighbours_that_are_not_coming() {
    let p = settled([0.0, 0.0]);
    let edge = p.tiles.iter().filter(|(_, s)| s.near_mesh).map(|(t, _)| *t).find(|t| p.stitch_mask_of(*t) != 0).unwrap();
    assert_eq!(p.tiles[&edge].stitch, p.stitch_mask_of(edge));
    let inner = p.tile_of([0.0, 0.0]);
    assert_eq!(p.stitch_mask_of(inner), 0);
}

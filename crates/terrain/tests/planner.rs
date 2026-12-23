//! The streaming planner's logic on bare synthetic state.

use std::collections::BTreeSet;
use terrain::planner::{Change, Coord, PlanSettings, Planner, Rush};
use terrain::Level;

type Set = BTreeSet<Coord>;

fn chunks_with(p: &Planner, f: impl Fn(&terrain::planner::ChunkState) -> bool) -> Set {
    p.chunks.iter().filter(|(_, s)| f(s)).map(|(c, _)| *c).collect()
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
    let (here, vel) = ([0.0, 0.0], [100.0, 0.0]);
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
fn a_tile_wanted_by_a_single_plan_is_held_after_the_car_turns_away() {
    let mut p = Planner::new(PlanSettings::default());
    let (here, start) = ([0.0, 0.0], 60_000_000);
    let speed = 2.0 * p.settings.near_reach() / p.settings.near_lead_s;
    p.plan(here, [speed, 0.0], start);
    let turned = p.wanted_near_tiles(here, [0.0, speed]);
    let left: Vec<Coord> = p.wanted_near_tiles(here, [speed, 0.0]).into_keys().filter(|t| !turned.contains_key(t)).collect();
    let coming = |p: &Planner| left.iter().filter(|t| p.tiles.get(*t).is_some_and(|s| s.near_job.is_some())).count();
    assert!(!left.is_empty());
    p.plan(here, [0.0, speed], start + 250_000);
    assert_eq!(coming(&p), left.len());
    p.plan(here, [0.0, speed], start + 10_000_000);
    assert!(coming(&p) < left.len());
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
fn a_job_completes_once_so_a_late_result_for_it_attaches_nothing() {
    let mut p = Planner::new(PlanSettings::default());
    let t = [3, 3];
    let id = match p.rush_collision(t) {
        Rush::Needs(id) => id,
        other => panic!("expected a chunk build, got {other:?}"),
    };
    let first = p.complete(id);
    assert!(first.bodies.iter().any(|(b, _)| *b == t));
    let late = p.complete(id);
    assert!(late.attached.is_none() && late.bodies.is_empty());
}

#[test]
fn the_guard_covers_the_tile_the_car_reaches_within_the_rush_time() {
    let mut p = Planner::new(PlanSettings::default());
    let tm = p.settings.base.near_tile_m;
    let middle = [tm * 0.5, tm * 0.5];
    let vel = [tm * 4.0 / p.settings.collision_rush_s, 0.0];
    let rushed = p.guard_collision(middle, vel);
    assert_eq!(rushed.iter().map(|r| r.0).collect::<Vec<_>>(), [[0, 0], [4, 0]]);
}

#[test]
fn the_guard_covers_every_tile_a_car_standing_across_an_edge_touches() {
    let mut p = Planner::new(PlanSettings::default());
    let tm = p.settings.base.near_tile_m;
    let rushed: Set = p.guard_collision([tm + 0.1, tm * 0.5], [0.0, 0.0]).into_iter().map(|r| r.0).collect();
    assert_eq!(rushed, Set::from([[0, 0], [1, 0]]));
}

#[test]
fn a_parked_car_keeps_its_ground_while_the_camera_is_far_away_until_it_leaves() {
    let home = [30.0, 30.0];
    for away in [[250.0, 30.0], [600.0, 30.0], [5_000.0, 30.0]] {
        let mut p = settled(home);
        let under: Vec<(Coord, Option<Level>)> = p.guard_collision(home, [0.0, 0.0]).into_iter().map(|(t, _)| (t, p.tiles[&t].body)).collect();
        for i in 1..=8 {
            p.changes.clear();
            p.plan(away, [0.0, 0.0], i * 250_000);
            for (t, body) in &under {
                assert!(!p.changes.contains(&Change::DropBody(*t)), "camera at {away:?}: plan {i} took the ground from under the car");
                assert_eq!(p.tiles[t].body, *body);
            }
            assert!(p.guard_collision(home, [0.0, 0.0]).iter().all(|(_, r)| *r == Rush::Have));
        }
        let kept: Set = p.tiles.iter().filter(|(_, s)| s.body.is_some()).map(|(t, _)| *t).collect();
        assert_eq!(kept, under.iter().map(|u| u.0).collect(), "camera at {away:?}: only the tiles under the car stay");
        p.plan(away, [0.0, 0.0], 3_000_000);
        p.changes.clear();
        p.plan(away, [0.0, 0.0], 3_250_000);
        assert!(under.iter().all(|(t, _)| p.tiles.get(t).is_none_or(|s| s.body.is_none())), "camera at {away:?}: ground nobody stands on stays");
    }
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

#[test]
fn every_drawn_near_tile_is_stitched_to_its_neighbours_as_the_car_drives_and_turns() {
    let mut p = Planner::new(PlanSettings::default());
    let mut here = [0.0, 0.0];
    let mut stale = 0;
    for i in 0..200i64 {
        let angle = i as f64 * 0.03;
        let vel = [30.0 * angle.cos(), 30.0 * angle.sin()];
        here = [here[0] + vel[0] * 0.25, here[1] + vel[1] * 0.25];
        p.settle();
        p.plan(here, vel, i * 250_000);
        stale += p.tiles.iter().filter(|(t, s)| s.near_mesh && s.near_job.is_none() && s.stitch != p.stitch_mask_of(**t)).count();
    }
    assert_eq!(stale, 0);
}

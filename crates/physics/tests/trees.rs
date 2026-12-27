//! Tree hitboxes (`Trees`): which trees get a box, how a contact maps back to a tree, and felling removes exactly that box.

use physics::boxes_built_on_this_thread;
use physics::static_world::{trunk_widths, Trees, TreeJob, TreeParams};
use physics::world::GameWorld;

fn params() -> TreeParams {
    TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 }
}

fn row() -> Trees {
    let tree = |x: f32, scale: f32| [1.0, 0.0, 0.0, x, 0.0, scale, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let xf: Vec<f32> = [tree(-10.0, 8.0), tree(0.0, 16.0), tree(10.0, 1.0)].concat();
    Trees::new(xf, vec![0, 3], 1, 100.0, params())
}

fn blocked(gw: &GameWorld, x: f32) -> Option<u32> {
    gw.world.cast_ray([x, 3.0, -20.0], [x, 3.0, 20.0], 1, None).map(|h| h.body)
}

#[test]
fn only_trees_tall_enough_get_a_hitbox_and_a_hit_names_its_tree() {
    let (mut gw, mut trees) = (GameWorld::new(), row());
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    let tall = blocked(&gw, -10.0).expect("tall tree blocks the ray");
    assert_eq!(blocked(&gw, 0.0), Some(tall), "one body per tile");
    assert_eq!(blocked(&gw, 10.0), None, "a short tree has no hitbox");
    let (first, size_a) = trees.hit(tall, 0).unwrap();
    let (second, size_b) = trees.hit(tall, 1).unwrap();
    assert_eq!((first, second), (0, 1));
    assert!(size_a < size_b && (0.0..=1.0).contains(&size_a) && (0.0..=1.0).contains(&size_b), "taller trees hit harder, clamped to 0..1");
    assert!(trees.hit(tall, 2).is_none());
}

#[test]
fn felling_removes_that_trees_box_only_and_the_last_one_removes_the_body() {
    let (mut gw, mut trees) = (GameWorld::new(), row());
    trees.update(&mut gw, &[[0.0, 0.0]]);
    trees.fell(&mut gw, 0);
    gw.world.step(1.0 / 60.0);
    assert_eq!(blocked(&gw, -10.0), None);
    let body = blocked(&gw, 0.0).expect("the other tree still stands");
    assert_eq!(trees.hit(body, 0).unwrap().0, 1, "box numbers follow the trees left");
    assert!(!trees.fell(&mut gw, 0), "it is already down");
    assert!(trees.fell(&mut gw, 1));
    gw.world.step(1.0 / 60.0);
    assert_eq!(blocked(&gw, 0.0), None);
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    assert_eq!(blocked(&gw, 0.0), None, "a felled tree stays down when its tile is rebuilt");
}

#[test]
fn hitboxes_are_dropped_when_the_car_is_far_and_rebuilt_when_it_returns() {
    let (mut gw, mut trees) = (GameWorld::new(), row());
    trees.update(&mut gw, &[[0.0, 0.0]]);
    trees.update(&mut gw, &[[5000.0, 0.0], [0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    assert!(blocked(&gw, 0.0).is_some(), "one of the spots is still near");
    trees.update(&mut gw, &[[5000.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    assert_eq!(blocked(&gw, 0.0), None);
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    assert!(blocked(&gw, 0.0).is_some());
}

#[test]
fn trees_near_a_spot_are_the_standing_ones_with_hitboxes_in_reach() {
    let (mut gw, mut trees) = (GameWorld::new(), row());
    assert_eq!(trees.standing_near(-9.0, 0.0, 2.0), vec![(0, 1.0)]);
    assert!(trees.standing_near(10.0, 0.0, 2.0).is_empty(), "too short for a hitbox");
    trees.fell(&mut gw, 0);
    assert!(trees.standing_near(-9.0, 0.0, 2.0).is_empty());
}

#[test]
fn trees_stood_up_again_get_their_hitboxes_back() {
    let (mut gw, mut trees) = (GameWorld::new(), row());
    trees.update(&mut gw, &[[0.0, 0.0]]);
    trees.fell(&mut gw, 0);
    trees.stand_all(&mut gw);
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    let body = blocked(&gw, -10.0).expect("the felled tree blocks the way again");
    assert_eq!(blocked(&gw, 0.0), Some(body), "still one body per tile");
    assert_eq!(trees.hit(body, 0).unwrap().0, 0);
    assert_eq!(trees.standing_near(-10.0, 0.0, 1.0), vec![(0, 0.0)]);
}

#[test]
fn each_trunk_is_as_solid_as_its_own_drawn_width_says_and_never_thinner_than_the_least() {
    let turned = |x: f32, crown: f32| [crown * 0.6, 0.0, 0.0, x, 0.0, 16.0, 0.0, 0.0, crown * 0.8, 0.0, 1.0, 0.0];
    let xf: Vec<f32> = [turned(-10.0, 20.0), turned(0.0, 40.0), turned(10.0, 20.0)].concat();
    let mut trees = Trees::new(xf, vec![0, 3], 1, 100.0, TreeParams { radius: 0.1, ..params() }).with_trunks(vec![0, 0, 1], vec![0.05, 0.0]);
    let mut gw = GameWorld::new();
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    for (x, half) in [(-10.0, 0.5), (0.0, 1.0), (10.0, 0.1)] {
        for side in [-1.0, 1.0] {
            assert!(blocked(&gw, x + side * (half - 0.05)).is_some(), "the trunk at {x} is thinner than {half}");
            assert_eq!(blocked(&gw, x + side * (half + 0.05)), None, "the trunk at {x} is thicker than {half}");
        }
    }
}

#[test]
fn a_kind_is_looked_up_by_its_picture_name_and_takes_the_share() {
    let config = serde_json::json!({"tree_trunk_solid_share": 0.5, "tree_trunk_width_fracs": {"oak": 0.2}});
    let kinds = ["levels/trees/oak.png", "tree.png"].map(String::from);
    assert_eq!(trunk_widths(&kinds, &config), [0.1, 0.0]);
}

const DENSE: usize = 400;
const FEW: usize = 20;

fn forest(tiles: usize, per_tile: usize) -> Trees {
    let size = tiles as f32 * 100.0;
    let across = (per_tile as f32).sqrt().ceil() as usize;
    let gap = 100.0 / across as f32;
    let tile = |t: usize| {
        let (ox, oz) = ((t % tiles) as f32 * 100.0 - size / 2.0, (t / tiles) as f32 * 100.0 - size / 2.0);
        (0..per_tile).flat_map(move |i| [1.0, 0.0, 0.0, ox + ((i % across) as f32 + 0.5) * gap, 0.0, 16.0, 0.0, 0.0, 0.0, 0.0, 1.0, oz + ((i / across) as f32 + 0.5) * gap])
    };
    let xf: Vec<f32> = (0..tiles * tiles).flat_map(tile).collect();
    Trees::new(xf, (0..=tiles * tiles).map(|t| (t * per_tile) as i32).collect(), tiles as i64, size as f64, params())
}

fn hits_tree(gw: &GameWorld, trees: &Trees, id: u32) -> bool {
    let [x, y, z] = trees.center(id);
    gw.world.cast_ray([x, y, z - 1.0], [x, y, z + 1.0], 1, None).is_some()
}

#[test]
fn knocking_down_a_tree_in_a_dense_forest_rebuilds_only_the_few_round_it() {
    let (mut gw, mut trees) = (GameWorld::new(), forest(1, DENSE));
    trees.update(&mut gw, &[[0.0, 0.0]]);
    for id in [0, 199, 200, 399] {
        let before = boxes_built_on_this_thread();
        assert!(trees.fell(&mut gw, id));
        let rebuilt = boxes_built_on_this_thread() - before;
        assert!(rebuilt <= FEW, "tree {id} rebuilt {rebuilt} of {DENSE}");
        gw.world.step(1.0 / 60.0);
        assert!(!hits_tree(&gw, &trees, id));
        assert!(hits_tree(&gw, &trees, id ^ 1), "the tree beside {id} fell with it");
    }
}

#[test]
fn every_box_of_a_dense_tile_names_its_own_tree_before_and_after_a_neighbour_falls() {
    let (mut gw, mut trees) = (GameWorld::new(), forest(1, DENSE));
    trees.update(&mut gw, &[[0.0, 0.0]]);
    gw.world.step(1.0 / 60.0);
    let [x, y, z] = trees.center(0);
    let body = gw.world.cast_ray([x, y, z - 1.0], [x, y, z + 1.0], 1, None).unwrap().body;
    let named = |trees: &Trees| {
        let mut ids: Vec<u32> = (0..2 * DENSE as u32).filter_map(|sub| trees.hit(body, sub)).map(|(id, _)| id).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(named(&trees), (0..DENSE as u32).collect::<Vec<_>>());
    trees.fell(&mut gw, 7);
    assert_eq!(named(&trees), (0..DENSE as u32).filter(|&i| i != 7).collect::<Vec<_>>());
}

fn run_elsewhere(jobs: Vec<TreeJob>) -> Vec<physics::static_world::BuiltTrees> {
    std::thread::spawn(move || jobs.into_iter().map(TreeJob::run).collect()).join().unwrap()
}

#[test]
fn driving_through_a_forest_with_late_workers_builds_no_tree_on_the_tick() {
    const LATE_TICKS: usize = 10;
    let (mut gw, mut trees) = (GameWorld::new(), forest(8, 100));
    let start = [-350.0, 5.0];
    trees.update(&mut gw, &[start]);
    let before = boxes_built_on_this_thread();
    let mut building = std::collections::VecDeque::new();
    let mut built = 0;
    for tick in 0..600 {
        let car = [start[0] + tick as f32 * 70.0 / 60.0, start[1]];
        building.push_back(run_elsewhere(trees.request(&mut gw, &[car])));
        if building.len() > LATE_TICKS {
            for done in building.pop_front().unwrap() {
                built += 1;
                trees.attach(&mut gw, done);
            }
        }
        trees.guard(&mut gw, car);
    }
    assert!(built > 10, "precondition: the workers built {built} tiles");
    assert_eq!(boxes_built_on_this_thread(), before);
    gw.world.step(1.0 / 60.0);
    let near = trees.standing_near(start[0] + 700.0, start[1], 30.0);
    assert!(!near.is_empty() && near.iter().all(|&(id, _)| hits_tree(&gw, &trees, id)), "the trees round the car are solid");
}

#[test]
fn trees_right_by_the_car_are_solid_even_when_no_worker_has_answered() {
    let (mut gw, mut trees) = (GameWorld::new(), forest(2, 100));
    let late = trees.request(&mut gw, &[[-50.0, -50.0]]);
    assert!(!late.is_empty());
    trees.guard(&mut gw, [-50.0, -50.0]);
    let solid = |gw: &mut GameWorld, trees: &Trees| {
        gw.world.step(1.0 / 60.0);
        trees.standing_near(-50.0, -50.0, 30.0).iter().all(|&(id, _)| hits_tree(gw, trees, id))
    };
    assert!(solid(&mut gw, &trees));
    let id = trees.standing_near(-50.0, -50.0, 30.0)[0].0;
    trees.fell(&mut gw, id);
    for done in run_elsewhere(late) {
        trees.attach(&mut gw, done);
    }
    gw.world.step(1.0 / 60.0);
    assert!(!hits_tree(&gw, &trees, id), "the late answer stood a felled tree up");
}

#[test]
fn a_tree_that_falls_or_stands_up_while_its_tile_is_building_is_right_when_it_arrives() {
    let (mut gw, mut trees) = (GameWorld::new(), forest(1, 100));
    let settle = |gw: &mut GameWorld, trees: &mut Trees| {
        let jobs = trees.request(gw, &[[0.0, 0.0]]);
        for done in run_elsewhere(jobs) {
            trees.attach(gw, done);
        }
        gw.world.step(1.0 / 60.0);
    };
    let old = trees.request(&mut gw, &[[0.0, 0.0]]);
    assert!(trees.request(&mut gw, &[[0.0, 0.0]]).is_empty(), "asked for only once");
    trees.fell(&mut gw, 3);
    for done in run_elsewhere(old) {
        trees.attach(&mut gw, done);
    }
    settle(&mut gw, &mut trees);
    assert!(!hits_tree(&gw, &trees, 3) && hits_tree(&gw, &trees, 4));

    trees.update(&mut gw, &[[5000.0, 0.0]]);
    let old = trees.request(&mut gw, &[[0.0, 0.0]]);
    trees.stand_all(&mut gw);
    for done in run_elsewhere(old) {
        trees.attach(&mut gw, done);
    }
    settle(&mut gw, &mut trees);
    assert!(hits_tree(&gw, &trees, 3));
}

#[test]
fn a_tile_left_behind_while_it_is_building_is_not_added() {
    let (mut gw, mut trees) = (GameWorld::new(), forest(1, 100));
    let old = trees.request(&mut gw, &[[0.0, 0.0]]);
    trees.request(&mut gw, &[[5000.0, 0.0]]);
    for done in run_elsewhere(old) {
        trees.attach(&mut gw, done);
    }
    gw.world.step(1.0 / 60.0);
    assert!(!hits_tree(&gw, &trees, 3));
}

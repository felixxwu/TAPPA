//! Tree hitboxes (`Trees`): which trees get a box, how a contact maps back to a tree, and felling removes exactly that box.

use physics::static_world::{trunk_widths, Trees, TreeParams};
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

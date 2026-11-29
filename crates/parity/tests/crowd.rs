//! R5: the crowd's steering against a Godot recording. Every member's position, tick by tick, must stay within a millimetre of the SpectatorGroup that Godot ran.

use game::crowd::{point_grid, Group, Params, PointGrid, RoadCells, V2};
use serde_json::Value;

const TOL_M: f32 = 0.001;
const DT: f64 = 1.0 / 60.0;

fn pairs(v: &Value) -> Vec<V2> {
    v.as_array().unwrap().chunks(2).map(|c| V2::new(c[0].as_f64().unwrap() as f32, c[1].as_f64().unwrap() as f32)).collect()
}

#[test]
fn spectator_steering_matches_godot() {
    let Some(path) = parity::reference("crowd.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut group: Option<Group> = None;
    let (mut ticks, mut scenarios, mut worst) = (0, 0, 0.0f32);
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if row.get("params").is_some() {
            let p = Params::from_json(&row["params"]);
            let road: RoadCells = row["road"].as_array().unwrap().iter().map(|c| (c[0].as_i64().unwrap() as i32, c[1].as_i64().unwrap() as i32)).collect();
            let trees: PointGrid = point_grid(&pairs(&row["trees"]), p.tree_cell_m);
            let mut g = Group::new(pairs(&row["members"]), None, p, road, trees);
            g.wide = row["wide"].as_bool().unwrap();
            group = Some(g);
            scenarios += 1;
            continue;
        }
        let g = group.as_mut().expect("a tick row comes before its scenario's inputs");
        let car = V2::new(row["car"][0].as_f64().unwrap() as f32, row["car"][1].as_f64().unwrap() as f32);
        g.step(DT, car);
        let want = pairs(&row["pos"]);
        let up: Vec<bool> = row["up"].as_array().unwrap().iter().map(|u| u.as_i64().unwrap() == 1).collect();
        assert_eq!(g.upright, up, "tick {ticks}: who is still standing differs");
        for (i, (a, b)) in g.pos.iter().zip(&want).enumerate() {
            let d = a.distance_to(*b);
            worst = worst.max(d);
            assert!(d <= TOL_M, "scenario {scenarios} tick {ticks} member {i}: rust ({}, {}) vs godot ({}, {}), {d} m apart", a.x, a.y, b.x, b.y);
        }
        ticks += 1;
    }
    assert!(scenarios >= 2 && ticks > 0, "the recording holds {scenarios} scenarios and {ticks} ticks");
    eprintln!("crowd: {scenarios} scenarios, {ticks} ticks, worst member error {worst} m");
}

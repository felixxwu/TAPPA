use game::world_systems::{loot, rallies, weather};
use serde_json::json;

fn known(id: &str) -> bool {
    ["a", "b", "c"].contains(&id)
}

#[test]
fn pool_drops_unknown_ids_and_empty_weights() {
    let pool = weather::parse_pool("a:2, x:1, b:0, c", &known);
    assert_eq!(pool, vec![("a".to_string(), 2.0), ("c".to_string(), 1.0)]);
}

#[test]
fn draw_is_deterministic_never_repeats_and_starts_at_first() {
    assert_eq!(weather::draw("a,b,c", &known, 7, 0, "b"), "b");
    let seq: Vec<String> = (0..40).map(|s| weather::draw("a,b,c", &known, 7, s, "a")).collect();
    assert_eq!(seq, (0..40).map(|s| weather::draw("a,b,c", &known, 7, s, "a")).collect::<Vec<_>>());
    assert!(seq.windows(2).all(|w| w[0] != w[1]));
}

#[test]
fn a_pool_with_no_usable_ids_holds_the_level_weather() {
    assert_eq!(weather::draw("", &known, 7, 3, "b"), "b");
    assert_eq!(weather::draw("x:1", &known, 7, 3, "b"), "b");
}


#[test]
fn engine_swap_conserves_mass_and_balance() {
    assert_eq!(loot::recompute_mass(1000.0, 100.0, 100.0), 1000.0);
    assert_eq!(loot::recompute_weight_front(1000.0, 0.5, 100.0, 100.0, 0.8), 0.5);
    assert!(loot::recompute_weight_front(1000.0, 0.5, 100.0, 200.0, 0.8) > 0.5);
}

#[test]
fn crowd_groups_leave_the_start_control_and_turn_with_the_line() {
    let a = rallies::crowd_groups(0.0, 0.0, 0.0);
    assert!(!a.is_empty());
    let b = rallies::crowd_groups(10.0, 20.0, 0.0);
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(&b).all(|(p, q)| (q.0 - p.0 - 10.0).abs() < 1e-9 && (q.1 - p.1 - 20.0).abs() < 1e-9));
}

#[test]
fn variant_pick_is_stable_and_from_the_seeds() {
    assert_eq!(rallies::variant_for("r", "start", &[]), None);
    let v = rallies::variant_for("r", "start", &[9, 3, 5]);
    assert!([3, 5, 9].contains(&v.unwrap()));
    assert_eq!(v, rallies::variant_for("r", "start", &[5, 9, 3]));
}

mod spectators {
    use game::crowd::{point_grid, RoadCells, V2};
    use game::spectators::{assign_models, edge_homes, near_point, place, umbrella_weather, wants_alive};

    fn strip() -> (Vec<(i32, i32)>, RoadCells) {
        let cells: Vec<(i32, i32)> = (-40..40).flat_map(|x| (-4..4).map(move |z| (x, z))).collect();
        let set = cells.iter().copied().collect();
        (cells, set)
    }

    #[test]
    fn groups_appear_inside_spawn_and_stay_until_despawn() {
        assert!(wants_alive(false, 100.0, 150.0, 200.0));
        assert!(!wants_alive(false, 170.0, 150.0, 200.0));
        assert!(wants_alive(true, 170.0, 150.0, 200.0));
        assert!(!wants_alive(true, 210.0, 150.0, 200.0));
    }

    #[test]
    fn placement_is_seeded_clear_of_road_and_spaced() {
        let (_, road) = strip();
        let obstacles = point_grid(&[V2::new(6.0, 6.0)], 2.0);
        let go = |seed| place(V2::new(0.0, 8.0), 7.0, 12, 1.0, &road, &obstacles, 2.0, 1.5, seed);
        let a = go(5);
        assert_eq!(a, go(5));
        assert!(!a.is_empty());
        for (i, p) in a.iter().enumerate() {
            assert!(!road.contains(&game::crowd::cell_of(*p)));
            assert!(p.distance_to(V2::new(6.0, 6.0)) > 1.5);
            assert!(a[i + 1..].iter().all(|q| q.distance_to(*p) >= 1.0));
        }
    }

    #[test]
    fn homes_step_back_from_the_edge_and_stay_off_the_road() {
        let (cells, road) = strip();
        let members: Vec<V2> = (0..6).map(|i| V2::new(i as f32 * 2.0 - 5.0, 6.0)).collect();
        let homes = edge_homes(&members, &cells, &road, &|_| false, 0.75, 1.5);
        assert_eq!(homes.len(), members.len());
        for (h, m) in homes.iter().zip(&members) {
            assert!(!road.contains(&game::crowd::cell_of(*h)));
            assert!(h.distance_to(*m) < 8.0);
        }
        assert_eq!(edge_homes(&members, &[], &RoadCells::new(), &|_| false, 0.75, 1.5), members);
    }

    #[test]
    fn a_home_steps_back_past_a_wall_at_the_road_edge() {
        let (cells, road) = strip();
        let wall = point_grid(&[V2::new(0.0, 3.0)], 1.5);
        let blocked = |p: V2| near_point(p, &wall, 1.5, 1.5);
        let member = V2::new(0.25, 9.0);
        let open = edge_homes(&[member], &cells, &road, &|_| false, 0.75, 0.75)[0];
        assert!(blocked(open), "with nothing in the way the home is where the wall stands: {open:?}");
        let home = edge_homes(&[member], &cells, &road, &blocked, 0.75, 0.75)[0];
        assert!(!blocked(home), "{home:?}");
        assert!(home.y > open.y && home.y < member.y, "still as near the road as the wall allows: {home:?}");
    }

    #[test]
    fn models_are_in_range_and_stable() {
        let a = assign_models(30, 10, 77, false);
        assert_eq!(a, assign_models(30, 10, 77, false));
        assert!(a.iter().all(|m| *m < 10));
        assert_eq!(assign_models(5, 1, 77, false), vec![0; 5]);
        assert_eq!(assign_models(5, 1, 77, true), vec![0; 5]);
    }

    #[test]
    fn umbrellas_come_from_the_storm_weather_only() {
        assert!(umbrella_weather("storm"));
        for weather in ["", "dry", "fog", "snow", "night", "sandstorm"] {
            assert!(!umbrella_weather(weather), "{weather}");
            let dry = assign_models(40, 40, 77, umbrella_weather(weather));
            assert!(dry.iter().all(|m| *m < 20), "{weather}: {dry:?}");
        }
        let wet = assign_models(40, 40, 77, umbrella_weather("storm"));
        assert!(wet.iter().all(|m| (20..40).contains(m)), "{wet:?}");
    }
}

#[test]
fn rally_lines_cover_both_ends_of_the_named_rally_only() {
    let level = serde_json::json!({"rallies": [
        {"name": "A", "start": {"x": 1.0, "z": 2.0, "yaw": 0.5}, "finish": {"x": 3.0, "z": 4.0}},
        {"name": "B", "start": {"x": 9.0, "z": 9.0}, "finish": {"x": 8.0, "z": 8.0}}]});
    let seeds = [7, 3];
    let lines = game::world::rally_lines(&level, "A", &seeds);
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].1, lines[0].2, lines[0].3), (1.0, 2.0, 0.5));
    assert_eq!((lines[1].1, lines[1].2, lines[1].3), (3.0, 4.0, 0.0));
    assert!(lines.iter().all(|l| seeds.contains(&l.0)));
    assert!(game::world::rally_lines(&level, "", &seeds).is_empty());
    assert!(game::world::rally_lines(&level, "A", &[]).is_empty());
}

#[test]
fn a_start_line_is_lit_from_the_same_side_of_the_world_whichever_way_it_faces() {
    let lit = |yaw: f64| game::world::dress_line(&game::world::LinePose { seed: game::world::line_seeds()[0], x: 0.0, y: 0.0, z: 0.0, yaw, stage: None }, &|_, _| 0.0).mesh;
    let (ahead, back) = (lit(0.0), lit(std::f64::consts::PI));
    let mut fronts = 0;
    for (n, (a, b)) in ahead.nrm.chunks(3).zip(ahead.col.iter().step_by(3).zip(back.col.iter().step_by(3))) {
        if n[2] > 0.99 && *a > 0.1 {
            assert!(b < a, "a face turned away from the sun should be darker: {b}, not under {a}");
            fronts += 1;
        }
    }
    assert!(fronts > 0);
}

#[test]
fn line_labels_turn_with_the_line_and_face_along_their_own_z() {
    let texts = serde_json::json!([
        {"text": "HI", "color": "#f00", "w": 2.0, "h": 0.5, "p": [1.0, 3.0, 0.0], "q": [0.0, 0.0, 0.0, 1.0]},
        {"text": "HI", "color": "#00ff80", "p": [0.0, 3.0, 0.0], "q": [0.0, 1.0, 0.0, 0.0]}]);
    let l = rallies::line_labels(&texts, 10.0, 5.0, 20.0, std::f64::consts::FRAC_PI_2);
    assert_eq!(l.len(), 2);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
    assert!(near(l[0].pos[0], 10.0) && near(l[0].pos[1], 8.0) && near(l[0].pos[2], 19.0));
    assert!(near(l[0].normal[0], 1.0) && near(l[0].normal[2], 0.0), "+z turned a quarter lands on +x");
    assert!(near(l[1].normal[0], -1.0), "the back-to-back copy faces the other way");
    assert_eq!(l[0].color, [1.0, 0.0, 0.0, 1.0]);
    assert!(near(l[1].color[1], 1.0) && near(l[1].color[2], 128.0 / 255.0));
}

#[test]
fn rally_names_list_the_level_rallies_in_order() {
    let level = serde_json::json!({"rallies": [{"name": "A"}, {"name": "B"}, {}]});
    assert_eq!(game::world::rally_names(&level), vec!["A".to_string(), "B".to_string()]);
    assert!(game::world::rally_names(&serde_json::json!({})).is_empty());
}

#[test]
fn shop_labels_come_from_shop_entries_only() {
    let head = |kind: &str| json!({"kind": kind, "np": 0, "shop": 0, "x": 4.0, "z": 6.0, "yaw": 0.0, "parts": [], "box": [0, 1, 0, 1, 4], "texts": [{"text": "OPEN", "p": [0.0, 3.0, 0.0], "q": [0.0, 0.0, 0.0, 1.0]}]});
    let list = serde_json::to_vec(&json!([head("shop"), head("farm"), head("shop")])).unwrap();
    let mut bin = (list.len() as u32).to_le_bytes().to_vec();
    bin.extend(list);
    let l = game::world::shop_labels(&|_, _| 10.0, &assets::buildings::parse_bin(&bin).unwrap()).unwrap();
    assert_eq!(l.len(), 2, "farms are not shops");
    assert_eq!(l[0].text, "OPEN");
    assert!((l[0].pos[0] - 4.0).abs() < 1e-5 && (l[0].pos[1] - 13.0).abs() < 1e-5 && (l[0].pos[2] - 6.0).abs() < 1e-5);
}

#[test]
fn a_look_fades_between_weathers_and_crossfades_the_night_sky_in_instead_of_swapping_it() {
    let day = weather::Look { fog_end: 1000.0, light: 1.0, ..Default::default() };
    let night = weather::Look { fog_end: 1000.0, light: 0.2, night_sky: 1.0, ..Default::default() };
    assert_eq!(weather::blend(&day, &night, 0.0), day);
    assert_eq!(weather::blend(&day, &night, 1.0).night_sky, night.night_sky);
    let half = weather::blend(&day, &night, 0.5);
    assert!(half.light > night.light && half.light < day.light);
    assert!(half.night_sky > 0.0 && half.night_sky < 1.0, "the sky is part way between day and night");
    let mut last = 0.0;
    for i in 0..=20 {
        let sky = weather::blend(&day, &night, i as f32 / 20.0).night_sky;
        assert!(sky >= last && sky - last < 0.2, "the night sky comes in smoothly: {last} -> {sky}");
        last = sky;
    }
}

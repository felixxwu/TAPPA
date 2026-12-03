use game::hud::banner::{Banner, DeliveryWatch};
use game::hud::map_page::{MapInput, MapPage, Picked};
use game::hud::route_arrow::{corners, rows};
use game::hud::codec::{base64_decode, base64_encode, zlib_inflate, zlib_store};
use game::hud::dial;
use game::hud::discovery::Discovery;
use game::hud::hud::{corner_index, grip_color, grip_text, Damage, Hud};
use game::hud::map::{reveal_now, box_of, known, nearest, place_names, reveal_at_car, MapView};
use game::hud::minimap::{Minimap, MinimapCfg};
use game::hud::route_arrow::{ahead, next_junction, nearest_point};
use game::trace::discovered_count;
use serde_json::json;
use ui::{theme, DrawList};

#[test]
fn stamp_shows_only_near_the_spot() {
    let mut d = Discovery::new(1000.0, 10.0);
    assert_eq!(d.shown([100.0, -50.0]), 0.0);
    assert!(d.stamp([100.0, -50.0], 200.0, 40.0));
    assert_eq!(d.shown([100.0, -50.0]), 1.0);
    assert_eq!(d.shown([100.0, 90.0]), 1.0);
    let edge = d.shown([285.0, -50.0]);
    assert!(edge > 0.0 && edge < 1.0);
    assert_eq!(d.shown([360.0, -50.0]), 0.0);
    assert_eq!(d.shown([-400.0, 400.0]), 0.0);
    assert_eq!(d.shown([5000.0, 0.0]), 0.0);
}

#[test]
fn restamping_the_same_spot_changes_nothing() {
    let mut d = Discovery::new(600.0, 10.0);
    d.stamp([0.0, 0.0], 100.0, 20.0);
    d.changed = false;
    assert!(!d.stamp([0.0, 0.0], 100.0, 20.0));
    assert!(!d.changed);
    assert!(!d.stamp([0.0, 0.0], 50.0, 20.0));
    assert_eq!(d.shown([70.0, 0.0]), 1.0);
}

#[test]
fn stamp_near_the_edge_stays_in_the_grid() {
    let mut d = Discovery::new(600.0, 10.0);
    d.stamp([299.0, 299.0], 150.0, 30.0);
    d.stamp([-400.0, 0.0], 150.0, 30.0);
    assert_eq!(d.shown([295.0, 295.0]), 1.0);
    assert_eq!(d.shown([-295.0, 0.0]), 1.0);
}

#[test]
fn fog_is_clear_where_shown() {
    let mut d = Discovery::new(600.0, 10.0);
    d.stamp([0.0, 0.0], 100.0, 20.0);
    let px = d.fog_rgba([1, 2, 3]);
    let at = |x: usize, y: usize| px[(y * d.cells + x) * 4 + 3];
    assert_eq!(at(d.cells / 2, d.cells / 2), 0);
    assert_eq!(at(0, 0), 255);
    assert_eq!(&px[0..3], &[1, 2, 3]);
}

#[test]
fn save_round_trip_and_mismatches() {
    let mut d = Discovery::new(600.0, 10.0);
    d.stamp([50.0, 50.0], 80.0, 20.0);
    let saved = d.to_save("res://a.json");
    let mut back = Discovery::new(600.0, 10.0);
    assert!(back.load_save(&saved, "res://a.json"));
    assert_eq!(back.grid, d.grid);
    let mut other = Discovery::new(600.0, 10.0);
    assert!(!other.load_save(&saved, "res://b.json"));
    assert!(!Discovery::new(600.0, 20.0).load_save(&saved, "res://a.json"));
    assert!(!Discovery::new(800.0, 10.0).load_save(&saved, "res://a.json"));
    assert!(!other.load_save(&json!(null), "res://a.json"));
    assert_eq!(other.shown([50.0, 50.0]), 0.0);
}

#[test]
fn codec_round_trips_any_bytes() {
    let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    assert_eq!(zlib_inflate(&zlib_store(&data)).unwrap(), data);
    assert_eq!(zlib_inflate(&zlib_store(&[])).unwrap(), Vec::<u8>::new());
    for n in 0..5 {
        let b = vec![9u8; n];
        assert_eq!(base64_decode(&base64_encode(&b)).unwrap(), b);
    }
    assert_eq!(base64_encode(b"Man"), "TWFu");
    assert_eq!(base64_encode(b"Ma"), "TWE=");
}

#[test]
fn discovered_count_follows_the_grid() {
    let mut d = Discovery::new(600.0, 10.0);
    assert_eq!(discovered_count(&d.grid), 0);
    d.stamp([0.0, 0.0], 50.0, 10.0);
    let n = discovered_count(&d.grid);
    assert!(n > 0 && n < d.grid.len() as i64);
    assert!(!d.stamp([0.0, 0.0], 50.0, 10.0));
    assert_eq!(discovered_count(&d.grid), n);
}

#[test]
fn map_conversions_invert_and_fit_the_level() {
    let m = MapView { size: [1280.0, 720.0], center: [30.0, -40.0], zoom: 0.7, size_m: 3000.0 };
    assert_eq!(m.fit_zoom(), 720.0 / 3000.0);
    for w in [[0.0, 0.0], [-500.0, 900.0], [123.4, -56.7]] {
        let back = m.to_world(m.to_screen(w));
        assert!((back[0] - w[0]).abs() < 1e-3 && (back[1] - w[1]).abs() < 1e-3);
    }
    assert_eq!(m.to_screen(m.center), [640.0, 360.0]);
}

#[test]
fn only_discovered_markers_are_found_and_hoverable() {
    let mut d = Discovery::new(1000.0, 10.0);
    d.stamp([0.0, 0.0], 100.0, 10.0);
    let pts = [[0.0, 0.0], [400.0, 400.0], [50.0, 0.0]];
    let found = known(&d, &pts);
    assert_eq!(found, vec![[0.0, 0.0], [50.0, 0.0]]);
    assert_eq!(nearest(&found, [45.0, 5.0]), Some([50.0, 0.0]));
    assert_eq!(nearest(&[], [0.0, 0.0]), None);
    let m = MapView { size: [800.0, 800.0], center: [0.0, 0.0], zoom: 1.0, size_m: 800.0 };
    assert_eq!(m.hovered(&found, [405.0, 400.0]), Some([0.0, 0.0]));
    assert_eq!(m.hovered(&found, [452.0, 402.0]), Some([50.0, 0.0]));
    assert_eq!(m.hovered(&found, [600.0, 600.0]), None);
}

#[test]
fn reveal_waits_for_a_cell_of_movement() {
    let mut d = Discovery::new(1000.0, 10.0);
    let mut at = None;
    assert!(reveal_at_car(&mut d, &mut at, [0.0, 0.0]));
    assert!(!reveal_at_car(&mut d, &mut at, [3.0, 0.0]));
    assert_eq!(at, Some([0.0, 0.0]));
    assert!(reveal_at_car(&mut d, &mut at, [300.0, 0.0]));
}

#[test]
fn names_stack_instead_of_overlapping() {
    let anchors = [[100.0, 100.0], [100.0, 104.0]];
    let r = place_names(&anchors, &[80.0, 80.0], 18.0, [0.0, 0.0, 400.0, 400.0], None);
    let (a, b) = (r[0].unwrap(), r[1].unwrap());
    let pad = 3.0;
    let apart = a[0] + a[2] + pad <= b[0] - pad || b[0] + b[2] + pad <= a[0] - pad || a[1] + a[3] + pad <= b[1] - pad || b[1] + b[3] + pad <= a[1] - pad;
    assert!(apart);
    assert_eq!(place_names(&anchors, &[0.0, 80.0], 18.0, [0.0, 0.0, 400.0, 400.0], None)[0], None);
    assert!(place_names(&[[5.0, 5.0]], &[80.0], 18.0, [0.0, 0.0, 20.0, 20.0], None)[0].is_none());
    let first = place_names(&anchors, &[80.0, 80.0], 18.0, [0.0, 0.0, 400.0, 400.0], Some(1));
    assert_eq!(first[1].unwrap()[0], 112.0);
}

#[test]
fn box_of_grows_by_ten() {
    assert_eq!(box_of(&[[0.0, 0.0], [10.0, 20.0]]), [-10.0, -10.0, 30.0, 40.0]);
}

#[test]
fn minimap_redraws_after_moving_or_a_new_route() {
    let cfg = MinimapCfg::default();
    let mut m = Minimap::default();
    let f = m.refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
    assert!(f.redraw);
    let f = m.refresh(&cfg, [5.0, 0.0], [0.0, -1.0], false);
    assert!(!f.redraw && f.car_uv[0] > 0.5);
    assert!(m.refresh(&cfg, [5.0, 0.0], [0.0, -1.0], true).redraw);
    assert!(m.refresh(&cfg, [500.0, 0.0], [0.0, -1.0], false).redraw);
    assert!(m.route_due(&cfg, [0.0, 0.0], "a"));
    assert!(!m.route_due(&cfg, [10.0, 0.0], "a"));
    assert!(m.route_due(&cfg, [10.0, 0.0], "b"));
    assert!(m.route_due(&cfg, [200.0, 0.0], "b"));
    assert!(m.route_due(&cfg, [200.0, 0.0], ""));
    assert!(!m.route_due(&cfg, [200.0, 0.0], ""));
}

#[test]
fn route_arrow_finds_the_next_junction_in_reach() {
    let pts = [[0.0, 0.0], [30.0, 0.0], [60.0, 0.0], [90.0, 0.0], [200.0, 0.0]];
    let j = [false, false, true, false, true];
    assert_eq!(nearest_point(&pts, [29.0, 3.0]), Some(1));
    assert_eq!(nearest_point(&[], [0.0, 0.0]), None);
    assert_eq!(next_junction(&pts, &j, Some(0), 70.0), Some(2));
    assert_eq!(next_junction(&pts, &j, Some(2), 70.0), None);
    assert_eq!(next_junction(&pts, &j, None, 70.0), None);
    assert_eq!(ahead(&pts, 0, 10.0), 1);
    assert_eq!(ahead(&pts, 3, 1000.0), 4);
}

#[test]
fn banner_fades_in_holds_and_ends() {
    let font = ui::text::test_font(8.0);
    let mut b = Banner::default();
    assert!(!b.is_showing());
    b.show("done", "+$100");
    assert_eq!(b.alpha(), 0.0);
    b.tick(0.3);
    assert!(b.alpha() > 0.0 && b.alpha() < 1.0);
    b.tick(1.0);
    assert_eq!(b.alpha(), 1.0);
    let mut out = DrawList::default();
    b.paint([1280.0, 720.0], &font, &mut out);
    assert!(out.quads.len() > 1);
    b.tick(3.0);
    assert!(!b.is_showing());
    let mut out = DrawList::default();
    b.paint([1280.0, 720.0], &font, &mut out);
    assert!(out.quads.is_empty());
}

#[test]
fn dial_scale_and_gauges() {
    assert!(dial::scale_for(6500.0) >= 6500.0 + 1000.0);
    assert_eq!(dial::scale_for(6500.0) % 1000.0, 0.0);
    assert_eq!(dial::angle_at(-1.0), dial::angle_at(0.0));
    assert_eq!(dial::angle_at(2.0), dial::angle_at(1.0));
    assert_eq!(dial::bezel_lit(1.0), dial::BEZEL_SEGMENTS);
    assert_eq!(dial::pips_lit(0.0), 0);
    assert_eq!(dial::pips_lit(1.0), dial::NITROUS_PIPS);
    assert_eq!(dial::pips_lit(0.01), 1);
    let font = ui::text::test_font(8.0);
    let mut out = DrawList::default();
    dial::Dial { hp: 0.5, boost: 0.5, nitrous: 0.5, ..Default::default() }.paint([0.0, 0.0], &font, 0.0, &mut out);
    assert!(out.quads.len() > 50);
    let glyphs = |speed_mph: f32| {
        let mut out = DrawList::default();
        dial::Dial { speed_mph, ..Default::default() }.paint([0.0, 0.0], &font, 0.0, &mut out);
        out.quads.len()
    };
    assert!(glyphs(123.4) > glyphs(1.0), "the dial writes the speed");
    let last = |speed_mph: f32| {
        let mut out = DrawList::default();
        dial::Dial { speed_mph, ..Default::default() }.paint([0.0, 0.0], &font, 0.0, &mut out);
        format!("{:?}", out.quads.last().unwrap())
    };
    assert_eq!(last(8.0), last(123.0), "the mph label stays put");
}

#[test]
fn grip_cells_map_to_corners_and_colour_by_limit() {
    assert_eq!(corner_index(false, -0.8), 0);
    assert_eq!(corner_index(false, 0.8), 1);
    assert_eq!(corner_index(true, -0.8), 2);
    assert_eq!(corner_index(true, 0.8), 3);
    assert_eq!(grip_text("FL", -1.0), "FL  --");
    assert_eq!(grip_text("RR", 1.234), "RR 123%");
    assert_eq!(grip_color(-1.0), theme::INK);
    assert_eq!(grip_color(0.5), theme::INK);
    assert_eq!(grip_color(0.95), theme::GOLD);
    assert_eq!(grip_color(1.0), theme::RED);
}

#[test]
fn damage_drives_the_rim_flash_and_cooling_warning() {
    let hurt = |hp: f32| Damage { hp, max_hp: 100.0, thermal: true, cooling_broken: true, temp_fraction: 0.9, overheating: false };
    let mut h = Hud::default();
    h.update_damage(Some(hurt(100.0)), true, 0.3, 0.016);
    assert_eq!(h.dial.hp, 1.0);
    assert_eq!(h.impact_flash, 0.0);
    h.update_damage(Some(hurt(80.0)), true, 0.3, 0.0);
    assert!(h.impact_flash > 0.0);
    h.update_damage(Some(hurt(80.0)), true, 0.3, 10.0);
    assert_eq!(h.impact_flash, 0.0);
    assert_eq!(h.dial.temp, 0.9);
    assert_eq!(h.cooling_text, "RADIATOR DAMAGED");
    h.update_damage(Some(hurt(10.0)), true, 0.3, 0.1);
    assert!(h.dial.hp_color[3] < 1.0);
    h.update_damage(Some(hurt(10.0)), false, 0.3, 0.1);
    assert!(h.dial.hp < 0.0);
    h.update_damage(None, true, 0.3, 0.1);
    assert!(h.dial.temp < 0.0 && h.cooling_text.is_empty());
}

#[test]
fn delivery_watch_announces_start_finish_and_loss() {
    let mut w = DeliveryWatch::default();
    let job = json!({"cargo": "Logs", "to": "Harbour"});
    assert_eq!(w.update(&json!({}), 0, 100.0), None);
    let (title, sub) = w.update(&job, 0, 100.0).unwrap();
    assert_eq!(title, "Delivery started");
    assert!(sub.contains("logs") && sub.contains("Harbour"));
    assert_eq!(w.update(&job, 0, 100.0), None);
    assert_eq!(w.update(&json!({}), 50, 100.0).unwrap().0, "Delivery complete");
    w.update(&job, 50, 100.0);
    assert_eq!(w.update(&json!({}), 50, 40.0).unwrap().0, "Cargo destroyed");
}

#[test]
fn delivery_watch_stays_quiet_on_the_first_look() {
    let mut w = DeliveryWatch::default();
    assert_eq!(w.update(&json!({"cargo": "Logs", "to": "x"}), 0, 100.0), None);
}

#[test]
fn arrow_points_along_the_road_and_faces_the_eye() {
    let pos = [0.0, 0.0, -10.0];
    let r = rows(pos, [1.0, 0.0], [0.0, 5.0, 0.0]);
    assert!(r.iter().all(|v| v.is_finite()));
    let tip = corners(pos, [1.0, 0.0], [0.0, 5.0, 0.0])[7];
    assert!((tip[0] - 2.0).abs() < 1e-5 && tip[1].abs() < 1e-5 && (tip[2] + 10.0).abs() < 1e-5);
    let wing = corners(pos, [1.0, 0.0], [0.0, 5.0, -10.0])[6];
    assert!(wing[1].abs() < 1e-5, "seen from straight above the arrow lies flat");
    let side = corners(pos, [1.0, 0.0], [0.0, 0.0, 5.0])[6];
    assert!((side[2] + 10.0).abs() < 1e-5 && side[1].abs() > 0.5, "seen from the side it stands up to face the eye");
}

const SCREEN: [f32; 2] = [1280.0, 720.0];
const LEVEL_M: f32 = 4000.0;

fn open_map() -> MapPage {
    let mut m = MapPage::default();
    m.open_at([100.0, -50.0], SCREEN, LEVEL_M);
    m
}

#[test]
fn map_opens_on_the_car_and_toggles_closed() {
    let mut m = open_map();
    assert!(m.open && m.center == [100.0, -50.0]);
    assert!(m.zoom > 0.0);
    m.input(MapInput::Toggle, SCREEN, LEVEL_M, &[], &[]);
    assert!(!m.open);
}

#[test]
fn map_wheel_zoom_keeps_the_spot_under_the_cursor() {
    let mut m = open_map();
    let at = [900.0, 200.0];
    let before = m.view(SCREEN, LEVEL_M).to_world(at);
    m.input(MapInput::Wheel { dy: -1.0, at }, SCREEN, LEVEL_M, &[], &[]);
    let after = m.view(SCREEN, LEVEL_M).to_world(at);
    assert!((before[0] - after[0]).abs() < 0.01 && (before[1] - after[1]).abs() < 0.01);
}

#[test]
fn map_zoom_stays_in_range() {
    let mut m = open_map();
    let fit = m.view(SCREEN, LEVEL_M).fit_zoom();
    for _ in 0..60 {
        m.input(MapInput::Zoom(1.5), SCREEN, LEVEL_M, &[], &[]);
    }
    assert!(m.zoom <= 20.0);
    for _ in 0..60 {
        m.input(MapInput::Zoom(1.0 / 1.5), SCREEN, LEVEL_M, &[], &[]);
    }
    assert!(m.zoom >= fit * 0.5 - 1e-6);
}

#[test]
fn map_drag_pans_but_a_click_picks() {
    let mut m = open_map();
    let tele = [[100.0, -50.0]];
    let mid = m.view(SCREEN, LEVEL_M).to_screen(tele[0]);
    m.input(MapInput::Down(mid), SCREEN, LEVEL_M, &tele, &[]);
    m.input(MapInput::Move([mid[0] + 100.0, mid[1]]), SCREEN, LEVEL_M, &tele, &[]);
    assert!(m.center[0] < 100.0);
    assert_eq!(m.input(MapInput::Up([mid[0] + 100.0, mid[1]]), SCREEN, LEVEL_M, &tele, &[]), None);
    let mid = m.view(SCREEN, LEVEL_M).to_screen(tele[0]);
    m.input(MapInput::Down(mid), SCREEN, LEVEL_M, &tele, &[]);
    assert_eq!(m.input(MapInput::Up(mid), SCREEN, LEVEL_M, &tele, &[]), Some(Picked::Teleport(tele[0])));
}

#[test]
fn map_accept_picks_what_is_under_the_middle_and_prefers_teleports() {
    let mut m = open_map();
    let centre = m.center;
    assert_eq!(m.input(MapInput::Accept, SCREEN, LEVEL_M, &[], &[centre]), Some(Picked::Shop(centre)));
    assert_eq!(m.input(MapInput::Accept, SCREEN, LEVEL_M, &[centre], &[centre]), Some(Picked::Teleport(centre)));
    assert_eq!(m.input(MapInput::Accept, SCREEN, LEVEL_M, &[], &[]), None);
}

#[test]
fn pinch_keeps_the_point_between_the_fingers_fixed() {
    use game::hud::map_page::{MapInput, MapPage};
    let (size, size_m) = ([800.0, 600.0], 5000.0);
    let mut page = MapPage::default();
    page.open_at([1200.0, -900.0], size, size_m);
    page.zoom_by(4.0, [400.0, 300.0], size, size_m);
    let (from, to) = ([[300.0, 250.0], [500.0, 350.0]], [[250.0, 240.0], [650.0, 400.0]]);
    let mid = |p: [[f32; 2]; 2]| [(p[0][0] + p[1][0]) / 2.0, (p[0][1] + p[1][1]) / 2.0];
    let world = page.view(size, size_m).to_world(mid(from));
    let before = page.zoom;
    page.input(MapInput::Pinch { from, to }, size, size_m, &[], &[]);
    let back = page.view(size, size_m).to_screen(world);
    assert!((back[0] - mid(to)[0]).abs() < 0.01 && (back[1] - mid(to)[1]).abs() < 0.01, "{back:?}");
    assert!(page.zoom > before, "fingers spread apart zoom in");
}

#[test]
fn pinch_zoom_is_clamped_and_ignores_fingers_on_one_spot() {
    use game::hud::map_page::MapPage;
    let (size, size_m) = ([800.0, 600.0], 5000.0);
    let mut page = MapPage::default();
    page.open_at([0.0, 0.0], size, size_m);
    let fit = page.view(size, size_m).fit_zoom();
    page.pinch_by([[400.0, 300.0], [401.0, 300.0]], [[0.0, 300.0], [800.0, 300.0]], size, size_m);
    assert!(page.zoom <= 20.0 + 1e-3);
    page.pinch_by([[0.0, 300.0], [800.0, 300.0]], [[399.0, 300.0], [401.0, 300.0]], size, size_m);
    assert!(page.zoom >= fit * 0.5 - 1e-6);
    let (z, c) = (page.zoom, page.center);
    page.pinch_by([[10.0, 10.0], [10.0, 10.0]], [[0.0, 0.0], [90.0, 0.0]], size, size_m);
    assert_eq!((page.zoom, page.center), (z, c));
}

#[test]
fn wheel_zoom_keeps_the_world_point_under_the_cursor() {
    use game::hud::map_page::{wheel_factor, MapInput, MapPage};
    let (size, size_m) = ([1024.0, 576.0], 5000.0);
    let mut page = MapPage::default();
    page.open_at([300.0, -700.0], size, size_m);
    for (dy, at) in [(1.0, [900.0, 100.0]), (-1.0, [50.0, 500.0]), (1.0, [900.0, 100.0]), (14.5, [300.0, 300.0]), (-0.4, [10.0, 10.0])] {
        let w = page.view(size, size_m).to_world(at);
        page.input(MapInput::Wheel { dy, at }, size, size_m, &[], &[]);
        let back = page.view(size, size_m).to_screen(w);
        assert!((back[0] - at[0]).abs() < 0.05 && (back[1] - at[1]).abs() < 0.05, "{back:?} vs {at:?}");
    }
    assert!(wheel_factor(1.0) > 1.0 && wheel_factor(-1.0) < 1.0 && wheel_factor(0.5) > 1.0);
}

#[test]
fn reopening_keeps_the_zoom_and_never_opens_below_the_fit() {
    let mut m = open_map();
    let fit = m.view(SCREEN, LEVEL_M).fit_zoom();
    assert!(m.zoom >= fit);
    m.zoom_by(3.0, [640.0, 360.0], SCREEN, LEVEL_M);
    let zoomed = m.zoom;
    m.open_at([0.0, 0.0], SCREEN, LEVEL_M);
    assert_eq!(m.zoom, zoomed);
    m.zoom = 0.0;
    m.open_at([0.0, 0.0], SCREEN, LEVEL_M);
    assert_eq!(m.zoom, fit);
}

#[test]
fn held_pan_moves_the_centre_every_frame_and_slower_when_zoomed_in() {
    let mut m = open_map();
    let c = m.center;
    for _ in 0..30 {
        m.pan_held([1.0, 0.0], 1.0 / 60.0);
    }
    let moved = m.center[0] - c[0];
    assert!(moved > 0.0 && m.center[1] == c[1]);
    m.zoom *= 2.0;
    let c = m.center;
    for _ in 0..30 {
        m.pan_held([1.0, 0.0], 1.0 / 60.0);
    }
    assert!((m.center[0] - c[0] - moved / 2.0).abs() < 1e-3);
    let c = m.center;
    m.pan_held([0.0, 0.0], 1.0);
    assert_eq!(m.center, c);
    m.open = false;
    m.pan_held([1.0, 0.0], 1.0);
    assert_eq!(m.center, c);
}

#[test]
fn hovering_then_clicking_a_teleport_spot_picks_it() {
    let mut m = open_map();
    let tele = [[130.0, -20.0]];
    let spot = m.view(SCREEN, LEVEL_M).to_screen(tele[0]);
    m.input(MapInput::Move([spot[0] + 3.0, spot[1] - 2.0]), SCREEN, LEVEL_M, &tele, &[]);
    assert_eq!(m.view(SCREEN, LEVEL_M).hovered(&tele, m.cursor.unwrap()), Some(tele[0]));
    m.input(MapInput::Down(spot), SCREEN, LEVEL_M, &tele, &[]);
    assert_eq!(m.input(MapInput::Up(spot), SCREEN, LEVEL_M, &tele, &[]), Some(Picked::Teleport(tele[0])));
}

#[test]
fn fresh_and_teleported_cars_reveal_at_once() {
    let mut d = Discovery::new(2000.0, 10.0);
    let mut at = None;
    assert!(reveal_now(at, [100.0, 50.0]));
    assert!(reveal_at_car(&mut d, &mut at, [100.0, 50.0]));
    assert!(d.shown([100.0, 50.0]) > 0.0);
    assert!(!reveal_now(at, [110.0, 50.0]));
    assert!(reveal_now(at, [600.0, 50.0]));
    assert!(reveal_at_car(&mut d, &mut at, [600.0, 50.0]));
    assert!(d.shown([600.0, 50.0]) > 0.0);
}

#[test]
fn reveal_all_shows_every_spot_and_marks_the_grid_for_saving() {
    let mut d = Discovery::new(1000.0, 10.0);
    d.reveal_all();
    assert!(d.changed);
    assert_eq!(d.shown([-490.0, 490.0]), 1.0);
    assert_eq!(d.shown([0.0, 0.0]), 1.0);
}

#[test]
fn off_road_warning_waits_then_counts_down_to_zero() {
    use game::hud::chrome::off_road_text;
    assert_eq!(off_road_text(0.5, 1.0, 5.0), None);
    let shown = off_road_text(1.5, 1.0, 5.0).unwrap();
    assert!(shown.ends_with("3.5"), "{shown}");
    assert!(off_road_text(9.0, 1.0, 5.0).unwrap().ends_with("0.0"));
}

#[test]
fn distance_left_follows_the_route_and_reads_in_km() {
    use game::hud::chrome::distance_text;
    use game::hud::nav::route_left;
    assert_eq!(route_left([0.0, 0.0], &[[300.0, 0.0], [300.0, 400.0]], [300.0, 1000.0]), 1300.0);
    assert_eq!(route_left([0.0, 0.0], &[], [0.0, 50.0]), 50.0);
    assert_eq!(distance_text(2449.0), "2.4 km");
}

#[test]
fn a_small_touchpad_scroll_zooms_less_than_a_wheel_notch() {
    use game::hud::map_page::wheel_factor;
    let (small, notch) = (wheel_factor(0.02), wheel_factor(1.0));
    assert!(small > 1.0 && small < notch);
    let many: f32 = (0..50).map(|_| small).product();
    assert!((many - notch).abs() < 1e-3, "scrolling a notch's worth in pieces zooms the same");
}

#[test]
fn teleport_anywhere_picks_empty_ground_only_when_on() {
    let mut m = MapPage::default();
    m.open_at([0.0, 0.0], SCREEN, LEVEL_M);
    assert_eq!(m.input(MapInput::Accept, SCREEN, LEVEL_M, &[], &[]), None);
    m.anywhere = true;
    assert_eq!(m.input(MapInput::Accept, SCREEN, LEVEL_M, &[], &[]), Some(Picked::Teleport(m.center)));
}

#[test]
fn a_wheel_before_the_mouse_has_moved_zooms_about_the_screen_middle() {
    use game::hud::map_page::{MapInput, MapPage};
    let (screen, size_m) = ([800.0, 400.0], 1000.0);
    let mut page = MapPage::default();
    page.open_at([100.0, 50.0], screen, size_m);
    page.input(MapInput::Wheel { dy: 1.0, at: [-1.0, -1.0] }, screen, size_m, &[], &[]);
    assert_eq!(page.center, [100.0, 50.0]);
}

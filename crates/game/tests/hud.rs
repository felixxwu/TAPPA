use game::hud::banner::Banner;
use game::hud::route_arrow::{corners, rows};
use game::hud::dial;
use game::hud::hud::{corner_index, grip_color, grip_text, Damage, Hud};
use game::hud::minimap::{Minimap, MinimapCfg};
use game::hud::route_arrow::{ahead, next_junction, nearest_point};
use ui::{theme, DrawList, FontMetrics, Rect};

fn game_font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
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
    b.paint([1280.0, 720.0], 0.0, &font, &mut out);
    assert!(out.quads.len() > 1);
    b.tick(3.0);
    assert!(!b.is_showing());
    let mut out = DrawList::default();
    b.paint([1280.0, 720.0], 0.0, &font, &mut out);
    assert!(out.quads.is_empty());
}

#[test]
fn dial_scale_and_gauges() {
    assert!(dial::scale_for(6500.0) >= 6500.0 + 1000.0);
    assert_eq!(dial::scale_for(6500.0) % 1000.0, 0.0);
    assert_eq!(dial::angle_at(-1.0), dial::angle_at(0.0));
    assert_eq!(dial::angle_at(2.0), dial::angle_at(1.0));
    assert_eq!(dial::bezel_lit(1.0), dial::BEZEL_SEGMENTS);
    let font = ui::text::test_font(8.0);
    let mut out = DrawList::default();
    dial::Dial { hp: 0.5, boost: 0.5, ..Default::default() }.paint([0.0, 0.0], dial::SIZE, &font, 0.0, &mut out);
    assert!(out.quads.len() > 50);
    let glyphs = |speed_mph: f32| {
        let mut out = DrawList::default();
        dial::Dial { speed_mph, ..Default::default() }.paint([0.0, 0.0], dial::SIZE, &font, 0.0, &mut out);
        out.quads.len()
    };
    assert!(glyphs(123.4) > glyphs(1.0), "the dial writes the speed");
    let last = |speed_mph: f32| {
        let mut out = DrawList::default();
        dial::Dial { speed_mph, ..Default::default() }.paint([0.0, 0.0], dial::SIZE, &font, 0.0, &mut out);
        format!("{:?}", out.quads.last().unwrap())
    };
    assert_eq!(last(8.0), last(123.0), "the mph label stays put");
    let abs = |abs: Option<bool>| {
        let mut out = DrawList::default();
        dial::Dial { abs, ..Default::default() }.paint([0.0, 0.0], dial::SIZE, &font, 0.0, &mut out);
        out.quads
    };
    let (none, idle, active) = (abs(None), abs(Some(false)), abs(Some(true)));
    assert!(idle.len() > none.len(), "a car with ABS gets the light, one without gets nothing");
    assert_eq!(idle.len(), active.len());
    assert_ne!(format!("{idle:?}"), format!("{active:?}"), "the light changes colour while ABS works");
}

#[test]
fn dial_scales_with_screen_like_the_minimap() {
    let small = dial::home_rect([1280.0, 720.0], 18.0);
    let big = dial::home_rect([2560.0, 1440.0], 18.0);
    let cfg = MinimapCfg::default();
    assert_eq!(small[2], (720.0 * cfg.size_frac).round());
    assert_eq!(big[2], small[2] * 2.0);
    assert_eq!(big[0] + big[2], 2560.0 - 18.0);
    assert_eq!(big[1] + big[3], 1440.0 - 18.0);
    let font = ui::text::test_font(8.0);
    let right = |size: f32| {
        let mut out = DrawList::default();
        dial::Dial { hp: 0.5, boost: 0.5, ..Default::default() }.paint([0.0, 0.0], size, &font, 0.0, &mut out);
        out.quads.iter().map(|q| q.rect[0] + q.rect[2]).fold(0.0f32, f32::max)
    };
    assert!(right(dial::SIZE * 2.0) > right(dial::SIZE) * 1.5, "the dial grows with its size");
}

fn overlap(a: Rect, b: Rect) -> bool {
    let both = a.intersect(&b);
    both.w > dial::TOUCH && both.h > dial::TOUCH
}

#[test]
fn words_and_numbers_on_a_small_dial_never_cover_each_other() {
    let Some(font) = game_font() else { return };
    for size in [100.0, 108.0, 120.0, 140.0, 162.0, 190.0, dial::SIZE, dial::SIZE * 2.0] {
        for redline in [5000.0, 6500.0, 8500.0, 11000.0] {
            for (boost, overheating, abs) in [(-1.0, false, None), (0.5, false, Some(false)), (0.5, true, Some(true))] {
                let d = dial::Dial { redline_rpm: redline, scale_rpm: dial::scale_for(redline), boost, overheating, abs, ..Default::default() };
                let labels = d.labels(size, &font, 0.0);
                let boxes: Vec<Rect> = d.readout_boxes(size, &font).into_iter().chain(labels.iter().map(|l| l.ink)).collect();
                for (i, a) in boxes.iter().enumerate() {
                    assert!(boxes[..i].iter().all(|b| !overlap(*a, *b)), "size {size}, redline {redline}: {labels:?}");
                }
                assert!(!overheating || labels.iter().any(|l| l.text == "HOT"), "the overheating warning always shows");
                assert!(labels.iter().filter(|l| l.text.parse::<u32>().is_ok()).count() >= 4, "size {size}: the scale can still be read");
            }
        }
    }
}

#[test]
fn a_full_size_dial_keeps_every_word_and_number() {
    let Some(font) = game_font() else { return };
    let d = dial::Dial { boost: 0.5, abs: Some(false), ..Default::default() };
    let texts: Vec<String> = d.labels(dial::SIZE, &font, 0.0).into_iter().map(|l| l.text).collect();
    assert_eq!(texts, ["BOOST", "0", "1", "2", "3", "4", "5", "6", "7", "8", "X1000"]);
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
    let hurt = |hp: f32| Damage { hp, max_hp: 100.0, impact_loss_total: 100.0 - hp, thermal: true, cooling_broken: true, temp_fraction: 0.9, overheating: false };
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
fn an_overheating_car_says_so_and_only_tells_the_driver_to_ease_off_when_that_cools_it() {
    let warning = |cooling_broken: bool, overheating: bool| {
        let mut h = Hud::default();
        h.update_damage(Some(Damage { hp: 50.0, max_hp: 100.0, impact_loss_total: 0.0, thermal: true, cooling_broken, temp_fraction: 1.0, overheating }), true, 0.3, 0.016);
        h.cooling_text
    };
    assert_eq!(warning(false, false), "");
    assert_eq!(warning(false, true), "OVERHEATING \u{2014} EASE OFF");
    assert_eq!(warning(true, true), "OVERHEATING \u{2014} LOSING HEALTH");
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
fn the_yaw_readout_draws_left_turns_left_of_the_middle_and_right_turns_right_of_it() {
    let Some(bytes) = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn") else { return };
    let font = ui::FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap();
    let screen = [1280.0, 720.0];
    let bar = |tyres: f64| {
        let y = physics::car::YawReadout { tyres, scale: 1000.0, ..Default::default() };
        let mut out = DrawList::default();
        game::hud::chrome::paint_yaw(screen, 0.0, &y, &font, &mut out);
        out.quads.iter().filter(|q| q.color == theme::GREEN && q.rect[2] > 20.0).map(|q| q.rect).next().expect("a tyres bar")
    };
    let (left, right) = (bar(500.0), bar(-500.0));
    assert!(right[0] > left[0] + left[2] - 1.0, "a right turn's bar starts where a left turn's ends: {left:?} vs {right:?}");
    assert!((bar(5000.0)[2] - bar(1000.0)[2]).abs() < 1.0, "past full scale the bar stops growing");
}

#[test]
fn the_yaw_readouts_input_bar_is_the_share_of_full_steering_whatever_the_cars_scale() {
    let font = ui::text::test_font(8.0);
    let length = |input: f64, scale: f64| {
        let mut out = DrawList::default();
        game::hud::chrome::paint_yaw([1280.0, 720.0], 0.0, &physics::car::YawReadout { input, scale, ..Default::default() }, &font, &mut out);
        out.quads.iter().filter(|q| q.color == theme::INK_DIM && q.rect[3] == 10.0).map(|q| q.rect[2]).fold(0.0, f32::max)
    };
    assert_eq!(length(0.5, 1000.0), length(0.5, 90_000.0));
    assert!((length(1.0, 1000.0) - 2.0 * length(0.5, 1000.0)).abs() <= 1.0);
}

#[test]
fn a_tyre_curve_marks_where_the_tyre_is_along_its_slip_axis() {
    let font = ui::text::test_font(8.0);
    let marker_x = |slip: f64| {
        let mut out = DrawList::default();
        let t = game::hud::chrome::TyreCurve { slip_peak: 0.14, slide_ratio: 0.72, fall_span: 1.5, grip_n: 4000.0, slip, slip_angle_rad: 0.0 };
        game::hud::chrome::paint_tyre_curves([0.0, 0.0], 8000.0, &[Some(t), None, None, None], &font, &mut out);
        out.quads.iter().find(|q| q.rect[2] == 6.0 && q.rect[3] == 6.0).expect("a marker").rect[0]
    };
    assert!(marker_x(0.3) > marker_x(0.1));
    assert!(marker_x(50.0) <= game::hud::chrome::TYRE_PLOT[0], "a spinning tyre's marker stays on its plot");
}

#[test]
fn h_steps_through_readouts_then_tiles_then_off() {
    use game::DebugOverlay::{Off, Readouts, ReadoutsAndTiles};
    assert_eq!([Off.next(), Readouts.next(), ReadoutsAndTiles.next()], [Readouts, ReadoutsAndTiles, Off]);
}

#[test]
fn the_target_gap_bar_grows_right_in_green_when_ahead_and_left_in_red_when_behind() {
    use game::hud::gap::{paint, BAR_H, FULL_S};
    let font = ui::text::test_font(8.0);
    let screen = [1280.0, 720.0];
    let filled = |delta: f64, color: theme::Color| {
        let mut out = DrawList::default();
        paint(screen, 18.0, delta, &font, &mut out);
        out.quads.iter().filter(|q| q.color == color && q.uv[0] < 0.0 && q.rect[3] == BAR_H).map(|q| q.rect).max_by(|a, b| a[2].total_cmp(&b[2]))
    };
    let ahead = filled(-FULL_S / 2.0, theme::GREEN).expect("a green fill");
    let behind = filled(FULL_S / 2.0, theme::RED).expect("a red fill");
    assert!(ahead[0] > screen[0] / 2.0 && behind[0] + behind[2] < screen[0] / 2.0);
    assert_eq!(ahead[2], behind[2]);
    let full = filled(-FULL_S, theme::GREEN).unwrap()[2];
    assert_eq!(full, ahead[2] * 2.0);
    assert_eq!(filled(-FULL_S * 10.0, theme::GREEN).unwrap()[2], full, "a huge gap stops at the end of the bar");
}

#[test]
fn a_narrow_window_puts_a_full_length_gap_bar_under_the_number() {
    use game::hud::gap::{paint, BAR_H, FULL_S};
    let Some(font) = game_font() else { return };
    let fill = |w: f32, delta: f64| {
        let mut out = DrawList::default();
        paint([w, 720.0], 18.0, delta, &font, &mut out);
        let color = if delta < 0.0 { theme::GREEN } else { theme::RED };
        out.quads.iter().filter(|q| q.color == color && q.uv[0] < 0.0 && q.rect[3] == BAR_H).map(|q| q.rect).max_by(|a, b| a[2].total_cmp(&b[2])).expect("a fill")
    };
    let wide = fill(1280.0, -FULL_S);
    let (ahead, behind) = (fill(400.0, -FULL_S), fill(400.0, FULL_S));
    assert_eq!(ahead[2], wide[2], "as long as in a wide window");
    assert!(ahead[1] > wide[1] + wide[3], "below the number");
    assert_eq!((ahead[0], behind[0] + behind[2]), (200.0, 200.0), "both sides start in the middle");
    assert!(behind[0] >= 0.0 && ahead[0] + ahead[2] <= 400.0);
    assert!(fill(320.0, FULL_S)[0] >= 0.0, "a very narrow window shortens it to fit");
}

#[test]
fn the_target_gap_reads_without_a_sign_and_says_which_way_it_goes() {
    use game::hud::gap::{caption, number};
    assert_eq!((number(-2.384).as_str(), caption(-2.384)), ("2.38", "Ahead of the ghost"));
    assert_eq!((number(1.47).as_str(), caption(1.47)), ("1.47", "Behind the ghost"));
    assert_eq!(caption(0.0), "Ahead of the ghost");
}

#[test]
fn a_top_warning_is_red_and_a_note_is_not() {
    use game::hud::live::{paint_top_stack, TopItem};
    let font = ui::text::test_font(8.0);
    let is_red = |item: TopItem| {
        let mut out = DrawList::default();
        paint_top_stack([1280.0, 720.0], 0.0, &[item], &font, &mut out);
        out.quads.iter().any(|q| q.color == theme::RED)
    };
    assert!(is_red(TopItem::Warning("Player 2 wrecked".into())));
    assert!(!is_red(TopItem::Note("A player finished".into())));
}

#[test]
fn everything_at_the_top_of_the_screen_stacks_without_covering_anything_else() {
    use game::hud::chrome::{fullscreen_button, pause_button};
    use game::hud::live::{paint_top_stack, TopItem, TOP_LABEL_MARGIN};
    let font = ui::text::test_font(8.0);
    let label = |t: &str| TopItem::Note(t.into());
    let overlap = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    for screen in [[1280.0, 720.0], [640.0, 720.0], [400.0, 720.0]] {
        for delta in [-2.38, 11.47, -123.45] {
            let mut last_bottom = TOP_LABEL_MARGIN;
            let items = [TopItem::Gap(delta), label("Time penalty: +1.20s"), label("OFF ROAD - RESET IN 6.2"), label("Player 2 wrecked"), label("A player finished, 0:42 left")];
            for item in &items {
                let mut out = DrawList::default();
                let next = paint_top_stack(screen, last_bottom, std::slice::from_ref(item), &font, &mut out);
                for q in out.quads.iter().filter(|q| q.uv[0] == -1.0) {
                    assert!(q.rect[1] >= last_bottom && q.rect[1] + q.rect[3] < next, "an item keeps to its own row");
                    for b in [pause_button(screen), fullscreen_button(screen)] {
                        assert!(!overlap(q.rect, [b.x, b.y, b.w, b.h]), "{screen:?} {delta}: over a corner button");
                    }
                }
                last_bottom = next;
            }
            for item in &items[1..] {
                let mut out = DrawList::default();
                paint_top_stack(screen, TOP_LABEL_MARGIN, std::slice::from_ref(item), &font, &mut out);
                let b = fullscreen_button(screen);
                assert!(out.quads.iter().all(|q| !overlap(q.rect, [b.x, b.y, b.w, b.h])), "{screen:?}: a label alone at the top is over a corner button");
            }
            let mut banner = Banner::default();
            banner.show("Wrong way", "This road is closed");
            banner.tick(1.0);
            let mut out = DrawList::default();
            banner.paint(screen, last_bottom, &font, &mut out);
            assert!(out.quads.iter().all(|q| q.rect[1] >= last_bottom), "the banner moves down below a tall stack");
        }
    }
}

#[test]
fn the_gap_caption_is_a_tag_in_the_colour_of_the_gap() {
    use game::hud::gap::paint;
    let Some(font) = game_font() else { return };
    for (delta, color) in [(-1.5, theme::GREEN), (1.5, theme::RED)] {
        let mut out = DrawList::default();
        let bottom = paint([1280.0, 720.0], 18.0, delta, &font, &mut out);
        let tag = out.quads.iter().find(|q| q.color == color && q.uv[0] == -1.0 && q.rect[2] > 60.0 && q.rect[3] > 12.0).expect("a filled tag").rect;
        assert_eq!(tag[1] + tag[3], bottom, "whatever is stacked below starts under it");
    }
}

#[test]
fn with_the_mirror_on_the_gap_sits_beside_it_and_takes_no_height_below() {
    use game::hud::chrome::fullscreen_button;
    use game::hud::live::{paint_top_labels, top_label_start, TopItem};
    let Some(font) = game_font() else { return };
    let paint = |screen: [f32; 2], mirror: ui::Rect, delta: f64| {
        let mut out = DrawList::default();
        let next = paint_top_labels(screen, Some(mirror), &[TopItem::Gap(delta)], &font, &mut out);
        (next, out.quads)
    };
    let (screen, mirror) = ([1280.0, 720.0], ui::Rect::new(410.0, 18.0, 460.0, 134.0));
    for (delta, color) in [(-2.38, theme::GREEN), (11.47, theme::RED), (123.45, theme::RED)] {
        let (next, quads) = paint(screen, mirror, delta);
        assert_eq!(next, top_label_start(Some(mirror.bottom())), "the next label goes right under the mirror");
        assert!(quads.iter().any(|q| q.color == color));
        for q in &quads {
            let [x, y, w, h] = q.rect;
            assert!(x >= mirror.right() && x + w < fullscreen_button(screen).x, "{delta}: {:?}", q.rect);
            assert!(y >= mirror.y && y + h <= mirror.bottom(), "{delta}: {:?}", q.rect);
        }
    }
    for (screen, mirror) in [([400.0, 720.0], ui::Rect::new(128.0, 18.0, 144.0, 42.0)), (screen, ui::Rect::new(410.0, 18.0, 460.0, 30.0))] {
        let (next, quads) = paint(screen, mirror, -2.38);
        assert!(next > top_label_start(Some(mirror.bottom())), "without room beside the mirror it goes below");
        assert!(quads.iter().all(|q| q.rect[1] >= mirror.bottom()));
    }
}

#[test]
fn the_speed_trap_panel_stays_on_a_narrow_screen() {
    use game::hud::trap::{paint, Mark, TrapPanel};
    use game::world_systems::run::speed_traps::Passed;
    let Some(font) = game_font() else { return };
    let panel = TrapPanel { shown: 1, target_mph: 157, speed_mph: 48, passed: Some(Passed::At(152)), left_m: 0.0, marks: vec![Mark::Lost; 10] };
    for screen in [[400.0, 640.0], [1280.0, 720.0]] {
        let mut out = DrawList::default();
        paint(screen, 18.0, &panel, &font, &mut out);
        assert!(!out.quads.is_empty() && out.quads.iter().all(|q| q.rect[0] >= 0.0 && q.rect[0] + q.rect[2] <= screen[0]), "{screen:?}");
    }
}

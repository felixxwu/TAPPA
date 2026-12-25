use labs::sound::SoundLab;

const RATE: f64 = 48_000.0;
const CLICK: &str = r#"{"id":"a","gain":0.5,"parts":[{"length_s":0.05,"tone_hz":800,"tone_amp":1}]}"#;
const HISS: &str = r#"{"id":"b","amp":0.4,"hz":1500,"q":1}"#;

fn peak(out: &[f32]) -> f32 {
    out.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn a_played_row_is_heard_once_and_the_gain_scales_it() {
    let mut lab = SoundLab::new(RATE);
    lab.play(CLICK, 0.0);
    let full = peak(&lab.render(4800));
    assert!((full - 0.5).abs() < 0.02, "{full}");
    assert_eq!(peak(&lab.render(4800)), 0.0);
    lab.play(CLICK, -20.0);
    assert!((peak(&lab.render(4800)) - 0.05).abs() < 0.005);
}

#[test]
fn a_held_layer_sounds_until_it_is_released() {
    let mut lab = SoundLab::new(RATE);
    lab.hold(HISS);
    assert!(peak(&lab.render(4800)) > 0.0);
    assert!(peak(&lab.render(4800)) > 0.0);
    lab.release();
    lab.render(4800);
    assert_eq!(peak(&lab.render(4800)), 0.0);
}

#[test]
fn an_engine_plays_underneath_until_it_is_turned_off() {
    let mut lab = SoundLab::new(RATE);
    lab.engine(0, 4000.0, 1.0);
    assert!(peak(&lab.render(24_000)) > 0.0);
    lab.engine_off();
    lab.render(4800);
    assert_eq!(peak(&lab.render(4800)), 0.0);
}

#[test]
fn levels_report_peak_average_and_length() {
    let lab = SoundLab::new(RATE);
    let [peak, average, seconds] = lab.measure(CLICK, 0.0)[..] else { panic!("three numbers") };
    assert!((peak - 0.5).abs() < 0.02, "{peak}");
    assert!(average > 0.2 && average < peak);
    assert!((seconds - 0.05).abs() < 0.005, "{seconds}");
    assert!(lab.measure(HISS, 0.0)[1] > 0.0);
    assert!(lab.measure_engine(0, 4000.0)[1] > 0.0);
}

const SURFACE_ROWS: &str = r#"[
  {"id":"roll_gravel","amp":0.5,"hz":900,"q":0.7},
  {"id":"skid_tarmac","amp":2,"hz":950,"q":6},
  {"id":"skid_loose","amp":2,"hz":600,"q":0.7},
  {"id":"skid_snow","amp":2,"hz":500,"q":0.7},
  {"id":"stone","gain":0.5,"parts":[{"length_s":0.03,"tone_hz":420,"tone_amp":1}]}
]"#;

fn loudest_while_driving(rows: &str, surface: &str, speed_ms: f64, slip_ms: f64, slip_use: f64) -> f32 {
    let mut lab = SoundLab::new(RATE);
    lab.drive(rows, surface, speed_ms, slip_ms, slip_use, 1.0);
    (0..100).fold(0.0, |m, _| m.max(peak(&lab.render(1024))))
}

#[test]
fn driving_plays_the_rows_of_the_surface_under_the_car() {
    assert!(loudest_while_driving(SURFACE_ROWS, "gravel", 30.0, 0.0, 0.0) > 0.0);
    assert_eq!(loudest_while_driving(SURFACE_ROWS, "tarmac", 30.0, 0.0, 0.0), 0.0);
    assert!(loudest_while_driving(SURFACE_ROWS, "tarmac", 30.0, 8.0, 2.0) > 0.0);
    assert_eq!(loudest_while_driving(SURFACE_ROWS, "gravel", 0.0, 0.0, 0.0), 0.0);
    assert!(loudest_while_driving(SURFACE_ROWS, "gravel", 0.0, 8.0, 2.0) > 0.0);
}

#[test]
fn stones_hit_on_gravel_from_the_given_row_until_the_car_is_parked() {
    let stones = r#"[{"id":"stone","gain":0.5,"parts":[{"length_s":0.03,"tone_hz":420,"tone_amp":1}]}]"#;
    assert!(loudest_while_driving(stones, "gravel", 30.0, 0.0, 0.0) > 0.0);
    assert_eq!(loudest_while_driving(stones, "grass", 30.0, 0.0, 0.0), 0.0);
    let mut lab = SoundLab::new(RATE);
    lab.drive(SURFACE_ROWS, "gravel", 30.0, 0.0, 0.0, 1.0);
    lab.render(4800);
    lab.park();
    lab.render(4800);
    assert!((0..100).all(|_| peak(&lab.render(1024)) == 0.0));
}

#[test]
fn a_row_can_be_held_over_the_driving_sounds() {
    let mut lab = SoundLab::new(RATE);
    lab.drive("[]", "gravel", 30.0, 0.0, 0.0, 1.0);
    lab.hold(HISS);
    assert!(peak(&lab.render(4800)) > 0.0);
    lab.park();
    assert!(peak(&lab.render(4800)) > 0.0);
    assert!(peak(&lab.render(4800)) > 0.0);
}

const RIGHT_AFTER: usize = 24_000;

fn click(id: &str) -> String {
    format!(r#"{{"id":"{id}","gain":0.5,"parts":[{{"length_s":0.05,"tone_hz":800,"tone_amp":1}}]}}"#)
}

fn heard(rows: &[&str], act: impl Fn(&mut SoundLab, &str)) -> Vec<f32> {
    let mut lab = SoundLab::new(RATE);
    act(&mut lab, &format!("[{}]", rows.iter().map(|id| click(id)).collect::<Vec<_>>().join(",")));
    lab.render(RIGHT_AFTER)
}

fn side_peaks(out: &[f32]) -> [f32; 2] {
    [0, 1].map(|ear| out.iter().skip(ear).step_by(2).fold(0.0f32, |m, x| m.max(x.abs())))
}

#[test]
fn a_hit_plays_the_body_and_the_struck_thing_that_the_games_rules_choose() {
    let hit = |rows: &[&str], dv_ms: f64, material: &str| peak(&heard(rows, |lab, r| lab.hit(r, dv_ms, 0.0, material)));
    assert!(hit(&["hit_big"], 11.0, "stone") > hit(&["hit_big"], 6.5, "stone"));
    assert!(hit(&["hit_small"], 1.0, "stone") > 0.0);
    assert_eq!(hit(&["hit_small", "struck_wood"], 11.0, "stone"), 0.0);
    assert!(hit(&["struck_wood"], 11.0, "wood") > 0.0);
    assert_eq!(hit(&["hit_small"], 0.1, "stone"), 0.0);
}

#[test]
fn a_hit_comes_from_its_side_and_a_second_one_at_once_is_not_heard() {
    let on = |side: f32| side_peaks(&heard(&["hit_big"], |lab, r| lab.hit(r, 11.0, side, "stone")));
    let ([left, right], [other_left, other_right]) = (on(1.0), on(-1.0));
    assert!(right > left && other_left > other_right);
    let mut lab = SoundLab::new(RATE);
    let rows = format!("[{}]", click("hit_big"));
    lab.hit(&rows, 11.0, 0.0, "stone");
    lab.render(2400);
    lab.render(1200);
    lab.hit(&rows, 11.0, 0.0, "stone");
    assert_eq!(peak(&lab.render(2400)), 0.0);
}

#[test]
fn a_scrape_is_held_at_its_speed_then_fades_when_it_ends() {
    let rows = r#"[{"id":"scrape_hard","amp":0.4,"hz":1500,"q":1}]"#;
    let mut lab = SoundLab::new(RATE);
    lab.scrape(rows, 12.0, 0.0, "stone");
    lab.render(4800);
    let fast = peak(&lab.render(24_000));
    lab.scrape(rows, 3.0, 0.0, "stone");
    lab.render(24_000);
    let slow = peak(&lab.render(24_000));
    assert!(fast > slow && slow > 0.0, "{fast} {slow}");
    lab.scrape_end();
    (0..40).for_each(|_| drop(lab.render(1024)));
    assert_eq!(peak(&lab.render(4800)), 0.0);
}

#[test]
fn a_tree_cracks_at_once_and_lands_about_a_second_later() {
    let mut lab = SoundLab::new(RATE);
    lab.fell(&format!("[{},{}]", click("tree_crack"), click("tree_land")), 1.0, 20.0);
    let blocks: Vec<bool> = (0..150).map(|_| peak(&lab.render(1024)) > 0.0).collect();
    let later = blocks.iter().skip(10).position(|on| *on).expect("it lands") + 10;
    assert!(blocks[0] && !blocks[9]);
    assert!((0.7..1.6).contains(&(later as f64 * 1024.0 / RATE)), "{later}");
}

#[test]
fn landing_and_bottoming_out_are_louder_the_harder_they_are_and_clicks_play() {
    let car = |id: &'static str, strength: f64| peak(&heard(&[id], |lab, r| lab.car_noise(r, id, strength, 0.0)));
    for (id, soft, hard) in [("land", 2.0, 6.0), ("bottom_out", 0.2, 1.0)] {
        assert!(car(id, hard) > car(id, soft) && car(id, soft) > 0.0, "{id}");
    }
    for id in ["gear_shift", "handbrake", "wreck", "knock_person"] {
        assert!(car(id, 1.0) > 0.0, "{id}");
    }
}

#[test]
fn a_crash_is_heard_over_the_driving_sounds_which_go_on() {
    let mut lab = SoundLab::new(RATE);
    lab.drive(SURFACE_ROWS, "gravel", 30.0, 0.0, 0.0, 1.0);
    lab.render(4800);
    let rows = format!("{},{}]", SURFACE_ROWS.trim_end().trim_end_matches(']'), click("hit_big"));
    let before = peak(&lab.render(4800));
    lab.hit(&rows, 12.0, 0.0, "stone");
    assert!(peak(&lab.render(4800)) > before);
    lab.render(24_000);
    assert!(peak(&lab.render(4800)) > 0.0);
}

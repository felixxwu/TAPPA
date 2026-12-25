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

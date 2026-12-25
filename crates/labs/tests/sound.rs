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

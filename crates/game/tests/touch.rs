use config::Config;
use game::touch::*;
use ui::Rect;

fn params() -> Params {
    Params::from_config(&Config::defaults())
}

const SCREEN: [f32; 2] = [1280.0, 720.0];

fn controls(scheme: i64, nitrous: bool) -> Controls {
    let mut c = Controls::new(params());
    c.configure(scheme, SCREEN, nitrous, params());
    c
}

fn centre(r: Rect) -> [f32; 2] {
    [r.x + r.w * 0.5, r.y + r.h * 0.5]
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn scheme_setting_is_clamped_and_defaults() {
    assert_eq!(scheme_from_setting(None), DEFAULT_SCHEME);
    assert_eq!(scheme_from_setting(Some(&serde_json::json!("x"))), DEFAULT_SCHEME);
    assert_eq!(scheme_from_setting(Some(&serde_json::json!(99))), SCHEME_COUNT - 1);
    assert_eq!(scheme_from_setting(Some(&serde_json::json!(-4))), 0);
}

#[test]
fn every_scheme_lays_out_on_screen_without_overlapping_controls() {
    for scheme in 0..SCHEME_COUNT {
        let c = controls(scheme, true);
        let rects = c.layout().button_rects();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= SCREEN[0] + 0.01 && a.y + a.h <= SCREEN[1] + 0.01);
            for b in &rects[i + 1..] {
                assert!(!overlap(*a, *b), "scheme {scheme}");
            }
        }
    }
}

#[test]
fn free_look_only_gets_touches_off_the_controls() {
    let c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let gas = c.layout().rect(Region::Gas).unwrap();
    assert!(c.owns(centre(gas)));
    assert!(!c.owns([SCREEN[0] * 0.5, SCREEN[1] * 0.3]));
}

#[test]
fn buttons_hold_per_finger_and_release_independently() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let l = c.layout().clone();
    c.press(1, centre(l.rect(Region::Gas).unwrap()));
    c.press(2, centre(l.rect(Region::SteerLeft).unwrap()));
    let o = c.update(None);
    assert!(o.gas && !o.brake && o.steer < 0.0);
    c.release(1);
    let o = c.update(None);
    assert!(!o.gas && o.steer < 0.0);
    c.release(2);
    assert_eq!(c.update(None).steer, 0.0);
}

#[test]
fn sliding_off_a_button_lets_it_go_and_onto_another_takes_it() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let l = c.layout().clone();
    c.press(1, centre(l.rect(Region::Gas).unwrap()));
    c.drag(1, centre(l.rect(Region::Brake).unwrap()));
    let o = c.update(None);
    assert!(o.brake && !o.gas);
    c.drag(1, [SCREEN[0] * 0.5, 10.0]);
    let o = c.update(None);
    assert!(!o.brake && !o.gas);
}

#[test]
fn a_new_press_from_a_finger_that_lost_its_release_drops_the_old_hold() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let l = c.layout().clone();
    c.press(1, centre(l.rect(Region::Gas).unwrap()));
    c.press(1, [SCREEN[0] * 0.5, 10.0]);
    assert!(!c.update(None).gas);
}

#[test]
fn clear_lets_go_of_everything() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let l = c.layout().clone();
    c.press(1, centre(l.rect(Region::Gas).unwrap()));
    c.clear();
    assert_eq!(c.update(None), Outputs::default());
}

#[test]
fn the_slider_keeps_its_finger_off_the_rail_and_recentres_on_release() {
    let mut c = controls(SCHEME_SLIDER_GAS_BRAKE, false);
    let s = c.layout().slider.unwrap();
    c.press(7, centre(s.rect));
    assert!(c.update(None).steer.abs() < 1e-3);
    c.drag(7, [s.rect.x + s.rect.w + 400.0, 5.0]);
    assert_eq!(c.update(None).steer, 1.0);
    c.drag(7, [-50.0, 5.0]);
    assert_eq!(c.update(None).steer, -1.0);
    c.release(7);
    assert_eq!(c.update(None).steer, 0.0);
}

#[test]
fn the_slider_is_captured_by_one_finger_only() {
    let mut c = controls(SCHEME_SLIDER_GAS_BRAKE, false);
    let s = c.layout().slider.unwrap();
    c.press(1, [s.rect.x + 2.0, s.rect.y + 5.0]);
    c.press(2, [s.rect.x + s.rect.w - 2.0, s.rect.y + 5.0]);
    assert_eq!(c.update(None).steer, -1.0);
    c.release(2);
    assert_eq!(c.update(None).steer, -1.0);
}

#[test]
fn a_thumb_kept_on_the_slider_through_a_menu_steers_again_when_it_moves() {
    let mut c = controls(SCHEME_SLIDER_GAS_BRAKE, false);
    let s = c.layout().slider.unwrap();
    let right_end = [s.rect.right() - 2.0, s.rect.y + 5.0];
    c.press(1, centre(s.rect));
    c.clear();
    c.drag(1, right_end);
    assert_eq!(c.update(None).steer, 1.0);
    c.drag(1, [-50.0, 5.0]);
    assert_eq!(c.update(None).steer, -1.0);
}

#[test]
fn sliding_from_a_pedal_onto_the_slider_lets_the_pedal_go() {
    let mut c = controls(SCHEME_SLIDER_GAS_BRAKE, false);
    let l = c.layout().clone();
    let s = l.slider.unwrap();
    c.press(1, centre(l.rect(Region::Gas).unwrap()));
    c.drag(1, [s.rect.x + 2.0, s.rect.y + 5.0]);
    let o = c.update(None);
    assert!(!o.gas);
    assert_eq!(o.steer, -1.0);
}

#[test]
fn auto_gas_runs_until_braking() {
    let mut c = controls(SCHEME_BUTTONS_BRAKE_AUTO, false);
    assert!(c.update(None).gas);
    let b = c.layout().rect(Region::Brake).unwrap();
    c.press(1, centre(b));
    let o = c.update(None);
    assert!(o.brake && !o.gas);
}

#[test]
fn nitrous_counts_as_gas_when_there_is_a_gas_button() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, true);
    let n = c.layout().rect(Region::Nitrous).expect("nitrous button fits");
    c.press(1, centre(n));
    let o = c.update(None);
    assert!(o.nitrous && o.gas);
}

#[test]
fn simple_halves_steer_and_both_together_brake() {
    let mut c = controls(SCHEME_SIMPLE_LR_AUTO, false);
    let l = c.layout().clone();
    assert!(c.update(None).gas);
    c.press(1, centre(l.rect(Region::SimpleRight).unwrap()));
    let o = c.update(None);
    assert!(o.steer > 0.0 && o.gas && !o.brake);
    c.press(2, centre(l.rect(Region::SimpleLeft).unwrap()));
    let o = c.update(None);
    assert!(o.brake && !o.gas && o.steer == 0.0);
}

#[test]
fn changing_scheme_drops_held_fingers() {
    let mut c = controls(SCHEME_BUTTONS_GAS_BRAKE, false);
    let g = c.layout().rect(Region::Gas).unwrap();
    c.press(1, centre(g));
    c.configure(SCHEME_SLIDER_GAS_BRAKE, SCREEN, false, params());
    assert!(!c.update(None).gas);
}

#[test]
fn tilt_scheme_steers_from_gravity_and_can_invert() {
    let mut c = controls(SCHEME_TILT_GAS_BRAKE, false);
    assert_eq!(c.update(None).steer, 0.0);
    assert!(c.update(Some([9.8, 0.0, 0.0])).steer > 0.0);
    assert!(c.update(Some([-9.8, 0.0, 0.0])).steer < 0.0);
    let mut p = params();
    p.tilt_invert = true;
    c.configure(SCHEME_TILT_GAS_BRAKE, SCREEN, false, p);
    assert!(c.update(Some([9.8, 0.0, 0.0])).steer < 0.0);
}

#[test]
fn tilt_steer_has_a_deadzone_a_sign_and_a_clamp() {
    assert_eq!(tilt_steer(0.1, 1.0, 0.1), 0.0);
    assert!(tilt_steer(5.0, 1.0, 0.1) > 0.0);
    assert!(tilt_steer(-5.0, 1.0, 0.1) < 0.0);
    assert_eq!(tilt_steer(9.8, 50.0, 0.1), 1.0);
    assert_eq!(tilt_steer(-9.8, 50.0, 0.1), -1.0);
}

#[test]
fn orientation_gives_screen_space_gravity() {
    let flat = gravity_from_orientation(0.0, 0.0, 0.0);
    assert!(flat[0].abs() < 1e-4 && flat[1].abs() < 1e-4 && flat[2] < -9.0);
    let right_down = gravity_from_orientation(0.0, 90.0, 0.0);
    assert!(right_down[0] > 9.0);
    let rotated = gravity_from_orientation(0.0, 90.0, 90.0);
    assert!(rotated[0].abs() < 1e-3 && rotated[1].abs() > 9.0);
}

#[test]
fn bottom_band_lift_only_moves_up_and_only_when_needed() {
    assert_eq!(bottom_band_lift(&[], SCREEN, 8.0), 0.0);
    let c = controls(SCHEME_BUTTONS_GAS_BRAKE, true);
    let lift = bottom_band_lift(&c.layout().button_rects(), SCREEN, 8.0);
    assert!(lift <= 0.0);
}

#[test]
fn nitrous_sits_beside_the_gas_button_on_its_row_at_its_height() {
    let c = controls(SCHEME_BUTTONS_GAS_BRAKE, true);
    let (n, g) = (c.layout().rect(Region::Nitrous).unwrap(), c.layout().rect(Region::Gas).unwrap());
    assert_eq!((n.y, n.h), (g.y, g.h), "same row, same height");
    assert!(n.x + n.w < g.x, "left of gas with a gap");
}

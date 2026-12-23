//! Shell maths on synthetic input: the photo camera, orbits, update check and frame cap.

use config::{Config, Value};
use game::camera::manager::View;
use game::shell::{orbit::{FlyIn, IdleOrbit, Orbit}, photo::{pad_move, zoom_look_scale, PhotoCamera, PhotoParams}, update_check as uc};
use gdcompat::{Basis, Transform3D, Vec3};

fn photo() -> PhotoCamera {
    PhotoCamera::enter(PhotoParams::from_config(&Config::defaults()), &Transform3D::IDENTITY, 75.0)
}

#[test]
fn photo_pitch_is_clamped_and_yaw_wraps() {
    let mut p = photo();
    p.look_by(0.0, 10.0);
    assert!(p.pitch() <= 89.0_f64.to_radians() + 1e-9);
    p.look_by(0.0, -20.0);
    assert!(p.pitch() >= -89.0_f64.to_radians() - 1e-9);
    p.look_by(10.0, 0.0);
    assert!(p.yaw().abs() <= std::f64::consts::PI);
}

#[test]
fn photo_zoom_stays_in_the_configured_range_and_slows_the_look() {
    let mut p = photo();
    for _ in 0..200 {
        p.zoom_by(1.5);
    }
    assert_eq!(p.fov, p.params.fov_min);
    for _ in 0..200 {
        p.zoom_by(0.5);
    }
    assert_eq!(p.fov, p.params.fov_max);
    p.zoom_by(-1.0);
    assert_eq!(p.fov, p.params.fov_max);
    assert!(zoom_look_scale(30.0, 75.0) < 1.0);
    assert_eq!(zoom_look_scale(90.0, 75.0), 1.0);
    assert_eq!(zoom_look_scale(0.0, 75.0), 1.0);
}

#[test]
fn photo_wheel_zooms_by_the_notches_turned_so_a_trackpad_scroll_is_smooth_and_a_sideways_one_does_nothing() {
    let zoomed = |turns: &[f32]| {
        let mut p = photo();
        p.params.wheel_zoom_step = 1.2;
        turns.iter().for_each(|&n| p.wheel(n));
        p.fov
    };
    let still = zoomed(&[]);
    assert_eq!(zoomed(&[0.0, -0.0]), still, "a sideways scroll or the end of a swipe");
    let notch = zoomed(&[1.0]);
    assert!((notch - still / 1.2).abs() < 1e-9, "one notch up is one step in");
    assert!((zoomed(&[0.05; 20]) - notch).abs() < 1e-4, "twenty small scrolls add up to one notch");
    assert!((zoomed(&[1.0, -1.0]) - still).abs() < 1e-9);
}

#[test]
fn photo_flight_stays_horizontal_normalised_and_inside_the_range() {
    let mut p = photo();
    p.look_by(0.0, 1.2);
    let y0 = p.position.y;
    p.apply_move(Vec3::new(0.0, 0.0, 1.0), 1.0);
    assert!((p.position.y - y0).abs() < 1e-4);
    let mut q = photo();
    q.apply_move(Vec3::new(1.0, 0.0, 1.0), 1.0);
    let diag = q.position.length();
    let mut r = photo();
    r.apply_move(Vec3::new(0.0, 0.0, 1.0), 1.0);
    assert!((diag - r.position.length()).abs() < 1e-3);
    let mut b = photo();
    b.boost = true;
    b.apply_move(Vec3::new(0.0, 0.0, 1.0), 1.0);
    assert!(b.position.length() > r.position.length());
    let mut far = photo();
    far.max_range_m = 5.0;
    far.apply_move(Vec3::new(0.0, 1.0, 0.0), 100.0);
    assert!((far.position.length() - 5.0).abs() < 1e-3);
    let straight_up = {
        let mut s = photo();
        s.look_by(0.0, 10.0);
        s.apply_move(Vec3::new(0.0, 0.0, 1.0), 1.0);
        s.position
    };
    assert!(straight_up.length() > 0.0 && straight_up.y.abs() < 1e-3);
    assert_eq!(pad_move(0.3, -1.0, 0.2, 0.9), Vec3::new(0.3, 0.7, 1.0));
}

#[test]
fn photo_enter_keeps_the_heading_and_drops_roll() {
    let mut p = photo();
    p.look_by(0.7, -0.3);
    let t = p.transform();
    let q = PhotoCamera::enter(PhotoParams::from_config(&Config::defaults()), &t, 60.0);
    assert!((q.yaw() - p.yaw()).abs() < 1e-5);
    assert!((q.pitch() - p.pitch()).abs() < 1e-5);
    assert!(q.basis().column(0).y.abs() < 1e-5);
}

#[test]
fn an_orbit_started_at_a_radius_keeps_that_radius() {
    let cfg = Config::defaults();
    let centre = Vec3::new(10.0, 3.0, -4.0);
    let o = Orbit::start_at(&cfg, centre, centre + Vec3::new(0.0, 0.0, 5.0), 100.0, 7.0);
    let p = o.transform(130.0).origin - centre;
    assert!(((p.x * p.x + p.z * p.z).sqrt() - 7.0).abs() < 1e-3);
    assert_eq!(o.radius_m(), 7.0);
}

#[test]
fn orbit_holds_its_radius_turns_with_time_and_recognises_its_centre() {
    let cfg = Config::defaults();
    let centre = Vec3::new(10.0, 3.0, -4.0);
    let o = Orbit::start(&cfg, centre, centre + Vec3::new(0.0, 0.0, 5.0), 100.0);
    let (a, b) = (o.transform(100.0), o.transform(110.0));
    let horiz = |t: &Transform3D| ((t.origin.x - centre.x).powi(2) + (t.origin.z - centre.z).powi(2)).sqrt();
    assert!((horiz(&a) - horiz(&b)).abs() < 1e-3);
    assert!((a.origin - b.origin).length() > 0.1);
    assert!(o.is_for(centre) && !o.is_for(centre + Vec3::new(1.0, 0.0, 0.0)));
    let look = -a.basis.column(2);
    let to_centre = (centre - a.origin).normalized();
    assert!((look - to_centre).length() < 1e-4);
}

#[test]
fn the_idle_orbit_waits_then_fades_in_from_the_driving_camera_and_reset_starts_over() {
    let c = Config::defaults();
    let (after, blend) = (c.f64("level_idle_orbit_after_s"), c.f64("level_idle_orbit_blend_s"));
    let view = View { transform: Transform3D::new(Basis::IDENTITY, Vec3::new(0.0, 2.0, 6.0)), fov: 70.0 };
    let mut idle = IdleOrbit::default();
    assert!(idle.step(&c, Vec3::ZERO, &view, 0.0).is_none());
    let first = idle.step(&c, Vec3::ZERO, &view, after).unwrap();
    assert!((first.origin - view.transform.origin).length() < 1e-3);
    let full = idle.step(&c, Vec3::ZERO, &view, after + blend).unwrap();
    assert!((full.origin - view.transform.origin).length() > 0.1);
    idle.reset();
    assert!(idle.step(&c, Vec3::ZERO, &view, after + blend).is_none());
    idle.set_away(true);
    idle.reset();
    assert!(idle.step(&c, Vec3::ZERO, &view, 0.0).is_some());
    idle.set_away(false);
    assert!(idle.step(&c, Vec3::ZERO, &view, 0.0).is_none());
}

#[test]
fn the_idle_orbit_pulls_back_from_the_bonnet_without_turning_the_view_round() {
    let c = Config::defaults();
    let (after, blend) = (c.f64("level_idle_orbit_after_s"), c.f64("level_idle_orbit_blend_s"));
    let view = View { transform: Transform3D::new(Basis::IDENTITY, Vec3::new(0.0, 0.7, -0.6)), fov: 70.0 };
    let mut idle = IdleOrbit::default();
    idle.step(&c, Vec3::ZERO, &view, 0.0);
    for i in 0..=20 {
        let t = idle.step(&c, Vec3::ZERO, &view, after + blend * i as f64 / 20.0).unwrap();
        let facing = t.basis.column(2).dot(view.transform.basis.column(2));
        assert!(facing > 0.0, "step {i}: the view turned away from where the driver was looking: {facing}");
    }
}

#[test]
fn the_start_flies_from_the_orbit_into_any_driving_camera_without_a_jump() {
    let c = Config::defaults();
    let length = FlyIn::length_s(&c);
    let slope = Basis::axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.1);
    let view = |basis, y, z| View { transform: Transform3D::new(basis, Vec3::new(0.0, y, z)), fov: 70.0 };
    for (name, view) in [("chase", view(Basis::IDENTITY, 2.0, 6.0)), ("bonnet", view(slope, 0.7, -0.6)), ("cockpit", view(slope, 0.8, 0.2))] {
        for side in 0..12 {
            let a = side as f32 * std::f32::consts::TAU / 12.0;
            let orbit = || Orbit::start_at(&c, Vec3::UP, Vec3::new(a.sin(), 1.0, a.cos()), 0.0, 18.0);
            let mut fly = FlyIn::new(&c, orbit(), 50.0, 5.0);
            let mut last = View { transform: orbit().transform(5.0), fov: 50.0 };
            assert!(!fly.seated());
            let steps = (length * 60.0).ceil() as usize;
            for i in 0..steps {
                let now = fly.step(&view, 5.0 + i as f64 / 60.0).expect("still flying");
                let moved = (now.transform.origin - last.transform.origin).length();
                assert!(moved < 1.0, "{name} from side {side}, step {i}: jumped {moved} m");
                for k in 0..3 {
                    let turned = now.transform.basis.column(k).dot(last.transform.basis.column(k));
                    assert!(turned > 0.99, "{name} from side {side}, step {i}: the picture snapped round, {turned}");
                }
                if name == "chase" {
                    assert!(now.transform.origin.length() > 4.0, "from side {side}, step {i}: flew through the car");
                }
                let near = (now.transform.origin - view.transform.origin).length() < 0.3;
                assert!(!near || fly.seated(), "{name}: the seat counts as taken before the eye is well inside the car");
                last = now;
            }
            assert!((last.transform.origin - view.transform.origin).length() < 0.1 && (last.fov - view.fov).abs() < 0.1, "{name} from side {side} arrives");
            assert!(last.transform.basis.column(1).dot(view.transform.basis.column(1)) > 0.999, "{name} from side {side} arrives with the car's lean");
            assert!(fly.step(&view, 5.0 + length).is_none(), "the driving camera takes over");
        }
    }
}

#[test]
fn the_flight_to_the_driving_camera_is_over_by_the_green_light() {
    let mut c = Config::defaults();
    let _ = c.set("run_fly_in_s", Value::Float(9.0));
    let _ = c.set("run_countdown_s", Value::Float(1.5));
    assert_eq!(FlyIn::length_s(&c), 1.5);
}

#[test]
fn update_check_parses_builds_and_decides() {
    assert_eq!(uc::build_number("0.61 (b154d5c)"), 61);
    assert_eq!(uc::build_number("0.0-dev"), -1);
    assert_eq!(uc::build_number(""), -1);
    assert_eq!(uc::display_version("0.0-dev"), "");
    assert_eq!(uc::display_version(" 0.61 (b154d5c) "), "0.61 (b154d5c)");
    assert!(!uc::applicable_on(false, true, false, 5));
    assert!(!uc::applicable_on(true, false, false, 5));
    assert!(!uc::applicable_on(false, false, false, -1));
    assert!(uc::applicable_on(false, false, false, 5));
    assert!(uc::should_prompt(5, 6, 0));
    assert!(!uc::should_prompt(5, 6, 6));
    assert!(!uc::should_prompt(6, 6, 0));
    assert!(!uc::should_prompt(-1, 6, 0));
    assert_eq!(uc::parse_latest(br#"{"build": 70}"#), 70);
    assert_eq!(uc::parse_latest(br#"{"build": " 70 "}"#), 70);
    for bad in [&br#"{"build": null}"#[..], b"[1]", b"nope", br#"{"build": "x"}"#, br#"{"build": 0}"#] {
        assert_eq!(uc::parse_latest(bad), -1);
    }
    assert_ne!(uc::store_url(true), uc::store_url(false));
}

#[test]
fn the_frame_cap_waits_only_when_a_frame_comes_early() {
    use game::shell::fps::{wait_ms, UNCAPPED};
    assert_eq!(wait_ms(UNCAPPED, 1.0), 0.0);
    assert!(wait_ms(30, 5.0) > 0.0);
    assert!(wait_ms(30, 5.0) > wait_ms(60, 5.0));
    assert_eq!(wait_ms(60, 40.0), 0.0);
}

use app::ui_shot::{names, names_for, render};
use assets::testing::or_skip;

#[test]
fn a_misspelled_shot_is_an_error_that_lists_the_real_names() {
    for typo in ["hud_no_such_state", "no_such_page", ""] {
        let err = names_for(typo).expect_err(typo);
        assert!(names().iter().all(|n| err.contains(n.as_str())), "{err}");
    }
}

#[test]
fn every_listed_shot_can_be_asked_for_alone_or_with_all() {
    for n in names() {
        assert_eq!(names_for(&n), Ok(vec![n]));
    }
    assert_eq!(names_for("all"), Ok(names()));
}

#[test]
fn the_route_shot_draws_a_route_on_the_minimap() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (assets, levels) = (format!("{root}/build/neutral"), format!("{root}/tools/levels"));
    let Some(gpu) = or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let shot = |name: &str| or_skip(pollster::block_on(render(&gpu, &assets, &levels, name, app::ui_shot::FRAME)));
    let (Some(plain), Some(route)) = (shot("hud_cruise"), shot("hud_route")) else { return };
    let changed = plain.chunks_exact(4).zip(route.chunks_exact(4)).enumerate().filter(|(i, (a, b))| i % 1280 < 640 && a != b).count();
    assert!(changed > 100, "only {changed} pixels of the left half differ");
}

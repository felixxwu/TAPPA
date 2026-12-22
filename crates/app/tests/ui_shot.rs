use app::ui_shot::{names, names_for};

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

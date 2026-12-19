use labs::models::build_crop;

#[test]
fn a_crop_ignores_a_trailing_unpaired_coordinate() {
    let square = [-10.0, -10.0, 10.0, -10.0, 10.0, 10.0, -10.0, 10.0];
    let with_stray = [square.as_slice(), &[99.0]].concat();

    let clean = build_crop("Wheat", 7, &square, 0.0, 0).expect("square plot builds");
    let stray = build_crop("Wheat", 7, &with_stray, 0.0, 0).expect("stray value is dropped, plot builds");

    assert_eq!(clean.positions(), stray.positions());
}

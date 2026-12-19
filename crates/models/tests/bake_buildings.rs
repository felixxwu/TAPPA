use std::process::Command;

#[test]
fn bake_without_a_level_path_prints_usage_and_fails() {
    let out = Command::new(env!("CARGO_BIN_EXE_bake_buildings")).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: bake_buildings"));
}

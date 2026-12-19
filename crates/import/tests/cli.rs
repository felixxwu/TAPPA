use std::process::Command;

#[test]
fn root_flag_without_a_value_prints_usage_and_fails() {
    let out = Command::new(env!("CARGO_BIN_EXE_import"))
        .args(["--out", "build/neutral", "--root"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: import"));
}

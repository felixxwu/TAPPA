use std::{fs, path::PathBuf, process::Command};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("asset_check_{}_{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn missing_levels_dir_fails_even_when_neutral_files_read() {
    let neutral = scratch("neutral");
    fs::write(neutral.join("index.json"), r#"{"files":[{"path":"music.ogg","kind":"ogg"}]}"#).unwrap();
    fs::write(neutral.join("music.ogg"), b"").unwrap();
    let missing = neutral.join("no_such_levels_dir");

    let out = Command::new(env!("CARGO_BIN_EXE_asset_check"))
        .arg(&neutral)
        .arg(&missing)
        .output()
        .unwrap();

    let _ = fs::remove_dir_all(&neutral);
    assert!(!out.status.success(), "a missing levels dir must fail the check");
    assert!(String::from_utf8_lossy(&out.stderr).contains("no_such_levels_dir"));
}

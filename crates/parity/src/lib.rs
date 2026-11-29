//! Test-only helpers for comparing Rust ports against what Godot wrote under `build/parity/`.

pub mod carrun;

use std::path::PathBuf;

pub fn required() -> bool {
    std::env::var_os("TAPPA_PARITY_REQUIRED").is_some()
}

pub fn reference_in(dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    p.is_file().then_some(p)
}

/// Finds `build/parity/<name>`; with `TAPPA_PARITY_REQUIRED` set, a missing file panics instead of skipping.
pub fn reference(name: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/parity");
    let found = reference_in(&dir, name);
    if found.is_none() && required() {
        panic!("parity reference {name} is missing under build/parity");
    }
    found
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_reference_is_none() {
        assert!(super::reference_in(std::path::Path::new("/nonexistent"), "x.tapn").is_none());
    }
}

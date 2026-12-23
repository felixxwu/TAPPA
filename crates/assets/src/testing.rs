//! Lets a test skip when a file or GPU it needs is missing, or fail instead when `TAPPA_PARITY_REQUIRED=1` is set.

use std::fmt::Debug;

pub fn or_skip<T, E: Debug>(got: Result<T, E>) -> Option<T> {
    skip_unless(std::env::var("TAPPA_PARITY_REQUIRED").is_ok_and(|v| v == "1"), got)
}

pub fn repo_file(path: &str) -> Option<Vec<u8>> {
    or_skip(std::fs::read(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).map_err(|e| format!("{path}: {e}")))
}

fn skip_unless<T, E: Debug>(required: bool, got: Result<T, E>) -> Option<T> {
    match got {
        Ok(v) => Some(v),
        Err(e) if required => panic!("a test needs something this machine lacks: {e:?}"),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_input_skips_the_test_by_default() {
        assert_eq!(skip_unless(false, Err::<u8, _>("no file")), None);
        assert_eq!(skip_unless(true, Ok::<_, ()>(3)), Some(3));
    }

    #[test]
    #[should_panic(expected = "no file")]
    fn a_missing_input_fails_the_test_when_every_test_must_run() {
        skip_unless(true, Err::<u8, _>("no file"));
    }
}

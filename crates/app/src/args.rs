//! The viewer's command line: a value it cannot read is an error, never a silent default.

use std::str::FromStr;

pub struct Args(pub Vec<String>);

impl Args {
    pub fn value(&self, name: &str) -> Option<String> {
        self.0.iter().find_map(|a| a.strip_prefix("--")?.strip_prefix(name)?.strip_prefix('=')).map(str::to_string)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.0.iter().any(|a| a.strip_prefix("--") == Some(name))
    }

    pub fn number<T: FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        self.value(name).map(|v| v.parse().map_err(|_| format!("--{name}: \"{v}\" is not a valid number"))).transpose()
    }

    pub fn size(&self) -> Result<Option<(u32, u32)>, String> {
        let read = |s: &str| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?)).filter(|&(w, h)| w > 0 && h > 0)
        };
        self.value("size").map(|s| read(&s).ok_or_else(|| format!("--size={s}: expected WxH, such as 1280x720"))).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        Args(list.iter().map(|a| a.to_string()).collect())
    }

    #[test]
    fn a_mistyped_number_is_an_error_and_a_missing_one_is_not() {
        assert_eq!(args(&["--ticks=300"]).number::<usize>("ticks"), Ok(Some(300)));
        assert_eq!(args(&["--fixed"]).number::<usize>("ticks"), Ok(None));
        let err = args(&["--ticks=3oo"]).number::<usize>("ticks").unwrap_err();
        assert!(err.contains("--ticks") && err.contains("3oo"), "{err}");
    }

    #[test]
    fn a_size_that_cannot_be_drawn_is_an_error_and_a_missing_one_is_not() {
        assert_eq!(args(&["--size=1280x720"]).size(), Ok(Some((1280, 720))));
        assert_eq!(args(&[]).size(), Ok(None));
        for bad in ["1280", "1280x", "1280*720", "0x720", "-1x720"] {
            let err = args(&[&format!("--size={bad}")]).size().unwrap_err();
            assert!(err.contains(bad), "{err}");
        }
    }
}

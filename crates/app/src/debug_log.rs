//! A per-run debug log on native builds: one file in `build/debug/` per run, a line per frame plus the controller events, flushed every frame.

use std::fmt::Arguments;

#[derive(Default)]
pub struct DebugLog {
    #[cfg(not(target_arch = "wasm32"))]
    out: Option<std::io::BufWriter<std::fs::File>>,
}

pub fn file_name(iso: &str) -> String {
    format!("run-{}.log", iso.replace([':', 'T'], "-"))
}

impl DebugLog {
    pub fn open() -> DebugLog {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = std::path::Path::new("build").join("debug");
            let out = std::fs::create_dir_all(&dir).ok().and_then(|_| std::fs::File::create(dir.join(file_name(&platform::iso_now()))).ok());
            DebugLog { out: out.map(std::io::BufWriter::new) }
        }
        #[cfg(target_arch = "wasm32")]
        DebugLog::default()
    }

    pub fn line(&mut self, args: Arguments) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(out) = &mut self.out {
            use std::io::Write;
            let _ = writeln!(out, "{:.0} {args}", platform::now_ms());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = args;
    }

    pub fn flush(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(out) = &mut self.out {
            use std::io::Write;
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn a_log_name_has_no_characters_windows_refuses() {
        let n = file_name("2026-12-11T09:05:03");
        assert_eq!(n, "run-2026-12-11-09-05-03.log");
        assert!(!n.contains(':'));
    }
}

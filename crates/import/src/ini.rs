//! Reads the `.import` sidecar files (Godot's INI dialect) that stay as the importer's per-asset settings.

use std::collections::HashMap;

#[derive(Default, Debug)]
pub struct Ini(HashMap<(String, String), String>);

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut map = HashMap::new();
        let mut section = String::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let line = line.trim();
            if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = s.to_string();
            } else if let Some((k, v)) = line.split_once('=') {
                let mut v = v.trim().to_string();
                let depth = |s: &str| s.matches(['{', '[']).count() as i32 - s.matches(['}', ']']).count() as i32;
                let mut open = depth(&v);
                while open > 0 {
                    let Some(next) = lines.next() else { break };
                    v.push_str(next);
                    open += depth(next);
                }
                map.insert((section.clone(), k.trim().to_string()), v);
            }
        }
        Ini(map)
    }

    pub fn raw(&self, section: &str, key: &str) -> Option<&str> {
        self.0.get(&(section.to_string(), key.to_string())).map(String::as_str)
    }

    pub fn string(&self, section: &str, key: &str) -> Option<String> {
        self.raw(section, key).map(|v| v.trim_matches('"').to_string())
    }

    pub fn float(&self, section: &str, key: &str) -> Option<f64> {
        self.raw(section, key)?.parse().ok()
    }

    pub fn int(&self, section: &str, key: &str) -> Option<i64> {
        self.float(section, key).map(|f| f as i64)
    }

    pub fn bool(&self, section: &str, key: &str) -> Option<bool> {
        self.raw(section, key).map(|v| v == "true")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_scalars_and_multiline_values() {
        let ini = Ini::parse("[remap]\n\nimporter=\"texture\"\nmetadata={\n\"a\": 1\n}\n\n[params]\ncompress/mode=2\nmipmaps/generate=true\nq=0.5\n");
        assert_eq!(ini.string("remap", "importer").as_deref(), Some("texture"));
        assert_eq!(ini.int("params", "compress/mode"), Some(2));
        assert_eq!(ini.bool("params", "mipmaps/generate"), Some(true));
        assert_eq!(ini.float("params", "q"), Some(0.5));
        assert!(ini.raw("remap", "metadata").unwrap().contains("\"a\": 1"));
        assert_eq!(ini.raw("params", "missing"), None);
    }
}

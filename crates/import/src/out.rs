//! Writes the importer's output tree: `.tapn` containers, raw copies, JSON files, and the `index.json` listing them.

use assets::container;
use serde_json::{json, Map, Value};
use std::{fs, io, path::{Path, PathBuf}};

pub struct Section {
    pub name: String,
    pub data: Vec<u8>,
    pub kind: &'static str,
}

impl Section {
    pub fn new(name: impl Into<String>, kind: &'static str, data: Vec<u8>) -> Section {
        Section { name: name.into(), data, kind }
    }
}

pub struct Out {
    dir: PathBuf,
    index: Vec<Value>,
}

impl Out {
    pub fn new(dir: &Path) -> Out {
        Out { dir: dir.to_path_buf(), index: Vec::new() }
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.dir.join(rel);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, bytes)
    }

    fn list(&mut self, rel: &str, kind: &str, source: &str) {
        self.index.push(json!({"path": rel, "kind": kind, "source": source}));
    }

    pub fn tapn(&mut self, source: &str, kind: &str, mut header: Map<String, Value>, sections: Vec<Section>) -> io::Result<()> {
        let rel = format!("{}.tapn", source.trim_start_matches("res://"));
        header.insert("kind".into(), kind.into());
        header.insert("source".into(), source.into());
        let zipped: Vec<(&str, Vec<u8>, Value)> = sections.iter().map(|s| (s.name.as_str(), container::zip(&s.data), json!({"type": s.kind}))).collect();
        self.write(&rel, &container::write(header, &zipped))?;
        self.list(&rel, kind, source);
        Ok(())
    }

    pub fn copy(&mut self, source: &str, kind: &str, bytes: &[u8]) -> io::Result<()> {
        let rel = source.trim_start_matches("res://");
        self.write(rel, bytes)?;
        self.list(rel, kind, source);
        Ok(())
    }

    pub fn json(&mut self, rel: &str, kind: &str, source: &str, bytes: &[u8]) -> io::Result<()> {
        self.write(rel, bytes)?;
        self.list(rel, kind, source);
        Ok(())
    }

    pub fn finish(self) -> io::Result<()> {
        let index = serde_json::to_vec(&json!({"files": self.index})).expect("index serialises");
        self.write("index.json", &index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_container_reads_back() {
        let dir = std::env::temp_dir().join(format!("import_out_test_{}", std::process::id()));
        let mut out = Out::new(&dir);
        out.tapn("res://a/b.png", "texture", Map::new(), vec![Section::new("pixels", "u8", vec![1, 2, 3])]).unwrap();
        out.finish().unwrap();
        let (h, sections) = container::read(&fs::read(dir.join("a/b.png.tapn")).unwrap()).unwrap();
        assert_eq!(h["kind"], "texture");
        assert_eq!(sections[0].1, vec![1, 2, 3]);
        let index: Value = serde_json::from_slice(&fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["files"][0]["path"], "a/b.png.tapn");
        fs::remove_dir_all(dir).unwrap();
    }
}

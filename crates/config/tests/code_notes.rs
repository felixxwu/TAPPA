//! Every note in features/code-notes names a file and a symbol that still exist, so a note can't outlive its code.
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn first_quoted<'a>(line: &'a str, before: &str) -> Option<&'a str> {
    line.strip_prefix(before)?.strip_prefix('`')?.split('`').next()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty())
}

fn stale(notes: &str, read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let (mut found, mut file, mut code) = (Vec::new(), "", String::new());
    for line in notes.lines() {
        if let Some(path) = first_quoted(line, "## ") {
            file = path;
            code = read(path).unwrap_or_else(|| {
                found.push(format!("{path} doesn't exist"));
                String::new()
            });
        } else if let Some(symbol) = first_quoted(line, "- ").filter(|s| !s.starts_with('(') && !code.is_empty()) {
            let gone = |w: &str| !words(&code).any(|c| c == w) && !file.ends_with(&format!("/{w}.rs"));
            if words(symbol).any(gone) {
                found.push(format!("{file}: `{symbol}`"));
            }
        }
    }
    found
}

#[test]
fn notes_on_code_that_is_gone_are_found() {
    let notes = "## `a.rs`\n\n- `Car::go`: moves.\n- `Car::stop`: stops.\n- `(module)`: all of it.\n\n## `b.rs`\n\n- `x`: y.\n";
    let read = |p: &str| (p == "a.rs").then(|| "struct Car; fn go() { stopped() }".to_string());
    assert_eq!(stale(notes, read), ["a.rs: `Car::stop`", "b.rs doesn't exist"]);
}

#[test]
fn every_code_note_still_has_its_code() {
    let mut found = Vec::new();
    for note in std::fs::read_dir(repo().join("features/code-notes")).unwrap() {
        let notes = std::fs::read_to_string(note.unwrap().path()).unwrap();
        found.extend(stale(&notes, |p| std::fs::read_to_string(repo().join(p)).ok()));
    }
    assert!(found.is_empty(), "delete or rename these notes in features/code-notes:\n{}", found.join("\n"));
}

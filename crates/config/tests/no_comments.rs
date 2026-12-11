//! Enforces the project's comment rule: the only comments in crates/ are `// SAFETY:` and a one-line `//!` module summary.
use std::path::{Path, PathBuf};

struct Comment {
    line: usize,
    text: String,
    first_code_line: bool,
}

fn comments(src: &str, rust: bool) -> Vec<Comment> {
    let b = src.as_bytes();
    let (mut i, mut line, mut seen_code) = (0, 1, false);
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
        } else if b[i..].starts_with(b"//") {
            let end = b[i..].iter().position(|&x| x == b'\n').map_or(b.len(), |p| i + p);
            out.push(Comment { line, text: src[i..end].to_string(), first_code_line: !seen_code });
            i = end;
        } else if b[i..].starts_with(b"/*") {
            let (start, mut depth) = (line, 0);
            let from = i;
            while i < b.len() {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    line += (b[i] == b'\n') as usize;
                    i += 1;
                }
            }
            out.push(Comment { line: start, text: src[from..i].to_string(), first_code_line: false });
        } else if rust && (c == b'r' || c == b'b') && raw_string_len(&b[i..]).is_some() {
            let n = raw_string_len(&b[i..]).unwrap();
            line += b[i..i + n].iter().filter(|&&x| x == b'\n').count();
            i += n;
            seen_code = true;
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                line += (b.get(i) == Some(&b'\n')) as usize;
                i += 1;
            }
            i += 1;
            seen_code = true;
        } else if rust && c == b'\'' {
            i += char_literal_or_lifetime_len(&b[i..]);
            seen_code = true;
        } else {
            seen_code |= !c.is_ascii_whitespace();
            i += 1;
        }
    }
    out
}

fn raw_string_len(b: &[u8]) -> Option<usize> {
    let mut i = (b[0] == b'b') as usize;
    if b.get(i) != Some(&b'r') {
        return None;
    }
    i += 1;
    let hashes = b[i..].iter().take_while(|&&x| x == b'#').count();
    i += hashes;
    if b.get(i) != Some(&b'"') {
        return None;
    }
    let close: Vec<u8> = std::iter::once(b'"').chain(std::iter::repeat(b'#').take(hashes)).collect();
    let end = b[i + 1..].windows(close.len()).position(|w| w == close)?;
    Some(i + 1 + end + close.len())
}

fn char_literal_or_lifetime_len(b: &[u8]) -> usize {
    if b.get(1) == Some(&b'\\') {
        return 2 + b[2..].iter().position(|&x| x == b'\'').map_or(0, |p| p + 1);
    }
    let ch_len = std::str::from_utf8(&b[1..b.len().min(5)]).map_or(1, |s| s.chars().next().map_or(1, char::len_utf8));
    if b.get(1 + ch_len) == Some(&b'\'') {
        2 + ch_len
    } else {
        1
    }
}

fn violations(src: &str, rust: bool) -> Vec<(usize, String)> {
    let mut bad = Vec::new();
    let mut summary_lines = 0;
    for c in comments(src, rust) {
        let allowed = if !rust {
            c.text.starts_with("//#")
        } else if c.text.starts_with("//!") {
            summary_lines += 1;
            c.first_code_line && summary_lines == 1
        } else {
            c.text.starts_with("// SAFETY:")
        };
        if !allowed {
            bad.push((c.line, c.text));
        }
    }
    if rust {
        for (n, l) in src.lines().enumerate() {
            let t = l.trim_start();
            let attr = t.starts_with("#[") || t.starts_with("#![");
            if attr && (t.contains("doc") && t.contains('=') || t.contains("reason")) {
                bad.push((n + 1, t.to_string()));
            }
        }
    }
    bad
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                sources(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs" || e == "wgsl") {
            out.push(path);
        }
    }
}

#[test]
fn only_safety_and_module_summary_comments() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    sources(crates, &mut files);
    let mut report = String::new();
    for f in &files {
        let rust = f.extension().unwrap() == "rs";
        for (line, text) in violations(&std::fs::read_to_string(f).unwrap(), rust) {
            report += &format!("{}:{line}: {text}\n", f.strip_prefix(crates).unwrap().display());
        }
    }
    assert!(report.is_empty(), "comments not allowed (see CLAUDE.md, \"Comments\"):\n{report}");
}

#[test]
fn lexer_tells_comments_from_strings() {
    let src = "//! Summary.\nfn f<'a>(x: &'a str) {\n    let s = \"// not a comment\";\n    let r = r#\"/* nor \"this\" */\"#;\n    let c = '\\'';\n    let d = '/';\n    // SAFETY: fine.\n    unsafe {}\n    // stray\n    /* block */\n}\n";
    let bad: Vec<usize> = violations(src, true).into_iter().map(|(l, _)| l).collect();
    assert_eq!(bad, vec![9, 10]);
    assert_eq!(violations("fn f() {}\n//! late\n", true).len(), 1);
    assert_eq!(violations("//! one\n//! two\n", true).len(), 1);
    assert_eq!(violations("/// item doc\nfn f() {}\n", true).len(), 1);
    assert_eq!(violations("#[expect(dead_code, reason = \"x\")]\nfn f() {}\n", true).len(), 1);
    assert_eq!(violations("// shader note\n//#if storage\nfn f() {}\n", false).len(), 1);
}

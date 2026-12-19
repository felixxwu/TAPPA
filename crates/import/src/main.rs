//! import [--root DIR] --out DIR: imports every asset under the project root into the neutral `.tapn` tree.

use std::{path::Path, process::exit};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    const USAGE: &str = "usage: import [--root DIR] --out DIR";
    let Some(out) = flag("--out") else {
        eprintln!("{USAGE}");
        exit(2)
    };
    let root = match flag("--root") {
        Some(root) => root,
        None if args.iter().any(|a| a == "--root") => {
            eprintln!("{USAGE}");
            exit(2)
        }
        None => ".".into(),
    };
    match import::run::run(Path::new(&root), Path::new(&out)) {
        Ok(failures) if failures.is_empty() => println!("import: wrote {out}"),
        Ok(failures) => {
            failures.iter().for_each(|f| eprintln!("import: {f}"));
            exit(1)
        }
        Err(e) => {
            eprintln!("import: {e}");
            exit(1)
        }
    }
}

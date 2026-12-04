//! Parse sweep: parses every .class under a directory and reports failures
//! grouped by error kind. Used to validate the parser against the real
//! JDK java.base corpus.

use ggava_classfile::parse;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

fn visit(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            visit(&p, out);
        } else if p.extension().map(|e| e == "class").unwrap_or(false) {
            out.push(p);
        }
    }
}

fn main() {
    let arg = std::env::args().nth(1).expect("usage: sweep <dir-of-classes>");
    let root = Path::new(&arg);
    let mut files = Vec::new();
    visit(root, &mut files);
    files.sort();
    let t0 = Instant::now();
    let mut ok = 0usize;
    let mut by_err: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut total_bytes = 0usize;
    for f in &files {
        let bytes = match std::fs::read(f) {
            Ok(b) => b,
            Err(e) => {
                by_err.entry(format!("io:{e}")).or_default().push(f.display().to_string());
                continue;
            }
        };
        total_bytes += bytes.len();
        match parse(&bytes) {
            Ok(_) => ok += 1,
            Err(e) => {
                let key = format!("{e}");
                by_err.entry(key).or_default().push(f.display().to_string());
            }
        }
    }
    let dt = t0.elapsed();
    println!("parsed {} / {} files OK ({} bytes, {:.1?} total, {:.1} MB/s)",
        ok, files.len(), total_bytes, dt,
        total_bytes as f64 / dt.as_secs_f64() / 1_048_576.0);
    for (k, v) in &by_err {
        println!("[{}] {} files", k, v.len());
        for f in v.iter().take(3) {
            println!("    e.g. {f}");
        }
    }
    if !by_err.is_empty() {
        std::process::exit(1);
    }
}

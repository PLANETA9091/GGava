//! `xtest` — the differential test harness.
//!
//! Compares GGava's in-process execution against HotSpot subprocess runs
//! over the compiled corpus (corpus/classes). A program passes when stdout
//! bytes and the exit code match HotSpot's exactly.

use ggava_runtime::{run_main, Classpath};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let corpus_dir = args
        .iter()
        .find(|a| a.starts_with("--corpus="))
        .map(|a| a[9..].to_string())
        .unwrap_or_else(|| "corpus/classes".to_string());
    let java_bin = std::env::var("GGAVA_JAVA").unwrap_or_else(|_| "java".to_string());
    let jdk_bin = std::env::var("GGAVA_JAVAC_BIN").unwrap_or_else(|_| "/home/z/my-project/tools/jdk-21/bin".to_string());
    let java = if java_bin.contains('/') {
        java_bin
    } else {
        format!("{jdk_bin}/java")
    };
    let filter = args
        .iter()
        .find(|a| !a.starts_with("--") && !a.contains('='))

        .cloned();

    let mut main_classes = Vec::new();
    collect(&PathBuf::from(&corpus_dir), "", &mut main_classes);
    main_classes.sort();

    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut failures: Vec<String> = Vec::new();

    for mc in &main_classes {
        if let Some(f) = &filter {
            if !mc.contains(f) {
                skipped += 1;
                continue;
            }
        }
        let (hotspot_out, hotspot_code) = run_hotspot(&java, &corpus_dir, mc);
        let (ggava_out, ggava_code) = run_ggava(&corpus_dir, mc);
        let fail_prefix = if hotspot_code != ggava_code || hotspot_out != ggava_out {
            if !hotspot_out.is_empty() && hotspot_out == ggava_out {
                // output equal but codes differ
            }
            true
        } else {
            false
        };
        if fail_prefix {
            failed += 1;
            failures.push(format!(
                "FAIL {}\n  exit: ggava={} hotspot={}\n  stdout diff: {}",
                mc,
                ggava_code,
                hotspot_code,
                first_diff(&ggava_out, &hotspot_out)
            ));
        } else {
            passed += 1;
            println!("PASS {mc}");
        }
    }

    println!();
    println!("xtest: {passed} passed, {failed} failed, {skipped} skipped");
    if !failures.is_empty() {
        println!("\n===== FAILURES =====");
        for f in &failures {
            println!("{f}");
        }
    }
    std::process::exit(if failed > 0 { 1 } else { 0 });
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            let path = e.path();
            if path.is_dir() {
                let new_prefix = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
                collect(&path, &new_prefix, out);
            } else if name == "Main.class" || name.ends_with("Main.class") {
                let base = name.trim_end_matches(".class");
                let cls = if prefix.is_empty() {
                    base.to_string()
                } else {
                    format!("{prefix}/{base}")
                };
                out.push(cls);
            } else if name.ends_with(".class") && !name.contains('$') && !name.contains("__Main") {
                let cls = format!(
                    "{}{}",
                    if prefix.is_empty() { String::new() } else { format!("{prefix}/") },
                    name.trim_end_matches(".class")
                );
                if !out.contains(&cls) {
                    out.push(cls);
                }
            }
        }
    }
}

fn run_hotspot(java: &str, corpus: &str, mc: &str) -> (String, i32) {
    let out = Command::new(java)
        .arg("-Dfile.encoding=UTF-8")
        .arg("-cp")
        .arg(corpus)
        .arg(mc)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    match out {
        Ok(o) => (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            o.status.code().unwrap_or(-1),
        ),
        Err(e) => (format!("hotspot spawn failed: {e}"), -1),
    }
}

fn run_ggava(corpus: &str, mc: &str) -> (String, i32) {
    let result = std::panic::catch_unwind(|| {
        let cp = match Classpath::from_string(corpus) {
            Ok(cp) => cp,
            Err(e) => return (format!("classpath: {e}"), -1),
        };
        let mut vm = match ggava_stdlib::install(cp) {
            Ok(vm) => vm,
            Err(e) => return (format!("vm init: {e}"), -1),
        };
        vm.hold_output = true;
        match run_main(&mut vm, mc, &[]) {
            Ok(code) => (String::from_utf8_lossy(&vm.out.clone()).into_owned(), code),
            // Uncaught exceptions / missing mains exit 1, like `java`.
            Err(_) => (String::from_utf8_lossy(&vm.out.clone()).into_owned(), 1),
        }
    });
    match result {
        Ok(pair) => pair,
        Err(_) => ("<GGava internal error: panic>".to_string(), -2),
    }
}

fn first_diff(a: &str, b: &str) -> String {
    let (al, bl): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    for i in 0..al.len().max(bl.len()) {
        match (al.get(i), bl.get(i)) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => return format!("line {}: ggava={x:?} hotspot={y:?}", i + 1),
            (Some(x), None) => return format!("line {}: ggava={x:?} hotspot=<missing>", i + 1),
            (None, Some(y)) => return format!("line {}: ggava=<missing> hotspot={y:?}", i + 1),
            (None, None) => {}
        }
    }
    if a == b {
        "none".to_string()
    } else {
        "byte-level difference (same lines?)".to_string()
    }
}

// Silence unused warning: stdout capture helper for future interactive runs.
#[allow(dead_code)]
fn _drain<T: Write>(w: &mut T) {}

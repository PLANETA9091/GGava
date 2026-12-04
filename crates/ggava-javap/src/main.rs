//! `ggava-javap` — classfile disassembler (javap -c -p style).

use ggava_classfile::javap::format_class;
use ggava_classfile::parse;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: ggava-javap <path-to.class|jar> [more files...]");
        std::process::exit(2);
    }
    let mut code = 0;
    for path in &args {
        let bytes = if path.ends_with(".jar") {
            use std::io::Read;
            let file = match std::fs::File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("ggava-javap: {path}: {e}");
                    code = 1;
                    continue;
                }
            };
            let mut archive = match zip::ZipArchive::new(std::io::BufReader::new(file)) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("ggava-javap: {path}: {e}");
                    code = 1;
                    continue;
                }
            };
            let mut first_class: Option<Vec<u8>> = None;
            for i in 0..archive.len() {
                if let Ok(mut f) = archive.by_index(i) {
                    if f.name().ends_with(".class") {
                        let mut buf = Vec::new();
                        if f.read_to_end(&mut buf).is_ok() {
                            first_class = Some(buf);
                            break;
                        }
                    }
                }
            }
            match first_class {
                Some(b) => b,
                None => {
                    eprintln!("ggava-javap: {path}: no class files in jar");
                    code = 1;
                    continue;
                }
            }
        } else {
            match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("ggava-javap: {path}: {e}");
                    code = 1;
                    continue;
                }
            }
        };
        match parse(&bytes) {
            Ok(cf) => {
                if std::env::var("GGAVA_CP_DUMP").ok().as_deref() == Some("1") {
                    for i in 1..50usize {
                        println!("cp[{}] = {:?}", i, cf.cp.get(i as u16));
                    }
                }
                if std::env::var("GGAVA_PARSE_ONLY").ok().as_deref() == Some("1") {
                    println!("PARSE_OK {} {}", path, cf.this_class);
                } else {
                    print!("{}", format_class(&cf))
                }
            }
            Err(e) => {
                eprintln!("ggava-javap: {path}: {e}");
                code = 1;
            }
        }
    }
    std::process::exit(code);
}

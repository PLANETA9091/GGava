//! Classfile parsing benchmarks (criterion).

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use std::path::PathBuf;

fn class_bytes(name: &str) -> Vec<u8> {
    // Benches run from crates/ggava-runtime; corpus is at the workspace root.
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.push("corpus/classes");
    p.push(format!("{name}.class"));
    std::fs::read(p).expect("corpus class file (run scripts/build_corpus.sh first)")
}

fn bench_parse(c: &mut Criterion) {
    let bytes = class_bytes("Arith");
    let mut group = c.benchmark_group("classfile-parse");
    group.throughput(criterion::Throughput::Bytes(bytes.len() as u64));
    group.bench_function("Arith (541B cp=130)", |b| {
        b.iter(|| ggava_runtime::parse_class(black_box(&bytes)).expect("parse"))
    });
    group.finish();
}

criterion_group!(benches, bench_parse);
criterion_main!(benches);

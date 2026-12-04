//! Interpreter throughput benchmarks (criterion).
//!
//! These run REAL Java bytecode in-process — no dead-code elimination is
//! possible because the workload's result is checked (black_box) and the
//! interpreter executes the actual classfiles from the corpus.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ggava_stdlib::install;
use ggava_runtime::{run_main, Classpath};
use std::path::PathBuf;

fn run_workload(classpath_root: &str, main: &str) -> u64 {
    let cp = Classpath::from_string(classpath_root).expect("classpath");
    let mut vm = install(cp).expect("vm");
    let code = run_main(&mut vm, main, &[]).expect("run");
    u64::try_from(code).unwrap_or(0)
}

fn workspace_path(rel: &str) -> String {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.push(rel);
    p.to_string_lossy().into_owned()
}

fn bench_interpreter(c: &mut Criterion) {
    let fib_cp = workspace_path("bench/classes");
    let mut group = c.benchmark_group("interpreter");
    group.sample_size(30);
    group.bench_function("Fib(24) — call/return + arith", |b| {
        b.iter(|| run_workload(black_box(&fib_cp), black_box("Fib")))
    });
    let primes_cp = fib_cp.clone();
    group.bench_function("Primes sieve to 200k — array + loops", |b| {
        b.iter(|| run_workload(black_box(&primes_cp), black_box("Primes")))
    });
    let strings_cp = fib_cp.clone();
    group.bench_function("StringBuilder 200k appends", |b| {
        b.iter(|| run_workload(black_box(&strings_cp), black_box("Strings")))
    });
    group.finish();
}

fn bench_number_format(c: &mut Criterion) {
    let mut group = c.benchmark_group("number-format");
    group.bench_function("Double.toString", |b| {
        b.iter(|| ggava_runtime::format::java_double_to_string(black_box(1234.5678)))
    });
    group.bench_function("Double.parseDouble", |b| {
        b.iter(|| ggava_runtime::format::java_parse_double(black_box("1234.5678E-12")))
    });
    group.finish();
}

criterion_group!(benches, bench_interpreter, bench_number_format);
criterion_main!(benches);

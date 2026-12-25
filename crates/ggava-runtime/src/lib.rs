//! GGava execution engine: classfile loading, heap, dispatch tables, and
//! the bytecode interpreter. See `docs/DESIGN.md` for the architecture.

pub mod class;
pub mod classpath;
pub mod error;
pub mod format;
pub mod gc;
pub mod heap;
pub mod helpers;
pub mod interp;
pub mod regex;
pub mod quick;
pub mod throw;
pub mod value;
pub mod vm;

pub use class::{Classes, MSlot, MethodKind, RuntimeClass, SyntheticDef};
pub use quick::QuickMethod;
pub use classpath::{jar_main_class, Classpath};
pub use error::VmError;
pub use heap::{HashEntry, Heap, Obj, NULL};
pub use throw::Throw;
pub use value::{Descriptor, Value};
pub use vm::{Frame, Vm};

/// Outstanding Rust-side allocation bytes (maintained by the CLI's
/// CountingAlloc wrapper). The Vm::sid diagnostics read it to correlate
/// RSS growth with live allocations.
pub static RT_ALLOC_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Outstanding bytes per size class (idx = ceil-log2 of the size): the
/// shape of whatever the [sid] walk fails to attribute shows up here.
pub static SIZE_BUCKETS: [std::sync::atomic::AtomicU64; 32] = {
    use std::sync::atomic::AtomicU64 as A;
    #[allow(clippy::declare_interior_mutable_const)]
    const Z: A = A::new(0);
    [Z; 32]
};

pub fn size_bucket_add(size: usize, delta: i64) {
    let b = (usize::BITS - size.max(1).leading_zeros()) as usize;
    let bucket = &SIZE_BUCKETS[b.min(31)];
    if delta >= 0 {
        bucket.fetch_add(delta as u64, std::sync::atomic::Ordering::Relaxed);
    } else {
        bucket.fetch_sub((-delta) as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn size_buckets_snapshot() -> [u64; 32] {
    let mut out = [0u64; 32];
    for (i, b) in SIZE_BUCKETS.iter().enumerate() {
        out[i] = b.load(std::sync::atomic::Ordering::Relaxed);
    }
    out
}

/// The underlying classfile parser crate (re-exported for benches).
pub use ggava_classfile;

/// Parses a classfile from bytes (bench/utility wrapper over the parser).
pub fn parse_class(bytes: &[u8]) -> Result<ggava_classfile::ClassFile, VmError> {
    ggava_classfile::parse(bytes).map_err(|e| VmError::ClassFormat(e.to_string()))
}

/// High-level convenience: runs `main(String[])` of `main_class`, returns
/// (exit code, captured stdout) with stdout flushed. Used by the CLI and
/// the differential test harness.
pub fn run_main(
    vm: &mut Vm,
    main_class: &str,
    args: &[String],
) -> Result<i32, VmError> {
    vm.args = args.to_vec();
    let class_idx = vm.resolve_class(main_class)?;
    // Java resolves and checks main() before initializing the class, so a
    // missing main must win over <clinit> side effects.
    let key = (vm.sid("main"), vm.sid("([Ljava/lang/String;)V"));
    let slot = {
        let cls = vm.classes.get(class_idx);
        cls.smap.get(&key).copied().ok_or(VmError::Unsupported(format!(
            "Main method not found in class {} (expected `public static void main(String[])`)",
            main_class.replace('/', ".")
        )))?
    };
    vm.ensure_init(class_idx).map_err(|t| {
        let (header, trace) = helpers::jdk25_throwable_report(vm, t.exc);
        VmError::Unsupported(format!("uncaught exception in <clinit>: {header}\n{trace}"))
    })?;
    if !slot.is_public() || !slot.is_static() {
        return Err(VmError::Unsupported(format!(
            "Main method of {} is not public static",
            main_class.replace('/', ".")
        )));
    }
    let args_copy = vm.args.clone();
    let arg_refs: Vec<Ref> = args_copy.iter().map(|a| vm.jstring_utf8(a)).collect();
    let arr = vm.alloc(Obj::RefArray {
        elems: arg_refs,
        comp: "Ljava/lang/String;".to_string(),
    });
    let r = interp::call_slot(vm, slot, &[Value::Ref(arr), Value::null()]);
    vm.flush_out();
    vm.flush_err();
    match r {
        Ok(_) => {
            // A real JVM outlives main(): the process stays alive while
            // non-daemon threads run. MC's Main.main starts the non-daemon
            // "Server thread" and returns — in this cooperative model we
            // drive those bodies here (runServer binds port 25565 inside).
            if std::env::var("GGAVA_MAIN_EXIT_DBG").ok().as_deref() == Some("1") {
                eprintln!("[main-exit] main() returned; top frames:");
                for l in vm.java_stack_trace().iter().take(12) {
                    eprintln!("[main-exit]{}", l);
                }
            }
            drain_non_daemon_threads(vm);
            vm.flush_out();
            vm.flush_err();
            Ok(vm.exit_code.unwrap_or(0))
        }
        Err(t) => {
            // Uncaught Java exception: Java-style report, exit code 1.
            if vm.jdk_dir.is_some() {
                let (header, trace) = helpers::jdk25_throwable_report(vm, t.exc);
                eprintln!("Exception in thread \"main\" {header}");
                eprint!("{trace}");
            } else {
                let header = helpers::throwable_to_string(vm, t.exc);
                let trace = helpers::throwable_trace(vm, t.exc);
                eprintln!("Exception in thread \"main\" {header}");
                eprint!("{trace}");
            }
            vm.flush_err();
            Ok(1)
        }
    }
}

/// Read an instance field walking the superclass chain.
fn read_field_chain(vm: &mut Vm, r: Ref, name: &str, desc: &str) -> Option<Value> {
    let key = (vm.sid(name), vm.sid(desc));
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return None,
    };
    let mut cur = Some(cls_idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&off) = cls.inst_idx.get(&key) {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get(r) {
                return Some(fields[off as usize]);
            }
            return None;
        }
        cur = cls.super_idx;
    }
    None
}

/// Drive every started, unfinished, non-daemon thread body to completion.
/// A body may start further threads (and its own joins run bodies
/// cooperatively), so scan repeatedly until no candidates remain. Daemon
/// threads (holder.daemon=1) are skipped: they die at JVM exit, never keep
/// it alive.
pub fn drain_non_daemon_threads(vm: &mut Vm) {
    loop {
        let started_unfinished: Vec<Ref> = vm
            .thread_recs
            .iter()
            .filter(|(_, (_, started, done))| *started && !*done)
            .map(|(t, _)| *t)
            .collect();
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            let recs: Vec<(Ref, bool, bool)> = vm.thread_recs.iter().map(|(t, (_, s, d))| (*t, *s, *d)).collect();
            let mut lines: Vec<String> = Vec::new();
            for (t, s, d) in recs {
                let cname = vm
                    .heap
                    .get(t)
                    .map(|o| match o {
                        Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                        _ => "?".to_string(),
                    })
                    .unwrap_or_else(|| "<swept>".to_string());
                let name = read_field_chain(vm, t, "holder", "Ljava/lang/Thread$FieldHolder;")
                    .and_then(|h| if let Value::Ref(hr) = h { read_field_chain(vm, hr, "name", "Ljava/lang/String;") } else { None })
                    .and_then(|v| if let Value::Ref(sr) = v { Some(vm.str_to_string(sr)) } else { None })
                    .unwrap_or_else(|| "?".to_string());
                let daemon = match read_field_chain(vm, t, "holder", "Ljava/lang/Thread$FieldHolder;") {
                    Some(Value::Ref(h)) if h != NULL => {
                        matches!(read_field_chain(vm, h, "daemon", "Z"), Some(Value::Int(1)))
                    }
                    _ => false,
                };
                lines.push(format!("{cname}({name}) started={s} done={d} daemon={daemon}"));
            }
            lines.sort();
            eprintln!("[ggava] drain: {} rec(s): {}", vm.thread_recs.len(), lines.join(" | "));
        }
        // Memory report: where did the heap go on a long boot? Gated — the
        // probes compare stderr byte-exact.
        if std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1") {
            let (heap_bytes, heap_objs) = vm.heap.stats();
            eprintln!(
                "[ggava] mem: heap={}B across {} objs; classes={}",
                heap_bytes,
                heap_objs,
                vm.classes.list.len()
            );
        }
        let mut candidates: Vec<Ref> = Vec::new();
        for t in started_unfinished {
            let daemon = match read_field_chain(vm, t, "holder", "Ljava/lang/Thread$FieldHolder;") {
                Some(Value::Ref(h)) if h != NULL => {
                    matches!(read_field_chain(vm, h, "daemon", "Z"), Some(Value::Int(1)))
                }
                _ => false,
            };
            let loop_body = vm.thread_recs.get(&t).map(|(r, _, _)| {
                match vm.heap.get(*r) {
                    Some(Obj::Instance { class, .. }) => {
                        let n: &str = &vm.classes.get(*class).name;
                        n == "io/netty/util/internal/ThreadExecutorMap$2"
                    }
                    _ => false,
                }
            }).unwrap_or(false);
            if !daemon || loop_body {
                candidates.push(t);
            }
        }
        if candidates.is_empty() {
            return;
        }
        let dbg = std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1");
        if dbg {
            let names: Vec<String> = candidates
                .iter()
                .map(|t| {
                    let cls = read_field_chain(vm, *t, "holder", "Ljava/lang/Thread$FieldHolder;")
                        .and_then(|h| if let Value::Ref(hr) = h { read_field_chain(vm, hr, "name", "Ljava/lang/String;") } else { None })
                        .and_then(|v| if let Value::Ref(sr) = v { Some(vm.str_to_string(sr)) } else { None })
                        .unwrap_or_else(|| "?".to_string());
                    let cname = vm
                        .heap
                        .get(*t)
                        .map(|o| match o {
                            Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                            _ => "?".to_string(),
                        })
                        .unwrap_or_else(|| "<swept>".to_string());
                    format!("{cname} ({cls})")
                })
                .collect();
            eprintln!("[ggava] drain: {} candidate(s): {}", candidates.len(), names.join(", "));
        }
        for t in candidates {
            let (runnable, started, done) = match vm.thread_recs.get(&t) {
                Some(v) => *v,
                None => continue,
            };
            if !started || done {
                continue;
            }
            // A body already on the stack (this body's internal park re-enters
            // unsafe_park's own drain) must not be re-run from scratch: the
            // flag makes both drains agree that the body is mid-flight. This
            // was the double-initServer bug: the shutdown drain ran the server
            // body, its waitForTasks park re-entered the park drain, and the
            // park drain re-executed initServer from the top.
            if vm.running_bodies.contains(&t) {
                continue;
            }
            vm.running_bodies.insert(t);
            let r = interp::call_virtual_general_st(vm, runnable, "run", "()V", &[Value::Ref(runnable)]);
            vm.running_bodies.remove(&t);
            // Loop bodies stay unfinished: each park grants them one batch.
            let done_now = !({
                match vm.heap.get(runnable) {
                    Some(Obj::Instance { class, .. }) => {
                        let n: &str = &vm.classes.get(*class).name;
                        // Keep in sync with runnable_is_loop_body in
                        // ggava-stdlib/jdk25.rs: the in-process ping probe's
                        // state-machine body must stay schedulable here too,
                        // else this drain marks it done after one pass.
                        n == "io/netty/util/internal/ThreadExecutorMap$2"
                            || n == "MCPingInProc26$PingThread"
                    }
                    _ => false,
                }
            });
            vm.thread_recs.insert(t, (runnable, true, done_now));
            if let Err(th) = r {
                let (header, trace) = helpers::jdk25_throwable_report(vm, th.exc);
                eprintln!("Exception in thread \"{:?}\" {header}", runnable);
                eprint!("{trace}");
                vm.flush_err();
            } else if dbg {
                eprintln!("[ggava] drain: body of {} returned normally", t);
            }
        }
    }
}

pub use value::Ref;

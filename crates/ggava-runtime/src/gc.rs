//! Mark-sweep garbage collector.
//!
//! The heap is an arena (`slab` + `free` list); objects never move. Without
//! reclamation the Minecraft boot dies OOM at ~3GB: the block/item-table
//! phase allocates ~1GB/min of temporary interpreted objects that stay
//! retained forever.
//!
//! Marking starts from the VM's precise roots — interpreter frames, class
//! statics, quick-method constants and caches, the native side-stores and
//! the interning tables — plus two conservative safety nets:
//!
//! 1. **Pin window**: objects allocated within the last `PIN_CAP`
//!    allocations are never swept. This covers Values held in Rust
//!    temporaries across a GC (native argument vectors, in-flight exception
//!    objects, mid-operation operands) whose only reference path is a Rust
//!    local invisible to the tracer.
//! 2. **2-cycle aging**: an object must have existed at the previous GC to
//!    be sweepable at all, so a ref parked outside the visible roots for a
//!    single collection cycle still survives.
//!
//! Sweeping an object that is actually still reachable panics on use (heap
//! `get` returns None); the xtest/j25 suites run with a tiny GC interval
//! (`GGAVA_GC_INTERVAL`) to stress exactly that.

use crate::heap::{Obj, PIN_CAP, NULL};

#[cfg(target_os = "linux")]
extern "C" {
    fn malloc_trim(pad: usize) -> i32;
}
#[cfg(not(target_os = "linux"))]
unsafe fn malloc_trim(_pad: usize) -> i32 { 0 }
use crate::quick::Cache;
use crate::value::Value;
use crate::vm::Vm;

fn mark_value(vm: &mut Vm, wl: &mut Vec<u32>, v: &Value) {
    if let Value::Ref(r) = v {
        if *r != NULL {
            mark(vm, wl, *r);
        }
    }
}

fn mark(vm: &mut Vm, wl: &mut Vec<u32>, r: u32) {
    if vm.heap.marks.get(r as usize).copied().unwrap_or(1) != 0 {
        return;
    }
    match vm.heap.slab.get(r as usize) {
        None | Some(None) => return,
        Some(Some(o)) => {
            if matches!(&**o, Obj::Freed { .. }) {
                return;
            }
        }
        _ => {}
    }
    vm.heap.marks[r as usize] = 1;
    wl.push(r);
}

/// Heap children of a marked object (heap refs only; entry indices into a
/// map's own entry vec are internal, not slab refs).
pub(crate) fn children(vm: &Vm, r: u32, out: &mut Vec<u32>) {
    let Some(Some(obj)) = vm.heap.slab.get(r as usize) else {
        return;
    };
    match &**obj {
        Obj::Instance { fields, .. } => {
            for v in fields {
                if let Value::Ref(x) = v {
                    if *x != NULL {
                        out.push(*x);
                    }
                }
            }
        }
        Obj::RefArray { elems, .. } => out.extend(elems.iter().copied().filter(|&x| x != NULL)),
        Obj::ArrayList { elems } => out.extend(elems.iter().copied().filter(|&x| x != NULL)),
        Obj::HashMap { entries, .. } => {
            for e in entries.iter() {
                if e.key != NULL {
                    out.push(e.key);
                }
                if e.val != NULL {
                    out.push(e.val);
                }
            }
        }
        Obj::ListItr { list, .. } | Obj::ListSpliterator { list, .. } => {
            if *list != NULL {
                out.push(*list);
            }
        }
        Obj::MapSpliterator { map, node, .. } => {
            if *map != NULL {
                out.push(*map);
            }
            if *node != NULL {
                out.push(*node);
            }
        }
        Obj::HashMapItr { map, .. } => {
            if *map != NULL {
                out.push(*map);
            }
        }
        Obj::Comparator { primary, secondary, .. } => {
            if *primary != NULL {
                out.push(*primary);
            }
            if *secondary != NULL {
                out.push(*secondary);
            }
        }
        Obj::Lambda { captured, .. } => {
            for v in captured.iter() {
                if let Value::Ref(x) = v {
                    if *x != NULL {
                        out.push(*x);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Runs one mark-sweep cycle. Returns the number of freed objects.
pub fn gc_run(vm: &mut Vm) -> u64 {
    let t0 = std::time::Instant::now();
    // Give the freed pages back to the OS: glibc keeps them in its arenas
    // otherwise, and the Minecraft registry phase reallocs millions of Vec
    // buffers — RSS was tracking the high-water mark, not the live set.
    unsafe { malloc_trim(0) };
    // Slots swept last cycle become reusable only now: a stale Ref held in
    // a Rust local of an in-flight native call reads `None` (handled
    // gracefully everywhere) for one full GC interval instead of pointing
    // into a freshly reused slot.
    if vm.heap.gc_count % 2 == 1 {
        vm.heap.free.extend(vm.heap.free_pending.drain(..));
    }
    let total = vm.heap.alloc_total;
    for m in vm.heap.marks.iter_mut() {
        *m = 0;
    }
    // Stale pooled frames hold refs to objects that may be swept; reuse
    // clears them anyway.
    for f in vm.frame_pool.iter_mut() {
        f.locals.clear();
        f.stack.clear();
    }
    let mut wl: Vec<u32> = Vec::with_capacity(8192);
    let mut push_children: Vec<u32> = Vec::with_capacity(256);

    // Gather roots first (Value clone is cheap; avoids overlapping borrows),
    // then mark.
    let mut roots: Vec<Value> = Vec::with_capacity(8192);
    let mut root_refs: Vec<u32> = Vec::with_capacity(8192);

    // Roots: interpreter frames.
    for f in &vm.frames {
        roots.extend(f.locals.iter().cloned());
        roots.extend(f.stack.iter().cloned());
    }
    // Roots: statics + quick-method constants/caches.
    for ci in 0..vm.classes.list.len() {
        let cls = &vm.classes.list[ci];
        for s in &cls.statics {
            roots.push(s.value);
        }
        for q in cls.quick.iter().flatten() {
            roots.extend(q.consts.iter().cloned());
            for c in q.caches.borrow().iter() {
                match c {
                    Cache::Condy(v) => roots.push(*v),
                    Cache::Concat { constants, .. } => {
                        roots.extend(constants.iter().cloned());
                    }
                    Cache::LambdaSite { captured, cached_obj, .. } => {
                        roots.extend(captured.iter().cloned());
                        if *cached_obj != NULL {
                            root_refs.push(*cached_obj);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Roots: VM-level ref stores.
    for (k, vals) in vm.native_fields.iter() {
        root_refs.push(*k);
        roots.extend(vals.iter().cloned());
    }
    root_refs.extend(vm.str_table.values().copied().filter(|&r| r != NULL));
    root_refs.extend(vm.class_objs.values().copied());
    root_refs.extend(vm.int_cache.iter().copied().filter(|&r| r != NULL));
    root_refs.extend(vm.long_cache.iter().copied().filter(|&r| r != NULL));
    root_refs.extend(vm.char_cache.iter().copied().filter(|&r| r != NULL));
    for r in [
        vm.stdout_ref,
        vm.stderr_ref,
        vm.boot_thread,
        vm.math_random_state,
        vm.current_thread,
    ] {
        if r != NULL {
            root_refs.push(r);
        }
    }
    root_refs.extend(vm.native_ifaces.values().copied());
    for (k, v) in vm.streams.iter() {
        root_refs.push(*k);
        if *v != NULL {
            root_refs.push(*v);
        }
    }
    for (k, (runnable, _, _)) in vm.thread_recs.iter() {
        root_refs.push(*k);
        if *runnable != NULL {
            root_refs.push(*runnable);
        }
    }
    root_refs.extend(vm.print_streams.keys().copied());
    root_refs.extend(vm.str_coders.keys().copied());
    root_refs.extend(vm.str_pending_value.keys().copied());
    for (k, v) in vm.str_value_cache.iter() {
        root_refs.push(*k);
        root_refs.push(*v);
    }
    root_refs.extend(vm.strb_class.keys().copied());
    root_refs.extend(vm.map_class.keys().copied());
    root_refs.extend(vm.latch_counts.keys().copied());
    root_refs.extend(vm.regex_mstate.keys().copied());
    for (k, v) in vm.tl_side.iter() {
        root_refs.push(*k as u32);
        roots.push(v.clone());
    }
    for v in vm.rk_intern.values() {
        root_refs.push(*v);
    }
    root_refs.extend(vm.id_hashes.keys().copied());
    // Dispatch temporaries: the args a native call is currently running
    // with (the interpreter pops them off the frame stack into
    // temporaries before a native runs — only rooted here).
    let dispatch_snapshot: Vec<Value> = vm.dispatch_args.clone();
    for v in dispatch_snapshot.iter() {
        mark_value(vm, &mut wl, v);
    }
    // Rust-local refs: objects the interpreter's Java stack cannot see
    // (a JSON parse's half-built element graph lives only in Rust locals
    // until the parse returns — without this seed the sweep at the
    // second GC of a long parse reclaimed live JsonObjects, leaving
    // empty-string primitives and corrupted registry keys).
    let rust_roots_snapshot: Vec<u32> = vm.rust_roots.clone();
    for r in rust_roots_snapshot.iter() {
        mark(vm, &mut wl, *r);
    }
    // Native side-stores holding heap refs (native-backed queues): without
    // this seed the GC swept task objects parked in the queue's Rust
    // VecDeque — the bind task's captured channel/promise refs died and the
    // bind chain threw on dead refs (b207: setFailure with a swept channel).
    let extra_roots_snapshot: Vec<Value> = vm.extra_gc_roots.clone();
    for v in extra_roots_snapshot.iter() {
        mark_value(vm, &mut wl, v);
    }
    // Interned strings: str_table hands the SAME ref out for identical
    // content forever, so the table's values must stay alive — otherwise
    // a later intern returns a swept slot and every reader of that
    // "string" sees empty/garbage content.
    let str_table_snapshot: Vec<u32> = vm.str_table.values().copied().collect();
    for r in str_table_snapshot.iter() {
        mark(vm, &mut wl, *r);
    }

    for v in &roots {
        mark_value(vm, &mut wl, v);
    }
    for r in &root_refs {
        mark(vm, &mut wl, *r);
    }

    // Trace.
    while let Some(r) = wl.pop() {
        push_children.clear();
        children(vm, r, &mut push_children);
        for c in push_children.drain(..) {
            mark(vm, &mut wl, c);
        }
    }

    // Evict dead entries from vm tables keyed by heap refs: their keys are
    // seeded as roots, so without eviction every object that ever appeared
    // here is immortal. A live object re-creates its entry on next access.
    // CRITICAL: evict only keys the SWEEP will free — unmarked AND past
    // both aging guards (two-cycle + pin window). The mark bit alone is
    // not enough: young objects are unmarked but protected, and dropping
    // their entries corrupts in-flight natives (b91: DataFixers died at
    // 8M allocs when first-GC evictions erased live side-store fields).
    let pin_floor = total.saturating_sub(PIN_CAP);
    let evictable = |r: &u32| {
        let i = *r as usize;
        vm.heap.marks.get(i).copied().unwrap_or(0) == 0
            && vm.heap.seqs.get(i).copied().unwrap_or(u64::MAX) <= vm.heap.prev_gc_seq
            && vm.heap.seqs.get(i).copied().unwrap_or(u64::MAX) <= pin_floor
    };
    {
        let n0 = vm.native_fields.len();
        vm.native_fields.retain(|k, _| !evictable(k));
        if n0 != vm.native_fields.len() {
            eprintln!("[gc-evict] native_fields {} -> {}", n0, vm.native_fields.len());
        }
        vm.regex_mstate.retain(|k, _| !evictable(k));
        vm.str_value_cache.retain(|k, _| !evictable(k));
        vm.str_pending_value.retain(|k, _| !evictable(k));
        // thread_recs must NEVER be evicted: a lost record lets Thread.start
        // (or a later drain) re-create it with done=false, and the park-drain
        // re-runs the thread body FROM SCRATCH — the b172 double initServer
        // (two "Loading properties", two binds, two spawn selections) came
        // from exactly this eviction between the two init runs.
        // vm.thread_recs.retain(|k, _| !evictable(k));
        vm.streams.retain(|k, _| !evictable(k));
        vm.print_streams.retain(|k, _| !evictable(k));
        vm.str_coders.retain(|k, _| !evictable(k));
        vm.latch_counts.retain(|k, _| !evictable(k));
        vm.tl_side.retain(|k, _| !evictable(&(*k as u32)));
    }

    // Dangling-edge detector (GGAVA_GC_POISON=1): a marked (live) object
    // with a ref edge to an unmarked slot is the missing-root bug caught
    // red-handed — the trace visited the parent, so a complete children()
    // would have marked the child.
    if crate::heap::gc_dangle_enabled() {
        let mut out: Vec<u32> = Vec::with_capacity(64);
        let mut danglers = 0u64;
        for i in 0..vm.heap.slab.len() {
            if vm.heap.marks[i] == 0 {
                continue;
            }
            out.clear();
            children(vm, i as u32, &mut out);
            for c in out.iter() {
                let unmarked = match vm.heap.slab.get(*c as usize) {
                    Some(Some(o)) => {
                        !matches!(&**o, Obj::Freed { .. })
                            && vm.heap.marks.get(*c as usize).copied().unwrap_or(1) == 0
                    }
                    _ => false,
                };
                if unmarked {
                    danglers += 1;
                    if danglers <= 20 {
                        let pc = match &**vm.heap.slab[i].as_ref().unwrap() {
                            Obj::Instance { class, .. } => {
                                vm.classes.get(*class).name.to_string()
                            }
                            _ => "<non-instance>".to_string(),
                        };
                        let cc = match vm.heap.slab.get(*c as usize) {
                            Some(Some(o)) => match &**o {
                                Obj::Instance { class, .. } => {
                                    vm.classes.get(*class).name.to_string()
                                }
                                _ => format!("<kind {:?}>", std::mem::discriminant(&**o)),
                            },
                            _ => "<taken>".to_string(),
                        };
                        eprintln!(
                            "[gc-dangle] live {} (slot {}) -> unmarked slot {} ({})",
                            pc, i, c, cc
                        );
                    }
                }
            }
        }
        if danglers > 0 {
            eprintln!("[gc-dangle] total={} at gc={} total={}", danglers, vm.heap.gc_count + 1, total);
        }
    }

    // Sweep: unreachable AND one full GC cycle old AND outside the pin
    // window. (First GC frees nothing — prev_gc_seq is 0.)
    let poison = crate::heap::gc_poison_enabled();
    let mut freed: u64 = 0;
    for i in 0..vm.heap.slab.len() {
        if vm.heap.slab[i].is_none() || vm.heap.marks[i] != 0 {
            continue;
        }
        // Two-cycle aging: keep anything allocated since the previous GC
        // (prev_gc_seq) or within the pin window. prev_gc_seq is updated to
        // hold the pre-previous watermark below, so an object must have been
        // present at BOTH of the last two GC starts to be sweepable.
        if vm.heap.seqs[i] > vm.heap.prev_gc_seq || vm.heap.seqs[i] > pin_floor {
            continue;
        }
        let obj = vm.heap.slab[i].take();
        vm.heap.free_pending.push(i as u32);
        // Poison mode: leave a tombstone in the slot so a stale Ref dies at
        // the deref instead of silently seeing whatever reuses the slot.
        if poison {
            let was = match &obj {
                Some(o) => match &**o {
                    Obj::Instance { class, .. } => *class,
                    _ => 0xFFFF_FFFF,
                },
                None => 0xFFFF_FFFF,
            };
            vm.heap.slab[i] = Some(Box::new(Obj::Freed { was }));
        }
        // Region-arena fast path: dead objects hand their inner buffers
        // back to the pools before the shell is dropped.
        if let Some(boxed) = obj {
            // The synthesized String.value cache intentionally kept its key
            // string alive (rooted) so the ref could never be reused with a
            // stale cached array. Now that the sweep evicts the entry, the
            // cache no longer immortalizes decode-phase strings (4.5M live
            // strings + arrays during datapack loading = the phase-2 OOM).
            if matches!(*boxed, Obj::Str(_)) {
                vm.str_value_cache.remove(&(i as u32));
            }
            vm.heap.pool_obj(*boxed);
        }
        vm.heap.live -= 1;
        freed += 1;
    }
    vm.heap.prev_gc_seq = total;
    vm.heap.last_gc_at = total;
    vm.heap.gc_count += 1;
    vm.heap.gc_freed_total += freed;
    // Tail truncation: objects never move (Refs are indices), so scattered
    // dead slots stay as holes — but the grind's garbage is allocation-
    // ordered, i.e. TAIL-heavy. Slots above the highest surviving object
    // are pure capacity; drop them and give the pages back (896MB of
    // slab + 126MB of seqs were being held by capacity alone at the
    // previous kill point). A stale Ref past the new length reads None —
    // the same graceful degradation as deferred slot reuse.
    {
        let slab = &mut vm.heap.slab;
        let mut new_len = slab.len();
        while new_len > 0
            && matches!(slab[new_len - 1].as_deref(), None | Some(Obj::Freed { .. }))
        {
            new_len -= 1;
        }
        // Keep a small pad so the very next allocations don't re-grow.
        let pad = (vm.heap.live / 64).max(4096) as usize;
        let target = (new_len + pad).min(slab.len());
        if target + 65536 < slab.len() {
            slab.truncate(target);
            slab.shrink_to_fit();
            vm.heap.marks.truncate(target);
            vm.heap.marks.shrink_to_fit();
            vm.heap.seqs.truncate(target);
            vm.heap.seqs.shrink_to_fit();
            vm.heap.free.retain(|&i| (i as usize) < target);
            vm.heap.free_pending.retain(|&i| (i as usize) < target);
            if std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1") {
                eprintln!("[gc-tail] truncated slab to {} slots", target);
            }
        }
    }
    if std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1") {
        eprintln!(
            "[gc] n={} total={} slab={} freed={} live={} took_ms={} pooled={} reused={}",
            vm.heap.gc_count,
            total,
            vm.heap.slab.len(),
            freed,
            vm.heap.live,
            t0.elapsed().as_millis(),
            vm.heap.pools.pooled_total,
            vm.heap.pools.reused_total
        );
    }
    // Memory breakdown (GGAVA_MEM_DBG=1): where the RSS actually goes.
    if std::env::var("GGAVA_MEM_DBG").ok().as_deref() == Some("1") {
        let slot_sz = std::mem::size_of::<Option<Obj>>();
        let seq_sz = std::mem::size_of::<u64>();
        let mut inner: usize = 0;
        let mut by_kind: [usize; 8] = [0; 8]; // 0=bool 1=byte 2=short 3=char 4=int 5=long 6=f/d 7=ref
        for s in vm.heap.slab.iter().flatten().map(|b| &**b) {
            inner += match s {
                Obj::BoolArray(v) => { by_kind[0] += v.capacity(); v.capacity() }
                Obj::ByteArray(v) => { by_kind[1] += v.capacity(); v.capacity() }
                Obj::ShortArray(v) => { by_kind[2] += v.capacity() * 2; v.capacity() * 2 }
                Obj::CharArray(v) => { by_kind[3] += v.capacity() * 2; v.capacity() * 2 }
                Obj::IntArray(v) => { by_kind[4] += v.capacity() * 4; v.capacity() * 4 }
                Obj::LongArray(v) => { by_kind[5] += v.capacity() * 8; v.capacity() * 8 }
                Obj::FloatArray(v) => { by_kind[6] += v.capacity() * 4; v.capacity() * 4 }
                Obj::DoubleArray(v) => { by_kind[6] += v.capacity() * 8; v.capacity() * 8 }
                Obj::RefArray { elems, .. } => { by_kind[7] += elems.capacity() * 4; elems.capacity() * 4 }
                Obj::Instance { fields, .. } => fields.capacity() * std::mem::size_of::<Value>(),
                _ => 0,
            };
        }
        let mut ir_b: usize = 0;
        let mut n_methods = 0usize;
        let mut body_b = 0usize;
        for c in vm.classes.list.iter() {
            for q in c.quick.iter().flatten() {
                n_methods += 1;
                ir_b += q.insns.capacity() * std::mem::size_of::<crate::quick::Insn>()
                    + q.consts.capacity() * std::mem::size_of::<Value>()
                    + q.caches.borrow().capacity() * 8;
            }
            if let crate::class::ClassBody::Java(cf) = &c.body {
                body_b += std::mem::size_of::<ggava_classfile::ClassFile>()
                    + cf.methods.len() * 64
                    + cf.fields.len() * 32;
                for m in &cf.methods {
                    body_b += 96 + m.name.capacity() + m.desc.capacity()
                        + m.code.as_ref().map(|c| 24 + c.bytecode.capacity() + c.exception_table.capacity() * 16).unwrap_or(0)
                        + m.throws.capacity() * 16;
                }
            }
        }
        // Per-class instance histogram (top 10) — what is the live set?
        {
            use std::collections::HashMap as IHM;
            let mut h: IHM<u32, usize> = IHM::new();
            for s in vm.heap.slab.iter().flatten().map(|b| &**b) {
                if let Obj::Instance { class, .. } = s {
                    *h.entry(*class).or_insert(0) += 1;
                }
            }
            let mut v: Vec<(usize, u32)> = h.into_iter().map(|(c, n)| (n, c)).collect();
            v.sort_unstable();
            let names: Vec<String> = v.iter().rev().take(10)
                .map(|&(n, c)| format!("{}x{}", vm.classes.get(c).name, n))
                .collect();
            eprintln!("[hist] {}", names.join(" | "));
        }
        let rss = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.split_whitespace().nth(1).unwrap_or("?").to_string()))
            .unwrap_or_default();
        eprintln!(
            "[mem] gc={} rss_kb={} slab_len={} live={} slot_sz={}B slab_b={} seqs_b={} inner_b={} ir_b={} body_b={} ncls={} nmeth={} kindMB=bool={} byt={} shrt={} chr={} int={} lng={} fd={} ref={}",
            vm.heap.gc_count, rss, vm.heap.slab.len(), vm.heap.live, slot_sz,
            vm.heap.slab.len() * slot_sz, vm.heap.slab.len() * seq_sz, inner, ir_b, body_b,
            vm.classes.list.len(), n_methods,
            by_kind[0] / (1024 * 1024), by_kind[1] / (1024 * 1024), by_kind[2] / (1024 * 1024),
            by_kind[3] / (1024 * 1024), by_kind[4] / (1024 * 1024), by_kind[5] / (1024 * 1024),
            by_kind[6] / (1024 * 1024), by_kind[7] / (1024 * 1024)
        );
    }
    freed
}

/// Panic with context when a poisoned (swept) slot is dereferenced. The
/// backtrace names the reading code; the tombstone names the dead object.
pub fn freed_read_panic(r: u32, was: u32) -> ! {
    let bt = std::backtrace::Backtrace::force_capture();
    panic!(
        "[gc-poison] deref of swept slot {} (was class {}); backtrace:\n{}",
        r, was, bt
    );
}

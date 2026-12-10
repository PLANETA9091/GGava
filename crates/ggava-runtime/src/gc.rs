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
    if matches!(vm.heap.slab.get(r as usize), None | Some(None)) {
        return;
    }
    vm.heap.marks[r as usize] = 1;
    wl.push(r);
}

/// Heap children of a marked object (heap refs only; entry indices into a
/// map's own entry vec are internal, not slab refs).
fn children(vm: &Vm, r: u32, out: &mut Vec<u32>) {
    let Some(Some(obj)) = vm.heap.slab.get(r as usize) else {
        return;
    };
    match obj {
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
            for e in entries {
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
            for v in captured {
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

    // Sweep: unreachable AND one full GC cycle old AND outside the pin
    // window. (First GC frees nothing — prev_gc_seq is 0.)
    let pin_floor = total.saturating_sub(PIN_CAP);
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
        vm.heap.free.push(i as u32);
        // Region-arena fast path: dead objects hand their inner buffers
        // back to the pools before the shell is dropped.
        if let Some(obj) = obj {
            vm.heap.pool_obj(obj);
        }
        vm.heap.live -= 1;
        freed += 1;
    }
    vm.heap.prev_gc_seq = total;
    vm.heap.last_gc_at = total;
    vm.heap.gc_count += 1;
    vm.heap.gc_freed_total += freed;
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
    freed
}

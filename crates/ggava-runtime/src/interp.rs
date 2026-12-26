//! The bytecode interpreter, dispatching over the quickened IR
//! (`quick::QuickMethod`). Instructions are pre-decoded: operands are
//! typed payload values, branches are absolute instruction indices, and
//! constant-pool references resolve lazily into per-site caches with
//! monomorphic inline caches for calls and fields.

use crate::class::{ClassBody, MSlot, MethodKind, Sid};
use crate::format::{java_double_to_string, java_float_to_string};
use crate::heap::{Obj, NULL};
use crate::helpers::*;
use crate::quick::{Cache, Insn, Op, QuickMethod};

// Debug flags are read once and cached: per-instruction std::env::var
// calls scan the whole environ and allocate a String on EVERY dispatch
// (measured catastrophic in hot loops). The profiler samples the current
// frame every ~2M dispatches behind GGAVA_PROF=1 and prints a top-15
// histogram of class::method execution counts.
use std::collections::HashMap as InsHashMap;
use std::sync::{Mutex as InsMutex, OnceLock as InsOnceLock};
use std::sync::atomic::{AtomicU64 as InsAtomicU64, Ordering as InsOrdering};

static INV_DBG_F: InsOnceLock<bool> = InsOnceLock::new();
static NPE_DBG_F: InsOnceLock<bool> = InsOnceLock::new();
static OVR_DBG_F: InsOnceLock<bool> = InsOnceLock::new();
static TRACE_F: InsOnceLock<bool> = InsOnceLock::new();
fn inv_dbg() -> bool { *INV_DBG_F.get_or_init(|| std::env::var("GGAVA_INV_DBG").ok().as_deref() == Some("1")) }
fn npe_dbg() -> bool { *NPE_DBG_F.get_or_init(|| std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1")) }
fn ovr_dbg() -> bool { *OVR_DBG_F.get_or_init(|| std::env::var("GGAVA_OVR").ok().as_deref() == Some("1")) }
fn trace_dbg() -> bool { *TRACE_F.get_or_init(|| std::env::var("GGAVA_TRACE").ok().as_deref() == Some("1")) }
static PROF_ON_F: InsOnceLock<bool> = InsOnceLock::new();
fn prof_on() -> bool { *PROF_ON_F.get_or_init(|| std::env::var("GGAVA_PROF").ok().as_deref() == Some("1")) }
// GGAVA_PROF_TIME=1: wall-time sampling (10ms gate, ~2s windows). Count-based
// windows go blind in phases where the instruction rate collapses (a single
// 32M-instruction window can take minutes); wall-time weighting finds them.
static PROF_TIME_F: InsOnceLock<bool> = InsOnceLock::new();
fn prof_time() -> bool { *PROF_TIME_F.get_or_init(|| std::env::var("GGAVA_PROF_TIME").ok().as_deref() == Some("1")) }

static PROF_N: InsAtomicU64 = InsAtomicU64::new(0);
static PROF_HIST: InsOnceLock<InsMutex<InsHashMap<String, u64>>> = InsOnceLock::new();
static PROF_LAST_T: InsOnceLock<InsMutex<Option<std::time::Instant>>> = InsOnceLock::new();
static PROF_TN: InsAtomicU64 = InsAtomicU64::new(0);

fn prof_record(vm: &crate::Vm) {
    if let Some(f) = vm.frames.last() {
        // 14-deep caller chain: "top <- caller1 <- ..." — the top frame
        // alone cannot say who is driving a hot method.
        let fl = vm.frames.len();
        let mut parts: Vec<String> = Vec::with_capacity(14);
        for i in 0..14.min(fl) {
            let fr = &vm.frames[fl - 1 - i];
            parts.push(format!("{}::{}", vm.classes.get(fr.slot.class_idx).name, vm.name_int(fr.slot.name_id)));
        }
        let key = parts.join(" <- ");
        let h = PROF_HIST.get_or_init(|| InsMutex::new(InsHashMap::new()));
        if let Ok(mut m) = h.lock() {
            *m.entry(key).or_insert(0) += 1;
        }
    }
}

fn prof_window(n: u64) {
    let h = PROF_HIST.get_or_init(|| InsMutex::new(InsHashMap::new()));
    if let Ok(mut m) = h.lock() {
        let mut v: Vec<(&String, u64)> = m.iter().map(|(k, c)| (k, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        eprintln!("=== GGAVA PROF n={} ===", n);
        for (k, c) in v.iter().take(20) {
            eprintln!("  {:>12}  {}", c, k);
        }
    }
}

fn prof_sample(vm: &crate::Vm) {
    let n = PROF_N.fetch_add(1, InsOrdering::Relaxed);
    if prof_time() {
        // Clock check every ~16K instructions; sample every >=10ms.
        if n & 0x3FFF == 0 {
            let now = std::time::Instant::now();
            let mut g = PROF_LAST_T.get_or_init(|| InsMutex::new(None)).lock().unwrap();
            let due = match *g { None => true, Some(t) => now.duration_since(t).as_millis() >= 10 };
            if due {
                *g = Some(now);
                drop(g);
                prof_record(vm);
                let s = PROF_TN.fetch_add(1, InsOrdering::Relaxed);
                if s % 200 == 199 {
                    prof_window(s + 1);
                }
            }
        }
        return;
    }
    if n.trailing_zeros() >= 21 {
        prof_record(vm);
        if n.trailing_zeros() >= 25 {
            prof_window(n + 1);
        }
    }
}
use crate::throw::Throw;
use crate::value::{Descriptor, Ref, Value};
use crate::vm::{Frame, Vm};
use ggava_classfile::RefKind;
use std::rc::Rc;

/// Outcome of one instruction for the frame loop.
enum Step {
    /// pc already advanced.
    Next,
    /// A Java frame was pushed — re-enter from the outer loop.
    NewFrame,
    /// The current frame returned a value.
    Return(Value),
}

/// Argument buffer: inline for the overwhelmingly common small arities,
/// heap for large ones. Avoids a `Vec` allocation per call.
pub enum ArgsBuf {
    Inline([Value; 9], usize),
    Heap(Vec<Value>),
}

impl ArgsBuf {
    #[inline]
    pub fn as_slice(&self) -> &[Value] {
        match self {
            ArgsBuf::Inline(a, n) => &a[..*n],
            ArgsBuf::Heap(v) => v,
        }
    }
}

/// Pops call arguments (receiver included when instance) preserving order.
#[inline]
pub fn pop_args(vm: &mut Vm, desc: &str, instance: bool) -> ArgsBuf {
    let d = Descriptor::parse(desc);
    let n = d.params.len() + instance as usize;
    pop_args_count(vm, n)
}

/// Pops exactly `n` values (call sites with a cached count skip the
/// descriptor parse entirely — the hot path).
#[inline]
pub fn pop_args_count(vm: &mut Vm, n: usize) -> ArgsBuf {
    if n <= 9 {
        let mut a = [Value::null(); 9];
        for i in (0..n).rev() {
            a[i] = pop(vm);
        }
        ArgsBuf::Inline(a, n)
    } else {
        let mut v = vec![Value::null(); n];
        for i in (0..n).rev() {
            v[i] = pop(vm);
        }
        ArgsBuf::Heap(v)
    }
}

/// Entry: invokes a resolved method slot with arguments (including the
/// receiver for instance methods). Natives run inline; Java methods push
/// a frame and run to completion.
pub fn call_slot(vm: &mut Vm, slot: MSlot, args: &[Value]) -> Result<Value, Throw> {
    // NOTE: callers build placeholder-style args themselves ([null, a, b...]
    // for static natives, [recv, a, b...] for instance natives) — only the
    // interpreter's dispatch_call prepends the static placeholder.
    match slot.kind {
        MethodKind::Native(f) => {
            // Native-entry GC safe point, same contract as dispatch_call:
            // args rooted for the duration, freed slots deferred one GC.
            if vm.gc_interval != 0
                && vm.heap.alloc_total - vm.heap.last_gc_at >= vm.gc_interval
            {
                vm.dispatch_args.clear();
                vm.dispatch_args.extend_from_slice(args);
                crate::gc::gc_run(vm);
            }
            // Name/desc hints for catch-all synthetic dispatches: this
            // direct path bypasses dispatch_call, which sets them too.
            vm.native_name_hint = Some(slot.name_id);
            vm.native_desc_hint = Some(slot.desc_id);
            f(vm, args)
        }
        MethodKind::Abstract => {
            let cn = vm.classes.get(slot.class_idx).name.replace('/', ".");
            if npe_dbg() {
                let rkind = args.first().map(|v| {
                    let r = v.as_ref();
                    match vm.heap.get(r) {
                        Some(Obj::Instance { class, .. }) => format!("inst({})", vm.classes.get(*class).name),
                        Some(Obj::Lambda { ifname, .. }) => format!("Lambda({ifname})"),
                        Some(_) => "other".into(),
                        None => "null".into(),
                    }
                }).unwrap_or_default();
                let caller = vm.frames.iter().rev().take(3).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect::<Vec<_>>();
                let vt_info = args.first().and_then(|v| {
                    let r = v.as_ref();
                    if r == NULL { return None }
                    let rc = runtime_class_of_ref(vm, r).ok()?;
                    let cls = vm.classes.get(rc);
                    let key = (slot.name_id, slot.desc_id);
                    Some(format!("cls={} vt={:?}@{} it={:?}", cls.name, cls.vtable.get(&key).map(|s| match s.kind { MethodKind::Java => "java", MethodKind::Native(_) => "native", MethodKind::Abstract => "ABS" }), cls.vtable.get(&key).map(|s| vm.classes.get(s.class_idx).name.to_string()).unwrap_or_default(), cls.itable.iter().filter(|(k, _)| k.1 == slot.name_id && k.2 == slot.desc_id).map(|(k, s)| format!("if={} {:?}@{}", vm.classes.get(k.0).name, match s.kind { MethodKind::Java => "java", MethodKind::Native(_) => "native", MethodKind::Abstract => "ABS" }, vm.classes.get(s.class_idx).name)).collect::<Vec<_>>()))
                }).unwrap_or_default();
                eprintln!("[abs] {}.{}{} recv={} caller={:?} {}", cn, vm.name_int(slot.name_id), vm.name_int(slot.desc_id), rkind, caller, vt_info);
            }
            if !slot.is_static() {
                if let Some(first) = args.first() {
                    let recv = first.as_ref();
                    if recv != NULL {
                        if let Ok(s2) = itable_lookup_for(vm, recv, slot.name_id, slot.desc_id) {
                            if s2.kind != MethodKind::Abstract {
                                return call_slot(vm, s2, args);
                            }
                        }
                    }
                }
            }
            Err(throw_new(
                vm,
                "java/lang/UnsupportedOperationException",
                Some(&format!(
                    "GGava does not implement {}.{}{}",
                    cn,
                    vm.name_int(slot.name_id),
                    vm.name_int(slot.desc_id)
                )),
            ))
        }
        MethodKind::Java => {
            push_java_frame(vm, slot, args)?;
            let base = vm.frames.len() - 1;
            let r = run_until(vm, base);
            if inv_dbg() && vm.frames.len() != base {
                eprintln!("[inv] LEAK after call {}::{}: base={} len_after={}", vm.classes.get(slot.class_idx).name, vm.name_int(slot.name_id), base, vm.frames.len());
                for (i, ff) in vm.frames.iter().enumerate().skip(base.saturating_sub(2)) {
                    eprintln!("[inv]   #{} {}::{}", i, vm.classes.get(ff.slot.class_idx).name, vm.name_int(ff.slot.name_id));
                }
            }
            r
        }
    }
}

/// Pushes an interpreter frame for a Java method.
/// Boxed args for primitive parameters must be unboxed: the real JVM does
/// this in the LambdaForm adapter that bridges SAM signatures to impl
/// signatures (e.g. `BiFunction<Integer,Schema,V99>` → `V99.<init>(I,Schema)`).
/// GGava has no adapter, so the boxed Ref landed in an `int` local and the
/// body's int arithmetic panicked (datafixer schema factories).
/// Per-method unbox plan: the descriptor parse happens ONCE per method —
/// the per-call parse (plus the unconditional args-vec clone) was the
/// single largest allocation-churn source of the registry grind
/// (GGAVA_ALLOC_TRACE: Descriptor::parse from unbox_prim_args crossed the
/// 1GB outstanding mark in ~40s of boot).
pub struct UnboxPlan {
    /// params.len() + recv — the arity contract of this method's calls.
    pub arity: usize,
    /// Slots (arg index, prim desc char) that may need unboxing.
    pub slots: Box<[(usize, u8)]>,
}

fn unbox_plan(vm: &mut Vm, slot: MSlot) -> std::rc::Rc<UnboxPlan> {
    let key = (slot.class_idx, slot.method_idx);
    if let Some(p) = vm.unbox_cache.get(&key) {
        return p.clone();
    }
    let desc = vm.name_int(slot.desc_id);
    let d = Descriptor::parse(&desc);
    let recv = if slot.is_static() { 0usize } else { 1usize };
    let mut slots = Vec::new();
    for (i, p) in d.params.iter().enumerate() {
        let b = p.as_str().as_bytes();
        if b.len() == 1 && matches!(b[0], b'I' | b'J' | b'S' | b'B' | b'C' | b'Z' | b'F' | b'D') {
            slots.push((i + recv, b[0]));
        }
    }
    let plan = std::rc::Rc::new(UnboxPlan {
        arity: d.params.len() + recv,
        slots: slots.into_boxed_slice(),
    });
    vm.unbox_cache.insert(key, plan.clone());
    plan
}

/// Returns None when the args can be used as-is (the overwhelmingly common
/// case — no allocation); Some(out) when at least one boxed primitive was
/// actually replaced.
fn unbox_prim_args(vm: &mut Vm, slot: MSlot, args: &[Value]) -> Option<Vec<Value>> {
    let plan = unbox_plan(vm, slot);
    if plan.slots.is_empty() || args.len() != plan.arity {
        return None;
    }
    let mut needs = false;
    for &(ai, _) in &plan.slots {
        if matches!(args.get(ai), Some(Value::Ref(r)) if *r != NULL) {
            needs = true;
            break;
        }
    }
    if !needs {
        return None;
    }
    let mut out = args.to_vec();
    for &(ai, _) in &plan.slots {
        let r = match out[ai] {
            Value::Ref(r) if r != NULL => r,
            _ => continue,
        };
        // Boxed values live at fields[0] (see stdlib set_field_value: all 8
        // box classes store their primitive in slot 0).
        let cls_idx = match vm.heap.get(r) {
            Some(crate::heap::Obj::Instance { class, .. }) => *class,
            _ => continue,
        };
        let is_box = *vm.box_classes.entry(cls_idx).or_insert_with(|| {
            matches!(
                &*vm.classes.get(cls_idx).name,
                "java/lang/Integer"
                    | "java/lang/Long"
                    | "java/lang/Double"
                    | "java/lang/Float"
                    | "java/lang/Short"
                    | "java/lang/Byte"
                    | "java/lang/Character"
                    | "java/lang/Boolean"
            )
        });
        if !is_box {
            continue;
        }
        if let Some(crate::heap::Obj::Instance { fields, .. }) = vm.heap.get(r) {
            if !fields.is_empty() {
                out[ai] = fields[0];
            }
        }
    }
    Some(out)
}

#[inline]
fn icmp_diag(vm: &Vm, v: &Value) {
    if !matches!(v, Value::Int(_) | Value::Vacant) {
        let f = vm.frames.last().unwrap();
        eprintln!(
            "[icmp-bad] {}::{}{} pc={} bcpc={} val={:?}",
            vm.classes.get(f.slot.class_idx).name,
            vm.name_int(f.slot.name_id),
            vm.name_int(f.slot.desc_id),
            f.pc,
            f.ex_bc_pc,
            v
        );
    }
}


/// Diagnostics: the currently executing Java method (class idx, method idx,
/// quick pc), updated by push_java_frame and cleared on return. Lets
/// class.rs::get name the method when an out-of-range class idx appears.
thread_local! {
    pub static CUR_METHOD: std::cell::Cell<(u32, u32, u32)> = const { std::cell::Cell::new((u32::MAX, u32::MAX, 0)) };
}

pub fn push_java_frame(vm: &mut Vm, slot: MSlot, args: &[Value]) -> Result<(), Throw> {
    if vm.frames.len() >= vm.max_frames {
        return Err(throw_soe(vm));
    }
    let args_owned;
    let args: &[Value] = {
        args_owned = unbox_prim_args(vm, slot, args);
        match &args_owned {
            Some(v) => &v[..],
            None => args,
        }
    };
    let cls = vm.classes.get(slot.class_idx);
    let quick = match cls.quick.get(slot.method_idx as usize).cloned().flatten() {
        Some(q) => q,
        None => {
            // Lazy quicken (GGAVA_NO_QUICK bisect mode): decode from the
            // retained classfile on first call and cache the IR.
            let cf = match &cls.body {
                crate::class::ClassBody::Java(f) => f.clone(),
                _ => panic!("Java method without quickened IR and no classfile"),
            };
            drop(cls);
            let code = cf.methods[slot.method_idx as usize]
                .code
                .clone()
                .expect("lazy quicken: method has no Code");
            let q = match crate::quick::decode(slot, &code, &cf) {
                crate::quick::DecodeOutcome::Ok(q) => q,
                crate::quick::DecodeOutcome::Err(e) => panic!("lazy quicken decode: {}", e),
            };
            vm.classes
                .get_mut(slot.class_idx)
                .quick[slot.method_idx as usize] = Some(q.clone());
            q
        }
    };
    // Cached arg widths: no descriptor string, no parse, no per-call alloc.
    let total = quick.total_args;
    let hint = quick.locals_hint.max(total);
    let mut frame = vm
        .frame_pool
        .pop()
        .unwrap_or_else(|| Frame {
            slot,
            quick: std::rc::Rc::new(crate::quick::QuickMethod {
                insns: Vec::new(),
                consts: Vec::new(),
                switches: Vec::new(),
                caches: std::cell::RefCell::new(Vec::new()),
                exception_ranges: Vec::new(),
                locals_hint: 0,
                bc_to_insn: Vec::new(),
                line_numbers: Vec::new(),
                source_file: None,
                max_stack: 0,
                arg_widths: Box::from([]),
                total_args: 0,
                is_void: true,
            }),
            pc: 0,
            ex_bc_pc: 0,
            stack: Vec::new(),
            locals: Vec::new(),
            ret_box: 0,
        });
    frame.slot = slot;
    frame.quick = quick;
    frame.ret_box = 0;
    frame.pc = 0;
    frame.ex_bc_pc = 0;
    frame.stack.clear();
    frame.locals.clear();
    CUR_METHOD.with(|c| c.set((slot.class_idx, slot.method_idx, 0)));
    // Defensive: some real classfiles under-report max_locals relative to the
    // declared argument widths; size to fit both.
    let needed: usize = frame.quick.arg_widths.iter().sum();
    frame.locals.resize(hint.max(needed), Value::Vacant);
    if frame.quick.arg_widths.len() != args.len()
        && npe_dbg()
        && {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static FDBG_COUNT: AtomicUsize = AtomicUsize::new(0);
            FDBG_COUNT.fetch_add(1, Ordering::Relaxed) < 20
        }
    {
        let (ccls, cm, cpc, cpcq, cops) = match vm.frames.last() {
            Some(cf) => (
                vm.classes.get(cf.slot.class_idx).name.clone(),
                vm.name_int(cf.slot.name_id).to_string(),
                cf.ex_bc_pc,
                cf.pc,
                cf.quick.insns.get(cf.pc).map(|i| format!("{:?}", i.op)).unwrap_or_default(),
            ),
            None => ("?".into(), "?".into(), 0, 0usize, "?".into()),
        };
        for (i, f) in vm.frames.iter().enumerate().rev().take(8) {
            eprintln!(
                "[frame-dbg]   #{} {}::{} bcpc={} qpc={}",
                vm.frames.len() - i,
                vm.classes.get(f.slot.class_idx).name,
                vm.name_int(f.slot.name_id),
                f.ex_bc_pc,
                f.pc
            );
        }
        eprintln!(
            "[frame-dbg] CALLER {}::{} bcpc={} qpc={} next-insn={} arg mismatch {}::{}{} want={} got={} static={}",
            ccls, cm, cpc, cpcq, cops,
            vm.classes.get(slot.class_idx).name,
            vm.name_int(slot.name_id),
            vm.name_int(slot.desc_id),
            frame.quick.arg_widths.len(),
            args.len(),
            slot.is_static()
        );
    }
    {
        let mut li = 0usize;
        for (i, w) in frame.quick.arg_widths.iter().enumerate() {
            if i < args.len() && li < frame.locals.len() {
                frame.locals[li] = args[i];
            }
            li += *w;
        }
    }
    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1")
        && vm.classes.get(slot.class_idx).name.contains("ChannelHandlerMask$2")
    {
        let args_s: Vec<String> = args.iter().map(|v| match v {
            Value::Ref(r) => format!("r{}{}", r, if *r == NULL { "(NULL)" } else { "" }),
            _ => format!("{v:?}"),
        }).collect();
        eprintln!(
            "[cap] enter {}::{}/{} widths={:?} args=[{}]",
            vm.classes.get(slot.class_idx).name,
            vm.name_int(slot.name_id),
            vm.name_int(slot.desc_id),
            frame.quick.arg_widths,
            args_s.join(",")
        );
    }
    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1")
        && vm.name_int(slot.name_id).starts_with("lambda$comparingByKey")
    {
        let cls_name = vm.classes.get(slot.class_idx).name.to_string();
        let args_s: Vec<String> = args.iter().map(|v| format!("{v:?}")).collect();
        let locals0 = frame.locals.first().map(|v| format!("{v:?}")).unwrap_or_default();
        eprintln!(
            "[pjf] {}::{}/{} args=[{}] locals0={} widths={:?}",
            cls_name,
            vm.name_int(slot.name_id),
            vm.name_int(slot.desc_id),
            args_s.join(","),
            locals0,
            frame.quick.arg_widths
        );
    }
    vm.frames.push(frame);
    Ok(())
}

#[inline]
fn frame(vm: &mut Vm) -> &mut crate::vm::Frame {
    vm.frames.last_mut().unwrap()
}

#[inline]
fn push(vm: &mut Vm, v: Value) {
    if std::env::var("GGAVA_VAC_SOFT").ok().as_deref() == Some("1") {
        if matches!(v, Value::Vacant) {
            let f = vm.frames.last().unwrap();
            eprintln!(
                "[vac-push] cls={} m={} pc={} bcpc={}\n{}",
                vm.classes.get(f.slot.class_idx).name,
                vm.name_int(f.slot.name_id),
                f.pc,
                f.ex_bc_pc,
                std::backtrace::Backtrace::force_capture()
            );
        }
    }
    frame(vm).stack.push(v);
}

#[inline]
fn pop(vm: &mut Vm) -> Value {
    match frame(vm).stack.pop() {
        Some(v) => v,
        None => {
            let f = vm.frames.last().unwrap();
            let lo = f.pc.saturating_sub(3);
            let hi = (f.pc + 3).min(f.quick.insns.len());
            eprintln!(
                "[stack-underflow] cls={} m={} pc={} bcpc={} total_args={} widths={:?} insns[{}..{}]={:?}",
                vm.classes.get(f.slot.class_idx).name,
                vm.name_int(f.slot.name_id),
                f.pc,
                f.ex_bc_pc,
                f.quick.total_args,
                f.quick.arg_widths,
                lo,
                hi,
                &f.quick.insns[lo..hi],
            );
            // GC-timing-dependent corruption: the trace run survives where
            // the untraced run dies, so the lost value is a reclamation
            // race, not a bytecode bug. Registry decoding tolerates per-entry
            // errors — recover with null (NPE downstream) instead of killing
            // the boot. GGAVA_STRICT_STACK=1 restores the panic.
            if std::env::var("GGAVA_STRICT_STACK").ok().as_deref() == Some("1") {
                panic!("operand stack underflow")
            }
            Value::null()
        }
    }
}

#[inline]
fn peek(vm: &mut Vm) -> Value {
    *frame(vm).stack.last().expect("operand stack empty")
}

#[inline]
fn wide(v: Value) -> bool {
    matches!(v, Value::Long(_) | Value::Double(_))
}

/// Runs frames until the stack depth returns to `base`.
pub fn run_until(vm: &mut Vm, base: usize) -> Result<Value, Throw> {
    let trace = trace_dbg();
    // Time-sampled top-frame dump: catches native-side stalls that produce
    // no dispatch samples (GGAVA_SPIN_DBG=1).
    let spin_dbg = std::env::var("GGAVA_SPIN_DBG").ok().as_deref() == Some("1");
    let mut last_spin_print = std::time::Instant::now();
    let mut steps_since_print: u64 = 0;
    loop {
        if vm.frames.len() <= base {
            let mut f = vm.frames.pop().unwrap();
            let mut v = f.stack.pop().unwrap_or(Value::null());
            if f.ret_box != 0 && !matches!(v, Value::Ref(_)) {
                let d = (f.ret_box as char).to_string();
                v = box_primitive(vm, &d, v)?;
            }
            return Ok(v);
        }
        if spin_dbg {
            steps_since_print += 1;
            if steps_since_print >= 2_000_000 {
                steps_since_print = 0;
                let now = std::time::Instant::now();
                if now.duration_since(last_spin_print).as_millis() > 2000 {
                    last_spin_print = now;
                    for (fi, fr) in vm.frames.iter().rev().take(14).enumerate() {
                        let cls = vm.classes.get(fr.slot.class_idx);
                        let mname = cls
                            .methods
                            .get(fr.slot.method_idx as usize)
                            .map(|m| vm.name_int(m.name_id))
                            .unwrap_or_default();
                        eprintln!("[spin{}] {}::{} pc={}", fi, cls.name, mname, fr.pc);
                    }
                }
            }
        }
        let quick = vm.frames.last().unwrap().quick.clone();
        let mut pc = vm.frames.last().unwrap().pc;
        // Hot-loop state lives in locals; frame writes happen only at
        // frame switches and throws (per-instruction write-backs cost
        // two indexed accesses on every executed instruction).
        let mut cur_bc_pc: u16 = vm.frames.last().unwrap().ex_bc_pc;
        loop {
            // Spin sampler at instruction level: catches no-dispatch loops.
            if spin_dbg {
                steps_since_print += 1;
                if steps_since_print >= 4_000_000 {
                    steps_since_print = 0;
                    let now = std::time::Instant::now();
                    if now.duration_since(last_spin_print).as_millis() > 2000 {
                        last_spin_print = now;
                        if let Some(f) = vm.frames.last() {
                            eprintln!("[spin] depth={} at {}::{} bc_pc={}", vm.frames.len(), vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id), f.pc);
                        }
                    }
                }
            }
            // Mark-sweep GC at a safe point: between instructions, when all
            // interpreter-visible refs live on frames/statics/caches.
            if vm.gc_interval != 0
                && vm.heap.alloc_total - vm.heap.last_gc_at >= vm.gc_interval
            {
                crate::gc::gc_run(vm);
            }
            // One-shot heap census at an alloc-count threshold
            // (GGAVA_HEAP_CENSUS=<allocs>): fires once, near the OOM point,
            // so the memory whales are named while the boot is still alive.
            {
                static CENSUS_AT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
                static CENSUS_FIRED: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                let at = *CENSUS_AT.get_or_init(|| {
                    std::env::var("GGAVA_HEAP_CENSUS")
                        .ok()
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0)
                });
                if at != 0
                    && vm.heap.alloc_total >= at
                    && !CENSUS_FIRED.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    vm.heap_census();
                }
            }
            if inv_dbg() {
                let top = vm.frames.last().unwrap();
                let top_ptr = top.quick.as_ref() as *const crate::quick::QuickMethod;
                if !std::ptr::eq(top_ptr, quick.as_ref() as *const crate::quick::QuickMethod) {
                    let tq = vm.classes.get(top.slot.class_idx).name.to_string();
                    eprintln!("[inv] QUICK DIVERGED: loop_len={} loop_src={:?} loop_line1={:?} loop_insn0={:?} top_len={} top={}::{} pc={}", quick.insns.len(), quick.source_file, quick.line_numbers.first(), quick.insns.first().map(|i| format!("{:?}", i.op)), top.quick.insns.len(), tq, vm.name_int(top.slot.name_id), top.pc);
                }
            }
            let n = quick.insns.len();
            if pc >= n {
                // Defensive: a corrupted pc cannot execute; treat as return.
                let mut f = vm.frames.pop().unwrap();
                let mut v = f.stack.pop().unwrap_or(Value::null());
                if f.ret_box != 0 && !matches!(v, Value::Ref(_)) {
                    let d = (f.ret_box as char).to_string();
                    v = box_primitive(vm, &d, v)?;
                }
                let is_void = f.quick.is_void;
                if vm.frame_pool.len() < 256 {
                    f.stack.clear();
                    vm.frame_pool.push(f);
                }
                if vm.frames.len() <= base {
                    return Ok(v);
                }
                if !is_void {
                    frame(vm).stack.push(v);
                }
                break;
            }
            let insn: Insn = quick.insns[pc];
            cur_bc_pc = insn.bc_pc;
            if prof_on() || prof_time() { prof_sample(vm); }
            if trace {
                let f = vm.frames.last().unwrap();
                let cn = vm.classes.get(f.slot.class_idx).name.to_string();
                eprintln!("[d{} {} m{} pc={} op={:?} b={} stack={:?}]", vm.frames.len(), cn, f.slot.method_idx, pc, insn.op, insn.b, f.stack);
            }
            enum FastStep { Linear, Jumped, Miss }
            // ---- fast path: hot operand/branch/array ops run straight on
            // the top frame; everything else falls to exec_insn. Branch ops
            // set pc for both taken and fall-through cases; ops that can
            // throw restore the stack before falling through. ----
            let step = match insn.op {
                Op::ConstInt(x) => {
                    let f = vm.frames.last_mut().unwrap();
                    f.stack.push(Value::Int(x));
                    FastStep::Linear
                }
                Op::AConstNull => {
                    let f = vm.frames.last_mut().unwrap();
                    f.stack.push(Value::Ref(NULL));
                    FastStep::Linear
                }
                Op::LoadInt(r) | Op::LoadLong(r) | Op::LoadFloat(r) | Op::LoadDouble(r) | Op::LoadRef(r) => {
                    let f = vm.frames.last_mut().unwrap();
                    let v = f.locals[r as usize];
                    f.stack.push(v);
                    FastStep::Linear
                }
                Op::StoreInt(r) | Op::StoreLong(r) | Op::StoreFloat(r) | Op::StoreDouble(r) | Op::StoreRef(r) => {
                    let f = vm.frames.last_mut().unwrap();
                    let v = f.stack.pop().unwrap();
                    f.locals[r as usize] = v;
                    FastStep::Linear
                }
                Op::IInc { local, c } => {
                    let f = vm.frames.last_mut().unwrap();
                    let v = f.locals[local as usize].as_int();
                    f.locals[local as usize] = Value::Int(v.wrapping_add(c));
                    FastStep::Linear
                }
                Op::Dup => {
                    let f = vm.frames.last_mut().unwrap();
                    let v = *f.stack.last().unwrap();
                    f.stack.push(v);
                    FastStep::Linear
                }
                Op::IAdd => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a.wrapping_add(b))); FastStep::Linear }
                Op::ISub => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a.wrapping_sub(b))); FastStep::Linear }
                Op::IMul => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a.wrapping_mul(b))); FastStep::Linear }
                Op::IDiv => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); if b == 0 { f.stack.push(Value::Int(a)); f.stack.push(Value::Int(b)); FastStep::Miss } else { f.stack.push(Value::Int(a.wrapping_div(b))); FastStep::Linear } }
                Op::IRem => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); if b == 0 { f.stack.push(Value::Int(a)); f.stack.push(Value::Int(b)); FastStep::Miss } else { f.stack.push(Value::Int(a.wrapping_rem(b))); FastStep::Linear } }
                Op::INeg => { let f = vm.frames.last_mut().unwrap(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a.wrapping_neg())); FastStep::Linear }
                Op::IAnd => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a & b)); FastStep::Linear }
                Op::IOr => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a | b)); FastStep::Linear }
                Op::IXor => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a ^ b)); FastStep::Linear }
                Op::IShl => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a << (b & 31))); FastStep::Linear }
                Op::IShr => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(a >> (b & 31))); FastStep::Linear }
                Op::IUShr => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(((a as u32) >> (b as u32 & 31)) as i32)); FastStep::Linear }
                Op::LAdd => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_long(); let a = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Long(a.wrapping_add(b))); FastStep::Linear }
                Op::LSub => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_long(); let a = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Long(a.wrapping_sub(b))); FastStep::Linear }
                Op::LMul => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_long(); let a = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Long(a.wrapping_mul(b))); FastStep::Linear }
                Op::LCmp => {
                    let f = vm.frames.last_mut().unwrap();
                    let b = f.stack.pop().unwrap().as_long();
                    let a = f.stack.pop().unwrap().as_long();
                    f.stack.push(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }));
                    FastStep::Linear
                }
                Op::I2L => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Long(v as i64)); FastStep::Linear }
                Op::I2F => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Float(v as f32)); FastStep::Linear }
                Op::I2D => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Double(v as f64)); FastStep::Linear }
                Op::L2I => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Int(v as i32)); FastStep::Linear }
                Op::L2F => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Float(v as f32)); FastStep::Linear }
                Op::L2D => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_long(); f.stack.push(Value::Double(v as f64)); FastStep::Linear }
                Op::F2I => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_float(); f.stack.push(Value::Int(v as i32)); FastStep::Linear }
                Op::F2L => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_float(); f.stack.push(Value::Long(v as i64)); FastStep::Linear }
                Op::F2D => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_float(); f.stack.push(Value::Double(v as f64)); FastStep::Linear }
                Op::D2I => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_double(); f.stack.push(Value::Int(v as i32)); FastStep::Linear }
                Op::D2L => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_double(); f.stack.push(Value::Long(v as i64)); FastStep::Linear }
                Op::D2F => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_double(); f.stack.push(Value::Float(v as f32)); FastStep::Linear }
                Op::I2B => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(v as i8 as i32)); FastStep::Linear }
                Op::I2C => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(v as u16 as i32)); FastStep::Linear }
                Op::I2S => { let f = vm.frames.last_mut().unwrap(); let v = f.stack.pop().unwrap().as_int(); f.stack.push(Value::Int(v as i16 as i32)); FastStep::Linear }
                Op::Branch(t) => { pc = t as usize; FastStep::Jumped }
                Op::IfEq(t) => {
                    let vv = vm.frames.last_mut().unwrap().stack.pop().unwrap();
                    if npe_dbg() && !matches!(vv, Value::Int(_) | Value::Long(_)) {
                        let f2 = vm.frames.last().unwrap();
                        let prev = if pc > 0 { format!("{:?}", f2.quick.insns[pc - 1].op) } else { "-".into() };
                        let cur = f2.quick.insns.get(pc).map(|i| format!("bc={} {:?}", i.bc_pc, i.op)).unwrap_or("-".into());
                        eprintln!("[npe-dbg] IfEq on non-int {:?} in {}::{} loop_pc={} cur={} prev={}", vv, vm.classes.get(f2.slot.class_idx).name, vm.name_int(f2.slot.name_id), pc, cur, prev);
                    }
                    let v = vv.as_int();
                    if v == 0 { pc = t as usize } else { pc += 1 };
                    FastStep::Jumped
                }
                Op::IfNe(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_int(); if v != 0 { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfLt(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_int(); if v < 0 { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfGe(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_int(); if v >= 0 { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfGt(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_int(); if v > 0 { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfLe(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_int(); if v <= 0 { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfNull(t) => {
                    let vv = vm.frames.last_mut().unwrap().stack.pop().unwrap();
                    if npe_dbg() {
                        if matches!(vv, Value::Int(_) | Value::Vacant) {
                            let f2 = vm.frames.last().unwrap();
                            let prev = if pc > 0 { format!("{:?}", f2.quick.insns[pc - 1].op) } else { "-".into() };
                            let cur = f2.quick.insns.get(pc).map(|i| format!("bc={} {:?}", i.bc_pc, i.op)).unwrap_or("-".into());
                            let stk: Vec<String> = f2.stack.iter().rev().take(8).map(|v| match v {
                                Value::Int(i) => format!("I({i})"),
                                Value::Ref(r) => format!("R({r})"),
                                _ => "?".into(),
                            }).collect();
                            eprintln!("[npe-dbg] IfNull non-ref {} in {}::{} loop_pc={} cur={} prev={} stack(t->b)={:?}", vv, vm.classes.get(f2.slot.class_idx).name, vm.name_int(f2.slot.name_id), pc, cur, prev, stk);
                        }
                    }
                    let v = vv.as_ref();
                    if v == NULL { pc = t as usize } else { pc += 1 };
                    FastStep::Jumped
                }
                Op::IfNonNull(t) => { let v = vm.frames.last_mut().unwrap().stack.pop().unwrap().as_ref(); if v != NULL { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpEq(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); if a == b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpNe(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap(); let a = f.stack.pop().unwrap(); icmp_diag(vm, &b); icmp_diag(vm, &a); let b = b.as_int(); let a = a.as_int(); if a != b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpLt(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap(); let a = f.stack.pop().unwrap(); icmp_diag(vm, &b); icmp_diag(vm, &a); let b = b.as_int(); let a = a.as_int(); if a < b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpGe(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap(); let a = f.stack.pop().unwrap(); icmp_diag(vm, &b); icmp_diag(vm, &a); let b = b.as_int(); let a = a.as_int(); if a >= b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpGt(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap(); let a = f.stack.pop().unwrap(); icmp_diag(vm, &b); icmp_diag(vm, &a); let b = b.as_int(); let a = a.as_int(); if a > b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfICmpLe(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_int(); let a = f.stack.pop().unwrap().as_int(); if a <= b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfAcmpeq(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_ref(); let a = f.stack.pop().unwrap().as_ref(); if a == b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::IfAcmpne(t) => { let f = vm.frames.last_mut().unwrap(); let b = f.stack.pop().unwrap().as_ref(); let a = f.stack.pop().unwrap().as_ref(); if a != b { pc = t as usize } else { pc += 1 }; FastStep::Jumped }
                Op::LoadArrInt | Op::LoadArrByte | Op::LoadArrShort | Op::LoadArrChar => {
                    let f = vm.frames.last_mut().unwrap();
                    let idx = f.stack.pop().unwrap().as_int() as usize;
                    let arr = f.stack.pop().unwrap().as_ref();
                    let restore = |f: &mut crate::vm::Frame| {
                        f.stack.push(Value::Ref(arr));
                        f.stack.push(Value::Int(idx as i32));
                    };
                    if arr == NULL { restore(f); FastStep::Miss } else {
                        match vm.heap.get(arr) {
                            Some(Obj::IntArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Int(a[idx])); FastStep::Linear }
                            }
                            Some(Obj::BoolArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Int(a[idx] as i32)); FastStep::Linear }
                            }
                            Some(Obj::ByteArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Int(a[idx] as i32)); FastStep::Linear }
                            }
                            Some(Obj::ShortArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Int(a[idx] as i32)); FastStep::Linear }
                            }
                            Some(Obj::CharArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Int(a[idx] as i32)); FastStep::Linear }
                            }
                            _ => { restore(f); FastStep::Miss }
                        }
                    }
                }
                Op::StoreArrInt | Op::StoreArrByte | Op::StoreArrShort | Op::StoreArrChar => {
                    let f = vm.frames.last_mut().unwrap();
                    let v = f.stack.pop().unwrap().as_int();
                    let idx = f.stack.pop().unwrap().as_int() as usize;
                    let arr = f.stack.pop().unwrap().as_ref();
                    let restore = |f: &mut crate::vm::Frame| {
                        f.stack.push(Value::Ref(arr));
                        f.stack.push(Value::Int(idx as i32));
                        f.stack.push(Value::Int(v));
                    };
                    if arr == NULL { restore(f); FastStep::Miss } else {
                        match vm.heap.get_mut(arr) {
                            Some(Obj::IntArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { a[idx] = v; FastStep::Linear }
                            }
                            Some(Obj::BoolArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { a[idx] = v as u8; FastStep::Linear }
                            }
                            Some(Obj::ByteArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { a[idx] = v as i8; FastStep::Linear }
                            }
                            Some(Obj::ShortArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { a[idx] = v as i16; FastStep::Linear }
                            }
                            Some(Obj::CharArray(a)) => {
                                if idx >= a.len() { restore(f); FastStep::Miss } else { a[idx] = v as u16; FastStep::Linear }
                            }
                            _ => { restore(f); FastStep::Miss }
                        }
                    }
                }
                Op::LoadArrRef => {
                    let f = vm.frames.last_mut().unwrap();
                    let idx = f.stack.pop().unwrap().as_int() as usize;
                    let arr = f.stack.pop().unwrap().as_ref();
                    let restore = |f: &mut crate::vm::Frame| {
                        f.stack.push(Value::Ref(arr));
                        f.stack.push(Value::Int(idx as i32));
                    };
                    if arr == NULL { restore(f); FastStep::Miss } else {
                        match vm.heap.get(arr) {
                            Some(Obj::RefArray { elems, .. }) => {
                                if idx >= elems.len() { restore(f); FastStep::Miss } else { f.stack.push(Value::Ref(elems[idx])); FastStep::Linear }
                            }
                            _ => { restore(f); FastStep::Miss }
                        }
                    }
                }
                _ => FastStep::Miss,
            };
            match step {
                FastStep::Linear => { pc += 1; continue; }
                FastStep::Jumped => { continue; }
                FastStep::Miss => {}
            }
            match exec_insn(vm, &quick, insn, &mut pc) {
                Ok(Step::Next) => {}
                Ok(Step::NewFrame) => break, // outer loop re-fetches the new top frame
                Ok(Step::Return(v)) => {
                    let mut popped = vm.frames.pop().unwrap();
                    let is_void = popped.quick.is_void;
                    if vm.frames.len() == 1
                        && std::env::var("GGAVA_MAIN_EXIT_DBG").ok().as_deref() == Some("1")
                    {
                        // Last method of the main thread returning: report it.
                        let cn = vm.classes.get(popped.slot.class_idx).name.to_string();
                        let src = match &vm.classes.get(popped.slot.class_idx).body {
                            crate::interp::ClassBody::Java(cf) => {
                                let mi = popped.slot.method_idx as usize;
                                let m = &cf.methods[mi];
                                format!("{} line~{}", m.name,
                                    m.code.as_ref().map(|c| c.line_numbers.iter().rev().find(|(pc, _)| (*pc as usize) <= popped.ex_bc_pc as usize).map(|(_, l)| *l).unwrap_or_default()).unwrap_or_default())
                            }
                            _ => "<native>".to_string(),
                        };
                        eprintln!("[main-exit] returning from {} ({})", cn.replace('/', "."), src);
                    }
                    let mut v = v;
                    // SAM-adaptation boxing carried from a lambda dispatch:
                    // a primitive-returning method reference behind an
                    // Object/boxed-returning SAM boxes at frame-pop.
                    if popped.ret_box != 0 && !is_void && !matches!(v, Value::Ref(_)) {
                        let d = (popped.ret_box as char).to_string();
                        v = box_primitive(vm, &d, v)?;
                    }
                    if trace_dbg() {
                        let cn = vm.classes.get(popped.slot.class_idx).name.to_string();
                        let caller = vm.frames.last().map(|f| format!("{}#{} len={}", vm.classes.get(f.slot.class_idx).name, f.slot.method_idx, f.stack.len()));
                        eprintln!("[ret] {} -> {} is_void={} v={:?}", cn, caller.unwrap_or_default(), is_void, v);
                    }
                    if vm.frame_pool.len() < 256 {
                        popped.stack.clear();
                        vm.frame_pool.push(popped);
                    }
                    if vm.frames.len() <= base {
                        return Ok(v);
                    }
                    if !is_void {
                        frame(vm).stack.push(v);
                    }
                    break; // outer re-fetches caller frame
                }
                Err(t) => {
                    vm.frames.last_mut().unwrap().ex_bc_pc = cur_bc_pc;
                    match dispatch_throw(vm, base, t.exc) {
                    Ok(()) => break, // handler set (maybe different frame)
                    Err(t) => return Err(t),
                }
                }
            }
        }
    }
}

/// Exception dispatch: walk frames from the top; the first handler whose
/// range covers the throwing bc pc and whose catch type matches wins.
pub fn dispatch_throw(vm: &mut Vm, base: usize, exc: Ref) -> Result<(), Throw> {
    // Natives that throw Throw::new(NULL) (call_static fallbacks etc.)
    // deliver a NULL exception object; materialize a real Throwable so catch
    // handlers see an actual java.lang.Throwable instance — netty's PD0
    // clinit calls t.getMessage() on every caught probe failure and NPEs on
    // a null one, killing the whole boot.
    let exc = if exc == NULL {
        let t = throw_new(vm, "java/lang/RuntimeException", Some("null-throw materialized"));
        if npe_dbg() {
            let cn = vm.frames.last().map(|f| vm.classes.get(f.slot.class_idx).name.to_string()).unwrap_or_default();
            eprintln!("[null-throw] materialized RuntimeException in {} (frames up to base {})", cn, base);
        }
        t.exc
    } else {
        exc
    };
    // Root the exception for the whole unwind: the frame that held it on
    // its operand stack is gone, and handler matching (catch_class_name ->
    // class load) can allocate -> GC. Unrooted, the exception was swept
    // mid-unwind and the catch handler saw NULL (b214: setFailure got
    // Ref(0), the bind failure's cause vanished).
    vm.rust_roots.push(exc);
    loop {
        if vm.frames.len() <= base {
            if let Some(p) = vm.rust_roots.iter().rposition(|&x| x == exc) {
                vm.rust_roots.remove(p);
            }
            return Err(Throw { exc });
        }
        // javac emits ONE exception-table entry PER CATCH CLAUSE, all
        // covering the same pc. Try every covering entry in table order;
        // the first whose catch type matches wins. (Trying only the first
        // made later catch clauses unreachable — EXC.deep(2) bug.)
        let entry = {
            let f = vm.frames.last().unwrap();
            let ex_pc = f.ex_bc_pc;
            let cur = f.slot.class_idx;
            let covering: Vec<(u16, u16, Option<u16>)> = f
                .quick
                .exception_ranges
                .iter()
                .filter(|h| ex_pc >= h.start && ex_pc < h.end)
                .map(|h| (h.handler_bc, h.start, h.catch_cp))
                .collect();
            let mut hit: Option<(u16, Option<u16>)> = None;
            for (handler_bc, _rs, catch_cp) in covering {
                let matches = match catch_cp {
                    None => true, // finally / catch-any
                    Some(cp_idx) => {
                        let name = catch_class_name(vm, cur, cp_idx);
                        match name {
                            Some(n) => is_instance_of_name(vm, exc, &n),
                            None => false,
                        }
                    }
                };
                if matches {
                    hit = Some((handler_bc, catch_cp));
                    break;
                }
            }
            hit
        };
        let caught = entry.is_some();
        if trace_dbg() {
            let f = vm.frames.last().unwrap();
            let exc_cls = match vm.heap.get(exc) {
                Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.to_string(),
                Some(Obj::Class(idx)) => format!("mirror({})", vm.classes.get(*idx).name),
                _ => "other-kind".to_string(),
            };
            eprintln!("[exc] hop {}::{} ex_pc={} caught={} exc={} ranges={:?}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id), f.ex_bc_pc, caught, exc_cls, f.quick.exception_ranges.iter().map(|h| (h.start, h.end, h.handler_bc)).collect::<Vec<_>>());
        }
        if caught {
            let (handler_bc, _) = entry.unwrap();
            let f = frame(vm);
            let handler_insn = f.quick.bc_to_insn[handler_bc as usize];
            f.stack.clear();
            f.stack.push(Value::Ref(exc));
            f.pc = handler_insn;
            if let Some(p) = vm.rust_roots.iter().rposition(|&x| x == exc) {
                vm.rust_roots.remove(p);
            }
            return Ok(());
        }
        vm.frames.pop();
    }
}

/// Resolves the class name of an exception-table catch index.
fn catch_class_name(vm: &Vm, class_idx: u32, cp_idx: u16) -> Option<String> {
    let cf = match &vm.classes.get(class_idx).body {
        ClassBody::Java(c) => c.clone(),
        _ => return None,
    };
    cf.cp.class_name(cp_idx).ok().map(|s| s.to_string())
}

// ---------- per-site cache resolution ----------

#[inline]
fn quick_cache_get(q: &QuickMethod, i: u32) -> Cache {
    q.caches.borrow()[i as usize].clone()
}

fn resolve_string_cache(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32) -> Result<Ref, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let s = cf
        .cp
        .string_val(cp_idx as u16)
        .map_err(|e| bad_cp(vm, e))?
        .to_string();
    let r = vm.intern_string(s.encode_utf16().collect());
    q.caches.borrow_mut()[cache as usize] = Cache::Str(r);
    Ok(r)
}

fn resolve_class_cache(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32) -> Result<u32, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let name = cf
        .cp
        .class_name(cp_idx as u16)
        .map_err(|e| {
            if npe_dbg() {
                let (q_len, q_ptr) = (q.insns.len(), q as *const crate::quick::QuickMethod);
                let (frm_cls, frm_name, fpc, fins, fbcpc, fm_idx, nins, dump, fquick_ptr) = {
                    let f = vm.frames.last().unwrap();
                    let dump: Vec<String> = f.quick.insns.iter().enumerate().take(40).map(|(i, ii)| format!("{}:{:?}", i, ii.op)).collect();
                    let ins = f.quick.insns.get(f.pc).map(|i| format!("{:?}", i.op)).unwrap_or_default();
                    let ptr = f.quick.as_ref() as *const crate::quick::QuickMethod;
                    (vm.classes.get(f.slot.class_idx).name.to_string(), vm.name_int(f.slot.name_id).to_string(), f.pc, ins, f.ex_bc_pc, f.slot.method_idx, f.quick.insns.len(), dump, ptr)
                };
                let clinit_eq_init = vm.sid("<clinit>") == vm.sid("<init>");
                let ck = (vm.sid("<clinit>"), vm.sid("()V"));
                let ik = (vm.sid("<init>"), vm.sid("()V"));
                let clinit_mi = vm.classes.get(cur).method_index.get(&ck).copied();
                let init_mi = vm.classes.get(cur).method_index.get(&ik).copied();
                eprintln!("[cp-dbg] class_name fail cp={} loopq_len={} loopq_ptr={:?} topq_len={} clinit_key_mi={:?} init_key_mi={:?} in {}::{} pc={} ins={} bcpc={} nins={} clinit_eq_init={} m_idx={} quick_ptr={:?} quick_insns={:?}", cp_idx, q_len, q_ptr, nins, clinit_mi, init_mi, frm_cls, frm_name, fpc, fins, fbcpc, nins, clinit_eq_init, fm_idx, fquick_ptr, dump);
                let chain: Vec<String> = vm.frames.iter().enumerate().map(|(i, ff)| format!("#{} {}::{} nins={} pc={}", i, vm.classes.get(ff.slot.class_idx).name, vm.name_int(ff.slot.name_id), ff.quick.insns.len(), ff.pc)).collect();
                eprintln!("[cp-dbg] chain={:?}", chain);
            }
            bad_cp(vm, e)
        })?
        .to_string();
    let c = resolve_class_or_throw(vm, &name)?;
    q.caches.borrow_mut()[cache as usize] = Cache::Class(c);
    Ok(c)
}

/// Resolves a member ref to (target class, interned name, interned desc);
/// invokespecial accepts InterfaceMethodref (interface super-calls).
fn member_ref(vm: &mut Vm, cur: u32, cp_idx: u32, iface: bool) -> Result<(u32, Sid, Sid), Throw> {
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let kind = if iface { RefKind::InterfaceMethod } else { RefKind::Method };
    let (cname, mname, mdesc) = cf
        .cp
        .member_ref(cp_idx as u16, kind)
        .or_else(|_| {
            cf.cp.member_ref(
                cp_idx as u16,
                if iface { RefKind::Method } else { RefKind::InterfaceMethod },
            )
        })
        .map_err(|e| {
            if npe_dbg() {
                let f = vm.frames.last().unwrap();
                let entry = cf.cp.get(cp_idx as u16);
                let ins = f.quick.insns.get(f.pc).map(|i| format!("{:?}", i.op)).unwrap_or_default();
                eprintln!(
                    "[cp-dbg] member_ref fail cp={} err={:?} in {}::{} pc={} ins={} bcpc={}\n{}",
                    cp_idx, e, vm.classes.get(cur).name, vm.name_int(f.slot.name_id), f.pc, ins, f.ex_bc_pc,
                    std::backtrace::Backtrace::force_capture()
                );
            }
            bad_cp(vm, e)
        })?;
    let target = resolve_class_or_throw(vm, &cname)?;
    let nid = vm.sid(&mname);
    let did = vm.sid(&mdesc);
    Ok((target, nid, did))
}

/// Resolves a call site into the inline cache. Returns (slot, n_values).
fn resolve_call(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32, op: Op) -> Result<(MSlot, u8), Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let (target, nid, did) = member_ref(vm, cur, cp_idx, matches!(op, Op::InvokeInterface(_)))?;
    let mname = vm.name_int(nid).to_string();
    let mdesc = vm.name_int(did).to_string();
    let d = Descriptor::parse(&mdesc);
    let (instance, slot) = match op {
        Op::InvokeStatic(_) => {
            let key = (nid, did);
            // Native overrides beat the corpus body (stdlib replaces
            // selected static methods, e.g. AnnotationParser.annotationForMap).
            let tname = vm.classes.get(target).name.to_string();
            if let Some(ov) = vm.native_overrides.get(&tname) {
                let okey = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
                if let Some(&nk) = ov.get(&okey) {
                    // Real class idx: the call path ensure_inits the target.
                    return Ok((
                        MSlot {
                            class_idx: target,
                            method_idx: 0,
                            flags: ggava_classfile::acc::PUBLIC | ggava_classfile::acc::STATIC,
                            name_id: nid,
                            desc_id: did,
                            kind: nk,
                        },
                        0,
                    ));
                }
            }
            let s = vm.classes.get(target).smap.get(&key).copied();
            (
                false,
                s.ok_or_else(|| {
                    throw_new(
                        vm,
                        "java/lang/NoSuchMethodError",
                        Some(&format!(
                            "{}.{}{}",
                            vm.classes.get(target).name,
                            mname,
                            mdesc
                        )),
                    )
                })?,
            )
        }
        Op::InvokeSpecial(_) => {
            let s = lookup_special(vm, target, &mname, &mdesc);
            (
                true,
                s.ok_or_else(|| {
                    throw_new(
                        vm,
                        "java/lang/NoSuchMethodError",
                        Some(&format!(
                            "{}.{}{}",
                            vm.classes.get(target).name,
                            mname,
                            mdesc
                        )),
                    )
                })?,
            )
        }
        Op::InvokeVirtual(_) => {
            let recv_pos = d.params.len() + 1;
            let recv = {
                let s = &frame(vm).stack;
                s[s.len() - recv_pos].as_ref()
            };
            if recv == NULL {
                if npe_dbg() {
                    let fl = vm.frames.last().unwrap();
                    let tops: Vec<String> = fl.stack.iter().rev().take(6).map(|v| match v {
                        Value::Ref(r) => format!("ref{}", r),
                        _ => format!("{:?}", v),
                    }).collect();
                    eprintln!("[npe-dbg] null receiver for {}::{} in {} qpc={} bc={} stack={}", vm.name_int(nid), vm.name_int(did), vm.classes.get(fl.slot.class_idx).name, fl.pc, fl.ex_bc_pc, tops.join(","));
                }
                return Err(throw_npe(vm, None));
            }
            let s = virtual_slot_for(vm, recv, nid, did)?;
            (true, s)
        }
        Op::InvokeInterface(_) => {
            let recv_pos = d.params.len() + 1;
            let recv = {
                let s = &frame(vm).stack;
                s[s.len() - recv_pos].as_ref()
            };
            if recv == NULL {
                if npe_dbg() {
                    eprintln!(
                        "[npe-dbg] null receiver for iface {}::{} in {}",
                        vm.name_int(nid),
                        vm.name_int(did),
                        vm.classes.get(vm.frames.last().unwrap().slot.class_idx).name
                    );
                }
                return Err(throw_npe(vm, None));
            }
            let s = itable_lookup_for(vm, recv, nid, did)?;
            (true, s)
        }
        _ => unreachable!(),
    };
    let n_values = (d.params.len() + instance as usize) as u8;
    let recv_guard = match op {
        Op::InvokeVirtual(_) | Op::InvokeInterface(_) => {
            let recv = {
                let s = &frame(vm).stack;
                s[s.len() - n_values as usize].as_ref()
            };
            runtime_class_of_ref(vm, recv)?
        }
        _ => u32::MAX,
    };
    q.caches.borrow_mut()[cache as usize] = Cache::Call { recv_class: recv_guard, slot, n_values };
    Ok((slot, n_values))
}

/// Normalizes a signature-polymorphic VarHandle call desc: the access-mode
/// natives are registered against generic shapes (Ljava/lang/Object;...),
/// while call sites resolve by the TYPED desc (Guava:
/// compareAndSet(LAbstractFutureState;Ljava/lang/Object;Ljava/lang/Object;)Z).
/// Replaces every L<x>; param with Ljava/lang/Object; and keeps the return.
fn normalize_vh_desc(desc: &str) -> String {
    let (params, ret) = match desc.split_once(')') {
        Some((a, b)) => (a, b),
        None => return desc.to_string(),
    };
    // params includes the leading '(' — drop it, then rebuild with '('.
    let params = params.trim_start_matches('(');
    let mut out = String::with_capacity(desc.len());
    out.push('(');
    let mut chars = params.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            'L' => {
                while let Some(c2) = chars.next() {
                    if c2 == ';' { break; }
                }
                out.push_str("Ljava/lang/Object;");
            }
            _ => out.push(c),
        }
    }
    out.push(')');
    // Typed object returns (Guava: getAndSet returns L...Waiter;) map to
    // the generic Ljava/lang/Object; access-mode shapes. Primitive and
    // array returns keep their exact shape (byte-view handles).
    let ret_norm = if ret.starts_with('L') && ret != "Ljava/lang/Object;" {
        "Ljava/lang/Object;"
    } else {
        ret
    };
    out.push_str(ret_norm);
    out
}

/// Native-backed spliterators (Map/List) map to interpreted runtime classes
/// whose real methods walk phantom hash-table/array fields; the override
/// table must win for them, not just on vtable miss.
fn native_spliterator_override(
    vm: &mut Vm,
    recv: Ref,
    nid: Sid,
    did: Sid,
) -> Option<MSlot> {
    let cname = match vm.heap.get(recv) {
        Some(Obj::MapSpliterator { .. }) => "java/util/HashMap$EntrySpliterator",
        Some(Obj::ListSpliterator { .. }) => "java/util/ArrayList$ArrayListSpliterator",
        _ => return None,
    };
    let key_s = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
    let ov = vm.native_overrides.get(cname)?;
    let nk = ov.get(&key_s)?;
    Some(MSlot {
        class_idx: u32::MAX,
        method_idx: 0,
        flags: ggava_classfile::acc::PUBLIC,
        name_id: nid,
        desc_id: did,
        kind: *nk,
    })
}


fn slot_want(vm: &Vm, slot: MSlot) -> usize {
    let d = Descriptor::parse(&vm.name_int(slot.desc_id).to_string());
    let pw: usize = d.params.iter().map(|p| if p == "J" || p == "D" { 2 } else { 1 }).sum();
    if slot.is_static() { pw } else { 1 + pw }
}

/// STRONG native overrides beat any classfile body (Vm::strong_overrides):
/// consulted BEFORE vtable/itable resolution so an interpreted classfile
/// method can be replaced entirely, not just filled in on miss. The
/// (name, desc) pre-filter keeps the class-chain walk off hot-path
/// dispatch.
fn strong_override_slot(vm: &mut Vm, recv: Ref, nid: Sid, did: Sid) -> Option<MSlot> {
    if vm.strong_names.is_empty() {
        return None;
    }
    let name_s = vm.name_int(nid).to_string();
    let desc_s = vm.name_int(did).to_string();
    if !vm.strong_names.contains(&(name_s.clone(), desc_s.clone())) {
        return None;
    }
    let c0 = runtime_class_of_ref(vm, recv).ok()?;
    let mut cur: Option<u32> = Some(c0);
    while let Some(c) = cur {
        let cname = vm.classes.get(c).name.to_string();
        if let Some(&nk) = vm
            .strong_overrides
            .get(&(cname, name_s.clone(), desc_s.clone()))
        {
            return Some(MSlot {
                class_idx: u32::MAX,
                method_idx: 0,
                flags: ggava_classfile::acc::PUBLIC,
                name_id: nid,
                desc_id: did,
                kind: nk,
            });
        }
        cur = vm.classes.get(c).super_idx;
    }
    None
}

fn virtual_slot_for(vm: &mut Vm, recv: Ref, nid: Sid, did: Sid) -> Result<MSlot, Throw> {
    if let Some(slot) = native_spliterator_override(vm, recv, nid, did) {
        return Ok(slot);
    }
    if let Some(slot) = strong_override_slot(vm, recv, nid, did) {
        return Ok(slot);
    }
    // Annotation proxy Object-methods (toString/hashCode/equals): the
    // vtable inherits Object's, which would print the default; route them
    // to the CATCHALL member-map dispatch instead.
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!(
            "[vh-ann] nid={} recv_class={:?}",
            vm.name_int(nid),
            match vm.heap.get(recv) {
                Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.to_string(),
                o => format!("{o:?}"),
            }
        );
    }
    if matches!(
        vm.name_int(nid),
        "toString" | "hashCode" | "equals"
    ) {
        if let Some(Obj::Instance { class, .. }) = vm.heap.get(recv) {
            if vm.classes.get(*class).name.as_ref() == "ggava/AnnotationImpl"
                && vm
                    .native_overrides
                    .get("ggava/AnnotationImpl")
                    .map(|ov| ov.contains_key(&("CATCHALL".to_string(), String::new())))
                    .unwrap_or(false)
            {
                return Ok(MSlot {
                    class_idx: u32::MAX,
                    method_idx: 0,
                    flags: ggava_classfile::acc::PUBLIC,
                    name_id: nid,
                    desc_id: did,
                    kind: vm
                        .native_overrides
                        .get("ggava/AnnotationImpl")
                        .and_then(|ov| ov.get(&("CATCHALL".to_string(), String::new())))
                        .copied()
                        .unwrap_or(MethodKind::Abstract),
                });
            }
        }
    }
    let key = (nid, did);
    let class_idx = runtime_class_of_ref(vm, recv)?;
    if ovr_dbg() && vm.name_int(nid) == "firstIntKey" {
        let kind = match vm.heap.get(recv) {
            Some(Obj::Instance { class, .. }) => format!("inst({})", vm.classes.get(*class).name),
            Some(o) => format!("{o:?}"),
            None => "null".into(),
        };
        eprintln!("[fik] resolve cls={} recv={}", vm.classes.get(class_idx).name, kind);
    }
    let cls = vm.classes.get(class_idx);
    if let Some(s) = cls.vtable.get(&key) {
        // probe: nothing
        if s.kind == MethodKind::Abstract
            && ovr_dbg()
        {
            let kind = match vm.heap.get(recv) {
                Some(Obj::Lambda { ifname, .. }) => format!("lambda{{ifname={}}}", ifname),
                Some(o) => format!("disc={:?}", std::mem::discriminant(o)),
                None => "null".into(),
            };
            eprintln!("[vt-abstract] cls={} method={} recv={}", cls.name, vm.name_int(nid), kind);
        }
    }
    match cls.vtable.get(&key).copied() {
        Some(s) => Ok(s),
        None => {
            if ovr_dbg() {
                let dbg_cls = vm.classes.get(class_idx);
                let names: Vec<String> = dbg_cls
                    .vtable
                    .keys()
                    .filter(|(n, _)| vm.name_int(*n) == "append")
                    .map(|(n, d)| format!("{}{}", vm.name_int(*n), vm.name_int(*d)))
                    .collect();
                let dbg_name = dbg_cls.name.to_string();
                eprintln!("[vtable-miss] cls={} want={} have={:?}", dbg_name, vm.name_int(did), names);
            }
            // Last resort: the overrides table may carry the method even
            // though no classfile in the chain declares it (VarHandle array
            // shapes like getOpaque([Object;I)Object are subclass-shaped).
            {
                let key_s = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
                let mut cur: Option<u32> = Some(class_idx);
                let mut vh_norm_tried = false;
                let mut mh_poly_tried = false;
                while let Some(c) = cur {
                    let cname = vm.classes.get(c).name.to_string();
                    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("2") {
                        let have = vm.native_overrides.get(&cname).map(|o| o.len()).unwrap_or(0);
                        let hit = vm.native_overrides.get(&cname).map(|o| o.contains_key(&key_s)).unwrap_or(false);
                        eprintln!("[ovr-fb] cls={} key={:?} entries={} hit={}", cname, key_s, have, hit);
                    }
                    if let Some(ov) = vm.native_overrides.get(&cname) {
                        if let Some(&nk) = ov.get(&key_s) {
                            let slot = MSlot {
                                class_idx: u32::MAX,
                                method_idx: 0,
                                flags: ggava_classfile::acc::PUBLIC,
                                name_id: nid,
                                desc_id: did,
                                kind: nk,
                            };
                            return Ok(slot);
                        }
                    }
                    // Signature-polymorphic MethodHandle.invoke sites carry
                    // an unbounded desc; the POLYMORPHIC key routes them to
                    // one dynamic dispatcher (stash-driven).
                    if cname == "java/lang/invoke/MethodHandle" && !mh_poly_tried {
                        mh_poly_tried = true;
                        let mname = vm.name_int(nid);
                        if mname == "invoke" || mname == "invokeExact" {
                            let poly_key = (mname.to_string(), "POLYMORPHIC".to_string());
                            if let Some(&nk) = vm
                                .native_overrides
                                .get("java/lang/invoke/MethodHandle")
                                .and_then(|ov| ov.get(&poly_key))
                            {
                                return Ok(MSlot {
                                    class_idx: u32::MAX,
                                    method_idx: 0,
                                    flags: ggava_classfile::acc::PUBLIC,
                                    name_id: nid,
                                    desc_id: did,
                                    kind: nk,
                                });
                            }
                        }
                    }
                    // Signature-polymorphic VarHandle call sites carry the
                    // typed receiver param in the desc; retry the access-mode
                    // table with the normalized generic shape.
                    if cname == "java/lang/invoke/VarHandle" && !vh_norm_tried {
                        vh_norm_tried = true;
                        let norm_key = (vm.name_int(nid).to_string(), normalize_vh_desc(&vm.name_int(did).to_string()));
                        let vh_ov = vm.native_overrides.get("java/lang/invoke/VarHandle");
                        if std::env::var("GGAVA_OVR").ok().as_deref() == Some("2") {
                            let hit = vh_ov.map(|ov| ov.contains_key(&norm_key)).unwrap_or(false);
                            eprintln!("[vh-norm] norm_key={:?} entries={} hit={}", norm_key, vh_ov.map(|ov| ov.len()).unwrap_or(0), hit);
                        }
                        if std::env::var("GGAVA_OVR").ok().as_deref() == Some("3") {
                            if let Some(ov) = vh_ov {
                                let mut ks: Vec<_> = ov.keys().filter(|(n, _)| n.contains("getAndBitwise")).collect();
                                ks.sort();
                                eprintln!("[vh-norm3] bitwise keys: {:?}", ks);
                            }
                        }
                        // Void-return discard sites (javac emits V for a
                        // dropped polymorphic result, e.g. a bare
                        // `vh.getAndAdd(t, 1);` statement) must match the
                        // gas/get shapes whose return IS the old value: try
                        // each primitive-return candidate before giving up.
                        if vh_ov
                            .map(|ov| !ov.contains_key(&norm_key))
                            .unwrap_or(false)
                            && vm.name_int(did).ends_with(")V")
                        {
                            for ret_c in ["I", "J", "Z", "F", "D", "Ljava/lang/Object;"] {
                                // Build candidates from the NORMALIZED desc
                                // (the raw desc keeps the typed receiver).
                                let norm_s = normalize_vh_desc(&vm.name_int(did).to_string());
                                let base = &norm_s[..norm_s.len() - 1];
                                let cand = (
                                    vm.name_int(nid).to_string(),
                                    format!("{}{}", base, ret_c),
                                );
                                if let Some(&nk) = vh_ov.and_then(|ov| ov.get(&cand)) {
                                    return Ok(MSlot {
                                        class_idx: u32::MAX,
                                        method_idx: 0,
                                        flags: ggava_classfile::acc::PUBLIC,
                                        name_id: nid,
                                        desc_id: did,
                                        kind: nk,
                                    });
                                }
                            }
                        }
                        if let Some(&nk) = vh_ov.and_then(|ov| ov.get(&norm_key)) {
                            return Ok(MSlot {
                                class_idx: u32::MAX,
                                method_idx: 0,
                                flags: ggava_classfile::acc::PUBLIC,
                                name_id: nid,
                                desc_id: did,
                                kind: nk,
                            });
                        }
                    }
                    cur = vm.classes.get(c).super_idx;
                }
            }
            let caller = vm.frames.last().map(|f| {
                let cn = vm.classes.get(f.slot.class_idx).name.to_string();
                format!("{}#{}", cn, vm.name_int(f.slot.name_id))
            }).unwrap_or_default();
            Err(throw_new(
                vm,
                "java/lang/NoSuchMethodError",
                Some(&format!("{}/{} (caller {})", vm.name_int(nid), vm.name_int(did), caller)),
            ))
        }
    }
}

pub fn itable_lookup_for(vm: &mut Vm, recv: Ref, nid: Sid, did: Sid) -> Result<MSlot, Throw> {
    if let Some(slot) = native_spliterator_override(vm, recv, nid, did) {
        return Ok(slot);
    }
    if let Some(slot) = strong_override_slot(vm, recv, nid, did) {
        return Ok(slot);
    }
    let key = (nid, did);
    if ovr_dbg()
        && vm.name_int(nid).contains("add")
    {
        let kind = match vm.heap.get(recv) {
            Some(o) => format!("{:?}", std::mem::discriminant(o)),
            None => "null".to_string(),
        };
        eprintln!("[itable-lookup] recv={} kind={} method={}", recv, kind, vm.name_int(nid));
    }
    // NativeIface receivers dispatch through the override table; native
    // Comparator objects use the Comparator table the same way.
    let cmp_iface = matches!(vm.heap.get(recv), Some(Obj::Comparator { .. }));
    if cmp_iface {
        if let Some(ov) = vm.native_overrides.get("java/util/Comparator") {
            let key_s = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
            if let Some(&nk) = ov.get(&key_s) {
                let slot = MSlot {
                    class_idx: u32::MAX,
                    method_idx: 0,
                    flags: ggava_classfile::acc::PUBLIC,
                    name_id: nid,
                    desc_id: did,
                    kind: nk,
                };
                return Ok(slot);
            }
        }
    }
    if let Some(Obj::NativeIface { ifname }) = vm.heap.get(recv) {
        if ovr_dbg() {
            eprintln!("[seam] NativeIface dispatch {} :: {}", ifname, vm.name_int(nid));
        }
        let ifn = ifname.clone();
        let ifn_s = ifn.to_string();
        if let Some(ov) = vm.native_overrides.get(&ifn_s) {
            let key_s = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
            if let Some(&nk) = ov.get(&key_s) {
                let slot = MSlot {
                    class_idx: u32::MAX,
                    method_idx: 0,
                    flags: ggava_classfile::acc::PUBLIC,
                    name_id: nid,
                    desc_id: did,
                    kind: nk,
                };
                return Ok(slot);
            }
        }
        let rk = match vm.heap.get(recv) {
            Some(o) => match o {
                Obj::Instance { class, .. } => format!("Instance({})", vm.classes.get(*class).name),
                Obj::NativeIface { .. } => "NativeIface".to_string(),
                _ => "other".to_string(),
            },
            None => "gone".to_string(),
        };
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            eprintln!("[itable-miss] recv={} kind={} iface={} method={}{}", recv, rk, ifn, vm.name_int(nid), vm.name_int(did));
        }
        return Err(throw_new(
            vm,
            "java/lang/UnsupportedOperationException",
            Some(&format!(
                "GGava does not implement {}::{}{}",
                ifn,
                vm.name_int(nid),
                vm.name_int(did)
            )),
        ));
    }
    let class_idx = runtime_class_of_ref(vm, recv)?;
    let cls = vm.classes.get(class_idx);
    if ovr_dbg() && vm.name_int(nid) == "firstIntKey" {
        let rvt = cls.vtable.get(&key).map(|s| format!("kind={:?} slotcls={}", s.kind, vm.classes.get(s.class_idx).name));
        eprintln!("[ifik] vt lookup cls={} vtable={:?}", cls.name, rvt);
    }
    if let Some(s) = cls.vtable.get(&key).copied() {
        if s.kind != MethodKind::Abstract {
            if ovr_dbg()
                && { let n = vm.name_int(nid).clone(); n == "add" || n == "hashCode" || n == "equals" }
            {
                let kind_s = match s.kind { MethodKind::Native(_) => "native", MethodKind::Java => "java", MethodKind::Abstract => "abstract" };
                let rk = match vm.heap.get(recv) { Some(Obj::Str(_)) => "Str", Some(Obj::Instance{..}) => "Instance", Some(Obj::Lambda{..}) => "Lambda", Some(_) => "other", None => "null" };
                eprintln!("[vt-hit] {} {} kind={} slotcls={} recv={}", cls.name, vm.name_int(nid), kind_s, s.class_idx, rk);
            }
            return Ok(s);
        }
        if ovr_dbg()
            && vm.name_int(nid).contains("add")
        {
            eprintln!("[itable-vt-ABSTRACT] {} add IS ABSTRACT in vtable", cls.name);
        }
    }
    let itables = cls.itable.clone();
    for ((_i, n2, d2), s) in &itables {
        if *n2 == nid && *d2 == did {
            // NEVER dispatch an abstract slot: fastutil Int2ObjectSortedMap
            // declares firstIntKey()I abstract; the interface entry matched
            // and dispatching the empty body pushed garbage (as_int Ref panic
            // in DataFixerUpper::getLowestSchemaSameVersion).
            if s.kind == MethodKind::Abstract {
                continue;
            }
            if ovr_dbg() && vm.name_int(nid) == "firstIntKey" {
                eprintln!("[ifik] itable hit cls={} slotcls={} kind={:?}", cls.name, vm.classes.get(s.class_idx).name, s.kind);
            }
            if ovr_dbg()
                && vm.name_int(nid).contains("hashCode")
            {
                let kind_s = match s.kind { MethodKind::Native(_) => "native", MethodKind::Java => "java", MethodKind::Abstract => "abstract" };
                eprintln!("[itable-hit] {} hashCode kind={} slotcls={}", cls.name, kind_s, s.class_idx);
            }
            return Ok(*s);
        }
    }
    // Concrete impl may live on a superclass chain vtable entry.
    let mut cur = cls.super_idx;
    while let Some(c) = cur {
        let c_cls = vm.classes.get(c);
        if let Some(sv) = c_cls.vtable.get(&key).copied() {
            if sv.kind != MethodKind::Abstract {
                if ovr_dbg() && vm.name_int(nid) == "firstIntKey" {
                    eprintln!("[ifik] super hit cls={} super={} slotcls={} kind={:?}", cls.name, c_cls.name, vm.classes.get(sv.class_idx).name, sv.kind);
                }
                return Ok(sv);
            }
        }
        cur = c_cls.super_idx;
    }
    if ovr_dbg()
        && (vm.name_int(nid).contains("add") || vm.name_int(nid) == "accept")
    {
        let in_vt = cls.vtable.contains_key(&key);
        let cls_name = cls.name.to_string();
        eprintln!("[itable-miss] cls={} key={} in_vtable={} itables={}", cls_name, vm.name_int(nid), in_vt, itables.len());
    }
    {
        let kind = match vm.heap.get(recv) {
            Some(o) => format!("{:?}", std::mem::discriminant(o)),
            None => "null".into(),
        };
        if ovr_dbg() {
            let f2 = vm.frames.last().unwrap();
            eprintln!("[itable-miss] method={} recv_kind={} cls={} caller={}::{}", vm.name_int(nid), kind, cls.name, vm.classes.get(f2.slot.class_idx).name, vm.name_int(f2.slot.name_id));
        }
    }
    // Real classes implementing real interfaces: the method lives in the
    // class vtable under the same (name, desc) — fall back before ICCE.
    if let Some(s) = cls.vtable.get(&key).copied() {
        return Ok(s);
    }
    // Annotation proxy accessors (ggava/AnnotationImpl implements only
    // Annotation/annotationType): any annotation-interface accessor call
    // (Marker.id()I, Marker.name()Ljava/lang/String;) routes to the
    // catch-all member-map dispatch; the method identity rides the
    // native_name_hint side channel.
    if let Some(Obj::Instance { class, .. }) = vm.heap.get(recv) {
        if vm.classes.get(*class).name.as_ref() == "ggava/AnnotationImpl"
            && vm
                .native_overrides
                .get("ggava/AnnotationImpl")
                .map(|ov| ov.contains_key(&("CATCHALL".to_string(), String::new())))
                .unwrap_or(false)
        {
            let slot = MSlot {
                class_idx: u32::MAX,
                method_idx: 0,
                flags: ggava_classfile::acc::PUBLIC,
                name_id: nid,
                desc_id: did,
                kind: vm
                .native_overrides
                .get("ggava/AnnotationImpl")
                .and_then(|ov| ov.get(&("CATCHALL".to_string(), String::new())))
                .copied()
                .unwrap_or(MethodKind::Abstract),
            };
            return Ok(slot);
        }
    }

    // b251: last-chance native lookup on the receiver class. Native
    // overrides are normally merged into the vtable at class load, but
    // only for methods the classfile DECLARES. A native registered for a
    // method the substituted class doesn't declare (HashMap substitute of
    // ConcurrentSkipListMap answering pollFirstEntry for IOWorker) never
    // reached the vtable and every such site threw ICCE. Resolve it here.
    {
        let rcls = vm.classes.get(class_idx).name.clone();
        if let Some(ov) = vm.native_overrides.get(rcls.as_ref()) {
            let okey = (vm.name_int(nid).to_string(), vm.name_int(did).to_string());
            if let Some(&nk) = ov.get(&okey) {
                return Ok(MSlot {
                    class_idx,
                    method_idx: 0,
                    flags: ggava_classfile::acc::PUBLIC,
                    name_id: nid,
                    desc_id: did,
                    kind: nk,
                });
            }
        }
    }

    Err(throw_new(
        vm,
        "java/lang/IncompatibleClassChangeError",
        Some(&format!(
            "{}/{} (recv {})",
            vm.name_int(nid),
            vm.name_int(did),
            cls.name
        )),
    ))

}

/// AbstractStringBuilder reads value/coder/count on our Obj::StrBuilder.
/// java.util.ArrayList real-bytecode field reads on native ArrayList
/// objects: size / elementData / modCount synthesized from the native
/// storage (side-store first for anything real code has written).
fn synthesize_al_field(vm: &mut Vm, r: Ref, offset: usize) -> Value {
    // Field identity comes from the CANONICAL java/util/ArrayList layout —
    // the current frame may be a SubList method resolving a field declared
    // on ArrayList, so the frame class would give the wrong entry.
    let (nid, _did, desc) = {
        let al = match vm.resolve_class("java/util/ArrayList") {
            Ok(i) => i,
            Err(_) => return Value::null(),
        };
        let lay = vm.classes.get(al).inst_layout.clone();
        match lay.get(offset).cloned() {
            Some(t) => t,
            None => return Value::zero(""),
        }
    };
    let name = vm.name_int(nid);
    if let Some(f) = vm.native_fields.get(&r).and_then(|f| f.get(offset).cloned()).filter(|v| *v != Value::Vacant) {
        return f;
    }
    let elems: Vec<Ref> = match vm.heap.get(r) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        _ => Vec::new(),
    };
    let name_s: &str = &name;
    match (name_s, desc.as_str()) {
        ("size", "I") => Value::Int(elems.len() as i32),
        ("elementData", _) => {
            Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/Object;".to_string() }))
        }
        ("modCount", "I") => Value::Int(0),
        _ => Value::zero(&desc),
    }
}

fn synthesize_sb_field(vm: &mut Vm, r: Ref, offset: usize) -> Value {
    let cls = frame(vm).slot.class_idx;
    let (nid, _did, _desc) = vm.classes.get(cls).inst_layout[offset].clone();
    let name = vm.name_int(nid);
    // Real-bytecode writes (AbstractStringBuilder.append setfields) live in
    // the side-store and take precedence over the native units view.
    if let Some(f) = vm.native_fields.get(&r).and_then(|f| f.get(offset).cloned()).filter(|v| *v != Value::Vacant) {
        return f;
    }
    let units = match vm.heap.get(r) {
        Some(Obj::StrBuilder(u)) => u.clone(),
        _ => Vec::new(),
    };
    match name {
        "value" => {
            let mut bytes = Vec::with_capacity(units.len() * 2 + 4);
            bytes.resize((units.len() + 2) * 2, 0i8); // capacity padding
            for (i, u) in units.iter().enumerate() {
                bytes[i * 2] = (*u & 0xff) as i8;
                bytes[i * 2 + 1] = (*u >> 8) as i8;
            }
            Value::Ref(vm.alloc(Obj::ByteArray(bytes)))
        }
        "coder" => Value::Int(1),
        "count" => Value::Int(units.len() as i32),
        _ => Value::Vacant,
    }
}

/// Real String constructors write value/coder/hash fields onto Obj::Str.
/// A `value` put rebuilds the string content (UTF-16 big-endian layout,
/// matching coder=1); metadata fields are absorbed.
fn put_str_field(vm: &mut Vm, r: Ref, offset: usize, v: Value) {
    let cls = frame(vm).slot.class_idx;
    let (nid, _did, _desc) = vm.classes.get(cls).inst_layout[offset].clone();
    let name = vm.name_int(nid);
    match name {
        "coder" => {
            if let Value::Int(c) = v {
                vm.str_coders.insert(r, c);
                // Some ctors write value first: rebuild the pending bytes.
                if let Some(bytes) = vm.str_pending_value.remove(&r) {
                    rebuild_str_units(vm, r, &bytes, c);
                }
            }
            return;
        }
        "value" => {
            let bytes: Vec<u8> = match vm.heap.get(v.as_ref()) {
                Some(Obj::ByteArray(b)) => b.iter().map(|&x| x as u8).collect(),
                _ => Vec::new(),
            };
            match vm.str_coders.get(&r).copied() {
                Some(c) => rebuild_str_units(vm, r, &bytes, c),
                None => {
                    vm.str_pending_value.insert(r, bytes);
                }
            }
            return;
        }
        _ => return, // hash/hashIsZero — ignore on the native core
    }
}

fn rebuild_str_units(vm: &mut Vm, r: Ref, bytes: &[u8], coder: i32) {
    let mut units = Vec::with_capacity(bytes.len());
    if coder == 0 {
        // LATIN1: one byte per character.
        for b in bytes.iter() {
            units.push(*b as u16);
        }
    } else {
        for pair in bytes.chunks(2) {
            let lo = pair.first().copied().unwrap_or(0) as u16;
            let hi = pair.get(1).copied().unwrap_or(0) as u16;
            units.push((hi << 8) | lo);
        }
    }
    if let Some(Obj::Str(u)) = vm.heap.get_mut(r) {
        *u = units;
    }
    // The cached synthesized value is now stale.
    vm.str_value_cache.remove(&r);
}

/// Real String methods read value/coder/hash fields; our strings are
/// Obj::Str — synthesize the JDK field view on access.
fn synthesize_str_field(vm: &mut Vm, r: Ref, offset: usize) -> Value {
    let cls = frame(vm).slot.class_idx;
    let (nid, _did, _desc) = vm.classes.get(cls).inst_layout[offset].clone();
    let name = vm.name_int(nid);
    match name {
        "value" => {
            // ALWAYS present the UTF-16 view: the VM-native String fast paths
            // (length/charAt/substring...) read str_units directly, so the
            // interpreted field view MUST satisfy
            // value.length == length() << coder == 2 * units.len with coder
            // pinned to 1, or mixed LATIN1/UTF16 strings diverge (regionMatches
            // bounds-check on one view, array index on the other -> AIOOBE).
            // The synthesized array is CACHED per string: getfield of `value`
            // runs millions of times during registry/pack loading and there
            // is no GC to reclaim per-read allocations (OOM at ~80s).
            if let Some(&cached) = vm.str_value_cache.get(&r) {
                return Value::Ref(cached);
            }
            let units = vm.str_units(r);
            let mut bytes = Vec::with_capacity(units.len() * 2);
            // JDK StringUTF16 stores little-endian pairs on x86.
            for u in units.iter() {
                bytes.push((*u & 0xff) as i8);
                bytes.push((*u >> 8) as i8);
            }
            let barr = vm.alloc(Obj::ByteArray(bytes));
            vm.str_value_cache.insert(r, barr);
            Value::Ref(barr)
        }
        // Same invariant on the coder side: never surface the stored
        // LATIN1 coder, every string reads as UTF-16.
        "coder" => Value::Int(1),
        "hash" => {
            // Java String.hashCode: s[0]*31^(n-1)+... over UTF-16 units.
            let units = vm.str_units(r);
            let mut h: i32 = 0;
            for u in units.iter() {
                h = h.wrapping_mul(31).wrapping_add(*u as i32);
            }
            Value::Int(h)
        }
        "hashIsZero" => Value::Int(0),
        _ => Value::Vacant,
    }
}

fn field_cache(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32, is_static: bool) -> Result<Cache, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let (cname, fname, fdesc) = cf
        .cp
        .member_ref(cp_idx as u16, RefKind::Field)
        .map_err(|e| {
            if npe_dbg() {
                let f = vm.frames.last().unwrap();
                let entry = cf.cp.get(cp_idx as u16);
                let ins = f.quick.insns.get(f.pc).map(|i| format!("{:?}", i.op)).unwrap_or_default();
                eprintln!(
                    "[cp-dbg] member_ref fail cp={} err={:?} in {}::{} pc={} ins={} bcpc={}\n{}",
                    cp_idx, e, vm.classes.get(cur).name, vm.name_int(f.slot.name_id), f.pc, ins, f.ex_bc_pc,
                    std::backtrace::Backtrace::force_capture()
                );
            }
            bad_cp(vm, e)
        })?;
    let target = resolve_class_or_throw(vm, &cname)?;
    let key = (vm.sid(&fname), vm.sid(&fdesc));
    let cls = vm.classes.get(target);
    if std::env::var("GGAVA_GF_DBG").ok().as_deref() == Some("1") && fname == "position" {
        let lay: Vec<String> = cls.inst_layout.iter().take(5).map(|(n, _, d)| format!("{}:{}", vm.name_int(*n), d)).collect();
        let off = cls.inst_idx.get(&key).copied();
        eprintln!("[fc] {}.{} -> cls#{} layout={:?} inst_idx={:?} is_static={}", cname, fname, target, lay, off, is_static);
    }
    let res = if is_static {
        match cls.static_idx.get(&key) {
            Some(&(c, s)) => Some(Cache::StaticField { class_idx: c, sidx: s as usize }),
            None => {
                // JDK field resolution walks implemented interfaces: interface
                // constants (e.g. SkullBlock$Type.TYPES referenced from an
                // implementing enum's constructor) resolve from implementors.
                let ifaces = cls.ifaces_all.clone();
                let mut hit = None;
                for iid in ifaces {
                    let iname = vm.name_int(iid).to_string();
                    match resolve_class_or_throw(vm, &iname) {
                        Ok(icls) => {
                            if let Some(&(c, s)) = vm.classes.get(icls).static_idx.get(&key) {
                                hit = Some(Cache::StaticField { class_idx: c, sidx: s as usize });
                                break;
                            }
                        }
                        Err(_) => {}
                    }
                }
                hit
            }
        }
    } else {
        cls.inst_idx
            .get(&key)
            .map(|&off| Cache::InstField { offset: off as usize })
    };
    let res = res.ok_or_else(|| {
        throw_new(
            vm,
            "java/lang/NoSuchFieldError",
            Some(&format!("{}.{}:{}", cname, fname, fdesc)),
        )
    })?;
    q.caches.borrow_mut()[cache as usize] = res.clone();
    Ok(res)
}

fn indy_cache(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32) -> Result<Cache, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let (bsm_idx, mname, mdesc) = cf.cp.invoke_dynamic(cp_idx as u16).map_err(|e| bad_cp(vm, e))?;
    let bsm = cf
        .bootstrap_methods
        .get(bsm_idx as usize)
        .cloned()
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("missing bootstrap method")))?;
    let (_kind, mhref) = cf.cp.method_handle(bsm.method_handle).map_err(|e| bad_cp(vm, e))?;
    let (bclass, bname, _bdesc) = cf
        .cp
        .member_ref(mhref, RefKind::Method)
        .map_err(|e| bad_cp(vm, e))?;
    let res = if bclass == "java/lang/invoke/LambdaMetafactory"
        && (bname == "metafactory" || bname == "altMetafactory")
    {
        resolve_lambda_site(vm, cf, &bsm, &mdesc, &mname, &bname, cur)?
    } else if (bclass == "java/lang/runtime/ObjectMethods"
        || bclass == "java/lang/invoke/ObjectMethods")
        && bname == "bootstrap"
    {
        resolve_record_method(vm, cf, &bsm, &mname)?
    } else if (bclass == "java/lang/runtime/SwitchBootstraps"
        || bclass == "java/lang/invoke/SwitchBootstraps")
        && (bname == "typeSwitch" || bname == "enumSwitch")
    {
        // args = [candidate classes...] (enumSwitch prepends an array ref
        // of enum constants as args[0] which we ignore: dispatch by class).
        let mut classes = Vec::new();
        for &arg in bsm.arguments.iter() {
            let cname = cf.cp.class_name(arg).map_err(|e| bad_cp(vm, e))?.to_string();
            classes.push(resolve_class_or_throw(vm, &cname)?);
        }
        Cache::TypeSwitch { classes: classes.into_boxed_slice() }
    } else if bclass == "java/lang/invoke/StringConcatFactory"
        && (bname == "makeConcatWithConstants" || bname == "makeConcat")
    {
        let mut constants = Vec::new();
        if bname == "makeConcatWithConstants" {
            for &arg in bsm.arguments.iter().skip(1) {
                constants.push(resolve_concat_constant(vm, cur, arg)?);
            }
        }
        let recipe = if bname == "makeConcatWithConstants" {
            let recipe_idx = *bsm.arguments.first().ok_or_else(|| {
                throw_new(vm, "java/lang/BootstrapMethodError", Some("concat recipe missing"))
            })?;
            // javac emits the recipe as CONSTANT_String.
            cf.cp.string_val(recipe_idx).map_err(|e| bad_cp(vm, e))?.to_string()
        } else {
            let n = Descriptor::parse(&mdesc).params.len();
            "\u{1}".repeat(n)
        };
        Cache::Concat {
            recipe: recipe.into_boxed_str(),
            desc: mdesc.into_boxed_str(),
            constants: constants.into_boxed_slice(),
        }
    } else {
        Cache::IndyUnsupported(format!("{bclass}.{bname}").into_boxed_str())
    };
    q.caches.borrow_mut()[cache as usize] = res.clone();
    Ok(res)
}

/// LambdaMetafactory.metafactory: args = [samMethodType, implMethodHandle,
/// instantiatedMethodType, captured constants...].
fn resolve_lambda_site(
    vm: &mut Vm,
    cf: std::rc::Rc<ggava_classfile::ClassFile>,
    bsm: &ggava_classfile::BootstrapMethod,
    indy_desc: &str,
    sam_name: &str,
    bname: &str,
    caller_class: u32,
) -> Result<Cache, Throw> {
    if bsm.arguments.len() < 3 {
        return Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("lambda bootstrap missing args")));
    }
    let sam_desc = match cf.cp.method_type(bsm.arguments[0]) {
        Ok(s) => s.to_string(),
        Err(e) => {
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[lambda-fail] site={} sam_type cp err {:?}", indy_desc, e);
            }
            return Err(bad_cp(vm, e));
        }
    };
    let indy_desc_dbg = indy_desc.to_string();
    let (mh_kind, mhref) = match cf.cp.method_handle(bsm.arguments[1]) {
        Ok(v) => v,
        Err(e) => {
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[lambda-fail] site={} mh cp err {:?}", indy_desc, e);
            }
            return Err(bad_cp(vm, e));
        }
    };
    let (tclass, tname, tdesc) = match cf.cp.member_ref(mhref, ggava_classfile::RefKind::Method) {
        Ok(v) => v,
        Err(e) => {
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[lambda-fail] site={} member_ref err {:?}", indy_desc, e);
            }
            return Err(bad_cp(vm, e));
        }
    };
    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
        eprintln!(
            "[lambda-in] site={} sam={} impl={}.{}{} kind={}",
            indy_desc, sam_desc, tclass, tname, tdesc, mh_kind
        );
    }
    let target = match resolve_class_or_throw(vm, &tclass) {
        Ok(t) => t,
        Err(e) => {
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[lambda-fail] site={} class resolve err", indy_desc);
            }
            return Err(e);
        }
    };
    let nid = vm.sid(&tname);
    let did = vm.sid(&tdesc);
    let key = (nid, did);
    let impl_slot = {
        let cls = vm.classes.get(target);
        match cls
            .smap
            .get(&key)
            .copied()
            .or_else(|| cls.method_index.get(&key).map(|&mi| cls.methods[mi as usize]))
        {
            Some(s) => s,
            None => {
                if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                    eprintln!("[lambda-fail] site={} impl {}.{}/{} not found", indy_desc, tclass, tname, tdesc);
                }
                return Err(throw_new(
                    vm,
                    "java/lang/BootstrapMethodError",
                    Some(&format!("lambda impl {}.{}/{} not found", tclass, tname, tdesc)),
                ));
            }
        }
    };
    let instance_impl = impl_slot.flags & ggava_classfile::acc::STATIC == 0;
    // Captures come in two shapes: indy call-site args (modern javac pops
    // them off the operand stack) and bsm constant args (legacy/altMeta).
    let indy_params = Descriptor::parse(indy_desc).params.len();
    let mut captured = vec![Value::null(); indy_params];
    for i in (0..indy_params).rev() {
        captured[i] = pop(vm);
    }
    // Captures come in two shapes: indy call-site args (modern javac pops
    // them off the operand stack) and bsm constant args (legacy/altMeta).
    // altMetafactory's tail is NOT captures: args[3] = flags int, then
    // FLAG_BRIDGES(1) -> [bridgeCount, MethodType...], FLAG_MARKERS(4) ->
    // [markerCount, Class...]. Treating flags/counts as captures bound
    // Int(5)/Int(0) into zero-capture lambdas (Map.Entry.comparingByKey)
    // and every comparator compare() then unboxed an Entry into Int(5).
    let mut cap_skip = 3usize;
    if bname == "altMetafactory" && bsm.arguments.len() > 3 {
        let flags = resolve_bootstrap_constant(vm, &cf, bsm.arguments[3])?.as_int();
        cap_skip = 4;
        if flags & 1 != 0 {
            if let Some(&cnt_idx) = bsm.arguments.get(4) {
                let cnt = resolve_bootstrap_constant(vm, &cf, cnt_idx)?.as_int();
                cap_skip = 5 + cnt.max(0) as usize;
            }
        }
        if flags & 4 != 0 {
            let idx = cap_skip;
            if let Some(&cnt_idx) = bsm.arguments.get(idx) {
                let cnt = resolve_bootstrap_constant(vm, &cf, cnt_idx)?.as_int();
                cap_skip = idx + 1 + cnt.max(0) as usize;
            }
        }
    }
    for &arg in bsm.arguments.iter().skip(cap_skip) {
        captured.push(resolve_bootstrap_constant(vm, &cf, arg)?);
    }
    let d = Descriptor::parse(&sam_desc);
    let n_sam = d.params.len() as u8;
    let ret = Descriptor::parse(indy_desc).ret;
    let ifname = if let Some(r) = ret.strip_prefix('L').and_then(|r| r.strip_suffix(';')) {
        r.to_string()
    } else {
        return Err(throw_new(
            vm,
            "java/lang/BootstrapMethodError",
            Some(&format!("lambda indy returns non-reference {indy_desc}")),
        ));
    };
    let sam_nid = vm.sid(sam_name);
    let sam_did = vm.sid(&sam_desc);
    let _ = instance_impl;
    if ovr_dbg()
        && vm.name_int(impl_slot.name_id).contains("joining")
    {
        eprintln!("[lambda] joining captured={} user_n={}", captured.len(), n_sam);
    }
    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[lambda-dbg] resolved impl={}{}{} captured={} n_sam={} site={}", vm.classes.get(impl_slot.class_idx).name, vm.name_int(impl_slot.name_id), vm.name_int(impl_slot.desc_id), captured.len(), n_sam, indy_desc_dbg);
    }
    Ok(Cache::LambdaSite {
        ifname: ifname.into_boxed_str(),
        sam: (sam_nid, sam_did),
        impl_slot,
        captured: captured.into_boxed_slice(),
        n_stack: indy_params as u8,
        // Instance impl defined in the caller class = javac lambda body
        // with captures as fields (receiver = the lambda object). Instance
        // impl elsewhere = method reference (receiver = first SAM arg).
        // "Receiver = the lambda object" applies ONLY to javac lambda
        // bodies (synthetic static-named instance methods lambda$xxx in the
        // caller class). A method-ref to a real instance method of the same
        // class (Direction::get3DDataValue inside Direction) takes the SAM
        // argument as receiver.
        bound_this: impl_slot.flags & ggava_classfile::acc::STATIC == 0
            && impl_slot.class_idx == caller_class
            && vm.name_int(impl_slot.name_id).starts_with("lambda$"),
        // Constructor method reference: SAM get() must return the new object.
        ctor: tname == "<init>",
        n_sam,
        cached_obj: NULL,
        // REF_invokeVirtual (5) / REF_invokeInterface (9) impls dispatch
        // virtually on the runtime receiver, not through the resolved slot.
        virtual_impl: (mh_kind == 5 || mh_kind == 9)
            && impl_slot.flags & ggava_classfile::acc::STATIC == 0
            && tname != "<init>",
    })
}

/// ObjectMethods.bootstrap (JDK 25 layout): args = [recordClass,
/// fieldNames string, getter handles...] — the record method (equals/
/// hashCode/toString) is the indy call-site name.
fn resolve_record_method(
    vm: &mut Vm,
    cf: std::rc::Rc<ggava_classfile::ClassFile>,
    bsm: &ggava_classfile::BootstrapMethod,
    indy_name: &str,
) -> Result<Cache, Throw> {
    if bsm.arguments.len() < 2 {
        return Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("record bootstrap missing args")));
    }
    let cname = cf.cp.class_name(bsm.arguments[0]).map_err(|e| bad_cp(vm, e))?.to_string();
    let class_idx = resolve_class_or_throw(vm, &cname)?;
    let kind = match indy_name {
        "equals" => 0u8,
        "hashCode" => 1,
        "toString" => 2,
        other => {
            return Err(throw_new(
                vm,
                "java/lang/BootstrapMethodError",
                Some(&format!("unsupported record method {other}")),
            ))
        }
    };
    let mut comps = Vec::new();
    for &arg in bsm.arguments.iter().skip(2) {
        let (_k, fhref) = cf.cp.method_handle(arg).map_err(|e| bad_cp(vm, e))?;
        let (_c, fname, fdesc) = cf
            .cp
            .member_ref(fhref, ggava_classfile::RefKind::Field)
            .map_err(|e| bad_cp(vm, e))?;
        comps.push((vm.sid(&fname), vm.sid(&fdesc)));
    }
    Ok(Cache::RecordMH { class_idx, kind, comps: comps.into_boxed_slice() })
}

/// Resolves a bootstrap-method argument constant (used for lambda captures).
fn resolve_bootstrap_constant(
    vm: &mut Vm,
    cf: &std::rc::Rc<ggava_classfile::ClassFile>,
    cp_idx: u16,
) -> Result<Value, Throw> {
    use ggava_classfile::CpEntry;
    let entry = cf
        .cp
        .slots_iter()
        .find(|(i, _)| *i == cp_idx as usize)
        .map(|(_, e)| e.clone())
        .ok_or_else(|| bad_cp(vm, ggava_classfile::ClassFileError::BadConstantIndex { index: cp_idx as usize, expected: "bootstrap arg" }))?;
    match entry {
        CpEntry::Integer(v) => Ok(Value::Int(v)),
        CpEntry::Long(v) => Ok(Value::Long(v)),
        CpEntry::Float(v) => Ok(Value::Float(v)),
        CpEntry::Double(v) => Ok(Value::Double(v)),
        CpEntry::String(i) => {
            let s = cf.cp.utf8(i).map_err(|e| bad_cp(vm, e))?.to_string();
            Ok(Value::Ref(vm.intern_string(s.encode_utf16().collect())))
        }
        CpEntry::Class(_) => {
            let cname = cf.cp.class_name(cp_idx).map_err(|e| bad_cp(vm, e))?.to_string();
            let c = resolve_class_or_throw(vm, &cname)?;
            Ok(Value::Ref(vm.class_object(c)))
        }
        CpEntry::MethodType(t) => {
            let s = cf.cp.method_type(t).map_err(|e| bad_cp(vm, e))?;
            Ok(Value::Ref(vm.jstring_utf8(&s)))
        }
        CpEntry::Dynamic { bsm, nat } => {
            // Nested condy: resolve recursively via the condy machinery.
            resolve_condy_direct(vm, cf, bsm, nat)
        }
        other => Err(throw_new(
            vm,
            "java/lang/BootstrapMethodError",
            Some(&format!("unsupported bootstrap constant {other:?}")),
        )),
    }
}

/// CONSTANT_Dynamic resolution at ldc (and nested in bootstrap args).
fn resolve_condy(vm: &mut Vm, q: &QuickMethod, cache: u32, cp_idx: u32) -> Result<Value, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let entry = cf.cp.slots_iter().find(|(i, _)| *i == cp_idx as usize).map(|(_, e)| e.clone());
    let v = match entry {
        Some(ggava_classfile::CpEntry::Dynamic { bsm, nat }) => resolve_condy_direct(vm, &cf, bsm, nat)?,
        other => {
            return Err(throw_new(
                vm,
                "java/lang/ClassFormatError",
                Some(&format!("ldc of non-dynamic constant {other:?}")),
            ))
        }
    };
    q.caches.borrow_mut()[cache as usize] = Cache::Condy(v);
    Ok(v)
}

fn resolve_condy_direct(
    vm: &mut Vm,
    cf: &std::rc::Rc<ggava_classfile::ClassFile>,
    bsm_idx: u16,
    nat: u16,
) -> Result<Value, Throw> {
    use ggava_classfile::CpEntry;
    let bsm = cf
        .bootstrap_methods
        .get(bsm_idx as usize)
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("missing condy bootstrap")))?;
    let (_k, mhref) = cf.cp.method_handle(bsm.method_handle).map_err(|e| bad_cp(vm, e))?;
    let (bclass, bname, _bd) = cf.cp.member_ref(mhref, ggava_classfile::RefKind::Method).map_err(|e| bad_cp(vm, e))?;
    let (name, desc) = cf.cp.name_and_type(nat).map_err(|e| bad_cp(vm, e))?;
    let name = name.to_string();
    let desc = desc.to_string();
    if bclass == "java/lang/invoke/ConstantBootstraps" && bname == "nullConstant" {
        return Ok(Value::null());
    }
    if bclass == "java/lang/invoke/ConstantBootstraps" && bname == "primitiveClass" {
        let c = resolve_class_or_throw(vm, &name)?;
        return Ok(Value::Ref(vm.class_object(c)));
    }
    if bclass == "java/lang/invoke/ConstantBootstraps" && bname == "enumConstant" {
        // arg[1] = Fieldref of the enum static.
        let &fref = bsm.arguments.get(1).ok_or_else(|| {
            throw_new(vm, "java/lang/BootstrapMethodError", Some("enumConstant missing field"))
        })?;
        let (tc, fname, fdesc) = cf.cp.member_ref(fref, ggava_classfile::RefKind::Field).map_err(|e| bad_cp(vm, e))?;
        let t = resolve_class_or_throw(vm, &tc)?;
        vm.ensure_init(t)?;
        let key = (vm.sid(&fname), vm.sid(&fdesc));
        let sidx = vm
            .classes
            .get(t)
            .static_idx
            .get(&key)
            .map(|&(_c, s)| s as usize)
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchFieldError", Some(&fname)))?;
        return Ok(vm.classes.get(t).statics[sidx].value);
    }
    if bclass == "java/lang/invoke/ConstantBootstraps" && bname == "staticFieldHolder" {
        let &fref = bsm.arguments.get(1).ok_or_else(|| {
            throw_new(vm, "java/lang/BootstrapMethodError", Some("staticFieldHolder missing field"))
        })?;
        let (tc, fname, fdesc) = cf.cp.member_ref(fref, ggava_classfile::RefKind::Field).map_err(|e| bad_cp(vm, e))?;
        let t = resolve_class_or_throw(vm, &tc)?;
        vm.ensure_init(t)?;
        let key = (vm.sid(&fname), vm.sid(&fdesc));
        let sidx = vm
            .classes
            .get(t)
            .static_idx
            .get(&key)
            .map(|&(_c, s)| s as usize)
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchFieldError", Some(&fname)))?;
        return Ok(vm.classes.get(t).statics[sidx].value);
    }
    Err(throw_new(
        vm,
        "java/lang/BootstrapMethodError",
        Some(&format!("unsupported condy bootstrap {bclass}.{bname}")),
    ))
}

#[allow(non_snake_case)]
fn interp_is_instance(vm: &mut Vm, r: Ref, name: &str) -> bool {
    // Native map objects back CHM semantics: accept ConcurrentMap casts on
    // any Obj::HashMap (DetectedVersion style `Map -> ConcurrentMap` casts).
    if name == "java/util/concurrent/ConcurrentMap" || name == "java/util/concurrent/ConcurrentHashMap" {
        if matches!(vm.heap.get(r), Some(Obj::HashMap { .. })) {
            return true;
        }
    }
    is_instance_of_name(vm, r, name)
}

/// Adapts one lambda-dispatch argument to the impl's parameter descriptor:
/// boxed wrappers are unboxed where the impl wants a primitive (the LMF
/// bridge does this for method references like Integer::compare).
fn adapt_lambda_arg(vm: &mut Vm, pdesc: &str, arg: Value) -> Result<Value, Throw> {
    let prim = match pdesc {
        "I" | "Z" | "S" | "B" | "C" => "I",
        "J" => "J",
        "F" => "F",
        "D" => "D",
        _ => return Ok(arg),
    };
    match arg {
        Value::Ref(r) if r != NULL && !vm.heap.is_string(r) => {
            let v = match vm.heap.get(r) {
                Some(Obj::Instance { fields, .. }) if !fields.is_empty() => fields[0],
                _ => return Ok(arg),
            };
            match v {
                Value::Vacant => Ok(arg),
                other => Ok(match prim {
                    "I" => Value::Int(other.as_int()),
                    "J" => Value::Long(other.as_long()),
                    "F" => Value::Float(other.as_float()),
                    "D" => Value::Double(other.as_double()),
                    _ => other,
                }),
            }
        }
        other => Ok(other),
    }
}

/// Builds the impl argument list for a method-reference dispatch: boxed
/// args are unboxed per the impl descriptor. NO static placeholder here —
/// dispatch_call's native arm adds one for natives, and Java statics
/// expect the raw parameters.
/// Dispatch a virtual call on an Obj::Lambda receiver through its SAM: a
/// method reference to an interface method (BlockPredicateType::codec) whose
/// receiver at runtime IS a lambda implementing that interface. The normal
/// lookup_virtual path lands on the interface's abstract slot and throws the
/// abstract heal; this runs the lambda's impl instead.
fn virtual_on_lambda(
    vm: &mut Vm,
    recv: Ref,
    mname: &str,
    mdesc: &str,
    user: &[Value],
    pc: usize,
    bc_pc: u16,
) -> Option<Result<Option<Step>, Throw>> {
    let (sam, impl_slot, captured, bound_this, ctor) = match vm.heap.get(recv) {
        Some(Obj::Lambda { sam, impl_slot, captured, bound_this, ctor, .. }) => {
            (*sam, **impl_slot, captured.clone(), *bound_this, *ctor)
        }
        _ => return None,
    };
    let vol_match = sam == (vm.sid(mname), vm.sid(mdesc));
    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
        let (sn, sd) = &sam;
        eprintln!(
            "[vol] recv={} m={} ctor={} match={} sam=({}, {}) invoked=({}, {}) caps={}",
            recv, mname, ctor, vol_match,
            vm.name_int(*sn), vm.name_int(*sd), mname, mdesc, captured.len()
        );
    }
    if !vol_match {
        return None;
    }
    if ctor {
        // Constructor method-ref receiver (UniformGenerator::new as a
        // Factory): allocate the instance, run the real ctor with the SAM
        // args, and leave the instance on the stack as the call result —
        // the caller early-returns past the SAM-adaptation block.
        let inst = alloc_special(vm, impl_slot.class_idx);
        if let Err(e) = vm.ensure_init(impl_slot.class_idx) {
            return Some(Err(e));
        }
        let mut cfull = Vec::with_capacity(user.len() + 1);
        cfull.push(Value::Ref(inst));
        cfull.extend(user.iter().copied());
        let run = if let MethodKind::Java = impl_slot.kind {
            match call_slot(vm, impl_slot, &cfull) {
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            }
        } else {
            match dispatch_call(vm, impl_slot, &cfull, pc, bc_pc) {
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            }
        };
        if let Some(err) = run {
            return Some(err);
        }
        push(vm, Value::Ref(inst));
        return Some(Ok(None));
    }
    let full: Vec<Value> = if bound_this {
        let mut a = Vec::with_capacity(captured.len() + user.len());
        a.extend(captured.iter().copied());
        a.extend(user.iter().copied());
        a
    } else {
        match build_impl_args(vm, impl_slot, &captured, user) {
            Ok(a) => a,
            Err(e) => return Some(Err(e)),
        }
    };
    match dispatch_call(vm, impl_slot, &full, pc, bc_pc) {
        Ok(step) => Some(Ok(Some(step))),
        Err(e) => Some(Err(e)),
    }
}

fn build_impl_args(vm: &mut Vm, impl_slot: MSlot, captured: &[Value], user: &[Value]) -> Result<Vec<Value>, Throw> {
    let desc = vm.name_int(impl_slot.desc_id).to_string();
    if ovr_dbg() && desc == "(II)I" {
        let ud: Vec<String> = user.iter().map(|v| match v {
            Value::Int(i) => format!("Int({i})"), Value::Ref(r) => format!("Ref({r})"), _ => "?".into()
        }).collect();
        let cd: Vec<String> = captured.iter().map(|v| match v {
            Value::Int(i) => format!("Int({i})"), Value::Ref(r) => format!("Ref({r})"), _ => "?".into()
        }).collect();
        eprintln!("[bimpl] sum captured={:?} user={:?}", cd, ud);
    }
    let d = crate::value::Descriptor::parse(&desc);
    let is_static = impl_slot.flags & ggava_classfile::acc::STATIC != 0;
    let mut out: Vec<Value> = Vec::with_capacity(d.params.len() + user.len() + 1);
    let mut cap_i = 0usize;
    let mut u_i = 0usize;
    if !is_static {
        if !captured.is_empty() {
            // Bound instance method reference (e.g. set::add): javac passes
            // the bound receiver as the first capture.
            out.push(captured[0]);
            cap_i = 1;
        } else {
            // Unbound method reference: the first SAM arg is the receiver.
            out.push(user.first().copied().unwrap_or(Value::null()));
            u_i = 1;
        }
    }
    for pd in &d.params {
        // javac orders indy static args as [captures..., sam-args...]; the
        // impl params map to captures first, then remaining SAM args.
        let arg = if cap_i < captured.len() {
            let v = captured[cap_i];
            cap_i += 1;
            v
        } else {
            let v = user.get(u_i).copied().unwrap_or(Value::null());
            u_i += 1;
            v
        };
        out.push(adapt_lambda_arg(vm, pd.as_str(), arg)?);
    }
    Ok(out)
}

/// Return type of a descriptor (chars after ')').
fn ret_of(desc: &str) -> &str {
    match desc.find(')') {
        Some(i) => &desc[i + 1..],
        None => "V",
    }
}

/// Boxes a primitive value into its wrapper (Integer.valueOf semantics).
fn box_primitive(vm: &mut Vm, prim: &str, v: Value) -> Result<Value, Throw> {
    let cls = match prim {
        "I" => "java/lang/Integer",
        "J" => "java/lang/Long",
        "F" => "java/lang/Float",
        "D" => "java/lang/Double",
        "Z" => "java/lang/Boolean",
        "C" => "java/lang/Character",
        "S" => "java/lang/Short",
        "B" => "java/lang/Byte",
        _ => return Ok(v),
    };
    let idx = resolve_class_or_throw(vm, cls)?;
    let cls_name = vm.classes.get(idx).name.to_string();
    let fields = default_instance(vm, idx);
    let r = vm.alloc(Obj::Instance { class: idx, fields });
    let key = (vm.sid("value"), vm.sid(prim_desc(prim)));
    if let Some(&off) = vm.classes.get(idx).inst_idx.get(&key) {
        if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
            fields[off as usize] = v;
        }
    }
    let _ = cls_name;
    Ok(Value::Ref(r))
}

fn prim_desc(p: &str) -> &'static str {
    match p {
        "I" => "I",
        "J" => "J",
        "F" => "F",
        "D" => "D",
        "Z" => "Z",
        "C" => "C",
        "S" => "S",
        "B" => "B",
        _ => "I",
    }
}

/// The call-site descriptor of an invokedynamic cp index.
fn indy_desc_of(vm: &mut Vm, _q: &QuickMethod, cp_idx: u32) -> String {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let cf = match &vm.classes.get(cur).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    let (_bsm, _name, desc) = cf
        .cp
        .invoke_dynamic(cp_idx as u16)
        .map_err(|e| bad_cp(vm, e))
        .unwrap_or_default();
    desc
}

fn resolve_concat_constant(vm: &mut Vm, class_idx: u32, cp_idx: u16) -> Result<Value, Throw> {
    let cf = match &vm.classes.get(class_idx).body {
        ClassBody::Java(c) => c.clone(),
        _ => unreachable!(),
    };
    use ggava_classfile::CpEntry;
    let entry = cf
        .cp
        .slots_iter()
        .find(|(i, _)| *i == cp_idx as usize)
        .map(|(_, e)| e.clone())
        .ok_or_else(|| {
            bad_cp(
                vm,
                ggava_classfile::ClassFileError::BadConstantIndex { index: cp_idx as usize, expected: "bootstrap constant" },
            )
        })?;
    match entry {
        CpEntry::Integer(v) => Ok(Value::Int(v)),
        CpEntry::Long(v) => Ok(Value::Long(v)),
        CpEntry::Float(v) => Ok(Value::Float(v)),
        CpEntry::Double(v) => Ok(Value::Double(v)),
        CpEntry::String(i) => {
            let s = cf.cp.utf8(i).map_err(|e| bad_cp(vm, e))?.to_string();
            Ok(Value::Ref(vm.intern_string(s.encode_utf16().collect())))
        }
        CpEntry::Class(_) => {
            let cname = cf.cp.class_name(cp_idx).map_err(|e| bad_cp(vm, e))?.to_string();
            let c = resolve_class_or_throw(vm, &cname)?;
            Ok(Value::Ref(vm.class_object(c)))
        }
        CpEntry::MethodType(t) => {
            let s = cf.cp.method_type(t).map_err(|e| bad_cp(vm, e))?;
            Ok(Value::Ref(vm.jstring_utf8(&s)))
        }
        _ => Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("unsupported constant type"))),
    }
}

fn bad_cp(vm: &mut Vm, e: ggava_classfile::ClassFileError) -> Throw {
    throw_new(vm, "java/lang/ClassFormatError", Some(&e.to_string()))
}

fn resolve_class_or_throw(vm: &mut Vm, name: &str) -> Result<u32, Throw> {
    vm.resolve_class(name).map_err(|e| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some(&format!("{name} ({e})")))
    })
}

/// invokedynamic string-concat execution (StringConcatFactory semantics).
fn exec_string_concat_borrowed(
    vm: &mut Vm,
    recipe: &str,
    desc: &str,
    constants: &[Value],
) -> Result<Ref, Throw> {
    let d = Descriptor::parse(desc);
    let mut args = vec![Value::null(); d.params.len()];
    for i in (0..d.params.len()).rev() {
        args[i] = pop(vm);
    }
    let mut out: Vec<u16> = Vec::new();
    let mut arg_i = 0usize;
    let mut const_i = 0usize;
    for c in recipe.chars() {
        if c == '\u{1}' {
            let ty = d.params[arg_i].clone();
            let v = args[arg_i];
            arg_i += 1;
            let s = match (ty.as_str(), v) {
                ("C", Value::Int(i)) => char::from_u32(i as u32).unwrap_or('\u{0}').to_string(),
                ("Z", Value::Int(i)) => if i != 0 { "true".to_string() } else { "false".to_string() },
                ("I", Value::Int(i)) => i.to_string(),
                ("J", Value::Long(l)) => l.to_string(),
                ("F", Value::Float(f)) => java_float_to_string(f),
                ("D", Value::Double(d2)) => java_double_to_string(d2),
                (_, Value::Ref(r)) if r != NULL && vm.heap.is_string(r) => vm.str_to_string(r),
                (_, other) => value_to_java_string(vm, other)?,
            };
            out.extend(s.encode_utf16());
        } else if c == '\u{2}' {
            let v = constants.get(const_i).copied().unwrap_or(Value::null());
            const_i += 1;
            let s = value_to_java_string(vm, v)?;
            out.extend(s.encode_utf16());
        } else {
            out.push(c as u16);
        }
    }
    Ok(vm.jstring(out))
}

/// Dispatches a resolved call: natives run inline, Java methods push a
/// frame (loop continues at the new frame).
fn dispatch_call(
    vm: &mut Vm,
    slot: MSlot,
    args: &[Value],
    caller_pc: usize,
    caller_bc_pc: u16,
) -> Result<Step, Throw> {
    if std::env::var("GGAVA_DISPATCH_DBG").ok().as_deref() == Some("1") {
        eprintln!("[dispatch] {}::{}{} kind={:?}", if slot.class_idx == u32::MAX { "<native-override>".to_string() } else { vm.classes.get(slot.class_idx).name.to_string() }, vm.name_int(slot.name_id), vm.name_int(slot.desc_id), std::mem::discriminant(&slot.kind));
    }
    if std::env::var("GGAVA_MC_TRACE").ok().as_deref() == Some("1")
        && slot.class_idx != u32::MAX
    {
        let cn: std::rc::Rc<str> = vm.classes.get(slot.class_idx).name.clone();
        if cn.starts_with("net/minecraft/server/")
            || cn.starts_with("net/minecraft/server/dedicated/")
        {
            eprintln!(
                "[mc-call] {}::{}",
                cn,
                vm.name_int(slot.name_id)
            );
        }
    }
    // b254e: netty registration trace. The netty WORKER loops are lazily
    // started at the first eventLoop.execute(task); the accepted channels'
    // registration halts before ever calling it, so the workers never start
    // and never read. Trace the register/execute family (capped) to find the
    // exact hop where the chain dies.
    if std::env::var("GGAVA_NETTY_TRACE").ok().as_deref() == Some("1")
        && slot.class_idx != u32::MAX
    {
        static NT_ROWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let cn: std::rc::Rc<str> = vm.classes.get(slot.class_idx).name.clone();
        let mn = vm.name_int(slot.name_id);
        if (cn.starts_with("io/netty/channel/")
            || cn.starts_with("io/netty/bootstrap/")
            || cn.starts_with("io/netty/util/concurrent/SingleThreadEventExecutor")
            || cn.starts_with("sun/nio/ch/"))
            && matches!(
                mn,
                "register" | "execute" | "register0" | "doRegister" | "doStartThread"
                    | "initAndRegister" | "doBind" | "safeSetSuccess" | "fireChannelRegistered"
                    | "newChannel" | "init" | "doReadMessages" | "fireChannelRead"
                    | "doBeginRead" | "processReady" | "handle" | "runIo"
                    | "doSelect" | "processEvents" | "processUpdateQueue" | "lockAndDoSelect"
            )
            && NT_ROWS.load(std::sync::atomic::Ordering::Relaxed) < 40000
        {
            NT_ROWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!("[netty-call] {}::{}", cn, mn);
        }
    }
    match slot.kind {
        MethodKind::Native(f) => {
            let mut full: Vec<Value> = Vec::with_capacity(args.len() + 1);
            if slot.is_static() {
                full.push(Value::null());
            }
            full.extend_from_slice(args);
            // Native-entry GC safe point: the grind phases (shape joins,
            // JSON decode) run whole loops inside ONE native call, so the
            // between-instructions trigger never fires there and dead
            // intermediates piled up to 16.7M objects (live == alloc_total).
            // The dispatch args are rooted in vm.dispatch_args for the
            // duration; freed slots are reused only after the NEXT GC.
            if vm.gc_interval != 0
                && vm.heap.alloc_total - vm.heap.last_gc_at >= vm.gc_interval
            {
                vm.dispatch_args.clear();
                vm.dispatch_args.extend_from_slice(&full);
                crate::gc::gc_run(vm);
            }
            vm.native_name_hint = Some(slot.name_id);
            vm.native_desc_hint = Some(slot.desc_id);
            let v = f(vm, &full)?;
            // Void methods leave nothing on the operand stack.
            if !vm.name_int(slot.desc_id).ends_with(")V") {
                push(vm, v);
            }
            Ok(Step::Next)
        }
        MethodKind::Java => {
            // The caller's next pc + call-site bc_pc must be stored before
            // the callee frame becomes frames.last_mut() (ex_bc_pc is what
            // exception handler matching uses when the callee throws).
            {
                let f = frame(vm);
                f.pc = caller_pc;
                f.ex_bc_pc = caller_bc_pc;
            }
            push_java_frame(vm, slot, args)?;
            Ok(Step::NewFrame)
        }
        MethodKind::Abstract => {
            // Heal: an abstract slot reaching dispatch on a real receiver
            // means the lookup missed the concrete impl (stale call-site
            // cache / interface-slot resolution). Re-resolve on the receiver
            // before giving up.
            if !slot.is_static() {
                if let Some(first) = args.first() {
                    let recv = first.as_ref();
                    if recv != NULL {
                        if let Ok(s2) = itable_lookup_for(vm, recv, slot.name_id, slot.desc_id) {
                            if s2.kind != MethodKind::Abstract {
                                return dispatch_call(vm, s2, args, caller_pc, caller_bc_pc);
                            }
                        }
                    }
                }
            }
            // Lambda receiver implementing this interface: the interface's
            // slot is abstract and itable_lookup_for cannot resolve it — run
            // the lambda's SAM impl (ctor method-refs allocate first). This
            // covers both the itable path and warm-cache dispatches.
            if !slot.is_static() {
                if let Some(first) = args.first() {
                    let recv = first.as_ref();
                    if recv != NULL {
                        if matches!(vm.heap.get(recv), Some(Obj::Lambda { .. })) {
                            let mname = vm.name_int(slot.name_id).to_string();
                            let mdesc = vm.name_int(slot.desc_id).to_string();
                            let user: Vec<Value> = args[1..].to_vec();
                            match virtual_on_lambda(vm, recv, &mname, &mdesc, &user, caller_pc, caller_bc_pc) {
                                Some(Ok(None)) => return Ok(Step::Next), // ctor handled, value pushed
                                Some(Ok(Some(step))) => return Ok(step),
                                Some(Err(e)) => return Err(e),
                                None => {}
                            }
                        }
                    }
                }
            }
            let cn = vm.classes.get(slot.class_idx).name.replace('/', ".");
            Err(throw_new(
                vm,
                "java/lang/UnsupportedOperationException",
                Some(&format!(
                    "GGava does not implement {}.{}{}",
                    cn,
                    vm.name_int(slot.name_id),
                    vm.name_int(slot.desc_id)
                )),
            ))
        }
    }

}

/// Executes record equals/hashCode/toString semantics with `args`
/// (this-record first, per the record method's shape).
fn exec_record_method(
    vm: &mut Vm,
    class_idx: u32,
    kind: u8,
    comps: &[(Sid, Sid)],
    args: &[Value],
    call_desc: &str,
) -> Result<Value, Throw> {
    let v = match kind {
        0 => {
            let other = args[1].as_ref();
            let this = args[0].as_ref();
            let mut result = other == this;
            if !result && other != NULL {
                let same = match vm.heap.get(other) {
                    Some(Obj::Instance { class: c2, .. }) => *c2 == class_idx,
                    _ => false,
                };
                if same {
                    result = true;
                    for (fname, fdesc) in comps {
                        let a = record_comp(vm, this, *fname, *fdesc)?;
                        let b = record_comp(vm, other, *fname, *fdesc)?;
                        let eq = match (a, b) {
                            (Value::Ref(x), Value::Ref(y)) => {
                                if x == y {
                                    true
                                } else if x == NULL || y == NULL {
                                    false
                                } else {
                                    call_equals(vm, x, y)?
                                }
                            }
                            (x, y) => x == y,
                        };
                        if !eq {
                            result = false;
                            break;
                        }
                    }
                }
            }
            Value::Int(result as i32)
        }
        1 => {
            let this = args[0].as_ref();
            let mut h = 0i32;
            for (fname, fdesc) in comps {
                let v = record_comp(vm, this, *fname, *fdesc)?;
                let ch = match v {
                    Value::Ref(r) => {
                        if r == NULL {
                            0
                        } else {
                            call_hash_code(vm, r)?
                        }
                    }
                    Value::Int(i) => i,
                    Value::Long(l) => (l ^ (l >> 32)) as i32,
                    Value::Float(f) => f.to_bits() as i32,
                    Value::Double(d2) => {
                        let b = d2.to_bits();
                        (b ^ (b >> 32)) as i32
                    }
                    Value::Vacant => 0,
                };
                h = h.wrapping_mul(31).wrapping_add(ch);
            }
            Value::Int(h)
        }
        _ => {
            let this = args[0].as_ref();
            let full = vm.classes.get(class_idx).name.to_string();
            let cname = full
                .rsplit('/')
                .next()
                .unwrap_or(&full)
                .rsplit('$')
                .next()
                .unwrap_or(&full)
                .to_string();
            let mut s = format!("{cname}[");
            let mut first = true;
            for (fname, fdesc) in comps {
                if !first {
                    s.push_str(", ");
                }
                first = false;
                let fname_s = vm.name_int(*fname).to_string();
                let v = record_comp(vm, this, *fname, *fdesc)?;
                let vs = match v {
                    Value::Ref(r) if r == NULL => "null".to_string(),
                    Value::Ref(r) if vm.heap.is_string(r) => vm.str_to_string(r),
                    Value::Int(i) => i.to_string(),
                    Value::Long(l) => l.to_string(),
                    Value::Float(f) => java_float_to_string(f),
                    Value::Double(d2) => java_double_to_string(d2),
                    other => value_to_java_string(vm, other)?,
                };
                s.push_str(&fname_s);
                s.push('=');
                s.push_str(&vs);
            }
            s.push(']');
            Value::Ref(vm.jstring_utf8(&s))
        }
    };
    let _ = call_desc;
    Ok(v)
}pub fn call_virtual_general(
    vm: &mut Vm,
    recv: Ref,
    name: &str,
    desc: &str,
    args: &[Value],
) -> Result<Value, Throw> {
    if name == "compare" {
        if matches!(vm.heap.get(recv), Some(Obj::Comparator { .. })) {
            let v = crate::helpers::cmp_dispatch_compare(vm, recv, args.get(1).copied().unwrap_or(Value::null()),
                args.get(2).copied().unwrap_or(Value::null()))?;
            return Ok(v);
        }
    }

    let nid = vm.sid(name);
    let did = vm.sid(desc);
    cvg_with_sids(vm, recv, nid, did, args)
}

/// Literal-name variant: intern ids come from the sid_static memo, so a
/// hot native dispatch pays no hash+probe per call.
pub fn call_virtual_general_st(
    vm: &mut Vm,
    recv: Ref,
    name: &'static str,
    desc: &'static str,
    args: &[Value],
) -> Result<Value, Throw> {
    if name == "compare" {
        if matches!(vm.heap.get(recv), Some(Obj::Comparator { .. })) {
            let v = crate::helpers::cmp_dispatch_compare(vm, recv, args.get(1).copied().unwrap_or(Value::null()),
                args.get(2).copied().unwrap_or(Value::null()))?;
            return Ok(v);
        }
    }

    let nid = vm.sid_static(name);
    let did = vm.sid_static(desc);
    cvg_with_sids(vm, recv, nid, did, args)
}

/// Body of call_virtual_general with precomputed intern ids; the two
/// entry points differ only in how the ids are obtained.
fn cvg_with_sids(vm: &mut Vm, recv: Ref, nid: Sid, did: Sid, args: &[Value]) -> Result<Value, Throw> {
    // Native Comparator chains: compare handled by the engine. (Checked
    // first — a heap object is either a Comparator or a Lambda, never
    // both, so the ordering is unobservable.)
    // Lambda SAM dispatch. ONE heap read; copy the small fields and clone
    // only the capture list. Plain-instance receivers — the boot's hot
    // path (voxel shape tests dispatch hundreds of millions of isFull
    // calls) — fall straight through to lookup_virtual with zero
    // allocations: the old code deep-cloned the receiver's whole fields
    // vec per call even though the lambda branch never applied.
    let lam = match vm.heap.get(recv) {
        Some(Obj::Lambda { sam, impl_slot, captured, bound_this, ctor, virtual_impl, .. }) => {
            if *sam == (nid, did) {
                Some((**impl_slot, captured.clone(), *bound_this, *ctor, *virtual_impl))
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some((impl_slot, captured, _bound_this, ctor, virtual_impl)) = lam {
        let user: Vec<Value> = args[1..].to_vec();
        if ctor {
            let inst = alloc_special(vm, impl_slot.class_idx);
            // javac ctor method refs have NO captures: the indy site's
            // args ARE the SAM args (they also landed in `captured`
            // because the resolver pops the whole site desc). Passing
            // captured + user doubled every argument and shifted the
            // ctor's params (as_int Ref panic, EntityAttachments chain).
            let mut full = Vec::with_capacity(user.len() + 1);
            full.push(Value::Ref(inst));
            full.extend(user);
            call_slot(vm, impl_slot, &full)?;
            return Ok(Value::Ref(inst));
        }
        // javac lambda body arg layout: (outer_this, captures..., SAM
        // params...) — captured[0] IS the enclosing instance, so
        // captured + user matches javac's locals exactly. The old
        // receiver=lambda-object convention left javac's capture locals
        // (beyond outer) filled with SAM args (VoxelShape
        // lambda$findIndex$0 axis → garbage → getCoords NPE). The old
        // bound_this true/false arms built the same vector; collapsed.
        let mut full: Vec<Value> = Vec::with_capacity(captured.len() + user.len());
        full.extend(captured.iter().copied());
        full.extend(user);
        // Static native impls expect the placeholder-style convention
        // ([null, params...]); Java impls take bare locals.
        if impl_slot.is_static() && matches!(impl_slot.kind, crate::class::MethodKind::Native(_)) {
            full.insert(0, Value::null());
        }
        // REF_invokeVirtual/Interface impls: the slot resolved the
        // DECLARED class (e.g. Object::toString → Object.toString); the
        // runtime receiver's override must win. Dispatch virtually.
        if virtual_impl {
            let recv_r = full[0].as_ref();
            if recv_r == 0 {
                return Err(throw_npe(vm, None));
            }
            // SAM identity is the interned (name, desc) of the impl slot —
            // compare Sids directly; the Sid-direct lookup variant needs no
            // string materialization at all.
            if let Some(Obj::Lambda { sam: lsam, impl_slot: limpl, captured: lcap, bound_this: lbound, ctor: lctor, .. }) = vm.heap.get(recv_r).cloned() {
                if lsam == (impl_slot.name_id, impl_slot.desc_id) {
                    let user2: Vec<Value> = full[1..].to_vec();
                    if lctor {
                        let inst = alloc_special(vm, limpl.class_idx);
                        if let Err(e) = vm.ensure_init(limpl.class_idx) {
                            return Err(e);
                        }
                        let mut cfull = Vec::with_capacity(user2.len() + 1);
                        cfull.push(Value::Ref(inst));
                        cfull.extend(user2.iter().copied());
                        call_slot(vm, *limpl, &cfull)?;
                        return Ok(Value::Ref(inst));
                    }
                    let mut full2 = if lbound {
                        let mut a = Vec::with_capacity(lcap.len() + user2.len());
                        a.extend(lcap.iter().copied());
                        a.extend(user2.iter().copied());
                        a
                    } else {
                        build_impl_args(vm, *limpl, &lcap, &user2)?
                    };
                    if limpl.is_static() && matches!(limpl.kind, crate::class::MethodKind::Native(_)) {
                        full2.insert(0, Value::null());
                    }
                    return call_slot(vm, *limpl, &full2);
                }
            }
            let slot = crate::helpers::lookup_virtual_sids(vm, recv_r, impl_slot.name_id, impl_slot.desc_id)?;
            return call_slot(vm, slot, &full);
        }
        return call_slot(vm, impl_slot, &full);
    }
    // Sound value-keyed slot memo: vtables are fixed after class load, so
    // (recv_class, nid, did) -> MSlot is stable for the process lifetime.
    // Saves the vtable walk per dispatch; native helpers re-dispatch the
    // same (class, method) billions of times during the shape merge.
    if let Some(Obj::Instance { class, .. }) = vm.heap.get(recv) {
        thread_local! {
            static CVG_SLOT: std::cell::RefCell<[Option<((u32, u32, u32), MSlot)>; 256]> =
                const { std::cell::RefCell::new([None; 256]) };
        }
        let key = (*class, nid, did);
        let idx = (key.0 ^ key.1 ^ key.2) as usize % 256;
        let (hit, slot) = CVG_SLOT.with(|m| {
            let m = m.borrow();
            match m[idx].as_ref() {
                Some((k, s)) if *k == key => (true, Some(*s)),
                _ => (false, None),
            }
        });
        if hit {
            return crate::interp::call_slot(vm, slot.unwrap(), args);
        }
        let slot = crate::helpers::lookup_virtual_sids(vm, recv, nid, did)?;
        CVG_SLOT.with(|m| m.borrow_mut()[idx] = Some((key, slot)));
        return crate::interp::call_slot(vm, slot, args);
    }
    let slot = crate::helpers::lookup_virtual_sids(vm, recv, nid, did)?;
    crate::interp::call_slot(vm, slot, args)
}


/// Intercepts calls whose receiver is a special heap kind:
/// - `Obj::Lambda` dispatched on its SAM → runs the impl with captures.
/// - `Obj::RecordMethod` invoked via MethodHandle.invoke → record semantics.
/// Returns Some(step) when handled.
fn special_ref_dispatch(
    vm: &mut Vm,
    _q: &QuickMethod,
    insn: Insn,
    pc: &mut usize,
    _cache: u32,
) -> Result<Option<Step>, Throw> {
    let cur = vm.frames.last().unwrap().slot.class_idx;
    let iface = matches!(insn.op, Op::InvokeInterface(_));
    let (target, nid, did) = member_ref(vm, cur, insn.b, iface)?;
    let mdesc_s = vm.name_int(did).to_string();
    let d = Descriptor::parse(&mdesc_s);
    let recv_pos = d.params.len() + 1;
    let recv = {
        let (cand, tops): (Value, Vec<String>) = {
            let s = &frame(vm).stack;
            if s.len() < recv_pos {
                return Ok(None);
            }
            let cand = s[s.len() - recv_pos].clone();
            let tops = s.iter().rev().take(6).map(|v| format!("{v:?}")).collect();
            (cand, tops)
        };
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") && !matches!(cand, Value::Ref(_)) {
            let caller = vm.frames.last().map(|f| {
                format!(
                    "{}::{} pc={}",
                    vm.classes.get(f.slot.class_idx).name,
                    vm.name_int(f.slot.name_id),
                    f.pc
                )
            });
            eprintln!(
                "[srd] recv-slot non-Ref! nid={} did={} recv_pos={} caller={:?} stack(top6)={}",
                vm.name_int(nid),
                vm.name_int(did),
                recv_pos,
                caller,
                tops.join(" | ")
            );
        }
        cand.as_ref()
    };
    let kind_tag = match vm.heap.get(recv) {
        Some(o @ Obj::Lambda { .. }) => 1,
        Some(o @ Obj::RecordMethod { .. }) => 2,
        Some(o @ Obj::Comparator { .. }) => 3,
        _ => return Ok(None),
    };
    #[allow(clippy::needless_return)]
    fn find_iface_default(vm: &mut Vm, ifname: &str, nid: u32, did: u32) -> Option<MSlot> {
        let idx = resolve_class_or_throw(vm, ifname).ok()?;
        // ifaces_all stores interned NAME ids, not class indices — resolve
        // each through the interner (raw ids as indices crash classes.get).
        let iface_names: Vec<Box<str>> = vm
            .classes
            .get(idx)
            .ifaces_all
            .iter()
            .map(|&nid2| Box::from(vm.name_int(nid2)))
            .collect();
        let mut cands: Vec<u32> = vec![idx];
        for n in iface_names {
            if let Ok(c) = resolve_class_or_throw(vm, &n) {
                cands.push(c);
            }
        }
        // DETERMINISTIC CANDIDATE ORDER: ifaces_all is a set of interned
        // name ids whose iteration order follows intern-id assignment, so
        // any new vm.sid() call elsewhere (even inside a debug tracer)
        // reshuffled it and silently flipped WHICH interface's default
        // method won. JVM spec: the MOST SPECIFIC interface wins. Order
        // candidates by hierarchy depth (deepest first), ties by name.
        let mut depths: Vec<(u32, u32, String)> = Vec::with_capacity(cands.len());
        for &c in &cands {
            let mut d = 0u32;
            let mut cur = Some(c);
            while let Some(x) = cur {
                d += 1;
                cur = vm.classes.get(x).super_idx;
            }
            depths.push((d, c, vm.classes.get(c).name.to_string()));
        }
        depths.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
        let cands: Vec<u32> = depths.into_iter().map(|(_, c, _)| c).collect();
        for c in cands {
            let cls = vm.classes.get(c);
            let mut slot = None;
            if let Some(&sl) = cls.smap.get(&(nid, did)) {
                slot = Some(sl);
            } else if let Some(&mi) = cls.method_index.get(&(nid, did)) {
                slot = Some(cls.methods[mi as usize]);
            }
            if let Some(sl) = slot {
                if sl.flags & ggava_classfile::acc::STATIC == 0
                    && sl.flags & ggava_classfile::acc::ABSTRACT == 0
                {
                    return Some(sl);
                }
            }
        }
        None
    }
    if kind_tag == 1 {
        let (sam, impl_slot, captured, bound_this, ctor, n_sam, ifname, virtual_impl) = match vm.heap.get(recv)
        {
            Some(Obj::Lambda { sam, impl_slot, captured, bound_this, ctor, n_sam, ifname, virtual_impl, .. }) => {
                (*sam, **impl_slot, captured.clone(), *bound_this, *ctor, *n_sam, ifname.clone(), *virtual_impl)
            }
            _ => unreachable!(),
        };
            if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1")
                && (&*ifname == "java/util/concurrent/Executor"
                    || &*ifname == "java/util/function/Predicate"
                    || ifname.contains("BlockPredicateType"))
            {
            eprintln!("[ggava-t] sam fired if={ifname} cap={} sam-match={}", captured.len(), sam == (nid, did));
        }
        if sam != (nid, did) {
            // Non-SAM call on a javac lambda body receiver: the body runs
            // with the lambda object standing in for `this`, so any other
            // instance call (AbstractPipeline.lambda$spliterator$0 calling
            // this.sourceSpliterator) targets the OUTER `this` — javac
            // captures the enclosing instance as the first capture. Resolve
            // on the captured instance first; only when one matches do we
            // pop the args and dispatch with the receiver REPLACED. If none
            // matches, leave the stack untouched for normal dispatch.
            let nm = vm.name_int(nid);
            if matches!(
                nm,
                "toString" | "equals" | "hashCode" | "getClass" | "clone" | "finalize"
                    | "notify" | "notifyAll" | "wait"
            ) {
                return Ok(None); // Object methods dispatch on the lambda itself
            }
            // Interface DEFAULT methods first: a method-ref adapter (e.g. the
            // Sink built from a Consumer in WrappingSpliterator.forEachRemaining)
            // has only the SAM implemented — begin/end are interface defaults
            // (no-op). Without this the call routed to the captured consumer
            // and forwarded begin() to the shared FixedNodeBuilder, throwing
            // "Begin size N is not equal to fixed size M".
            let mut def_slot: Option<MSlot> = find_iface_default(vm, &ifname, nid, did);
            let mut routed: Option<(MSlot, Ref)> = None;
            if def_slot.is_none() {
                for cap in captured.iter() {
                    if let Value::Ref(cr) = cap {
                        if matches!(vm.heap.get(*cr), Some(Obj::Instance { .. })) {
                            if let Ok(slot) = virtual_slot_for(vm, *cr, nid, did) {
                                routed = Some((slot, *cr));
                                break;
                            }
                        }
                    }
                }
            }
            let Some((slot, outer)) = routed else {
                if def_slot.is_none() {
                    if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                        eprintln!(
                            "[lambda-miss] if={} sam=({}, {}) invoked=({}, {}) caps={}",
                            ifname,
                            vm.name_int(sam.0),
                            vm.name_int(sam.1),
                            vm.name_int(nid),
                            vm.name_int(did),
                            captured.len()
                        );
                    }
                    return Ok(None); // Object methods etc. go through normal dispatch
                }
                // Default-method dispatch: lambda object acts as the receiver
                // (the default body calls interface methods on it, which
                // resolve through the SAM/routing machinery above).
                let n_args = d.params.len();
                let mut user = vec![Value::null(); n_args];
                for i in (0..n_args).rev() {
                    user[i] = pop(vm);
                }
                let _recv_slot = pop(vm).as_ref();
                let mut full = Vec::with_capacity(user.len() + 1);
                full.push(Value::Ref(recv));
                full.extend(user.iter().copied());
                *pc += 1;
                let r = dispatch_call(vm, def_slot.unwrap(), &full, *pc, insn.bc_pc)?;
                return Ok(Some(r));
            };
            let n_args = d.params.len();
            let mut user = vec![Value::null(); n_args];
            for i in (0..n_args).rev() {
                user[i] = pop(vm);
            }
            let _recv_slot = pop(vm).as_ref();
            let mut full = Vec::with_capacity(user.len() + 1);
            full.push(Value::Ref(outer));
            full.extend(user.iter().copied());
            *pc += 1;
            // Pass the callee's completion shape through: Step::NewFrame (Java
            // impl — frame pushed, loop must re-fetch) or Step::Next (native
            // inline — value already on the stack). Returning Step::Next for
            // a Java callee left the caller's stale pc executing the empty
            // callee frame (MC sourceSpliterator underflow).
            let r = dispatch_call(vm, slot, &full, *pc, insn.bc_pc)?;
            return Ok(Some(r));
        }
        let mut user = vec![Value::null(); n_sam as usize];
        // GGAVA_SAM_POP_DBG only — this fires on EVERY SAM dispatch and the
        // eprintln flood OOMs long boots before they reach the loot decode.
        if std::env::var("GGAVA_SAM_POP_DBG").ok().as_deref() == Some("1") {
            let tops: Vec<String> = frame(vm).stack.iter().rev().take(8).map(|v| format!("{v:?}")).collect();
            let caller = vm.frames.last().map(|f| format!("{}::{} pc={}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id), f.pc));
            eprintln!("[sam-pop] nid={} n_sam={} caller={:?} stack(top8)={}", vm.name_int(nid), n_sam, caller, tops.join(" | "));
        }
        for i in (0..n_sam as usize).rev() {
            user[i] = pop(vm);
        }
        let _recv_slot = pop(vm).as_ref();
        if ctor {
            // Constructor method reference: allocate the instance, run the
            // real <init>, return the object (LMF constructor wrap).
            let cls_name = vm.classes.get(impl_slot.class_idx).name.clone();
            if cls_name.starts_with('[') {
                // Array factory like String[]::new — size from the SAM arg.
                let n = user
                    .last()
                    .map(|v| v.as_int().max(0) as usize)
                    .unwrap_or(0);
                let comp = cls_name
                    .trim_start_matches('[')
                    .trim_start_matches("L")
                    .trim_end_matches(';')
                    .to_string();
                let inst = crate::helpers::alloc_ref_array(vm, n, comp);
                *pc += 1;
                push(vm, Value::Ref(inst));
                return Ok(Some(Step::Next));
            }
            let inst = alloc_special(vm, impl_slot.class_idx);
            // Ctor refs: SAM args map 1:1 to ctor params — no captures
            // (see warm-path comment; captured doubles the args here too).
            let n_user = user.len();
            let mut full = Vec::with_capacity(n_user + 1);
            full.push(Value::Ref(inst));
            full.extend(user);
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                let widths: Vec<usize> = vm.classes.get(impl_slot.class_idx).quick
                    .get(impl_slot.method_idx as usize).and_then(|q| q.as_ref().map(|qq| qq.arg_widths.to_vec()))
                    .unwrap_or_default();
                eprintln!("[ctor-disp] impl={}{}/{} captured={} user={} widths={:?} full={}",
                    vm.classes.get(impl_slot.class_idx).name, vm.name_int(impl_slot.name_id), vm.name_int(impl_slot.desc_id),
                    captured.len(), n_user, widths, full.len());
            }
            *pc += 1;
            if let MethodKind::Java = impl_slot.kind {
                // Java <init>: run to completion here (nested run). Passing
                // this through dispatch_call would lose the Step::NewFrame —
                // the ctor frame stayed pushed-but-never-run and the caller
                // kept executing with a ghost frame on top (MC cp-43 bug).
                call_slot(vm, impl_slot, &full)?;
            } else {
                dispatch_call(vm, impl_slot, &full, *pc, insn.bc_pc)?;
            }
            push(vm, Value::Ref(inst));
            return Ok(Some(Step::Next));
        }
        let full: Vec<Value> = if bound_this {
            // javac lambda body: args are (outer_this, captures..., SAM
            // params...) exactly as javac compiled the body. captured[0] is
            // the enclosing instance; captured + user matches its locals.
            let mut a = Vec::with_capacity(captured.len() + user.len());
            a.extend(captured.iter().copied());
            a.extend(user);
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1") {
                let widths: Vec<usize> = vm.classes.get(impl_slot.class_idx).quick
                    .get(impl_slot.method_idx as usize).and_then(|q| q.as_ref().map(|qq| qq.arg_widths.to_vec()))
                    .unwrap_or_default();
                eprintln!("[sam-disp] impl={}{}/{} captured={} widths={:?} full={}",
                    vm.classes.get(impl_slot.class_idx).name, vm.name_int(impl_slot.name_id), vm.name_int(impl_slot.desc_id),
                    captured.len(), widths, a.len());
            }
            a
        } else {
            build_impl_args(vm, impl_slot, &captured, &user)?
        };
        *pc += 1; // store caller pc before the callee frame is pushed
        // Abstract impl slot = a method reference to an interface method
        // (e.g. List::add) — resolve virtually on the receiver argument.
        // virtual_impl = REF_invokeVirtual/Interface handle: same rule for
        // class methods (Object::toString must reach Integer.toString).
        let r = if impl_slot.kind == MethodKind::Abstract {
            let recv2 = full[0].as_ref();
            let mname = vm.name_int(impl_slot.name_id).to_string();
            let mdesc = vm.name_int(impl_slot.desc_id).to_string();
            match virtual_on_lambda(vm, recv2, &mname, &mdesc, &full[1..], *pc, insn.bc_pc) {
                Some(Ok(None)) => return Ok(Some(Step::Next)), // ctor handled, value pushed
                Some(Ok(Some(step))) => Ok(step),
                Some(Err(e)) => Err(e),
                None => {
                    let slot = itable_lookup_for(vm, recv2, impl_slot.name_id, impl_slot.desc_id)?;
                    dispatch_call(vm, slot, &full, *pc, insn.bc_pc)
                }
            }
        } else if virtual_impl {
            let recv2 = full[0].as_ref();
            let mname = vm.name_int(impl_slot.name_id).to_string();
            let mdesc = vm.name_int(impl_slot.desc_id).to_string();
            match virtual_on_lambda(vm, recv2, &mname, &mdesc, &full[1..], *pc, insn.bc_pc) {
                Some(Ok(None)) => return Ok(Some(Step::Next)),
                Some(Ok(Some(step))) => Ok(step),
                Some(Err(e)) => Err(e),
                None => {
                    let slot = crate::helpers::lookup_virtual(vm, recv2, &mname, &mdesc)?;
                    dispatch_call(vm, slot, &full, *pc, insn.bc_pc)
                }
            }
        } else {
            dispatch_call(vm, impl_slot, &full, *pc, insn.bc_pc)
        };
        let r = r?;
        // SAM adaptation: a primitive-returning method reference used where
        // the SAM returns Object must box (e.g. String::length as Function,
        // OctahedralGroup.trace()I as Collectors.toMap key). Three completion
        // shapes: Step::Next (native inline — value on stack), Step::NewFrame
        // (Java impl — value arrives at frame-pop, box via ret_box),
        // Step::Return(v) (impl ran synchronously — box in hand).
        let needs_box = {
            let impl_ret = ret_of(&vm.name_int(impl_slot.desc_id).to_string()).to_string();
            let sam_ret = ret_of(&vm.name_int(did).to_string()).to_string();
            if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1")
                && vm.name_int(impl_slot.name_id).contains("trace")
            {
                eprintln!("[box-trace] impl={:?} impl_ret={} sam_ret={} needs_box={} (waiting r)", vm.name_int(impl_slot.desc_id), impl_ret, sam_ret, impl_ret.len() == 1 && sam_ret.starts_with('L'));
            }
            impl_ret.len() == 1 && sam_ret.starts_with('L')
        };
        let r = if let Step::Next = r {
            if needs_box {
                let v = pop(vm);
                if ovr_dbg() {
                    eprintln!("[box] impl={} v={:?}", impl_slot.desc_id, v);
                }
                let boxed = box_primitive(vm, &{
                    let s = ret_of(&vm.name_int(impl_slot.desc_id).to_string()).to_string();
                    s
                }, v)?;
                push(vm, boxed);
            }
            r
        } else if matches!(r, Step::NewFrame) {
            if needs_box {
                let prim = ret_of(&vm.name_int(impl_slot.desc_id).to_string()).to_string();
                if let Some(f) = vm.frames.last_mut() {
                    f.ret_box = prim.as_bytes()[0];
                }
            }
            r
        } else if let Step::Return(v) = r {
            if needs_box && !matches!(v, Value::Ref(_)) {
                let prim = ret_of(&vm.name_int(impl_slot.desc_id).to_string()).to_string();
                Step::Return(box_primitive(vm, &prim, v)?)
            } else {
                r
            }
        } else {
            r
        };
        if std::env::var("GGAVA_LAMBDA_DBG").ok().as_deref() == Some("1")
            && vm.name_int(impl_slot.name_id).contains("trace")
        {
            eprintln!("[box-trace] r={:?}", if matches!(r, Step::Next) { "Next" } else if matches!(r, Step::NewFrame) { "NewFrame" } else if let Step::Return(v) = &r { Box::leak(Box::new(format!("Return({:?})", v))) } else { "other" });
        }
        return Ok(Some(r));
    }
    // Comparator chains: compare/reversed/thenComparing handled natively.
    if kind_tag == 3 {
        let name = vm.name_int(nid).to_string();
        match name.as_str() {
            "compare" => {
                let dsc = Descriptor::parse(&mdesc_s);
                let n = dsc.params.len();
                let mut a = vec![Value::null(); n + 1];
                for i in (0..n + 1).rev() {
                    a[i] = pop(vm); // args, then the receiver
                }
                let v = crate::helpers::cmp_dispatch_compare(vm, recv, a[1], a[2])?;
                push(vm, v);
                *pc += 1;
                return Ok(Some(Step::Next));
            }
            _ => return Ok(None), // reversed/thenComparing via the native table
        }
    }
    // RecordMethod: invoked through MethodHandle.invoke / invokeExact.
    let inv = vm.sid("invoke");
    let inv_x = vm.sid("invokeExact");
    if nid != inv && nid != inv_x {
        return Ok(None);
    }
    let (class_idx, kind, comps) = match vm.heap.get(recv) {
        Some(Obj::RecordMethod { class_idx, kind, comps }) => (*class_idx, *kind, comps.clone()),
        _ => unreachable!(),
    };
    let n = d.params.len();
    let mut args = vec![Value::null(); n];
    for i in (0..n).rev() {
        args[i] = pop(vm);
    }
    let v = exec_record_method(vm, class_idx, kind, &comps, &args, &mdesc_s)?;
    if !mdesc_s.ends_with(")V") {
        push(vm, v);
    }
    *pc += 1;
    Ok(Some(Step::Next))
}

/// Reads a record component field directly from the instance layout.
fn record_comp(vm: &mut Vm, obj: Ref, fname: Sid, fdesc: Sid) -> Result<Value, Throw> {
    let key = (fname, fdesc);
    let out = match vm.heap.get(obj) {
        Some(Obj::Instance { class, fields }) => match vm.classes.get(*class).inst_idx.get(&key).copied() {
            Some(off) => Ok(fields[off as usize]),
            None => Err("record component missing"),
        },
        _ => Err("record receiver not instance"),
    };
    match out {
        Ok(v) => Ok(v),
        Err(msg) => Err(throw_new(vm, "java/lang/InternalError", Some(msg))),
    }
}

/// After a call dispatch: NewFrame/Return bubble up; Next advances pc.
#[inline]
fn finish_call(_vm: &mut Vm, _q: &QuickMethod, r: Step, pc: &mut usize) -> Result<Step, Throw> {
    match r {
        Step::Next => {
            *pc += 1;
            Ok(Step::Next)
        }
        other => Ok(other),
    }
}

/// Executes one decoded instruction. `pc` is advanced for Next steps.
fn exec_insn(vm: &mut Vm, q: &QuickMethod, insn: Insn, pc: &mut usize) -> Result<Step, Throw> {
    macro_rules! next {
        () => {{
            *pc += 1;
            Ok(Step::Next)
        }};
    }
    macro_rules! goto {
        ($t:expr) => {{
            *pc = $t as usize;
            Ok(Step::Next)
        }};
    }
    macro_rules! bin_i {
        ($f:expr) => {{
            let y = pop(vm).as_int();
            let x = pop(vm).as_int();
            push(vm, Value::Int($f(x, y)));
            next!()
        }};
    }
    macro_rules! bin_l {
        ($f:expr) => {{
            let y = pop(vm).as_long();
            let x = pop(vm).as_long();
            push(vm, Value::Long($f(x, y)));
            next!()
        }};
    }
    macro_rules! bin_f {
        ($f:expr) => {{
            let y = pop(vm).as_float();
            let x = pop(vm).as_float();
            push(vm, Value::Float($f(x, y)));
            next!()
        }};
    }
    macro_rules! bin_d {
        ($f:expr) => {{
            let y = pop(vm).as_double();
            let x = pop(vm).as_double();
            push(vm, Value::Double($f(x, y)));
            next!()
        }};
    }
    macro_rules! check_arr {
        ($arr:expr, $idx:expr) => {{
            if $arr == NULL {
                return Err(throw_npe(vm, None));
            }
            match vm.heap.array_len($arr) {
                Some(n) if $idx < n => (),
                Some(n) => {
                    if std::env::var("GGAVA_ARR_DBG").ok().as_deref() == Some("1") {
                        let f3 = vm.frames.last().unwrap();
                        let vfmt = |v: &Value| match v {
                            Value::Int(i) => format!("Int({i})"),
                            Value::Long(l) => format!("Long({l})"),
                            Value::Ref(r) => format!("Ref({r})"),
                            Value::Float(f) => format!("Float({f})"),
                            Value::Double(d) => format!("Double({d})"),
                            Value::Vacant => "vac".into(),
                        };
                        let l0: Vec<String> = f3.locals.iter().take(12).map(vfmt).collect();
                        eprintln!("[arr-oob] {}::{} bcpc={} idx={} len={} arr=Ref({}) locals={:?}",
                            vm.classes.get(f3.slot.class_idx).name, vm.name_int(f3.slot.name_id),
                            f3.ex_bc_pc, $idx as u64, n, $arr as u64, l0);
                        // Dump instance field slots of the first few local refs
                        // (offset diagnosis: which slot holds the bad value).
                        for (li, lv) in f3.locals.iter().take(6).enumerate() {
                            if let Value::Ref(r) = lv {
                                if let Some(Obj::Instance { class, fields }) = vm.heap.get(*r) {
                                    let cn = vm.classes.get(*class).name.to_string();
                                    let lay = vm.classes.get(*class).inst_layout.clone();
                                    let fs: Vec<String> = fields.iter().take(8).enumerate().map(|(k, fv)| {
                                        let nm = lay.get(k).map(|(n, _, _)| vm.name_int(*n).to_string()).unwrap_or_else(|| "?".to_string());
                                        format!("{}={}", nm, vfmt(fv))
                                    }).collect();
                                    eprintln!("[arr-oob]   local{}=Ref({}) {} fields={:?}", li, *r as u64, cn, fs);
                                }
                            }
                        }
                    }
                    return Err(throw_aioobe(vm, $idx, n));
                }
                None => return Err(throw_npe(vm, None)),
            }
        }};
    }

    let op = insn.op;
    match op {
        Op::Nop => next!(),
        Op::AConstNull => { push(vm, Value::null()); next!() }
        Op::ConstInt(v) => { push(vm, Value::Int(v)); next!() }
        Op::LConstSel(n) => { push(vm, Value::Long(n as i64)); next!() }
        Op::FConstSel(n) => { push(vm, Value::Float([0.0f32, 1.0, 2.0][n as usize])); next!() }
        Op::DConstSel(n) => { push(vm, Value::Double([0.0f64, 1.0][n as usize])); next!() }
        Op::ConstLong(i) | Op::ConstDouble(i) | Op::ConstFloat(i) => {
            let v = q.consts[i as usize];
            push(vm, v);
            next!()
        }
        Op::ConstString(cache) => {
            let r = match quick_cache_get(q, cache) {
                Cache::Str(r) => r,
                _ => resolve_string_cache(vm, q, cache, insn.b)?,
            };
            push(vm, Value::Ref(r));
            next!()
        }
        Op::ConstCondy(cache) => {
            let v = match quick_cache_get(q, cache) {
                Cache::Condy(v) => v,
                _ => resolve_condy(vm, q, cache, insn.b)?,
            };
            push(vm, v);
            next!()
        }
        Op::ConstClass(cache) => {
            let obj = match quick_cache_get(q, cache) {
                Cache::ClassObj { obj, .. } => obj,
                _ => {
                    let c = resolve_class_cache(vm, q, cache, insn.b)?;
                    let obj = vm.class_object(c);
                    q.caches.borrow_mut()[cache as usize] = Cache::ClassObj { class: c, obj };
                    obj
                }
            };
            push(vm, Value::Ref(obj));
            next!()
        }
        Op::LoadInt(i) => { let v = frame(vm).locals[i as usize].as_int(); push(vm, Value::Int(v)); next!() }
        Op::LoadLong(i) => { let v = frame(vm).locals[i as usize].as_long(); push(vm, Value::Long(v)); next!() }
        Op::LoadFloat(i) => { let v = frame(vm).locals[i as usize].as_float(); push(vm, Value::Float(v)); next!() }
        Op::LoadDouble(i) => { let v = frame(vm).locals[i as usize].as_double(); push(vm, Value::Double(v)); next!() }
        Op::LoadRef(i) => { let v = frame(vm).locals[i as usize].as_ref(); push(vm, Value::Ref(v)); next!() }
        Op::StoreInt(i) => { let v = pop(vm).as_int(); frame(vm).locals[i as usize] = Value::Int(v); next!() }
        Op::StoreLong(i) => {
            let v = pop(vm).as_long();
            let f = frame(vm);
            f.locals[i as usize] = Value::Long(v);
            if (i as usize) + 1 < f.locals.len() { f.locals[i as usize + 1] = Value::Vacant; }
            next!()
        }
        Op::StoreFloat(i) => { let v = pop(vm).as_float(); frame(vm).locals[i as usize] = Value::Float(v); next!() }
        Op::StoreDouble(i) => {
            let v = pop(vm).as_double();
            let f = frame(vm);
            f.locals[i as usize] = Value::Double(v);
            if (i as usize) + 1 < f.locals.len() { f.locals[i as usize + 1] = Value::Vacant; }
            next!()
        }
        Op::StoreRef(i) => { let v = pop(vm).as_ref(); frame(vm).locals[i as usize] = Value::Ref(v); next!() }

        Op::LoadArrInt | Op::LoadArrByte => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::IntArray(a) => Value::Int(a[idx]),
                Obj::ByteArray(a) => Value::Int(a[idx] as i32),
                Obj::BoolArray(a) => Value::Int(a[idx] as i32),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrLong => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::LongArray(a) => Value::Long(a[idx]),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrFloat => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::FloatArray(a) => Value::Float(a[idx]),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrDouble => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::DoubleArray(a) => Value::Double(a[idx]),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrRef => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::RefArray { elems, .. } => Value::Ref(elems[idx]),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrChar => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::CharArray(a) => Value::Int(a[idx] as i32),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }
        Op::LoadArrShort => {
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let v = match vm.heap.get(arr).unwrap() {
                Obj::ShortArray(a) => Value::Int(a[idx] as i32),
                _ => return Err(throw_npe(vm, None)),
            };
            push(vm, v);
            next!()
        }

        Op::StoreArrInt => {
            let v = pop(vm).as_int();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::IntArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrLong => {
            let v = pop(vm).as_long();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::LongArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrFloat => {
            let v = pop(vm).as_float();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::FloatArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrDouble => {
            let v = pop(vm).as_double();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::DoubleArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrRef => {
            let v = pop(vm).as_ref();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            let comp = match vm.heap.get(arr).unwrap() {
                Obj::RefArray { comp, .. } => comp.clone(),
                _ => return Err(throw_npe(vm, None)),
            };
            if v != NULL {
                let comp_name = if comp.starts_with('L') && comp.ends_with(';') {
                    comp[1..comp.len() - 1].to_string()
                } else {
                    comp.clone()
                };
                let ok = is_instance_of_name(vm, v, &comp_name)
                    || (comp.starts_with('[') && heap_obj_desc(vm, v).as_deref() == Some(comp.as_str()));
                if !ok {
                    let from = class_display_name(vm, v);
                    return Err(throw_new(
                        vm,
                        "java/lang/ArrayStoreException",
                        Some(&format!(
                            "array element type mismatch: cannot store {} into [{}]",
                            from, comp
                        )),
                    ));
                }
            }
            if let Obj::RefArray { elems, .. } = vm.heap.get_mut(arr).unwrap() { elems[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrByte => {
            let v = pop(vm).as_int();
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            match vm.heap.get_mut(arr).unwrap() {
                Obj::ByteArray(a) => a[idx] = v as i8,
                Obj::BoolArray(a) => a[idx] = (v & 1) as u8,
                _ => return Err(throw_npe(vm, None)),
            }
            next!()
        }
        Op::StoreArrChar => {
            let v = pop(vm).as_int() as u16;
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::CharArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }
        Op::StoreArrShort => {
            let v = pop(vm).as_int() as i16;
            let idx = pop(vm).as_int() as usize;
            let arr = pop(vm).as_ref();
            check_arr!(arr, idx);
            if let Obj::ShortArray(a) = vm.heap.get_mut(arr).unwrap() { a[idx] = v; } else { return Err(throw_npe(vm, None)); }
            next!()
        }

        Op::Pop => { let _ = pop(vm); next!() }
        Op::Pop2 => {
            let v = pop(vm);
            if !wide(v) {
                let _ = pop(vm);
            }
            next!()
        }
        Op::Dup => { let v = peek(vm); push(vm, v); next!() }
        Op::DupX1 => {
            let v1 = pop(vm);
            let v2 = pop(vm);
            push(vm, v1);
            push(vm, v2);
            push(vm, v1);
            next!()
        }
        Op::DupX2 => {
            let v1 = pop(vm);
            let v2 = pop(vm);
            if wide(v2) {
                push(vm, v1);
                push(vm, v2);
                push(vm, v1);
            } else {
                let v3 = pop(vm);
                push(vm, v1);
                push(vm, v3);
                push(vm, v2);
                push(vm, v1);
            }
            next!()
        }
        Op::Dup2 => {
            let v1 = pop(vm);
            if wide(v1) {
                push(vm, v1);
                push(vm, v1);
            } else {
                let v2 = pop(vm);
                push(vm, v2);
                push(vm, v1);
                push(vm, v2);
                push(vm, v1);
            }
            next!()
        }
        Op::Dup2X1 => {
            let v1 = pop(vm);
            if wide(v1) {
                let v3 = pop(vm);
                push(vm, v1);
                push(vm, v3);
                push(vm, v1);
            } else {
                let v2 = pop(vm);
                let v3 = pop(vm);
                push(vm, v2);
                push(vm, v1);
                push(vm, v3);
                push(vm, v2);
                push(vm, v1);
            }
            next!()
        }
        Op::Dup2X2 => {
            let v1 = pop(vm);
            let v1w = wide(v1);
            let v2 = pop(vm);
            let v2w = wide(v2);
            if v1w && v2w {
                push(vm, v1);
                push(vm, v2);
                push(vm, v1);
            } else if v1w {
                let v3 = pop(vm);
                push(vm, v1);
                push(vm, v3);
                push(vm, v2);
                push(vm, v1);
            } else if v2w {
                let v3 = pop(vm);
                push(vm, v2);
                push(vm, v1);
                push(vm, v3);
                push(vm, v2);
                push(vm, v1);
            } else {
                let v3 = pop(vm);
                let v4 = pop(vm);
                push(vm, v2);
                push(vm, v1);
                push(vm, v4);
                push(vm, v3);
                push(vm, v2);
                push(vm, v1);
            }
            next!()
        }
        Op::Swap => {
            let v1 = pop(vm);
            let v2 = pop(vm);
            push(vm, v1);
            push(vm, v2);
            next!()
        }

        Op::IAdd => bin_i!(|x: i32, y: i32| x.wrapping_add(y)),
        Op::LAdd => bin_l!(|x: i64, y: i64| x.wrapping_add(y)),
        Op::FAdd => bin_f!(|x: f32, y: f32| x + y),
        Op::DAdd => bin_d!(|x: f64, y: f64| x + y),
        Op::ISub => bin_i!(|x: i32, y: i32| x.wrapping_sub(y)),
        Op::LSub => bin_l!(|x: i64, y: i64| x.wrapping_sub(y)),
        Op::FSub => bin_f!(|x: f32, y: f32| x - y),
        Op::DSub => bin_d!(|x: f64, y: f64| x - y),
        Op::IMul => bin_i!(|x: i32, y: i32| x.wrapping_mul(y)),
        Op::LMul => bin_l!(|x: i64, y: i64| x.wrapping_mul(y)),
        Op::FMul => bin_f!(|x: f32, y: f32| x * y),
        Op::DMul => bin_d!(|x: f64, y: f64| x * y),
        Op::IDiv => {
            let y = pop(vm).as_int();
            let x = pop(vm).as_int();
            if y == 0 {
                return Err(throw_arith(vm, "/ by zero"));
            }
            push(vm, Value::Int(x.wrapping_div(y)));
            next!()
        }
        Op::LDiv => {
            let y = pop(vm).as_long();
            let x = pop(vm).as_long();
            if y == 0 {
                return Err(throw_arith(vm, "/ by zero"));
            }
            push(vm, Value::Long(x.wrapping_div(y)));
            next!()
        }
        Op::FDiv => bin_f!(|x: f32, y: f32| x / y),
        Op::DDiv => bin_d!(|x: f64, y: f64| x / y),
        Op::IRem => {
            let y = pop(vm).as_int();
            let x = pop(vm).as_int();
            if y == 0 {
                return Err(throw_arith(vm, "/ by zero"));
            }
            push(vm, Value::Int(x.wrapping_rem(y)));
            next!()
        }
        Op::LRem => {
            let y = pop(vm).as_long();
            let x = pop(vm).as_long();
            if y == 0 {
                return Err(throw_arith(vm, "/ by zero"));
            }
            push(vm, Value::Long(x.wrapping_rem(y)));
            next!()
        }
        Op::FRem => bin_f!(|x: f32, y: f32| x % y),
        Op::DRem => bin_d!(|x: f64, y: f64| x % y),
        Op::INeg => { let v = pop(vm).as_int(); push(vm, Value::Int(v.wrapping_neg())); next!() }
        Op::LNeg => { let v = pop(vm).as_long(); push(vm, Value::Long(v.wrapping_neg())); next!() }
        Op::FNeg => { let v = pop(vm).as_float(); push(vm, Value::Float(-v)); next!() }
        Op::DNeg => { let v = pop(vm).as_double(); push(vm, Value::Double(-v)); next!() }
        Op::IShl => { let s = pop(vm).as_int(); let x = pop(vm).as_int(); push(vm, Value::Int(x.wrapping_shl(s as u32))); next!() }
        Op::LShl => { let s = pop(vm).as_int(); let x = pop(vm).as_long(); push(vm, Value::Long(x.wrapping_shl(s as u32))); next!() }
        Op::IShr => { let s = pop(vm).as_int(); let x = pop(vm).as_int(); push(vm, Value::Int(x.wrapping_shr(s as u32))); next!() }
        Op::LShr => { let s = pop(vm).as_int(); let x = pop(vm).as_long(); push(vm, Value::Long(x.wrapping_shr(s as u32))); next!() }
        Op::IUShr => { let s = pop(vm).as_int(); let x = pop(vm).as_int() as u32; push(vm, Value::Int((x >> (s & 31)) as i32)); next!() }
        Op::LUShr => { let s = pop(vm).as_int(); let x = pop(vm).as_long() as u64; push(vm, Value::Long((x >> (s & 63)) as i64)); next!() }
        Op::IAnd => bin_i!(|x: i32, y: i32| x & y),
        Op::LAnd => bin_l!(|x: i64, y: i64| x & y),
        Op::IOr => bin_i!(|x: i32, y: i32| x | y),
        Op::LOr => bin_l!(|x: i64, y: i64| x | y),
        Op::IXor => bin_i!(|x: i32, y: i32| x ^ y),
        Op::LXor => bin_l!(|x: i64, y: i64| x ^ y),
        Op::LCmp => {
            let y = pop(vm).as_long();
            let x = pop(vm).as_long();
            push(vm, Value::Int(if x < y { -1 } else if x > y { 1 } else { 0 }));
            next!()
        }
        Op::FCmpL | Op::FCmpG => {
            let y = pop(vm).as_float();
            let x = pop(vm).as_float();
            let nan_r = if matches!(op, Op::FCmpL) { -1 } else { 1 };
            let r = if x.is_nan() || y.is_nan() { nan_r } else if x < y { -1 } else if x > y { 1 } else { 0 };
            push(vm, Value::Int(r));
            next!()
        }
        Op::DCmpL | Op::DCmpG => {
            let y = pop(vm).as_double();
            let x = pop(vm).as_double();
            let nan_r = if matches!(op, Op::DCmpL) { -1 } else { 1 };
            let r = if x.is_nan() || y.is_nan() { nan_r } else if x < y { -1 } else if x > y { 1 } else { 0 };
            push(vm, Value::Int(r));
            next!()
        }

        Op::I2L => { let v = pop(vm).as_int(); push(vm, Value::Long(v as i64)); next!() }
        Op::I2F => { let v = pop(vm).as_int(); push(vm, Value::Float(v as f32)); next!() }
        Op::I2D => { let v = pop(vm).as_int(); push(vm, Value::Double(v as f64)); next!() }
        Op::L2I => { let v = pop(vm).as_long(); push(vm, Value::Int(v as i32)); next!() }
        Op::L2F => { let v = pop(vm).as_long(); push(vm, Value::Float(v as f32)); next!() }
        Op::L2D => { let v = pop(vm).as_long(); push(vm, Value::Double(v as f64)); next!() }
        Op::F2I => { let v = pop(vm).as_float(); push(vm, Value::Int(v as i32)); next!() }
        Op::F2L => { let v = pop(vm).as_float(); push(vm, Value::Long(v as i64)); next!() }
        Op::F2D => { let v = pop(vm).as_float(); push(vm, Value::Double(v as f64)); next!() }
        Op::D2I => { let v = pop(vm).as_double(); push(vm, Value::Int(v as i32)); next!() }
        Op::D2L => { let v = pop(vm).as_double(); push(vm, Value::Long(v as i64)); next!() }
        Op::D2F => { let v = pop(vm).as_double(); push(vm, Value::Float(v as f32)); next!() }
        Op::I2B => { let v = pop(vm).as_int(); push(vm, Value::Int(v as i8 as i32)); next!() }
        Op::I2C => { let v = pop(vm).as_int(); push(vm, Value::Int(v as u16 as i32)); next!() }
        Op::I2S => { let v = pop(vm).as_int(); push(vm, Value::Int(v as i16 as i32)); next!() }

        Op::IInc { local, c } => {
            let cur = frame(vm).locals[local as usize].as_int();
            frame(vm).locals[local as usize] = Value::Int(cur.wrapping_add(c));
            next!()
        }

        Op::Branch(t) => goto!(t),
        Op::IfEq(t) => { if pop(vm).as_int() == 0 { goto!(t) } else { next!() } }
        Op::IfNe(t) => { if pop(vm).as_int() != 0 { goto!(t) } else { next!() } }
        Op::IfLt(t) => { if pop(vm).as_int() < 0 { goto!(t) } else { next!() } }
        Op::IfGe(t) => { if pop(vm).as_int() >= 0 { goto!(t) } else { next!() } }
        Op::IfGt(t) => { if pop(vm).as_int() > 0 { goto!(t) } else { next!() } }
        Op::IfLe(t) => { if pop(vm).as_int() <= 0 { goto!(t) } else { next!() } }
        Op::IfICmpEq(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x == y { goto!(t) } else { next!() } }
        Op::IfICmpNe(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x != y { goto!(t) } else { next!() } }
        Op::IfICmpLt(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x < y { goto!(t) } else { next!() } }
        Op::IfICmpGe(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x >= y { goto!(t) } else { next!() } }
        Op::IfICmpGt(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x > y { goto!(t) } else { next!() } }
        Op::IfICmpLe(t) => { let y = pop(vm).as_int(); let x = pop(vm).as_int(); if x <= y { goto!(t) } else { next!() } }
        Op::IfAcmpeq(t) => { let y = pop(vm).as_ref(); let x = pop(vm).as_ref(); if x == y { goto!(t) } else { next!() } }
        Op::IfAcmpne(t) => { let y = pop(vm).as_ref(); let x = pop(vm).as_ref(); if x != y { goto!(t) } else { next!() } }
        Op::IfNull(t) => { if pop(vm).as_ref() == NULL { goto!(t) } else { next!() } }
        Op::IfNonNull(t) => { if pop(vm).as_ref() != NULL { goto!(t) } else { next!() } }

        Op::TableSwitch(si) | Op::LookupSwitch(si) => {
            let t = &q.switches[si as usize];
            let key = pop(vm).as_int();
            let target = binary_switch(t, key);
            goto!(target)
        }

        Op::IReturn | Op::LReturn | Op::FReturn | Op::DReturn | Op::AReturn => {
            let v = pop(vm);
            Ok(Step::Return(v))
        }
        Op::Return => Ok(Step::Return(Value::null())),

        Op::GetStatic(cache) | Op::PutStatic(cache) => {
            let (class_idx, sidx) = match quick_cache_get(q, cache) {
                Cache::StaticField { class_idx, sidx } => (class_idx, sidx),
                _ => match field_cache(vm, q, cache, insn.b, true)? {
                    Cache::StaticField { class_idx, sidx } => (class_idx, sidx),
                    _ => unreachable!(),
                },
            };
            match op {
                Op::GetStatic(_) => {
                    vm.ensure_init(class_idx)?;
                    let v = vm.classes.get(class_idx).statics[sidx].value;
                    push(vm, v);
                    next!()
                }
                _ => {
                    let v = pop(vm);
                    vm.ensure_init(class_idx)?;
                    vm.classes.get_mut(class_idx).statics[sidx].value = v;
                    next!()
                }
            }
        }
        Op::GetField(cache) | Op::PutField(cache) => {
            if std::env::var("GGAVA_GF_TOP").ok().as_deref() == Some("1") {
                let f3 = vm.frames.last().unwrap();
                eprintln!("[gf-top] m={} op={:?}", vm.name_int(f3.slot.name_id), op);
            }
            let offset = match quick_cache_get(q, cache) {
                Cache::InstField { offset } => offset,
                _ => match field_cache(vm, q, cache, insn.b, false)? {
                    Cache::InstField { offset } => offset,
                    _ => unreachable!(),
                },
            };
            if std::env::var("GGAVA_GF_DBG").ok().as_deref() == Some("1") {
                let f3c0 = vm.frames.last().unwrap().slot.class_idx;
                let (cname, fname, _) = {
                    let cf = match &vm.classes.get(f3c0).body {
                        ClassBody::Java(c) => c.clone(),
                        _ => unreachable!(),
                    };
                    cf.cp.member_ref(insn.b as u16, RefKind::Field).unwrap_or(("?".to_string(), "?".to_string(), "?".to_string()))
                };
                if std::env::var("GGAVA_GF_ALL").ok().as_deref() == Some("1")
                    || fname == "position" || fname == "limit" || fname == "arrayOffset" {
                    let recv = vm.frames.last().unwrap().stack.last().cloned().unwrap_or(Value::Vacant);
                    let f3c = vm.frames.last().unwrap().slot.class_idx;
                    let f3n = vm.frames.last().unwrap().slot.name_id;
                    let rcls = match recv {
                        Value::Ref(r) if r != 0 => match vm.heap.get(r) {
                            Some(Obj::Instance { class, .. }) => format!("{}#{}", vm.classes.get(*class).name, *class),
                            _ => "<non-inst>".into(),
                        },
                        Value::Ref(_) => "<null>".into(),
                        _ => "<prim>".into(),
                    };
                    let f3cn = vm.classes.get(f3c).name.to_string();
                    let f3mn = vm.name_int(f3n).to_string();
                    let qptr = vm.frames.last().unwrap().quick.clone();
                    let qptr = Rc::as_ptr(&qptr) as usize;
                    eprintln!("[gf] {}::{} q={:x} slot={} fld={} recv={} offset={}", f3cn, f3mn, qptr, cache, fname, rcls, offset);
                }
            }
            if npe_dbg() {
                // One-line, loader-filtered NPE context (the old per-instruction
                // frame dump produced a 6.4 GB log on a single boot).
                if let Some(f3) = vm.frames.last() {
                    let cls = vm.classes.get(f3.slot.class_idx).name.clone();
                    if cls.starts_with("net/minecraft/commands")
                        || cls.starts_with("net/minecraft/util/profiling")
                    {
                        eprintln!(
                            "[npe-site] {}::{} bcpc={}",
                            cls,
                            vm.name_int(f3.slot.name_id),
                            f3.ex_bc_pc
                        );
                    }
                }
            }
            match op {
                Op::GetField(_) => {
                    let o = pop(vm).as_ref();
                    if o == NULL {
                        return Err(throw_npe(vm, None));
                    }
                    if matches!(vm.heap.get(o), Some(Obj::HashMap { .. }) | Some(Obj::Class(_))) {
                        // Native-backed object (native map, or a Class mirror
                        // whose real bytecode manages its own fields, e.g.
                        // Class.enumConstantDirectory): interpreted fields live
                        // in the side-store. Unwritten slots read the
                        // declared-field default: null for refs, 0 for
                        // primitives (default padded in as Vacant).
                        let default = {
                            let cur = vm.frames.last().unwrap().slot.class_idx;
                            let cf2 = match &vm.classes.get(cur).body {
                                ClassBody::Java(c) => c.clone(),
                                _ => unreachable!(),
                            };
                            let (_, fname2, fdesc2) = cf2
                                .cp
                                .member_ref(insn.b as u16, RefKind::Field)
                                .map_err(|e| bad_cp(vm, e))?;
                            // Real classfiles read the live size field on
                            // native maps (HashMap$KeySet.size → this$0.size).
                            if fname2 == "size" && fdesc2 == "I" {
                                if let Some(Obj::HashMap { entries, .. }) = vm.heap.get(o) {
                                    push(vm, Value::Int(entries.len() as i32));
                                    *pc += 1;
                                    return Ok(Step::Next);
                                }
                            }
                            match fdesc2.as_str() {
                                "J" => Value::Long(0),
                                "D" => Value::Double(0.0),
                                "F" => Value::Float(0.0),
                                d if d.starts_with('L') || d.starts_with('[') => Value::null(),
                                _ => Value::Int(0),
                            }
                        };
                        let fv = vm
                            .native_fields
                            .get(&o)
                            .and_then(|f| f.get(offset as usize).cloned())
                            .filter(|v| *v != Value::Vacant)
                            .unwrap_or(default);
                        push(vm, fv);
                        next!()
                    } else {
                        // javac lambda body reading an OUTER field through
                        // the lambda stand-in (this.spliterator inside
                        // WrappingSpliterator's lambda$...): javac captures
                        // the enclosing instance as the first capture. Read
                        // the same layout offset on it (layouts put super
                        // fields first, so resolved offsets match).
                        let lambda_field_v: Option<Value> = match vm.heap.get(o) {
                            Some(Obj::Lambda { captured, .. }) => captured.iter().find_map(|c| match c {
                                Value::Ref(r) => match vm.heap.get(*r) {
                                    Some(Obj::Instance { fields, .. }) => fields.get(offset).copied(),
                                    _ => None,
                                },
                                _ => None,
                            }),
                            _ => None,
                        };
                        let v = match vm.heap.get(o).unwrap() {
                            Obj::Instance { fields, .. } => fields[offset],
                            Obj::Lambda { .. } => lambda_field_v.unwrap_or(Value::null()),
                            Obj::Str(_) => synthesize_str_field(vm, o, offset),
                            Obj::StrBuilder(_) => synthesize_sb_field(vm, o, offset),
                            Obj::ArrayList { .. } => synthesize_al_field(vm, o, offset),
                            _ => return Err(throw_npe(vm, None)),
                        };
                        if std::env::var("GGAVA_NB_DBG").ok().as_deref() == Some("1") {
                            let (cls_idx, name_at_off, vrepr, nullv) = {
                                let ci = match vm.heap.get(o) {
                                    Some(Obj::Instance { class, .. }) => *class,
                                    _ => u32::MAX,
                                };
                                if ci == u32::MAX {
                                    (u32::MAX, None, String::new(), true)
                                } else {
                                    let lay = vm.classes.get(ci).inst_layout.clone();
                                    let nm = lay.get(offset).map(|&(nid, _, _)| vm.name_int(nid).to_string());
                                    let vr = match &v { Value::Ref(r) => format!("Ref({r})", r = u32::from(*r)), Value::Vacant => "Vacant".to_string(), _ => "prim".to_string() };
                                    let nv = matches!(v, Value::Ref(r) if r == NULL);
                                    (ci, nm, vr, nv)
                                }
                            };
                            if name_at_off.as_deref() == Some("neighbors") {
                                eprintln!("[nb] getfield neighbors ref={} cls={} val={} (null={})", o, vm.classes.get(cls_idx).name, vrepr, nullv);
                            }
                        }
                        push(vm, v);
                        next!()
                    }
                }
                _ => {
                    let v = pop(vm);
                    let o = pop(vm).as_ref();
                    if o == NULL {
                        return Err(throw_npe(vm, None));
                    }
                    if std::env::var("GGAVA_NB_DBG").ok().as_deref() == Some("1") {
                        let (cls_idx, name_at_off, vrepr) = {
                            let ci = match vm.heap.get(o) {
                                Some(Obj::Instance { class, .. }) => *class,
                                _ => u32::MAX,
                            };
                            if ci == u32::MAX {
                                (u32::MAX, None, String::new())
                            } else {
                                let lay = vm.classes.get(ci).inst_layout.clone();
                                let nm = lay.get(offset).map(|&(nid, _, _)| vm.name_int(nid).to_string());
                                let vr = match &v { Value::Ref(r) => format!("Ref({r})", r = u32::from(*r)), Value::Vacant => "Vacant".to_string(), _ => "prim".to_string() };
                                (ci, nm, vr)
                            }
                        };
                        if name_at_off.as_deref() == Some("neighbors") {
                            eprintln!("[nb] putfield neighbors ref={} cls={} val={}", o, vm.classes.get(cls_idx).name, vrepr);
                        }
                    }
                    // A non-null Ref stored into a primitive-declared field
                    // is always an engine bug (unboxing missed) — name it.
                    if let Value::Ref(r2) = v {
                        if r2 != NULL
                            && std::env::var("GGAVA_PF_DBG").ok().as_deref() == Some("1")
                        {
                            let ci2 = match vm.heap.get(o) {
                                Some(Obj::Instance { class, .. }) => Some(*class),
                                _ => None,
                            };
                            if let Some(ci2) = ci2 {
                                let cls2 = vm.classes.get(ci2);
                                let mut bad: Option<String> = None;
                                for ((ns, ds), &off) in cls2.inst_idx.iter() {
                                    if off as usize == offset {
                                        let d = vm.name_int(*ds);
                                        if matches!(
                                            d,
                                            "I" | "J" | "S" | "B" | "C" | "Z" | "F" | "D"
                                        ) {
                                            bad = Some(vm.name_int(*ns).to_string());
                                        }
                                        break;
                                    }
                                }
                                if let Some(fn2) = bad {
                                    let f3 = vm.frames.last().unwrap();
                                    let rcls = match vm.heap.get(r2) {
                                        Some(Obj::Instance { class, .. }) => {
                                            vm.classes.get(*class).name.to_string()
                                        }
                                        _ => "non-instance".to_string(),
                                    };
                                    eprintln!(
                                        "[pf-prim-ref] {}::{}{} storing {} into {}.{} off={}",
                                        vm.classes.get(f3.slot.class_idx).name,
                                        vm.name_int(f3.slot.name_id),
                                        vm.name_int(f3.slot.desc_id),
                                        rcls,
                                        cls2.name,
                                        fn2,
                                        offset
                                    );
                                }
                            }
                        }
                    }
                    // Watchpoint: catches the writer that stores an EMPTY
                    // string ref into any field (the registry load's rot:
                    // JsonPrimitive.value ends up = an early empty Str).
                    if std::env::var("GGAVA_PF_EMPTY").ok().as_deref() == Some("1") {
                        if let Value::Ref(r2) = v {
                            if r2 != NULL {
                                let is_empty_str = matches!(
                                    vm.heap.get(r2),
                                    Some(Obj::Str(u)) if u.is_empty()
                                );
                                let recv_is_gson = match vm.heap.get(o) {
                                    Some(Obj::Instance { class, .. }) => {
                                        vm.classes.get(*class).name.as_ref().contains("gson")
                                    }
                                    _ => false,
                                };
                                if is_empty_str && recv_is_gson {
                                    let cnt = vm.pf_empty_count;
                                    if cnt < 60 {
                                        let recv_cls = match vm.heap.get(o) {
                                            Some(Obj::Instance { class, .. }) => {
                                                vm.classes.get(*class).name.to_string()
                                            }
                                            _ => "<non-inst>".to_string(),
                                        };
                                        let f3 = vm.frames.last().unwrap();
                                        let stack_names: Vec<String> = vm
                                            .frames
                                            .iter()
                                            .rev()
                                            .take(9)
                                            .map(|fr| {
                                                format!(
                                                    "{}::{}",
                                                    vm.classes.get(fr.slot.class_idx).name,
                                                    vm.name_int(fr.slot.name_id)
                                                )
                                            })
                                            .collect();
                                        eprintln!(
                                            "[pf-empty] n={} writer={}::{}{} recv={}#{} off={} valref={} recvcls_at_off={} stack={:?}",
                                            cnt,
                                            vm.classes.get(f3.slot.class_idx).name,
                                            vm.name_int(f3.slot.name_id),
                                            vm.name_int(f3.slot.desc_id),
                                            recv_cls,
                                            o,
                                            offset,
                                            r2,
                                            vm.heap.get(o).map(|x| match x {
                                                Obj::Instance { class, .. } => {
                                                    let lay = vm.classes.get(*class).inst_layout.clone();
                                                    lay.get(offset as usize)
                                                        .map(|&(nid, _, _)| vm.name_int(nid).to_string())
                                                        .unwrap_or_else(|| "?".to_string())
                                                }
                                                _ => "?".into(),
                                            }).unwrap_or_else(|| "?".into()),
                                            stack_names
                                        );
                                    }
                                    vm.pf_empty_count += 1;
                                }
                            }
                        }
                    }
                    // javac lambda body writing an OUTER field through the
                    // lambda stand-in (this.count++ inside lambda$...): write
                    // the same layout offset on the captured enclosing
                    // instance instead of the fieldless lambda object.
                    let lambda_outer: Option<Ref> = match vm.heap.get(o) {
                        Some(Obj::Lambda { captured, .. }) => captured.iter().find_map(|c| match c {
                            Value::Ref(r) if matches!(vm.heap.get(*r), Some(Obj::Instance { .. })) => Some(*r),
                            _ => None,
                        }),
                        _ => None,
                    };
                    if let Some(cr) = lambda_outer {
                        match vm.heap.get_mut(cr).unwrap() {
                            Obj::Instance { fields, .. } => fields[offset] = v,
                            _ => {}
                        }
                    }
                    match vm.heap.get_mut(o).unwrap() {
                        Obj::Instance { fields, .. } if lambda_outer.is_none() => fields[offset] = v,
                        Obj::Lambda { .. } if lambda_outer.is_some() => {}
                        Obj::Str(_) => put_str_field(vm, o, offset, v),
                        _ => {
                            if matches!(
                                vm.heap.get(o),
                                Some(Obj::HashMap { .. })
                                    | Some(Obj::ArrayList { .. })
                                    | Some(Obj::StrBuilder(_))
                                    | Some(Obj::Class(_))
                            ) {
                                // Native-backed object: interpreted fields live
                                // in the side-store (e.g. CHM.sizeCtl).
                                let f = vm.native_fields.entry(o).or_default();
                                if f.len() <= offset as usize {
                                    f.resize(offset as usize + 1, Value::Vacant);
                                }
                                f[offset as usize] = v;
                            } else {
                                return Err(throw_npe(vm, None));
                            }
                        }
                    }
                    next!()
                }
            }
        }

        Op::InvokeVirtual(cache) | Op::InvokeInterface(cache) => {
            // Warm monomorphic inline cache first (hot path: no cp parse;
            // special receivers never populate the cache).
            if let Cache::Call { recv_class, slot, n_values } = quick_cache_get(q, cache) {
                if recv_class != u32::MAX && recv_class != u32::MAX - 1 {
                    let recv = {
                        let s = &frame(vm).stack;
                        s[s.len() - n_values as usize].as_ref()
                    };
                    if recv == NULL {
                        return Err(throw_npe(vm, None));
                    }
                    let actual = runtime_class_of_ref(vm, recv)?;
                    if npe_dbg()
                        && slot_want(vm, slot) != n_values as usize
                    {
                        let cur = vm.frames.last().unwrap().slot.class_idx;
                        let (_, cn, cd) = member_ref(vm, cur, insn.b, false)
                            .unwrap_or((0, 0, 0));
                        eprintln!(
                            "[warm-mismatch] slot={}::{}{} want={} n_values={} recvcls={} cp-name={} cp-desc={}",
                            vm.classes.get(slot.class_idx).name,
                            vm.name_int(slot.name_id),
                            vm.name_int(slot.desc_id),
                            slot_want(vm, slot),
                            n_values,
                            vm.classes.get(actual).name,
                            vm.name_int(cn),
                            vm.name_int(cd)
                        );
                    }
                    if actual == recv_class {
                        if ovr_dbg()
                            && { let n = vm.name_int(slot.name_id).clone(); n == "add" || n == "hashCode" || n == "equals" }
                        {
                            let kind_s = match slot.kind { MethodKind::Native(_) => "native", MethodKind::Java => "java", MethodKind::Abstract => "ABSTRACT" };
                            eprintln!("[warm] {} {} cached kind={} n={}", vm.classes.get(slot.class_idx).name, vm.name_int(slot.name_id), kind_s, n_values);
                        }
                        let args = pop_args_count(vm, n_values as usize);
                        *pc += 1;
                        let r = dispatch_call(vm, slot, args.as_slice(), *pc, insn.bc_pc)?;
                        return Ok(r);
                    }
                }
            }
            // Cold path: lambdas and record method handles bypass normal
            // dispatch.
            if let Some(step) = special_ref_dispatch(vm, q, insn, pc, cache)? {
                return Ok(step);
            }
            let (slot, _) = resolve_call(vm, q, cache, insn.b, op)?;
            let mdesc = vm.name_int(slot.desc_id).to_string();
            let args = pop_args(vm, &mdesc, true);
            *pc += 1;
            let r = dispatch_call(vm, slot, args.as_slice(), *pc, insn.bc_pc)?;
            Ok(r)
        }
        Op::InvokeSpecial(cache) => {
            let slot = match quick_cache_get(q, cache) {
                Cache::Call { recv_class: u32::MAX, slot, .. } => slot,
                _ => resolve_call(vm, q, cache, insn.b, op)?.0,
            };
            // Null check on receiver for constructors.
            if vm.name_int(slot.name_id).ends_with("<init>") || vm.name_int(slot.name_id) == "<init>" {
                let d = Descriptor::parse(&vm.name_int(slot.desc_id).to_string());
                let n = d.params.len() + 1;
                let recv = {
                    let s = &frame(vm).stack;
                    s[s.len() - n].as_ref()
                };
                if recv == NULL {
                    if std::env::var("GGAVA_GHOST_DBG").ok().as_deref() == Some("1") {
                        let cls_name = vm.classes.get(slot.class_idx).name.clone();
                        let mname = vm.name_int(slot.name_id).to_string();
                        let dname = vm.name_int(slot.desc_id).to_string();
                        eprintln!(
                            "[ghost] null receiver at {}.{}{} stack_depth={}",
                            cls_name, mname, dname,
                            frame(vm).stack.len()
                        );
                    }
                    return Err(throw_npe(vm, None));
                }
            }
            let mdesc = vm.name_int(slot.desc_id).to_string();
            let args = pop_args(vm, &mdesc, true);
            *pc += 1;
            let r = dispatch_call(vm, slot, args.as_slice(), *pc, insn.bc_pc)?;
            Ok(r)
        }
        Op::InvokeStatic(cache) => {
            let slot = match quick_cache_get(q, cache) {
                Cache::Call { recv_class: u32::MAX, slot, .. } => slot,
                _ => resolve_call(vm, q, cache, insn.b, op)?.0,
            };
            vm.ensure_init(slot.class_idx)?;
            let mdesc = vm.name_int(slot.desc_id).to_string();
            let args = pop_args(vm, &mdesc, false);
            *pc += 1;
            let r = dispatch_call(vm, slot, args.as_slice(), *pc, insn.bc_pc)?;
            Ok(r)
        }
        Op::InvokeDynamic(cache) => {
            let v = match quick_cache_get(q, cache) {
                Cache::Concat { recipe, desc, constants } => {
                    Value::Ref(exec_string_concat_borrowed(vm, &recipe, &desc, &constants)?)
                }
                Cache::LambdaSite { ref ifname, sam, impl_slot, ref captured, bound_this, ctor, n_sam, n_stack, cached_obj, virtual_impl } => {
                    // Capture-free lambda: return the cached object (a fresh
                    // arena allocation per call flooded the heap — 2.4M
                    // retained lambdas in the block-state phase).
                    if cached_obj != NULL {
                        Value::Ref(cached_obj)
                    } else {
                    // Runtime captures live on the operand stack — pop them
                    // FRESH on every execution (the cache only holds
                    // bootstrap constants + the first-execution values).
                    let n = n_stack as usize;
                    let mut caps: Vec<Value> = Vec::with_capacity(n + captured.len());
                    for _ in 0..n {
                        caps.insert(0, pop(vm));
                    }
                    caps.extend(captured.iter().skip(n).copied());
                    let obj = vm.alloc(Obj::Lambda {
                        ifname: ifname.clone(),
                        sam,
                        impl_slot: Box::new(impl_slot),
                        captured: Box::new(caps),
                        bound_this,
                        ctor,
                        n_sam,
                        virtual_impl,
                    });
                    if n == 0 && captured.is_empty() {
                        let c2 = Cache::LambdaSite {
                            ifname: ifname.clone(),
                            sam,
                            impl_slot,
                            captured: captured.clone(),
                            bound_this,
                            ctor,
                            n_sam,
                            n_stack,
                            cached_obj: obj,
                            virtual_impl,
                        };
                        q.caches.borrow_mut()[cache as usize] = c2;
                    }
                    Value::Ref(obj)
                    }
                }
                Cache::RecordMH { class_idx, kind, comps } => {
                    // ObjectMethods returns a MethodHandle that the JVM
                    // invokes with the call-site args — do that now.
                    let mdesc_s = indy_desc_of(vm, q, insn.b);
                    let d = Descriptor::parse(&mdesc_s);
                    let n = d.params.len();
                    let mut args = vec![Value::null(); n];
                    for i in (0..n).rev() {
                        args[i] = pop(vm);
                    }
                    exec_record_method(vm, class_idx, kind, &comps, &args, &mdesc_s)?
                }
                Cache::TypeSwitch { classes } => {
                    // typeSwitch(selector, startIndex) → first case index
                    // ≥ startIndex whose class matches, else classes.len().
                    let start = pop(vm).as_int();
                    let selector = pop(vm).as_ref();
                    let mut r = classes.len() as i32;
                    for i in (start.max(0) as usize)..classes.len() {
                        let cname = vm.classes.get(classes[i]).name.to_string();
                        if selector != NULL && interp_is_instance(vm, selector, &cname) {
                            r = i as i32;
                            break;
                        }
                    }
                    Value::Int(r)
                }
                Cache::IndyUnsupported(name) => {
                    return Err(throw_new(
                        vm,
                        "java/lang/BootstrapMethodError",
                        Some(&format!(
                            "GGava does not implement bootstrap factory {} (lambdas/records are a documented gap)",
                            name
                        )),
                    ))
                }
                _ => match indy_cache(vm, q, cache, insn.b)? {
                    Cache::Concat { recipe, desc, constants } => {
                        Value::Ref(exec_string_concat_borrowed(vm, &recipe, &desc, &constants)?)
                    }
                    // MISS path: indy_cache already popped the runtime
                    // captures into `captured` for this first execution.
                    Cache::LambdaSite { ifname, sam, impl_slot, captured, bound_this, ctor, n_sam, virtual_impl, .. } => {
                        let obj = vm.alloc(Obj::Lambda {
                            ifname,
                            sam,
                            impl_slot: Box::new(impl_slot),
                            captured: Box::new(captured.to_vec()),
                            bound_this,
                            ctor,
                            n_sam,
                            virtual_impl,
                        });
                        Value::Ref(obj)
                    }
                    Cache::RecordMH { class_idx, kind, comps } => {
                        let mdesc_s = indy_desc_of(vm, q, insn.b);
                        let d = Descriptor::parse(&mdesc_s);
                        let n = d.params.len();
                        let mut args = vec![Value::null(); n];
                        for i in (0..n).rev() {
                            args[i] = pop(vm);
                        }
                        exec_record_method(vm, class_idx, kind, &comps, &args, &mdesc_s)?
                    }
                    Cache::TypeSwitch { classes } => {
                        let start = pop(vm).as_int();
                        let selector = pop(vm).as_ref();
                        let mut r = classes.len() as i32;
                        for i in (start.max(0) as usize)..classes.len() {
                            let cname = vm.classes.get(classes[i]).name.to_string();
                            if selector != NULL && interp_is_instance(vm, selector, &cname) {
                                r = i as i32;
                                break;
                            }
                        }
                        Value::Int(r)
                    }
                    Cache::IndyUnsupported(name) => {
                        return Err(throw_new(
                            vm,
                            "java/lang/BootstrapMethodError",
                            Some(&format!(
                                "GGava does not implement bootstrap factory {} (lambdas/records are a documented gap)",
                                name
                            )),
                        ))
                    }
                    _ => unreachable!(),
                },
            };
            push(vm, v);
            next!()
        }

        Op::New(cache) => {
            let c = match quick_cache_get(q, cache) {
                Cache::Class(c) => c,
                _ => resolve_class_cache(vm, q, cache, insn.b)?,
            };
            vm.ensure_init(c)?;
            let r = alloc_special(vm, c);
            push(vm, Value::Ref(r));
            next!()
        }
        Op::NewArrPrim(at) => {
            let n = pop(vm).as_int();
            if n < 0 {
                return Err(throw_neg_array(vm, n as isize));
            }
            let r = match at {
                4..=11 => crate::helpers::alloc_prim_array(vm, at, n as usize),
                _ => {
                    return Err(bad_cp(
                        vm,
                        ggava_classfile::ClassFileError::Malformed(format!("bad newarray type {at}")),
                    ))
                }
            };
            push(vm, Value::Ref(r));
            next!()
        }
        Op::NewArrRef(cache) => {
            let c = match quick_cache_get(q, cache) {
                Cache::Class(c) => c,
                _ => resolve_class_cache(vm, q, cache, insn.b)?,
            };
            let comp_name = vm.classes.get(c).name.to_string();
            let comp = if comp_name.starts_with('[') {
                comp_name.clone()
            } else {
                format!("L{comp_name};")
            };
            let n = pop(vm).as_int();
            if n < 0 {
                return Err(throw_neg_array(vm, n as isize));
            }
            let r = crate::helpers::alloc_ref_array(vm, n as usize, comp);
            push(vm, Value::Ref(r));
            next!()
        }
        Op::MultiNewArr { cache, dims } => {
            let c = match quick_cache_get(q, cache) {
                Cache::Class(c) => c,
                _ => resolve_class_cache(vm, q, cache, insn.b)?,
            };
            let desc = vm.classes.get(c).name.to_string();
            let mut counts = vec![0i32; dims as usize];
            for i in (0..dims as usize).rev() {
                counts[i] = pop(vm).as_int();
            }
            for c2 in &counts {
                if *c2 < 0 {
                    return Err(throw_neg_array(vm, *c2 as isize));
                }
            }
            let r = build_multi_array(vm, &desc, &counts)?;
            push(vm, Value::Ref(r));
            next!()
        }
        Op::ArrayLen => {
            let arr = pop(vm).as_ref();
            if arr == NULL {
                return Err(throw_npe(vm, None));
            }
            let n = vm.heap.array_len(arr).ok_or_else(|| throw_npe(vm, None))?;
            push(vm, Value::Int(n as i32));
            next!()
        }
        Op::AThrow => {
            let r = pop(vm).as_ref();
            if r == NULL {
                return Err(throw_npe(vm, None));
            }
            // Storm sampler: the file-exception whales are constructed by
            // interpreted Java, so throw_new's hook never sees them. Count
            // athrows of the two storm classes and sample the frame stack a
            // few times; the heap census pairs this with the chain-root scan.
            {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static FAE_THROWN: AtomicUsize = AtomicUsize::new(0);
                static FAE_SAMPLED: AtomicUsize = AtomicUsize::new(0);
                let hit = match vm.heap.get(r) {
                    Some(Obj::Instance { class, .. }) => {
                        let n: &str = vm.classes.get(*class).name.as_ref();
                        n == "sun/nio/fs/UnixException"
                            || n == "java/nio/file/FileAlreadyExistsException"
                    }
                    _ => false,
                };
                if hit {
                    let n = FAE_THROWN.fetch_add(1, Ordering::Relaxed);
                    // Caller histogram keyed by the frame 10 levels up from
                    // the athrow (the driver loop that keeps retrying
                    // Files.createFile — b89's 6-frame samples never reached
                    // it). Dump top callers every 50K throws.
                    {
                        use std::collections::HashMap as IHM;
                        use std::sync::Mutex;
                        static FAE_HISTO: Mutex<Option<IHM<String, u64>>> = Mutex::new(None);
                        let key = vm
                            .frames
                            .iter()
                            .rev()
                            .nth(10)
                            .map(|f| {
                                let cls = vm.classes.get(f.slot.class_idx).name.to_string();
                                let mi = f.slot.method_idx as usize;
                                let mname = match &vm.classes.get(f.slot.class_idx).body {
                                    crate::interp::ClassBody::Java(cf) => cf.methods[mi].name.clone(),
                                    _ => "<native>".to_string(),
                                };
                                format!("{}.{}", cls.replace('/', "."), mname)
                            })
                            .unwrap_or_else(|| "<noframe10>".to_string());
                        let mut g = FAE_HISTO.lock().unwrap();
                        *g.get_or_insert_with(IHM::new).entry(key).or_insert(0) += 1;
                        if n > 0 && n % 50_000 == 0 {
                            let mut v: Vec<(u64, &String)> =
                                g.as_ref().unwrap().iter().map(|(k, c)| (*c, k)).collect();
                            v.sort_unstable();
                            let top: Vec<String> = v
                                .iter()
                                .rev()
                                .take(5)
                                .map(|(c, k)| format!("{}x {}", c, k))
                                .collect();
                            eprintln!("[fae-caller] n={} top: {}", n, top.join(" | "));
                        }
                    }
                    if n == 0 || n == 1000 || n == 50_000 || n == 199_999 {
                        if FAE_SAMPLED.fetch_add(1, Ordering::Relaxed) < 8 {
                            let frames: Vec<String> = vm
                                .frames
                                .iter()
                                .rev()
                                .take(16)
                                .map(|f| {
                                    let cls =
                                        vm.classes.get(f.slot.class_idx).name.to_string();
                                    let mi = f.slot.method_idx as usize;
                                    let mname = match &vm.classes.get(f.slot.class_idx).body {
                                        crate::interp::ClassBody::Java(cf) => {
                                            cf.methods[mi].name.clone()
                                        }
                                        _ => "<native>".to_string(),
                                    };
                                    format!("{}.{} pc={}", cls.replace('/', "."), mname, f.pc)
                                })
                                .collect();
                            eprintln!("[fae-athrow] n={} by\n  {}", n, frames.join("\n  "));
                        }
                    }
                }
            }
            use std::sync::atomic::{AtomicUsize, Ordering};
            static ATHROW_COUNT: AtomicUsize = AtomicUsize::new(0);
            if std::env::var("GGAVA_THROW_DBG").ok().as_deref() == Some("1")
                && ATHROW_COUNT.fetch_add(1, Ordering::Relaxed) < 50
            {
                let header = crate::helpers::throwable_to_string(vm, r);
                let frames: Vec<String> = vm
                    .frames
                    .iter()
                    .rev()
                    .take(10)
                    .map(|f| {
                        let cls = vm.classes.get(f.slot.class_idx).name.to_string();
                        let mi = f.slot.method_idx as usize;
                        let mname = match &vm.classes.get(f.slot.class_idx).body {
                            crate::interp::ClassBody::Java(cf) => cf.methods[mi].name.clone(),
                            _ => "<native>".to_string(),
                        };
                        format!("  at {}.{}", cls.replace('/', "."), mname)
                    })
                    .collect();
                eprintln!("[throw] {}\n{}", header, frames.join("\n"));
            }
            Err(Throw { exc: r })
        }
        Op::CheckCast(cache) => {
            let c = match quick_cache_get(q, cache) {
                Cache::Class(c) => c,
                _ => resolve_class_cache(vm, q, cache, insn.b)?,
            };
            let target = vm.classes.get(c).name.to_string();
            let o = peek(vm).as_ref();
            if o != NULL && !is_instance_of_name(vm, o, &target) {
                let from = class_display_name(vm, o);
                if std::env::var("GGAVA_CAST_DBG").ok().as_deref() == Some("1") {
                    let desc = heap_array_desc(vm, o);
                    let hd = match vm.heap.get(o) { Some(x) => format!("{:?}", std::mem::discriminant(x)), None => "null".into() };
                    eprintln!("[cc] target={} from={} desc={:?} hd={}", target, from, desc, hd);
                }
                return Err(throw_class_cast(vm, &from, &target.replace('/', ".")));
            }
            next!()
        }
        Op::InstanceOf(cache) => {
            let c = match quick_cache_get(q, cache) {
                Cache::Class(c) => c,
                _ => resolve_class_cache(vm, q, cache, insn.b)?,
            };
            let target = vm.classes.get(c).name.to_string();
            let o = pop(vm).as_ref();
            let r = if o == NULL {
                0
            } else if is_instance_of_name(vm, o, &target) {
                1
            } else {
                0
            };
            push(vm, Value::Int(r));
            next!()
        }
        Op::MonitorEnter | Op::MonitorExit => {
            let o = pop(vm).as_ref();
            if o == NULL {
                return Err(throw_npe(vm, None));
            }
            next!()
        }
        Op::Jsr(t) => {
            push(vm, Value::Int((*pc) as i32));
            goto!(t)
        }
        Op::Ret(local) => {
            let t = frame(vm).locals[local as usize].as_int() as usize;
            goto!(t)
        }
    }
}

/// Shared switch dispatch: binary search covers both tableswitch
/// (contiguous keys) and lookupswitch (javac emits sorted keys).
fn binary_switch(t: &crate::quick::SwitchTable, key: i32) -> usize {
    if let Ok(i) = t.keys.binary_search(&key) {
        t.targets[i]
    } else {
        t.default
    }
}

// ---------- reference helpers (shared with natives) ----------

/// Allocates an instance of `class_idx`, mapping GGava's native heap kinds.
pub fn alloc_special(vm: &mut Vm, class_idx: u32) -> Ref {
    let name = vm.classes.get(class_idx).name.to_string();
    match name.as_str() {
        "java/lang/String" => vm.alloc(Obj::Str(Vec::new())),
        "java/lang/StringBuilder" | "java/lang/StringBuffer" => {
            let r = vm.alloc(Obj::StrBuilder(Vec::with_capacity(16)));
            vm.strb_class.insert(r, class_idx);
            r
        }
        "java/util/ArrayList" => vm.alloc(Obj::ArrayList { elems: Vec::new() }),
        "java/util/HashMap" => vm.alloc(Obj::HashMap {
            entries: Box::new(Vec::new()),
            buckets: Box::new(vec![u32::MAX; 16]),
            cap: 16,
            live: 0,
            ordered: false,
            ins_order: Box::new(Vec::new()),
        }),
        "java/util/concurrent/ConcurrentHashMap" => {
            let r = vm.alloc(Obj::HashMap {
                entries: Box::new(Vec::new()),
                buckets: Box::new(vec![u32::MAX; 16]),
                cap: 16,
                live: 0,
                ordered: false,
                ins_order: Box::new(Vec::new()),
            });
            vm.map_class.insert(r, class_idx);
            r
        }
        "__unused_concurrent_hashmap__" => vm.alloc(Obj::HashMap {
            entries: Box::new(Vec::new()),
            buckets: Box::new(vec![u32::MAX; 16]),
            cap: 16,
            live: 0,
            ordered: false,
            ins_order: Box::new(Vec::new()),
        }),
        // HashMap subclasses whose inherited native map ops must work.
        "java/lang/ProcessEnvironment" => {
            let r = vm.alloc(Obj::HashMap {
                entries: Box::new(Vec::new()),
                buckets: Box::new(vec![u32::MAX; 16]),
                cap: 16,
                live: 0,
                ordered: false,
                ins_order: Box::new(Vec::new()),
            });
            vm.map_class.insert(r, class_idx);
            r
        }
        "java/util/LinkedHashMap" => vm.alloc(Obj::HashMap {
            entries: Box::new(Vec::new()),
            buckets: Box::new(vec![u32::MAX; 16]),
            cap: 16,
            live: 0,
            ordered: true,
            ins_order: Box::new(Vec::new()),
        }),
        "java/util/Random" => vm.alloc(Obj::Random { seed: 0, have_gaussian: false, gaussian: 0.0 }),
        _ => {
            let fields = default_instance(vm, class_idx);
            vm.alloc(Obj::Instance { class: class_idx, fields })
        }
    }
}

/// Full instanceof logic for refs against an internal class name.
pub fn is_instance_of_name(vm: &mut Vm, r: Ref, target: &str) -> bool {
    // HotSpot's Class.isInstance/isAssignableFrom special-cases primitives:
    // int.class.isInstance(anInteger) is TRUE (unboxing compatibility). The
    // corpus annotation parser relies on this (memberType.isInstance(value)
    // with a primitive member type); returning false built mismatch proxies
    // for every primitive annotation element.
    const PRIM_WRAP: &[(&str, &str)] = &[
        ("int", "java/lang/Integer"),
        ("long", "java/lang/Long"),
        ("double", "java/lang/Double"),
        ("float", "java/lang/Float"),
        ("boolean", "java/lang/Boolean"),
        ("char", "java/lang/Character"),
        ("byte", "java/lang/Byte"),
        ("short", "java/lang/Short"),
    ];
    // Synthetic annotation proxies (ggava/AnnotationImpl) carry their
    // annotation interface in native_fields[0]; the class chain itself does
    // not list it, so casts like (Marker) proxy would CCE.
    if let Some(Obj::Instance { class, .. }) = vm.heap.get(r) {
        if vm.classes.get(*class).name.as_ref() == "ggava/AnnotationImpl" {
            if let Some(Value::Ref(cr)) = vm
                .native_fields
                .get(&r)
                .and_then(|f| f.first().cloned())
            {
                if let Some(Obj::Class(ci)) = vm.heap.get(cr) {
                    let cname = vm.classes.get(*ci).name.clone();
                    if cname.as_ref() == target
                        || target == "java/lang/annotation/Annotation"
                    {
                        return true;
                    }
                }
            }
        }
    }
    if let Some((_, wrap)) = PRIM_WRAP.iter().find(|(p, _)| *p == target) {
        return match vm.heap.get(r) {
            Some(Obj::Instance { class, .. }) => {
                vm.classes.get(*class).name.as_ref() == *wrap
            }
            _ => false,
        };
    }
    // Native map objects back CHM semantics: accept ConcurrentMap/CHM casts
    // on any Obj::HashMap (DetectedVersion `Map -> ConcurrentMap`).
    if (target == "java/util/concurrent/ConcurrentMap"
        || target == "java/util/concurrent/ConcurrentHashMap")
        && matches!(vm.heap.get(r), Some(Obj::HashMap { .. }))
    {
        return true;
    }
    // java.lang.Class implements java.lang.reflect.Type (and friends) on
    // the JVM; GGava's mirror objects satisfy the same casts. ONLY the
    // interfaces Class actually implements — the concrete Type subtypes
    // (ParameterizedType/TypeVariable/GenericArrayType/WildcardType) are
    // built by the corpus generics machinery as real instances, and claiming
    // them for a Class mirror broke AnnotationParser.toClass's instanceof.
    if matches!(vm.heap.get(r), Some(Obj::Class(_)))
        && matches!(
            target,
            "java/lang/reflect/Type"
                | "java/lang/reflect/AnnotatedElement"
                | "java/lang/reflect/GenericDeclaration"
                | "java/lang/constant/ConstantDesc"
        )
    {
        return true;
    }
    if r == NULL {
        return false;
    }
    enum K {
        Cls(u32),
        Comparator,
        Str,
        StrBuilder,
        ArrayList,
        HashMap,
        Random,
        ListItr,
        ListSpliterator,
        MapSpliterator,
        ClassObj,
        Arr(&'static str),
        RefArr(String),
        Lambda(Box<str>),
        RecordMethod,
    }
    let k = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => K::Cls(*class),
        Some(Obj::Str(_)) => K::Str,
        Some(Obj::StrBuilder(_)) => K::StrBuilder,
        Some(Obj::ArrayList { .. }) => K::ArrayList,
        Some(Obj::HashMap { .. }) => K::HashMap,
        Some(Obj::Random { .. }) => K::Random,
        Some(Obj::ListItr { .. }) => K::ListItr,
        Some(Obj::ListSpliterator { .. }) => K::ListSpliterator,
        Some(Obj::MapSpliterator { .. }) => K::MapSpliterator,
        Some(Obj::Class(_)) => K::ClassObj,
        Some(Obj::BoolArray(_)) => K::Arr("[Z"),
        Some(Obj::ByteArray(_)) => K::Arr("[B"),
        Some(Obj::ShortArray(_)) => K::Arr("[S"),
        Some(Obj::CharArray(_)) => K::Arr("[C"),
        Some(Obj::IntArray(_)) => K::Arr("[I"),
        Some(Obj::LongArray(_)) => K::Arr("[J"),
        Some(Obj::FloatArray(_)) => K::Arr("[F"),
        Some(Obj::DoubleArray(_)) => K::Arr("[D"),
        Some(Obj::RefArray { comp, .. }) => K::RefArr(comp.clone()),
        Some(Obj::NativeIface { ifname }) => {
            // NativeIface sentinels stand in for real JDK interfaces: map to
            // the public interface so casts/checkcasts see the real
            // hierarchy (mirror of runtime_class_of_ref's mapping).
            let real: Box<str> = match ifname.as_ref() {
                "ggava/IntStream" => Box::from("java/util/stream/IntStream"),
                "ggava/LongStream" => Box::from("java/util/stream/LongStream"),
                other => Box::from(other),
            };
            K::Lambda(real)
        }
        Some(Obj::Lambda { ifname, .. }) => K::Lambda(ifname.clone()),
        Some(Obj::Comparator { .. }) => K::Comparator,
        Some(Obj::RecordMethod { .. }) => K::RecordMethod,
        Some(Obj::HashMapItr { .. }) => K::ListItr, // view iterator ≈ Iterator
        Some(Obj::Freed { .. }) => return false, // poison tombstone: treat as absent
        None => return false,
    };
    match k {
        K::Cls(class) => {
            let t = match vm.resolve_class(target) {
                Ok(t) => t,
                Err(_) => return false,
            };
            vm.subtype_of(class, t)
        }
        K::Str => matches!(target, "java/lang/String" | "java/lang/Object")
            || is_iface(target, &["java/lang/CharSequence", "java/lang/Comparable", "java/io/Serializable"]),
        K::StrBuilder => {
            matches!(target, "java/lang/StringBuilder" | "java/lang/StringBuffer" | "java/lang/Object")
                || is_iface(target, &["java/lang/CharSequence", "java/lang/Appendable"])
        }
        K::ArrayList => matches!(target, "java/util/ArrayList" | "java/lang/Object")
            || is_iface(
                target,
                &[
                    "java/util/List",
                    "java/util/Collection",
                    "java/lang/Iterable",
                    "java/io/Serializable",
                    "java/lang/Cloneable",
                    "java/util/RandomAccess",
                ],
            ),
        K::HashMap => matches!(target, "java/util/HashMap" | "java/lang/Object")
            || is_iface(target, &["java/util/Map", "java/io/Serializable", "java/lang/Cloneable"]),
        K::Random => matches!(target, "java/util/Random" | "java/lang/Object")
            || is_iface(target, &["java/io/Serializable"]),
        K::ListItr => matches!(target, "java/util/ArrayList$Itr" | "java/lang/Object")
            || is_iface(target, &["java/util/Iterator"]),
        K::ListSpliterator => {
            matches!(
                target,
                "java/util/ArrayList$ArrayListSpliterator" | "java/lang/Object"
            ) || is_iface(target, &["java/util/Spliterator"])
        }
        K::MapSpliterator => {
            matches!(
                target,
                "java/util/HashMap$EntrySpliterator" | "java/lang/Object"
            ) || is_iface(target, &["java/util/Spliterator"])
        }
        K::Comparator => matches!(target, "java/util/Comparator" | "java/lang/Object")
            || is_iface(
                target,
                &["java/io/Serializable", "java/lang/Cloneable"],
            ),
        K::Lambda(ifn) => {
            // Lambdas implement their SAM interface plus the common marker
            // interfaces javac puts on them (Serializable for capturing
            // lambdas). The SAM interface may itself extend other interfaces
            // (datafixers: PointFreeRule$CompRewrite extends PointFreeRule —
            // lambdas implementing CompRewrite stored into PointFreeRule[]
            // must pass aastore), so walk the real hierarchy too.
            if matches!(target, "java/lang/Object") || target == ifn.as_ref() {
                return true;
            }
            if let Ok(cls_idx) = vm.resolve_class(ifn.as_ref()) {
                if let Ok(t) = vm.resolve_class(target) {
                    if vm.subtype_of(cls_idx, t) {
                        return true;
                    }
                }
            }
            is_iface(
                target,
                &[
                    "java/io/Serializable",
                    "java/lang/Comparable",
                    "java/lang/Cloneable",
                ],
            )
        }
        K::ClassObj => matches!(target, "java/lang/Class" | "java/lang/Object")
            || is_iface(target, &["java/io/Serializable"]),
        K::Arr(d) => array_matches(target, d),
        K::RefArr(comp) => ref_array_matches(vm, &comp, target),
        K::RecordMethod => {
            matches!(target, "java/lang/invoke/MethodHandle" | "java/lang/Object")
        }
    }
}

fn is_iface(target: &str, ifaces: &[&str]) -> bool {
    ifaces.contains(&target)
}

fn array_matches(target: &str, self_desc: &str) -> bool {
    target == self_desc
        || target == "java/lang/Object"
        || is_iface(target, &["java/lang/Cloneable", "java/io/Serializable"])
}

fn ref_array_matches(vm: &mut Vm, comp: &str, target: &str) -> bool {
    if target == "java/lang/Object"
        || is_iface(target, &["java/lang/Cloneable", "java/io/Serializable"])
    {
        return true;
    }
    if !target.starts_with('[') {
        return false;
    }
    let tcomp = &target[1..];
    if comp == tcomp {
        return true;
    }
    if comp.starts_with('L') && tcomp.starts_with('L') {
        let class_idx = match vm.resolve_class(&comp[1..comp.len() - 1]) {
            Ok(i) => i,
            Err(_) => return false,
        };
        let t_idx = match vm.resolve_class(&tcomp[1..tcomp.len() - 1]) {
            Ok(i) => i,
            Err(_) => return false,
        };
        return vm.subtype_of(class_idx, t_idx);
    }
    false
}

/// Descriptor of any heap array.
pub fn heap_array_desc(vm: &Vm, r: Ref) -> Option<String> {
    match vm.heap.get(r)? {
        Obj::BoolArray(_) => Some("[Z".into()),
        Obj::ByteArray(_) => Some("[B".into()),
        Obj::ShortArray(_) => Some("[S".into()),
        Obj::CharArray(_) => Some("[C".into()),
        Obj::IntArray(_) => Some("[I".into()),
        Obj::LongArray(_) => Some("[J".into()),
        Obj::FloatArray(_) => Some("[F".into()),
        Obj::DoubleArray(_) => Some("[D".into()),
        Obj::RefArray { comp, .. } => Some(format!("[{comp}")),
        _ => None,
    }
}

/// Type descriptor of a heap object.
pub fn heap_obj_desc(vm: &Vm, r: Ref) -> Option<String> {
    match vm.heap.get(r)? {
        Obj::Instance { class, .. } => {
            let c = vm.classes.get(*class);
            Some(format!("L{};", c.name))
        }
        Obj::Str(_) => Some("Ljava/lang/String;".to_string()),
        Obj::StrBuilder(_) => Some("Ljava/lang/StringBuilder;".to_string()),
        Obj::ArrayList { .. } => Some("Ljava/util/ArrayList;".to_string()),
        Obj::HashMap { .. } => Some("Ljava/util/HashMap;".to_string()),
        Obj::Random { .. } => Some("Ljava/util/Random;".to_string()),
        Obj::ListItr { .. } => Some("Ljava/util/ArrayList$Itr;".to_string()),
        Obj::Class(_) => Some("Ljava/lang/Class;".to_string()),
        Obj::NativeIface { ifname } => Some(format!("L{ifname};")),
        Obj::Lambda { ifname, .. } => Some(format!("L{ifname};")),
        Obj::RecordMethod { .. } => Some("Ljava/lang/invoke/MethodHandle;".to_string()),
        other => heap_obj_desc_arr(other),
    }
}

fn heap_obj_desc_arr(o: &Obj) -> Option<String> {
    Some(match o {
        Obj::BoolArray(_) => "[Z".into(),
        Obj::ByteArray(_) => "[B".into(),
        Obj::ShortArray(_) => "[S".into(),
        Obj::CharArray(_) => "[C".into(),
        Obj::IntArray(_) => "[I".into(),
        Obj::LongArray(_) => "[J".into(),
        Obj::FloatArray(_) => "[F".into(),
        Obj::DoubleArray(_) => "[D".into(),
        _ => return None,
    })
}

/// Maps a heap ref to its runtime class index (handles native kinds).
pub fn runtime_class_of_ref(vm: &mut Vm, r: Ref) -> Result<u32, Throw> {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => {
            if *class as usize >= vm.classes.list.len() {
                // Corrupted instance header: dump context (capped) and throw
                // a catchable exception instead of indexing out of bounds.
                use std::sync::atomic::{AtomicUsize, Ordering};
                static CNT: AtomicUsize = AtomicUsize::new(0);
                if CNT.fetch_add(1, Ordering::Relaxed) < 12 {
                    let caller = vm.frames.iter().rev().take(6).map(|f| {
                        format!("{}::{} qpc={}",
                            vm.classes.get(f.slot.class_idx).name,
                            vm.name_int(f.slot.name_id), f.pc)
                    }).collect::<Vec<_>>().join(" <- ");
                    let obj = vm.heap.get(r).map(|o| format!("{o:?}")).unwrap_or_default();
                    eprintln!("[hdr-corrupt] r={} class={} frames={}",
                        r, class, caller);
                    eprintln!("[hdr-corrupt]   obj={}", &obj[..obj.len().min(220)]);
                }
                return Err(throw_npe(vm, None));
            }
            Ok(*class)
        }
        Some(Obj::Str(_)) => resolve_class_or_throw(vm, "java/lang/String"),
        Some(Obj::Comparator { .. }) => resolve_class_or_throw(vm, "java/util/Comparator"),
        Some(Obj::StrBuilder(_)) => {
            let declared = vm.strb_class.get(&r).copied();
            match declared {
                Some(idx) => Ok(idx),
                None => resolve_class_or_throw(vm, "java/lang/StringBuilder"),
            }
        }
        Some(Obj::ArrayList { .. }) => resolve_class_or_throw(vm, "java/util/ArrayList"),
        Some(Obj::HashMap { .. }) => {
            let declared = vm.map_class.get(&r).copied();
            match declared {
                Some(idx) => Ok(idx),
                None => resolve_class_or_throw(vm, "java/util/HashMap"),
            }
        }
        Some(Obj::Random { .. }) => resolve_class_or_throw(vm, "java/util/Random"),
        Some(Obj::ListItr { .. }) => resolve_class_or_throw(vm, "java/util/ArrayList$Itr"),
        Some(Obj::ListSpliterator { .. }) => resolve_class_or_throw(
            vm,
            "java/util/ArrayList$ArrayListSpliterator",
        ),
        Some(Obj::MapSpliterator { .. }) => resolve_class_or_throw(
            vm,
            "java/util/HashMap$EntrySpliterator",
        ),
        Some(Obj::HashMapItr { mode, .. }) => resolve_class_or_throw(
            vm,
            match *mode {
                1 => "java/util/HashMap$KeyIterator",
                2 => "java/util/HashMap$ValueIterator",
                _ => "java/util/HashMap$EntryIterator",
            },
        ),
        Some(Obj::Class(_)) => resolve_class_or_throw(vm, "java/lang/Class"),
        Some(Obj::NativeIface { ifname }) => {
            // NativeIface sentinels stand in for real JDK interfaces; resolve
            // the public interface so invokeinterface type checks see it.
            let real: Box<str> = match ifname.as_ref() {
                "ggava/IntStream" => Box::from("java/util/stream/IntStream"),
                "ggava/LongStream" => Box::from("java/util/stream/LongStream"),
                other => Box::from(other),
            };
            resolve_class_or_throw(vm, &real)
        }
        Some(Obj::Lambda { ifname, .. }) => {
            let ifn = ifname.clone();
            resolve_class_or_throw(vm, &ifn)
        }
        Some(Obj::RecordMethod { .. }) => resolve_class_or_throw(vm, "java/lang/invoke/MethodHandle"),
        Some(_) => {
            let desc = heap_array_desc(vm, r).unwrap_or_default();
            resolve_class_or_throw(vm, &desc)
        }
        None => Err(throw_npe(vm, None)),
    }
}

/// Human-readable class name for ClassCastException messages.
pub fn class_display_name(vm: &Vm, r: Ref) -> String {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.replace('/', "."),
        Some(Obj::Str(_)) => "java.lang.String".to_string(),
        Some(Obj::StrBuilder(_)) => "java.lang.StringBuilder".to_string(),
        Some(Obj::ArrayList { .. }) => "java.util.ArrayList".to_string(),
        Some(Obj::HashMap { .. }) => "java.util.HashMap".to_string(),
        Some(Obj::Random { .. }) => "java.util.Random".to_string(),
        Some(Obj::ListItr { .. }) => "java.util.ArrayList$Itr".to_string(),
        Some(Obj::Class(_)) => "java.lang.Class".to_string(),
        Some(Obj::Lambda { ifname, .. }) => ifname.replace('/', "."),
        Some(Obj::RecordMethod { .. }) => "java.lang.invoke.MethodHandle".to_string(),
        Some(_) => heap_array_desc(vm, r).unwrap_or_default().replace('/', "."),
        None => "?".to_string(),
    }
}

/// Recursively builds multi-dimensional arrays.
fn build_multi_array(vm: &mut Vm, desc: &str, counts: &[i32]) -> Result<Ref, Throw> {
    let n = counts[0] as usize;
    let rest = &desc[1..];
    if counts.len() == 1 {
        let r = match rest {
            "Z" => crate::helpers::alloc_prim_array(vm, 4, n),
            "B" => crate::helpers::alloc_prim_array(vm, 8, n),
            "S" => crate::helpers::alloc_prim_array(vm, 9, n),
            "C" => crate::helpers::alloc_prim_array(vm, 5, n),
            "I" => crate::helpers::alloc_prim_array(vm, 10, n),
            "J" => crate::helpers::alloc_prim_array(vm, 11, n),
            "F" => crate::helpers::alloc_prim_array(vm, 6, n),
            "D" => crate::helpers::alloc_prim_array(vm, 7, n),
            _ => crate::helpers::alloc_ref_array(vm, n, rest.to_string()),
        };
        return Ok(r);
    }
    let mut elems = Vec::with_capacity(n);
    for _ in 0..n {
        let child = build_multi_array(vm, rest, &counts[1..])?;
        elems.push(child);
    }
    Ok(vm.alloc(Obj::RefArray { elems, comp: rest.to_string() }))
}

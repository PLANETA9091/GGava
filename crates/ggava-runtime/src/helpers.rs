//! Shared runtime helpers used by the interpreter and natives: throwing
//! exceptions, calling Java methods from Rust, string conversions.

use crate::class::{ClassBody, MSlot, MethodKind};
use crate::heap::{utf16_to_utf8, Obj, NULL};
use crate::value::Ref;
use crate::throw::Throw;
use crate::value::{Descriptor, Value};
use crate::vm::Vm;

/// Instantiates an exception class and calls its `(String)V` or `()V`
/// constructor. The constructor native captures the stack trace at this
/// point, matching Java's fillInStackTrace-at-construction semantics.
pub fn throw_new(vm: &mut Vm, class_name: &str, msg: Option<&str>) -> Throw {
    use std::sync::atomic::{AtomicUsize, Ordering};
    // Storm census: count the two file-exception classes and sample their
    // call sites a few times, so the heap census can name both the thrower
    // and (via the sample frames) the loop behind the 200K retained graph.
    static N_FAE: AtomicUsize = AtomicUsize::new(0);
    static N_UX: AtomicUsize = AtomicUsize::new(0);
    static SAMPLED: AtomicUsize = AtomicUsize::new(0);
    if class_name == "java/nio/file/FileAlreadyExistsException" {
        let n = N_FAE.fetch_add(1, Ordering::Relaxed);
        if n == 0 || n == 1000 || n == 50000 || n == 199_999 {
            if SAMPLED.fetch_add(1, Ordering::Relaxed) < 8 {
                let callers: Vec<String> = vm
                    .capture_frames_structured()
                    .into_iter()
                    .take(5)
                    .map(|(c, m, _, l, _)| format!("{c}.{m}:{l}"))
                    .collect();
                eprintln!("[fae-sample] n={} at {}", n, callers.join(" <- "));
            }
        }
    } else if class_name == "sun/nio/fs/UnixException" {
        let _ = N_UX.fetch_add(1, Ordering::Relaxed);
    }
    static TN_COUNT: AtomicUsize = AtomicUsize::new(0);
    if std::env::var("GGAVA_THROW_DBG").ok().as_deref() == Some("1")
        && TN_COUNT.fetch_add(1, Ordering::Relaxed) < 200
    {
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(2)
            .map(|(c, m, _, l, _)| format!("{c}.{m}:{l}"))
            .collect();
        eprintln!(
            "[throw] {} ({}) at {}",
            class_name,
            msg.unwrap_or(""),
            callers.join(" <- ")
        );
    }
    match throw_new_ok(vm, class_name, msg) {
        Ok(r) => Throw::new(r),
        Err(_) => {
            // Last resort: the class could not even be resolved; report via
            // stderr and hard-exit, like a fatal VM error.
            eprintln!("GGava fatal: cannot throw {class_name}: class missing");
            std::process::exit(3);
        }
    }
}

pub fn throw_new_ok(vm: &mut Vm, class_name: &str, msg: Option<&str>) -> Result<Ref, Throw> {
    let class_idx = vm
        .resolve_class(class_name)
        .map_err(|_| Throw::new(NULL))?;
    vm.ensure_init(class_idx)?;
    let inst = vm.alloc(Obj::Instance {
        class: class_idx,
        fields: default_instance(vm, class_idx),
    });
    // Choose constructor: (String)V preferred, then ()V.
    let ctor_key = (vm.sid("<init>"), vm.sid("(Ljava/lang/String;)V"));
    let desc = if vm.classes.get(class_idx).method_index.contains_key(&ctor_key) {
        "(Ljava/lang/String;)V"
    } else {
        "()V"
    };
    let slot = lookup_special(vm, class_idx, "<init>", desc)
        .expect("exception constructor missing");
    let msg_val = match msg {
        Some(m) => Value::Ref(vm.jstring_utf8(m)),
        None => Value::null(),
    };
    let args: Vec<Value> = vec![Value::Ref(inst), msg_val];
    let _ = crate::interp::call_slot(vm, slot, &args)?;
    Ok(inst)
}

/// Instance field values zeroed per the class layout.
pub fn default_instance(vm: &Vm, class_idx: u32) -> Vec<Value> {
    vm.classes
        .get(class_idx)
        .inst_layout
        .iter()
        .map(|(_, _, desc)| Value::zero(desc))
        .collect()
}

/// Allocates an instance with zeroed fields; the fields vector comes from
/// the sweep's buffer pools when one of the right size is available.
pub fn alloc_instance(vm: &mut Vm, class_idx: u32) -> Ref {
    let n = vm.classes.get(class_idx).inst_layout.len();
    let mut fields = vm.heap.take_inst_fields(n);
    match &mut fields {
        Some(f) => {
            for (i, (_, _, desc)) in vm.classes.get(class_idx).inst_layout.iter().enumerate() {
                f[i] = Value::zero(desc);
            }
            vm.heap.pools.reused_total += 1;
        }
        None => fields = Some(default_instance(vm, class_idx)),
    }
    vm.alloc(Obj::Instance { class: class_idx, fields: fields.unwrap() })
}

/// anewarray with a pooled backing store.
pub fn alloc_ref_array(vm: &mut Vm, n: usize, comp: String) -> Ref {
    match vm.heap.take_ref_elems(n) {
        Some(e) => vm.alloc(Obj::RefArray { elems: e, comp }),
        None => vm.alloc(Obj::RefArray { elems: vec![NULL; n], comp }),
    }
}

/// newarray (at: 4=Z 5=C 6=F 7=D 8=B 9=S 10=I 11=J) with a pooled backing
/// store; buffers come back zeroed, matching fresh array semantics.
pub fn alloc_prim_array(vm: &mut Vm, at: u8, n: usize) -> Ref {
    match at {
        4 => match vm.heap.take_u8(n) { Some(v) => vm.alloc(Obj::BoolArray(v)), None => vm.alloc(Obj::BoolArray(vec![0; n])) },
        5 => match vm.heap.take_u16(n) { Some(v) => vm.alloc(Obj::CharArray(v)), None => vm.alloc(Obj::CharArray(vec![0; n])) },
        6 => match vm.heap.take_f32(n) { Some(v) => vm.alloc(Obj::FloatArray(v)), None => vm.alloc(Obj::FloatArray(vec![0.0; n])) },
        7 => match vm.heap.take_f64(n) { Some(v) => vm.alloc(Obj::DoubleArray(v)), None => vm.alloc(Obj::DoubleArray(vec![0.0; n])) },
        8 => match vm.heap.take_i8(n) { Some(v) => vm.alloc(Obj::ByteArray(v)), None => vm.alloc(Obj::ByteArray(vec![0; n])) },
        9 => match vm.heap.take_i16(n) { Some(v) => vm.alloc(Obj::ShortArray(v)), None => vm.alloc(Obj::ShortArray(vec![0; n])) },
        10 => match vm.heap.take_i32(n) { Some(v) => vm.alloc(Obj::IntArray(v)), None => vm.alloc(Obj::IntArray(vec![0; n])) },
        11 => match vm.heap.take_i64(n) { Some(v) => vm.alloc(Obj::LongArray(v)), None => vm.alloc(Obj::LongArray(vec![0; n])) },
        _ => unreachable!("bad newarray atype"),
    }
}

/// invokespecial-style lookup: exact declaration on `class_idx`, else its
/// merged vtable.
pub fn lookup_special(vm: &mut Vm, class_idx: u32, name: &str, desc: &str) -> Option<MSlot> {
    // Native overrides win even for methods the classfile declares: ctors
    // and private impls are resolved here (not through the vtable), so
    // without this check replaced ctors like BigInteger.<init>(String,int)
    // would still run their (broken under GGava) interpreted bodies.
    if let Some(nk) = vm
        .native_overrides
        .get(vm.classes.get(class_idx).name.to_string().as_str())
        .and_then(|o| o.get(&(name.to_string(), desc.to_string())))
        .copied()
    {
        return Some(MSlot {
            class_idx: u32::MAX,
            method_idx: 0,
            flags: ggava_classfile::acc::PUBLIC,
            name_id: vm.sid(name),
            desc_id: vm.sid(desc),
            kind: nk,
        });
    }
    let key = (vm.sid(name), vm.sid(desc));
    let cls = vm.classes.get(class_idx);
    let hit = if let Some(&mi) = cls.method_index.get(&key) {
        Some(cls.methods[mi as usize])
    } else {
        cls.vtable.get(&key).copied()
    };
    if let Some(sl) = &hit {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LSPECIAL_COUNT: AtomicUsize = AtomicUsize::new(0);
        if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1")
            && LSPECIAL_COUNT.fetch_add(1, Ordering::Relaxed) < 20
        {
            let fn_ = vm.name_int(sl.name_id);
            let fd_ = vm.name_int(sl.desc_id);
            if fn_ != name || fd_ != desc {
                eprintln!(
                    "[lspecial-bug] requested {}:{} {} -> got {}:{} {} (class={})",
                    vm.classes.get(class_idx).name, name, desc,
                    vm.classes.get(class_idx).name, fn_, fd_,
                    vm.classes.get(class_idx).name
                );
            }
        }
    }
    hit
}

/// invokevirtual-style lookup on the receiver's runtime class.
use crate::interp::{call_virtual_general, call_virtual_general_st};

/// Runs one compare step for a native Comparator chain object.
fn cmp_step(vm: &mut Vm, c: Ref, a: Value, b: Value) -> Result<i32, Throw> {
    use crate::heap::{CompKind, Obj};
    let (kind, primary, secondary) = match vm.heap.get(c) {
        Some(Obj::Comparator { kind, primary, secondary }) => (*kind, *primary, *secondary),
        _ => return Ok(0),
    };
    match kind {
        CompKind::Natural => natural_compare(vm, a, b),
        CompKind::Reverse => Ok(-natural_compare(vm, a, b)?),
        CompKind::Reversed => Ok(-cmp_step(vm, primary, a, b)?),
        CompKind::Then => {
            let c0 = cmp_step(vm, primary, a, b)?;
            if c0 != 0 {
                Ok(c0)
            } else {
                cmp_step(vm, secondary, a, b)
            }
        }
        CompKind::Comparing => {
            let ka = call_virtual_general_st(vm, primary, "apply",
                "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(primary), a])?;
            let kb = call_virtual_general_st(vm, primary, "apply",
                "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(primary), b])?;
            natural_compare(vm, ka, kb)
        }
        CompKind::ComparingInt => {
            let ia = call_virtual_general_st(vm, primary, "applyAsInt",
                "(Ljava/lang/Object;)I", &[Value::Ref(primary), a])?.as_int();
            let ib = call_virtual_general_st(vm, primary, "applyAsInt",
                "(Ljava/lang/Object;)I", &[Value::Ref(primary), b])?.as_int();
            Ok((ia > ib) as i32 - (ia < ib) as i32)
        }
        _ => Ok(0),
    }
}

/// a.compareTo(b) through the interpreter (works for Str and boxed/real).
pub fn natural_compare(vm: &mut Vm, a: Value, b: Value) -> Result<i32, Throw> {
    if a.as_ref() == b.as_ref() {
        return Ok(0);
    }
    let ra = a.as_ref();
    let v = call_virtual_general_st(vm, ra, "compareTo",
        "(Ljava/lang/Object;)I", &[Value::Ref(ra), b])?;
    Ok(v.as_int())
}

/// Public entry used by the interpreter's Comparator dispatch.
pub fn cmp_dispatch_compare(vm: &mut Vm, c: Ref, a: Value, b: Value) -> Result<Value, Throw> {
    use crate::heap::{CompKind, Obj};
    // widen the ComparingInt/Long/Double kinds handled inside cmp_step
    let (kind, primary, secondary) = match vm.heap.get(c) {
        Some(Obj::Comparator { kind, primary, secondary }) => (*kind, *primary, *secondary),
        _ => return Ok(Value::Int(0)),
    };
    match kind {
        CompKind::ComparingLong => {
            let la = call_virtual_general_st(vm, primary, "applyAsLong",
                "(Ljava/lang/Object;)J", &[Value::Ref(primary), a])?.as_long();
            let lb = call_virtual_general_st(vm, primary, "applyAsLong",
                "(Ljava/lang/Object;)J", &[Value::Ref(primary), b])?.as_long();
            Ok(Value::Int((la > lb) as i32 - (la < lb) as i32))
        }
        CompKind::ComparingDouble => {
            let da = call_virtual_general_st(vm, primary, "applyAsDouble",
                "(Ljava/lang/Object;)D", &[Value::Ref(primary), a])?.as_double();
            let db = call_virtual_general_st(vm, primary, "applyAsDouble",
                "(Ljava/lang/Object;)D", &[Value::Ref(primary), b])?.as_double();
            Ok(Value::Int((da > db) as i32 - (da < db) as i32))
        }
        _ => Ok(Value::Int(cmp_step(vm, c, a, b)?)),
    }
}

pub fn lookup_virtual(vm: &mut Vm, recv: Ref, name: &str, desc: &str) -> Result<MSlot, Throw> {
    if recv == NULL {
        return Err(throw_npe(vm, None));
    }
    let class_idx = crate::interp::runtime_class_of_ref(vm, recv)?;
    if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
        if let Some(Obj::Instance { class, .. }) = vm.heap.get(recv) {
            if vm.classes.get(*class).name.as_ref() == "ggava/AnnotationImpl" {
                eprintln!("[impl-lookup] name={} desc={}", name, desc);
            }
        }
    }
    // Annotation proxy Object-methods must NOT hit the vcall cache
    // (Object.toString gets cached before the proxy class exists).
    if matches!(name, "toString" | "hashCode" | "equals")
        && vm
            .native_overrides
            .get("ggava/AnnotationImpl")
            .map(|ov| ov.contains_key(&("CATCHALL".to_string(), String::new())))
            .unwrap_or(false)
    {
        if let Some(Obj::Instance { class, .. }) = vm.heap.get(recv) {
            if vm.classes.get(*class).name.as_ref() == "ggava/AnnotationImpl" {
                let kind = vm
                    .native_overrides
                    .get("ggava/AnnotationImpl")
                    .and_then(|ov| ov.get(&("CATCHALL".to_string(), String::new())))
                    .copied()
                    .unwrap_or(MethodKind::Abstract);
                return Ok(MSlot {
                    class_idx: u32::MAX,
                    method_idx: 0,
                    flags: ggava_classfile::acc::PUBLIC,
                    name_id: vm.sid(name),
                    desc_id: vm.sid(desc),
                    kind,
                });
            }
        }
    }
    let key = (vm.sid(name), vm.sid(desc));
    // Resolved-slot cache: vtable/itable resolution is deterministic per
    // (class, method), and MSlot is Copy — one FxHash lookup replaces the
    // SipHash vtable probe on the boot's hottest dispatch path.
    let ckey = (class_idx, key.0, key.1);
    if let Some(&slot) = vm.vcall_cache.get(&ckey) {
        return Ok(slot);
    }
    let found = vm.classes.get(class_idx).vtable.get(&key).copied();
    let slot = match found {
        Some(s) => s,
        None => {
            // Interface default methods live in the itable (Collection.stream
            // on an ArrayList, for example).
            crate::interp::itable_lookup_for(vm, recv, key.0, key.1)?
        }
    };
    vm.vcall_cache.insert(ckey, slot);
    Ok(slot)
}

/// Sid-direct variant of `lookup_virtual` for callers that already hold
/// interned method name/desc Sids (lambda SAM dispatch) — no string
/// hashing at all.
pub fn lookup_virtual_sids(vm: &mut Vm, recv: Ref, nid: Sid, did: Sid) -> Result<MSlot, Throw> {
    if recv == NULL {
        return Err(throw_npe(vm, None));
    }
    let class_idx = crate::interp::runtime_class_of_ref(vm, recv)?;
    let ckey = (class_idx, nid, did);
    if let Some(&slot) = vm.vcall_cache.get(&ckey) {
        return Ok(slot);
    }
    let found = vm.classes.get(class_idx).vtable.get(&(nid, did)).copied();
    let slot = match found {
        Some(s) => s,
        None => crate::interp::itable_lookup_for(vm, recv, nid, did)?,
    };
    vm.vcall_cache.insert(ckey, slot);
    Ok(slot)
}

/// Common conversions of a stack value to its Java string form
/// (`String.valueOf` semantics). Calls `toString()` for references.
pub fn value_to_java_string(vm: &mut Vm, v: Value) -> Result<String, Throw> {
    Ok(match v {
        Value::Int(i) => i.to_string(),
        Value::Long(l) => format!("{l}"),
        Value::Float(f) => crate::format::java_float_to_string(f),
        Value::Double(d) => crate::format::java_double_to_string(d),
        Value::Ref(r) => {
            if r == NULL {
                "null".to_string()
            } else if vm.heap.is_string(r) {
                vm.str_to_string(r)
            } else {
                let s = call_to_string(vm, r)?;
                if s == NULL {
                    "null".to_string()
                } else if !vm.heap.is_string(s) {
                    panic!(
                        "call_to_string returned non-String: recv={} got={:?}\n{}",
                        r,
                        vm.heap.get(s),
                        std::backtrace::Backtrace::force_capture()
                    )
                } else {
                    vm.str_to_string(s)
                }
            }
        }
        Value::Vacant => "null".to_string(),
    })
}

/// Invokes `toString()Ljava/lang/String;` on `recv`; returns the Ref of
/// the resulting string. Falls back to Object.toString.
pub fn call_to_string(vm: &mut Vm, recv: Ref) -> Result<Ref, Throw> {
    let slot = match lookup_virtual(vm, recv, "toString", "()Ljava/lang/String;") {
        Ok(s) => s,
        Err(_) => return Ok(object_to_string(vm, recv)),
    };
    // toString() takes ONLY the receiver — same stray-null disease as
    // call_hash_code (fixed earlier this round).
    let r = crate::interp::call_slot(vm, slot, &[Value::Ref(recv)])?;
    Ok(r.as_ref())
}

/// Object.toString: `ClassName@hashHex`.
pub fn object_to_string(vm: &mut Vm, recv: Ref) -> Ref {
    let cls = match vm.heap.class_of(recv) {
        Some(c) => vm.classes.get(c).name.to_string(),
        None => "?".to_string(),
    };
    let h = vm.identity_hash(recv);
    vm.jstring_utf8(&format!("{}@{:x}", cls.replace('/', "."), h))
}

/// Calls `hashCode()I` on `recv` (Java method or native).
pub fn call_hash_code(vm: &mut Vm, recv: Ref) -> Result<i32, Throw> {
    let slot = lookup_virtual(vm, recv, "hashCode", "()I")?;
    // hashCode()I takes ONLY the receiver. The stray trailing null made every
    // native-map hashing call push a 2-arg frame for a 1-arg method (the
    // frame-dbg "want=1 got=2" storm signature, boots 61-71).
    let r = crate::interp::call_slot(vm, slot, &[Value::Ref(recv)])?;
    Ok(r.as_int())
}

/// Calls `equals(Ljava/lang/Object;)Z` on `a` with argument `b`.
pub fn call_equals(vm: &mut Vm, a: Ref, b: Ref) -> Result<bool, Throw> {
    if a == b {
        return Ok(true);
    }
    if a == NULL || b == NULL {
        return Ok(false);
    }
    let slot = match lookup_virtual(vm, a, "equals", "(Ljava/lang/Object;)Z") {
        Ok(s) => s,
        Err(_) => return Ok(a == b), // Object.equals identity
    };
    let r = crate::interp::call_slot(vm, slot, &[Value::Ref(a), Value::Ref(b), Value::null()])?;
    Ok(r.as_int() != 0)
}

/// `compareTo(Ljava/lang/Object;)I` or the generic-parameterized variant
/// used by Comparable<T> after erasure: `(Ljava/lang/Object;)I` for our
/// synthetic Comparable. Returns the compare int.
pub fn call_compare_to(vm: &mut Vm, a: Ref, b: Ref, desc: &str) -> Result<i32, Throw> {
    let slot = lookup_virtual(vm, a, "compareTo", desc)?;
    let r = crate::interp::call_slot(vm, slot, &[Value::Ref(a), Value::Ref(b), Value::null()])?;
    Ok(r.as_int())
}

/// Converts a Java string ref to a Rust String (UTF-16 → UTF-8).
pub fn ref_to_rust_string(vm: &Vm, r: Ref) -> String {
    if r == NULL {
        "null".to_string()
    } else {
        vm.str_to_string(r)
    }
}

/// UTF-8 bytes of a Java string ref.
pub fn ref_utf8_bytes(vm: &Vm, r: Ref) -> Vec<u8> {
    if r == NULL {
        b"null".to_vec()
    } else {
        utf16_to_utf8(vm.str_units(r))
    }
}

/// NPE with HotSpot's default message when `msg` is None.
pub fn throw_npe(vm: &mut Vm, msg: Option<&str>) -> Throw {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NPE_COUNT: AtomicUsize = AtomicUsize::new(0);
    let dbg = std::env::var("GGAVA_NPE_DBG").ok();
    if dbg.as_deref() == Some("2")
        && NPE_COUNT.fetch_add(1, Ordering::Relaxed) < 2
    {
        eprintln!("[npe-dbg-2]\n{}", std::backtrace::Backtrace::force_capture());
    }
    if dbg.as_deref() == Some("1")
        && NPE_COUNT.fetch_add(1, Ordering::Relaxed) < 5
    {
        let n = vm.frames.len();
        eprintln!("[npe-first] depth={n}");
        for (i, f) in vm.frames.iter().enumerate().rev().take(6) {
            let cls = vm.classes.get(f.slot.class_idx).name.clone();
            let m = vm.name_int(f.slot.name_id).to_string();
            let locs: Vec<String> = f
                .locals
                .iter()
                .take(4)
                .map(|v| match v {
                    crate::value::Value::Ref(r) if *r != crate::heap::NULL => {
                        match vm.heap.get(*r) {
                            Some(crate::heap::Obj::Instance { class, .. }) => format!(
                                "ref:{}",
                                vm.classes.get(*class).name
                            ),
                            _ => "ref:?".to_string(),
                        }
                    }
                    crate::value::Value::Ref(_) => "NULL".to_string(),
                    other => format!("{other:?}"),
                })
                .collect();
            eprintln!("[npe-first]   #{} {}::{} bcpc={} locals=[{}]",
                n - i, cls, m, f.ex_bc_pc, locs.join(", "));
        }
    }
    throw_new(vm, "java/lang/NullPointerException", msg)
}

pub fn throw_aioobe(vm: &mut Vm, index: usize, len: usize) -> Throw {
    throw_new(
        vm,
        "java/lang/ArrayIndexOutOfBoundsException",
        Some(&format!("Index {} out of bounds for length {}", index, len)),
    )
}

pub fn throw_arith(vm: &mut Vm, msg: &str) -> Throw {
    throw_new(vm, "java/lang/ArithmeticException", Some(msg))
}

pub fn throw_class_cast(vm: &mut Vm, from: &str, to: &str) -> Throw {
    throw_new(
        vm,
        "java/lang/ClassCastException",
        Some(&format!("class {} cannot be cast to class {}", from, to)),
    )
}

pub fn throw_illegal_arg(vm: &mut Vm, msg: &str) -> Throw {
    throw_new(vm, "java/lang/IllegalArgumentException", Some(msg))
}

pub fn throw_illegal_state(vm: &mut Vm, msg: &str) -> Throw {
    throw_new(vm, "java/lang/IllegalStateException", Some(msg))
}

pub fn throw_number_format(vm: &mut Vm, msg: &str) -> Throw {
    throw_new(vm, "java/lang/NumberFormatException", Some(msg))
}

pub fn throw_unsupported(vm: &mut Vm, msg: &str) -> Throw {
    throw_new(vm, "java/lang/UnsupportedOperationException", Some(msg))
}

/// StackOverflowError without invoking its constructor (the constructor
/// call itself would overflow again).
pub fn throw_soe(vm: &mut Vm) -> Throw {
    let class_idx = match vm.resolve_class("java/lang/StackOverflowError") {
        Ok(i) => i,
        Err(_) => return Throw::new(NULL),
    };
    let fields = default_instance(vm, class_idx);
    let inst = vm.alloc(Obj::Instance { class: class_idx, fields });
    let trace = capture_trace(vm);
    let tr = vm.jstring_utf8(&trace);
    set_instance_field(vm, inst, "ggavaTrace", "Ljava/lang/String;", Value::Ref(tr));
    Throw::new(inst)
}

pub fn throw_neg_array(vm: &mut Vm, n: isize) -> Throw {
    throw_new(vm, "java/lang/NegativeArraySizeException", Some(&n.to_string()))
}

/// Reads the `detailMessage` field of a Throwable (native helper).
pub fn throwable_message(vm: &Vm, r: Ref) -> Option<String> {
    let f = get_instance_field(vm, r, "detailMessage", "Ljava/lang/String;");
    if f.is_null() {
        None
    } else {
        Some(ref_to_rust_string(vm, f.as_ref()))
    }
}

/// Renders `java.lang.Throwable.toString()`:
/// `className: message` (message omitted when null).
pub fn throwable_to_string(vm: &mut Vm, r: Ref) -> String {
    let class_idx = vm.heap.class_of(r).expect("not an object");
    let name = vm.classes.get(class_idx).name.replace('/', ".");
    match throwable_message(vm, r) {
        Some(m) => format!("{name}: {m}"),
        None => name,
    }
}

/// Prints a stack trace to stderr, Java-style (header + `at` lines).
pub fn print_stack_trace(vm: &mut Vm, r: Ref) {
    let header = throwable_to_string(vm, r);
    vm.write_err_bytes(format!("{header}\n").as_bytes());
    let trace = throwable_trace(vm, r);
    vm.write_err_bytes(trace.as_bytes());
}

/// Reads the captured trace string from the `ggavaTrace` field.
pub fn throwable_trace(vm: &Vm, r: Ref) -> String {
    let f = get_instance_field(vm, r, "ggavaTrace", "Ljava/lang/String;");
    if f.is_null() {
        String::new()
    } else {
        ref_to_rust_string(vm, f.as_ref())
    }
}

/// Formats the current VM stack as a Java stack trace body.
pub fn capture_trace(vm: &Vm) -> String {
    let mut s = String::new();
    for line in vm.java_stack_trace() {
        s.push_str(&line);
        s.push('\n');
    }
    s
}

/// Whether `class_idx` is (or extends) java/lang/Throwable.
pub fn is_throwable(vm: &Vm, class_idx: u32) -> bool {
    let mut cur = Some(class_idx);
    while let Some(ci) = cur {
        let c = vm.classes.get(ci);
        if c.name.as_ref() == "java/lang/Throwable" {
            return true;
        }
        cur = c.super_idx;
    }
    false
}

/// Sets an instance field by (name, desc) — used by natives on synthetic
/// classes where field offsets are known via the layout.
pub fn set_instance_field(vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value) {
    let (class_idx, _) = { let (c, f) = vm.heap.instance(r); (*c, f.len()) };
    let key = (vm.sid(name), vm.sid(desc));
    let off = {
        let cls = vm.classes.get(class_idx);
        *cls.inst_idx.get(&key).expect("field missing") as usize
    };
    match vm.heap.get_mut(r).unwrap() {
        Obj::Instance { fields, .. } => {
            fields[off] = v;
            // ensure vacancy for wide
            if matches!(v, Value::Long(_) | Value::Double(_)) {
                if off + 1 < fields.len() {
                    fields[off + 1] = Value::Vacant;
                }
            }
        }
        _ => panic!("not an instance"),
    }
}

pub fn get_instance_field(vm: &Vm, r: Ref, name: &str, desc: &str) -> Value {
    let class_idx = vm.heap.class_of(r).expect("not an instance");
    let key = (vm.sid_unchecked(name), vm.sid_unchecked(desc));
    let off = {
        let cls = vm.classes.get(class_idx);
        *cls.inst_idx.get(&key).expect("field missing") as usize
    };
    match vm.heap.get(r).unwrap() {
        Obj::Instance { fields, .. } => fields[off],
        _ => panic!("not an instance"),
    }
}

/// Parses descriptor params (used by natives that pop varargs).
pub fn desc_params(desc: &str) -> Vec<String> {
    Descriptor::parse(desc).params
}

use crate::class::Sid;

impl Vm {
    /// Interner lookup for strings that are always pre-interned (panic if
    /// absent — indicates a bug in bootstrap ordering, not user input).
    pub fn sid_unchecked(&self, s: &str) -> Sid {
        match self.intern.lookup(s) {
            Some(id) => id,
            None => panic!(
                "sid_unchecked: string not interned during bootstrap: \"{s}\"\n{}",
                std::backtrace::Backtrace::force_capture()
            ),
        }
    }

    pub fn write_err_bytes(&mut self, bytes: &[u8]) {
        self.err.extend_from_slice(bytes);
        if self.err.ends_with(b"\n") {
            self.flush_err();
        }
    }
}

/// Java 25 mode: header + stack trace from a real Throwable's real fields
/// (detailMessage / stackTrace array of real StackTraceElement objects).
pub fn jdk25_throwable_report(vm: &mut Vm, exc: Ref) -> (String, String) {
    let class_idx = match vm.heap.get(exc) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return ("?".to_string(), String::new()),
    };
    let dotted = vm.classes.get(class_idx).name.replace('/', ".");
    let msg = field_walk(vm, exc, "detailMessage", "Ljava/lang/String;");
    let header = match msg {
        Value::Ref(r) if r != NULL && vm.heap.is_string(r) => {
            format!("{dotted}: {}", vm.str_to_string(r))
        }
        _ => dotted,
    };
    let mut trace = String::new();
    // Materialize first: the corpus stackTrace field is only populated
    // once getStackTrace() runs (Throwable.<init> captures into
    // ggavaTrace); exceptions created inside the parallel-executor tasks
    // were printing with empty traces without this.
    if vm.heap.get(exc).is_some() {
        let _ = call_virtual_general(
            vm, exc, "getStackTrace", "()[Ljava/lang/StackTraceElement;",
            &[Value::Ref(exc)],
        );
    }
    let st = field_walk(vm, exc, "stackTrace", "[Ljava/lang/StackTraceElement;");
    if let Value::Ref(arr) = st {
        if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(arr).cloned() {
            for e in elems {
                if e == NULL {
                    continue;
                }
                let c = field_walk(vm, e, "declaringClass", "Ljava/lang/String;");
                let m = field_walk(vm, e, "methodName", "Ljava/lang/String;");
                let f = field_walk(vm, e, "fileName", "Ljava/lang/String;");
                let l = field_walk(vm, e, "lineNumber", "I");
                let c = match c { Value::Ref(r) if r != NULL => vm.str_to_string(r), _ => "?".into() };
                let m = match m { Value::Ref(r) if r != NULL => vm.str_to_string(r), _ => "?".into() };
                let f = match f { Value::Ref(r) if r != NULL => vm.str_to_string(r), _ => "UnknownSource".into() };
                let l = match l { Value::Int(i) => i, _ => -1 };
                if l >= 0 {
                    trace.push_str(&format!("\tat {}.{}({}:{})\n", c.replace('/', "."), m, f, l));
                } else {
                    trace.push_str(&format!("\tat {}.{}({})\n", c.replace('/', "."), m, f));
                }
            }
        }
    }
    // Cause chain: EIIaE/NoClassDefFoundError hide the real failure; print
    // "Caused by:" sections (up to 5 levels) using the real cause field.
    let mut cur = exc;
    for _depth in 0..5 {
        let c = field_walk(vm, cur, "cause", "Ljava/lang/Throwable;");
        let cr = match c {
            Value::Ref(r) if r != NULL => r,
            _ => break,
        };
        if cr == cur {
            break;
        }
        let (ch, ct) = jdk25_throwable_report(vm, cr);
        trace.push_str(&format!("Caused by: {ch}\n"));
        trace.push_str(&ct);
        cur = cr;
    }
    (header, trace)
}

/// Instance field read walking the superclass chain.
fn field_walk(vm: &Vm, r: Ref, name: &str, desc: &str) -> Value {
    let key_n = vm.intern.lookup(name);
    let key_d = vm.intern.lookup(desc);
    let (kn, kd) = match (key_n, key_d) {
        (Some(n), Some(d)) => (n, d),
        _ => return Value::null(),
    };
    let mut cur = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => Some(*class),
        _ => None,
    };
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&off) = cls.inst_idx.get(&(kn, kd)) {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get(r) {
                return fields[off as usize];
            }
        }
        cur = cls.super_idx;
    }
    Value::null()
}

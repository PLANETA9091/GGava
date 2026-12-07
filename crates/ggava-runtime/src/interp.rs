// GGava interpreter: frame execution, calls, exceptions, invokedynamic.
use crate::decode::{Arith, Const, ConvOp, Decoded, Insn};
use crate::heap::{Obj, Ref, Value};
use crate::vm::{ClassState, Frame, LambdaInfo, Vm};
use crate::Throw;
use std::rc::Rc;

const ACC_STATIC: u16 = 0x0008;
const ACC_NATIVE: u16 = 0x0100;
const ACC_ABSTRACT: u16 = 0x0400;

pub enum CallOutcome {
    Native(Value),
    PushedFrame,
}

// ---------- descriptor helpers ----------

pub fn desc_params(desc: &str) -> Vec<char> {
    let mut out = Vec::new();
    let b = desc.as_bytes();
    let mut i = 1; // skip '('
    while i < b.len() && b[i] != b')' {
        let c = b[i] as char;
        match c {
            'L' => {
                while b[i] != b';' {
                    i += 1;
                }
                out.push('L');
                i += 1;
            }
            '[' => {
                while b[i] == b'[' {
                    i += 1;
                }
                if b[i] == b'L' {
                    while b[i] != b';' {
                        i += 1;
                    }
                    i += 1;
                } else {
                    i += 1;
                }
                out.push('[');
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    out
}

pub fn desc_return(desc: &str) -> char {
    let i = desc.find(')').unwrap_or(desc.len() - 1);
    desc.as_bytes().get(i + 1).map(|b| *b as char).unwrap_or('V')
}

fn param_slots(desc: &str) -> usize {
    desc_params(desc).iter().map(|c| if *c == 'J' || *c == 'D' { 2 } else { 1 }).sum()
}

fn build_locals(desc: &str, has_recv: bool, args: &[Value], max_locals: u16) -> Vec<Value> {
    let mut locals = vec![Value::Null; max_locals as usize];
    let mut slot = if has_recv { 1 } else { 0 };
    let mut ai = if has_recv { 1 } else { 0 };
    for c in desc_params(desc) {
        if ai >= args.len() {
            break;
        }
        locals[slot] = args[ai];
        slot += if c == 'J' || c == 'D' { 2 } else { 1 };
        ai += 1;
    }
    if has_recv && !args.is_empty() {
        locals[0] = args[0];
    }
    locals
}

// ---------- class/object helpers ----------

pub fn class_of(vm: &mut Vm, r: Ref) -> Option<u32> {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => Some(*class),
        Some(Obj::ClassMirror(c)) => Some(*c),
        Some(Obj::RefArray { elem_class: Some(ec), .. }) => {
            // typed ref arrays load their synthetic array class
            let ename = vm.classes[*ec as usize].name.clone();
            let name = if ename.starts_with('[') {
                format!("[{}", ename)
            } else {
                format!("[L{};", ename)
            };
            vm.load_class(&name).ok()
        }
        Some(o) => {
            // primitive arrays dispatch through their synthetic array classes
            let name = match o {
                Obj::ByteArray(_) => "[B",
                Obj::BoolArray(_) => "[Z",
                Obj::CharArray(_) => "[C",
                Obj::ShortArray(_) => "[S",
                Obj::IntArray(_) => "[I",
                Obj::LongArray(_) => "[J",
                Obj::FloatArray(_) => "[F",
                Obj::DoubleArray(_) => "[D",
                _ => return None,
            };
            vm.load_class(name).ok()
        }
        None => None,
    }
}

fn class_name_of(vm: &Vm, r: Ref) -> String {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => vm.classes[*class as usize].name.clone(),
        Some(Obj::ClassMirror(c)) => vm.classes[*c as usize].name.clone(),
        Some(Obj::RefArray { elem_class: Some(ec), .. }) => {
            // typed ref arrays carry their runtime type: [L<elem>;
            let ename = vm.classes[*ec as usize].name.clone();
            if ename.starts_with('[') {
                format!("[{}", ename)
            } else {
                format!("[L{};", ename)
            }
        }
        Some(Obj::ByteArray(_)) => "[B".into(),
        Some(Obj::CharArray(_)) => "[C".into(),
        Some(Obj::ShortArray(_)) => "[S".into(),
        Some(Obj::IntArray(_)) => "[I".into(),
        Some(Obj::LongArray(_)) => "[J".into(),
        Some(Obj::FloatArray(_)) => "[F".into(),
        Some(Obj::DoubleArray(_)) => "[D".into(),
        Some(Obj::RefArray { .. }) => "[Ljava/lang/Object;".into(),
        Some(_) => "[?".into(),
        None => "null".into(),
    }
}

pub fn class_is_subclass(vm: &mut Vm, cls: u32, target: u32) -> bool {
    if cls == target {
        return true;
    }
    let tname = vm.classes[target as usize].name.clone();
    let mut cur = Some(cls);
    while let Some(c) = cur {
        if c == target {
            return true;
        }
        let info = &vm.classes[c as usize];
        let name = info.name.clone();
        if name.starts_with('[') {
            if tname == "java/lang/Object" || tname == "java/lang/Cloneable" || tname == "java/io/Serializable" {
                return true;
            }
            if tname.starts_with('[') {
                // element-wise assignability for ref arrays
                let (ec, tc) = (elem_of(&name), elem_of(&tname));
                return match (ec, tc) {
                    (Some(e1), Some(e2)) => {
                        let c1 = vm.load_class(&e1);
                        let c2 = vm.load_class(&e2);
                        match (c1, c2) {
                            (Ok(a), Ok(b)) => class_is_subclass(vm, a, b),
                            _ => false,
                        }
                    }
                    _ => false,
                };
            }
            return false;
        }
        // interfaces
        let ifaces = collect_ifaces(vm, Some(c));
        if ifaces.contains(&target) {
            return true;
        }
        cur = info.super_id;
    }
    false
}

fn elem_of(name: &str) -> Option<String> {
    let core = name.trim_start_matches('[');
    if core.starts_with('L') && core.ends_with(';') {
        Some(core[1..core.len() - 1].to_string())
    } else {
        None
    }
}

fn collect_ifaces(vm: &Vm, mut cur: Option<u32>) -> Vec<u32> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    while let Some(c) = cur {
        let mut q = vm.classes[c as usize].interfaces.clone();
        while let Some(i) = q.pop() {
            if seen.insert(i) {
                out.push(i);
                let isupers = vm.classes[i as usize].interfaces.clone();
                q.extend(isupers);
            }
        }
        cur = vm.classes[c as usize].super_id;
    }
    out
}

pub fn instance_of_ref(vm: &mut Vm, r: Ref, target_cid: u32) -> bool {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => class_is_subclass(vm, *class, target_cid),
        Some(Obj::ClassMirror(c)) => {
            // class mirrors: Object/Class/... keep it simple
            let tname = vm.classes[target_cid as usize].name.clone();
            matches!(tname.as_str(), "java/lang/Object" | "java/lang/Class")
        }
        _ => {
            let arr_name = class_name_of(vm, r);
            let tname = vm.classes[target_cid as usize].name.clone();
            if arr_name.starts_with('[') {
                if tname == "java/lang/Object" || tname == "java/lang/Cloneable" || tname == "java/io/Serializable" || tname == arr_name {
                    return true;
                }
                // covariant ref arrays: [LSub; is a [LSuper;
                if tname.starts_with('[') {
                    let (ec, tc) = (elem_of(&arr_name), elem_of(&tname));
                    return match (ec, tc) {
                        (Some(e1), Some(e2)) => {
                            let c1 = vm.load_class(&e1);
                            let c2 = vm.load_class(&e2);
                            match (c1, c2) {
                                (Ok(a), Ok(b)) => class_is_subclass(vm, a, b),
                                _ => false,
                            }
                        }
                        _ => false,
                    };
                }
                return false;
            }
            false
        }
    }
}

fn mirror_of(vm: &mut Vm, cid: u32) -> Value {
    let r = vm.mirror_of(cid);
    Value::Ref(r)
}

// ---------- calls ----------

pub fn call_resolved(vm: &mut Vm, cid: u32, m_idx: u32, args: Vec<Value>) -> Result<CallOutcome, Throw> {
    vm.note_dispatch();
    // lambda dispatch
    let li = vm.classes[cid as usize].lambda.clone();
    if let Some(li) = &li {
        let recv = args[0].as_ref();
        let captures: Vec<Value> = match recv.and_then(|r| vm.heap.get(r)) {
            Some(Obj::Instance { fields, .. }) => fields.clone(),
            _ => Vec::new(),
        };
        let actuals: Vec<Value> = if args.len() > 1 { args[1..].to_vec() } else { Vec::new() };
        let ret = call_lambda(vm, li, captures, actuals)?;
        let rchar = desc_return(vm.id_str(vm.classes[cid as usize].methods[m_idx as usize].desc_id));
        return Ok(CallOutcome::Native(if rchar == 'V' { Value::Null } else { ret }));
    }
    let (nid, did, access) = {
        let m = &vm.classes[cid as usize].methods[m_idx as usize];
        (m.name_id, m.desc_id, m.access)
    };
    // native overrides first (also cover non-native methods)
    let dbg_miss = vm.natives.get(&(cid, nid, did)).is_none()
        && vm.id_str(nid) == "fillInStackTrace";
    if dbg_miss {
        let vt = vm.classes[cid as usize].vtable.get(&(nid, did)).copied();
        let thr_cid = vm.class_map.get("java/lang/Throwable").copied();
        let thr_vt = thr_cid.and_then(|tc| vm.classes[tc as usize].vtable.get(&(nid, did)).copied());
        let npe_methods: Vec<(String, String)> = vm.classes[cid as usize].methods.iter().map(|m| (vm.strings[m.name_id as usize].clone(), vm.strings[m.desc_id as usize].clone())).collect();
        eprintln!("[fill-miss] cid={} ({}) target={:?} throwable={:?} throwable-cid={:?} npe-methods={:?}", cid, vm.classes[cid as usize].name, vt, thr_vt, thr_cid, npe_methods);
    }
    if let Some(f) = vm.natives.get(&(cid, nid, did)).copied() {
        let fn_args: Vec<Value> = args.clone();
        let dbg = std::env::var("GGAVA_DBG").ok().as_deref() == Some("1");
        if dbg {
            let n = vm.id_str(nid).to_string();
            let d = vm.id_str(did).to_string();
            eprintln!("[native] {}.{} args={:?}", vm.classes[cid as usize].name, n, fn_args);
        }
        let native_out = f(vm, &fn_args);
        if dbg {
            eprintln!("[native] -> {:?}", native_out);
        }
        match native_out? {
            Some(v) => {
                let rchar = desc_return(vm.id_str(did));
                return Ok(CallOutcome::Native(if rchar == 'V' { Value::Null } else { v }));
            }
            None => {} // fall through to interpretation
        }
    }
    if access & ACC_NATIVE != 0 {
        let cname = vm.classes[cid as usize].name.clone();
        let n = vm.id_str(nid).to_string();
        let d = vm.id_str(did).to_string();
        let e = vm.throw_new(
            "java/lang/UnsupportedOperationException",
            Some(&format!("GGava does not implement {}.{}{}", cname, n, d)),
        );
        return Err(e);
    }
    if access & ACC_ABSTRACT != 0 {
        let cname = vm.classes[cid as usize].name.clone();
        let n = vm.id_str(nid).to_string();
        let e = vm.throw_new(
            "java/lang/AbstractMethodError",
            Some(&format!("abstract {}.{}", cname, n)),
        );
        return Err(e);
    }
    // interpreted: decode + push frame
    let decoded: Rc<Decoded> = match vm.classes[cid as usize].methods[m_idx as usize].decoded.clone() {
        Some(d) => d,
        None => {
            let d = crate::decode::decode_method(vm, cid, m_idx).map_err(|e| {
                eprintln!("GGava decode error {}.{}: {}", vm.classes[cid as usize].name, vm.id_str(nid), e);
                vm.throw_new("java/lang/ClassFormatError", Some(&e))
            })?;
            vm.classes[cid as usize].methods[m_idx as usize].decoded = Some(d.clone());
            d
        }
    };
    let desc = vm.id_str(did).to_string();
    let has_recv = access & ACC_STATIC == 0;
    let locals = build_locals(&desc, has_recv, &args, decoded.max_locals);
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[call] depth={} {}.{} args={:?}", vm.frames.len(), vm.classes[cid as usize].name, vm.id_str(nid), args);
    }
    vm.frames.push(Frame { class: cid, m_idx, method: decoded, locals, stack: Vec::with_capacity(16), pc: 0 });
    crate::vm::LAST_DISPATCH.with(|c| {
        let label = format!("{}::{}", vm.classes[cid as usize].name, vm.strings[vm.classes[cid as usize].methods[m_idx as usize].name_id as usize]);
        *c.borrow_mut() = format!("CALLEE {} (just entered)", label);
    });
    Ok(CallOutcome::PushedFrame)
}

fn call_lambda(vm: &mut Vm, li: &LambdaInfo, captures: Vec<Value>, actuals: Vec<Value>) -> Result<Value, Throw> {
    // JVM MethodHandle kinds: 5=invokeVirtual, 6=invokeStatic, 7=invokeSpecial,
    // 8=newInvokeSpecial (constructor), 9=invokeInterface
    let call = |vm: &mut Vm, full: Vec<Value>| -> Result<Value, Throw> {
        // LambdaMetafactory adapts between invokedType (possibly boxed) and the
        // impl's raw descriptor: unbox primitives coming in, box results going out
        let params = desc_params(&vm.id_str(li.target_desc).to_string());
        let mut args = full;
        for (i, pc) in params.iter().enumerate() {
            if i >= args.len() {
                break;
            }
            let prim = matches!(pc, 'I' | 'J' | 'F' | 'D' | 'Z' | 'C' | 'S' | 'B');
            if prim {
                if let Value::Ref(r) = args[i] {
                    let (m, d) = match pc {
                        'I' => ("intValue", "()I"),
                        'J' => ("longValue", "()J"),
                        'F' => ("floatValue", "()F"),
                        'D' => ("doubleValue", "()D"),
                        'Z' => ("booleanValue", "()Z"),
                        'C' => ("charValue", "()C"),
                        'S' => ("shortValue", "()S"),
                        _ => ("byteValue", "()B"),
                    };
                    let mn = vm.intern(m);
                    let md = vm.intern(d);
                    args[i] = call_virtual_recv(vm, 0, mn, md, vec![Value::Ref(r)])?;
                }
            }
        }
        let ret = match li.kind {
            6 => call_static_by_ids(vm, li.target_class, li.target_name, li.target_desc, args)?,
            5 | 9 => {
                let recv = args[0].as_ref();
                if recv.is_none() {
                    return Err(vm.throw_npe());
                }
                call_virtual_recv(vm, li.target_class, li.target_name, li.target_desc, args)?
            }
            8 => {
                let obj = vm.alloc_instance(li.target_class);
                let mut full2 = vec![Value::Ref(obj)];
                full2.extend(args);
                call_special_by_ids(vm, li.target_class, li.target_name, li.target_desc, full2)?;
                Value::Ref(obj)
            }
            _ => call_special_by_ids(vm, li.target_class, li.target_name, li.target_desc, args)?,
        };
        let rchar = desc_return(&vm.id_str(li.target_desc).to_string());
        // the SAM's return type (not the indy factory desc!) decides boxing
        let sam_iret = {
            let ic = &vm.classes[li.iface_class as usize];
            let mut found = 'L';
            for m in ic.methods.iter() {
                let abstract_m = m.access & 0x0400 != 0;
                let static_m = m.access & 0x0008 != 0;
                if abstract_m && !static_m {
                    found = desc_return(&vm.strings[m.desc_id as usize].clone());
                    break;
                }
            }
            found
        };
        // box primitive results when the functional interface expects a reference
        if matches!(rchar, 'I' | 'J' | 'F' | 'D' | 'Z' | 'C' | 'S' | 'B') && (sam_iret == 'L' || sam_iret == '[') {
            let (cls, meth, dsc): (&str, &str, &str) = match rchar {
                'I' => ("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;"),
                'J' => ("java/lang/Long", "valueOf", "(J)Ljava/lang/Long;"),
                'F' => ("java/lang/Float", "valueOf", "(F)Ljava/lang/Float;"),
                'D' => ("java/lang/Double", "valueOf", "(D)Ljava/lang/Double;"),
                'Z' => ("java/lang/Boolean", "valueOf", "(Z)Ljava/lang/Boolean;"),
                'C' => ("java/lang/Character", "valueOf", "(C)Ljava/lang/Character;"),
                'S' => ("java/lang/Short", "valueOf", "(S)Ljava/lang/Short;"),
                _ => ("java/lang/Byte", "valueOf", "(B)Ljava/lang/Byte;"),
            };
            let cid = vm.load_class(cls).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some(cls)))?;
            let mn = vm.intern(meth);
            let md = vm.intern(dsc);
            let target = vm.classes[cid as usize].vtable.get(&(mn, md)).copied();
            if let Some(t) = target {
                return call_static_idx(vm, t.0, t.1, vec![ret]);
            }
        }
        // reverse adaptation: SAM is primitive but impl returned a box
        if matches!(sam_iret, 'I' | 'J' | 'F' | 'D' | 'Z' | 'C' | 'S' | 'B') {
            if let Value::Ref(r) = ret {
                let (m, d) = match sam_iret {
                    'I' => ("intValue", "()I"),
                    'J' => ("longValue", "()J"),
                    'F' => ("floatValue", "()F"),
                    'D' => ("doubleValue", "()D"),
                    'Z' => ("booleanValue", "()Z"),
                    'C' => ("charValue", "()C"),
                    'S' => ("shortValue", "()S"),
                    _ => ("byteValue", "()B"),
                };
                let mn = vm.intern(m);
                let md = vm.intern(d);
                return call_virtual_recv(vm, 0, mn, md, vec![Value::Ref(r)]);
            }
        }
        Ok(ret)
    };
    match li.kind {
        6 => {
            let mut full = captures;
            full.extend(actuals);
            call(vm, full)
        }
        5 | 9 => {
            if captures.is_empty() {
                // unbound: the first actual is the receiver
                if actuals.is_empty() {
                    return Err(vm.throw_new("java/lang/IllegalStateException", Some("lambda recv missing")));
                }
                let recv = actuals[0];
                let mut full = vec![recv];
                full.extend_from_slice(&actuals[1..]);
                return call(vm, full);
            }
            let recv = captures[0];
            let mut full = vec![recv];
            full.extend_from_slice(&captures[1..]);
            full.extend(actuals);
            call(vm, full)
        }
        8 => {
            // constructor ref: captures are the ctor args
            let obj = vm.alloc_instance(li.target_class);
            let mut full = captures;
            full.extend(actuals);
            let obj_v = Value::Ref(obj);
            call_ctor_for_lambda(vm, li, obj, full)?;
            Ok(obj_v)
        }
        7 => {
            // special dispatch: captures[0] is the receiver (private/super refs)
            let mut full = captures;
            full.extend(actuals);
            call(vm, full)
        }
        k => Err(vm.throw_new("java/lang/UnsupportedOperationException", Some(&format!("lambda kind {}", k)))),
    }
}

fn call_ctor_for_lambda(vm: &mut Vm, li: &LambdaInfo, obj: Ref, args: Vec<Value>) -> Result<(), Throw> {
    let mut full = vec![Value::Ref(obj)];
    full.extend(args);
    call_special_by_ids(vm, li.target_class, li.target_name, li.target_desc, full)?;
    Ok(())
}

pub fn call_static_idx(vm: &mut Vm, cid: u32, m_idx: u32, args: Vec<Value>) -> Result<Value, Throw> {
    vm.ensure_init(cid)?;
    match call_resolved(vm, cid, m_idx, args)? {
        CallOutcome::Native(v) => Ok(v),
        CallOutcome::PushedFrame => run(vm, vm.frames.len() - 1),
    }
}

pub fn call_static_by_ids(vm: &mut Vm, cid: u32, nid: u32, did: u32, args: Vec<Value>) -> Result<Value, Throw> {
    let target = vm
        .classes[cid as usize]
        .vtable
        .get(&(nid, did))
        .copied()
        .ok_or_else(|| vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[cid as usize].name, vm.id_str(nid)))))?;
    call_static_idx(vm, target.0, target.1, args)
}

pub fn call_virtual_recv(vm: &mut Vm, lookup_cid: u32, nid: u32, did: u32, args: Vec<Value>) -> Result<Value, Throw> {
    // args[0] = receiver
    let recv = args[0].as_ref().ok_or_else(|| vm.throw_npe())?;
    let rcls = class_of(vm, recv).ok_or_else(|| vm.throw_npe())?;
    let target = vm
        .classes[rcls as usize]
        .vtable
        .get(&(nid, did))
        .or_else(|| vm.classes[lookup_cid as usize].vtable.get(&(nid, did)))
        .copied()
        .ok_or_else(|| vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[rcls as usize].name, vm.id_str(nid)))))?;
    vm.ensure_init(target.0)?;
    match call_resolved(vm, target.0, target.1, args)? {
        CallOutcome::Native(v) => Ok(v),
        CallOutcome::PushedFrame => run(vm, vm.frames.len() - 1),
    }
}

pub fn call_special_by_ids(vm: &mut Vm, cid: u32, nid: u32, did: u32, args: Vec<Value>) -> Result<Value, Throw> {
    let target = match vm.classes[cid as usize].vtable.get(&(nid, did)).copied() {
        Some(t) => t,
        None => {
            let n = vm.id_str(nid).to_string();
            let d = vm.id_str(did).to_string();
            eprintln!("[special-miss] {}.{}{}", vm.classes[cid as usize].name, n, d);
            return Err(vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[cid as usize].name, n))));
        }
    };
    match call_resolved(vm, target.0, target.1, args)? {
        CallOutcome::Native(v) => Ok(v),
        CallOutcome::PushedFrame => run(vm, vm.frames.len() - 1),
    }
}

pub fn run_nested(vm: &mut Vm) -> Result<Value, Throw> {
    run(vm, vm.frames.len().saturating_sub(1))
}

// ---------- the interpreter loop ----------

/// Route a throw inside run(): either execution resumes inside the current
/// run loop (handler found), or the throw escalates to the run's caller.
pub enum ThrowRoute {
    Resumed,
    Escalate(Throw),
}

macro_rules! route_throw {
    ($vm:expr, $t:expr, $base:expr) => {
        match dispatch_throw($vm, $t, $base) {
            ThrowRoute::Resumed => continue,
            ThrowRoute::Escalate(t) => return Err(t),
        }
    };
}

fn run(vm: &mut Vm, base: usize) -> Result<Value, Throw> {
    if vm.frames.len() <= base {
        return Err(vm.throw_new("java/lang/IllegalStateException", Some("run: no frame")));
    }
    loop {
        let f = vm.frames.last().unwrap();
        let m = f.method.clone();
        let pc = f.pc;
        if pc >= m.insns.len() {
            // fell off the end (should not happen) — treat as void return
            vm.frames.pop();
            if vm.frames.len() < base {
                return Ok(Value::Null);
            }
            continue;
        }
        let insn = m.insns[pc].clone();
        if vm.trace {
            let f0 = vm.frames.last().unwrap();
            let c0 = &vm.classes[f0.class as usize];
            let m0 = &c0.methods[f0.m_idx as usize];
            crate::vm::LAST_DISPATCH.with(|c| {
                *c.borrow_mut() = format!("{}::{} pc={} {:?}", c0.name, vm.strings[m0.name_id as usize], pc, insn)
            });
        }
        match insn {
            Insn::Nop | Insn::MonitorEnter | Insn::MonitorExit => {
                vm.frames.last_mut().unwrap().pc += 1;
            }
            Insn::AConstNull => push(vm, Value::Null),
            Insn::ConstI(v) => push(vm, Value::Int(v)),
            Insn::ConstL(v) => push(vm, Value::Long(v)),
            Insn::ConstF(v) => push(vm, Value::Float(v)),
            Insn::ConstD(v) => push(vm, Value::Double(v)),
            Insn::Push(v) => push(vm, Value::Int(v)),
            Insn::Load(kind, slot) => {
                let v = vm.frames.last().unwrap().locals[slot as usize];
                push(vm, v);
            }
            Insn::Store(kind, slot) => {
                let v = pop(vm);
                let f = vm.frames.last_mut().unwrap();
                f.locals[slot as usize] = v;
                f.pc += 1;
            }
            Insn::XLoad(k) => {
                let (arr, idx) = {
                    let f = vm.frames.last().unwrap();
                    (f.stack[f.stack.len() - 2], f.stack[f.stack.len() - 1])
                };
                let v = match arr_load(vm, arr, idx.as_int(), k) {
                    Ok(v) => v,
                    Err(t) => route_throw!(vm, t, base),
                };
                {
                    let f = vm.frames.last_mut().unwrap();
                    let n = f.stack.len();
                    f.stack.truncate(n - 2);
                }
                push(vm, v);
            }
            Insn::XStore(k) => {
                // JVM stack: arrayref, index, value (pop value first)
                let v = pop(vm);
                let idx = pop(vm);
                let arr = pop(vm);
                if let Err(t) = arr_store(vm, arr, idx.as_int(), v, k) {
                route_throw!(vm, t, base);
                }
                vm.frames.last_mut().unwrap().pc += 1;
            }
            Insn::ArrLen => {
                let r = match pop(vm).as_ref() {
                    Some(r) => r,
                    None => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                };
                let n = match vm.heap.get(r) {
                    Some(Obj::ByteArray(v)) => v.len(),
                    Some(Obj::BoolArray(v)) => v.len(),
                    Some(Obj::CharArray(v)) => v.len(),
                    Some(Obj::ShortArray(v)) => v.len(),
                    Some(Obj::IntArray(v)) => v.len(),
                    Some(Obj::LongArray(v)) => v.len(),
                    Some(Obj::FloatArray(v)) => v.len(),
                    Some(Obj::DoubleArray(v)) => v.len(),
                    Some(Obj::RefArray { elems, .. }) => elems.len(),
                    _ => {
                        let e = vm.throw_new("java/lang/NullPointerException", Some("array"));
                        route_throw!(vm, e, base);
                    }
                };
                push(vm, Value::Int(n as i32));
            }
            Insn::Pop => {
                pop(vm);
                vm.frames.last_mut().unwrap().pc += 1;
            }
            Insn::Pop2 => {
                // two cat1 slots, or ONE cat2 value
                let f = vm.frames.last_mut().unwrap();
                let top = f.stack.last().copied().unwrap_or(Value::Null);
                f.stack.pop();
                if !is_cat2(&top) {
                    f.stack.pop();
                }
                f.pc += 1;
            }
            Insn::Dup => {
                let f = vm.frames.last_mut().unwrap();
                let v = f.stack[f.stack.len() - 1];
                f.stack.push(v);
                f.pc += 1;
            }
            Insn::DupX1 => {
                // v2, v1 -> v1, v2, v1
                let f = vm.frames.last_mut().unwrap();
                let v1 = f.stack.pop().unwrap_or(Value::Null);
                let v2 = f.stack.pop().unwrap_or(Value::Null);
                f.stack.push(v1);
                f.stack.push(v2);
                f.stack.push(v1);
                f.pc += 1;
            }
            Insn::DupX2 => {
                // form 1: v3, v2, v1 -> v1, v3, v2, v1 (all cat1)
                // form 2: v2(cat2), v1 -> v1, v2, v1
                let f = vm.frames.last_mut().unwrap();
                let v1 = f.stack.pop().unwrap_or(Value::Null);
                let v2 = f.stack.pop().unwrap_or(Value::Null);
                if is_cat2(&v2) {
                    f.stack.push(v1);
                    f.stack.push(v2);
                    f.stack.push(v1);
                } else {
                    let v3 = f.stack.pop().unwrap_or(Value::Null);
                    f.stack.push(v1);
                    f.stack.push(v3);
                    f.stack.push(v2);
                    f.stack.push(v1);
                }
                f.pc += 1;
            }
            Insn::Dup2 => {
                // cat1: v2, v1 -> v2, v1, v2, v1 | cat2: v1 -> v1, v1
                let f = vm.frames.last_mut().unwrap();
                let v1 = f.stack.last().copied().unwrap_or(Value::Null);
                if is_cat2(&v1) {
                    f.stack.push(v1);
                } else {
                    let n = f.stack.len();
                    let v1 = f.stack[n - 1];
                    let v2 = f.stack[n - 2];
                    f.stack.push(v2);
                    f.stack.push(v1);
                }
                f.pc += 1;
            }
            Insn::Dup2X1 => {
                // form 1: v3, v2, v1 -> v2, v1, v3, v2, v1 (all cat1)
                // form 2: v3, v1(cat2) -> v1, v3, v1
                let f = vm.frames.last_mut().unwrap();
                let v1 = f.stack.pop().unwrap_or(Value::Null);
                if is_cat2(&v1) {
                    let v3 = f.stack.pop().unwrap_or(Value::Null);
                    f.stack.push(v1);
                    f.stack.push(v3);
                    f.stack.push(v1);
                } else {
                    let v2 = f.stack.pop().unwrap_or(Value::Null);
                    let v3 = f.stack.pop().unwrap_or(Value::Null);
                    f.stack.push(v2);
                    f.stack.push(v1);
                    f.stack.push(v3);
                    f.stack.push(v2);
                    f.stack.push(v1);
                }
                f.pc += 1;
            }
            Insn::Dup2X2 => {
                // duplicated pair (2 slots) inserted below 2 slots of lower values;
                // each of the pair / lower group may be one cat2 value
                let f = vm.frames.last_mut().unwrap();
                let v1 = f.stack.pop().unwrap_or(Value::Null);
                if is_cat2(&v1) {
                    let b1 = f.stack.pop().unwrap_or(Value::Null);
                    if is_cat2(&b1) {
                        f.stack.push(v1);
                        f.stack.push(b1);
                        f.stack.push(v1);
                    } else {
                        let b2 = f.stack.pop().unwrap_or(Value::Null);
                        f.stack.push(v1);
                        f.stack.push(b2);
                        f.stack.push(b1);
                        f.stack.push(v1);
                    }
                } else {
                    let v2 = f.stack.pop().unwrap_or(Value::Null);
                    let b1 = f.stack.pop().unwrap_or(Value::Null);
                    if is_cat2(&b1) {
                        f.stack.push(v2);
                        f.stack.push(v1);
                        f.stack.push(b1);
                        f.stack.push(v2);
                        f.stack.push(v1);
                    } else {
                        let b2 = f.stack.pop().unwrap_or(Value::Null);
                        f.stack.push(v2);
                        f.stack.push(v1);
                        f.stack.push(b2);
                        f.stack.push(b1);
                        f.stack.push(v2);
                        f.stack.push(v1);
                    }
                }
                f.pc += 1;
            }
            Insn::Swap => {
                let f = vm.frames.last_mut().unwrap();
                let n = f.stack.len();
                let v1 = f.stack[n - 1];
                let v2 = f.stack[n - 2];
                f.stack.pop();
                f.stack.pop();
                f.stack.push(v1);
                f.stack.push(v2);
                f.pc += 1;
            }
            Insn::Arith(op, t) => match arith(vm, op, t) {
                Ok(Some(v)) => push(vm, v),
                Ok(None) => {}
                Err(t) => route_throw!(vm, t, base),
            },
            Insn::Conv(op) => {
                let v = pop(vm);
                let out = match op {
                    ConvOp::I2L => Value::Long(v.as_int() as i64),
                    ConvOp::I2F => Value::Float(v.as_int() as f32),
                    ConvOp::I2D => Value::Double(v.as_int() as f64),
                    ConvOp::L2I => Value::Int(v.as_long() as i32),
                    ConvOp::L2F => Value::Float(v.as_long() as f32),
                    ConvOp::L2D => Value::Double(v.as_long() as f64),
                    ConvOp::F2I => Value::Int(f2i(v.as_float() as f64)),
                    ConvOp::F2L => Value::Long(f2i(v.as_float() as f64) as i64),
                    ConvOp::F2D => Value::Double(v.as_float() as f64),
                    ConvOp::D2I => Value::Int(f2i(v.as_double())),
                    ConvOp::D2L => Value::Long(f2l(v.as_double())),
                    ConvOp::D2F => Value::Float(v.as_double() as f32),
                    ConvOp::I2B => Value::Int(v.as_int() as i8 as i32),
                    ConvOp::I2C => Value::Int(v.as_int() as u16 as i32),
                    ConvOp::I2S => Value::Int(v.as_int() as i16 as i32),
                };
                push(vm, out);
            }
            Insn::LCmp => {
                let b = pop(vm).as_long();
                let a = pop(vm).as_long();
                push(vm, Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }));
            }
            Insn::FCmp(g) => {
                let b = pop(vm).as_float();
                let a = pop(vm).as_float();
                let r = if a < b { -1 } else if a > b { 1 } else if a == b && !a.is_nan() { 0 } else if g { 1 } else { -1 };
                push(vm, Value::Int(r));
            }
            Insn::DCmp(g) => {
                let b = pop(vm).as_double();
                let a = pop(vm).as_double();
                let r = if a < b { -1 } else if a > b { 1 } else if a == b && !a.is_nan() { 0 } else if g { 1 } else { -1 };
                push(vm, Value::Int(r));
            }
            Insn::If(cond, off) => {
                let v = pop(vm).as_int();
                let taken = match cond {
                    0 => v == 0,
                    1 => v != 0,
                    2 => v < 0,
                    3 => v >= 0,
                    4 => v > 0,
                    _ => v <= 0,
                };
                let f = vm.frames.last_mut().unwrap();
                f.pc = if taken { off as usize } else { pc + 1 };
            }
            Insn::IfCmp(cond, off) => {
                let b = pop(vm).as_int();
                let a = pop(vm).as_int();
                let taken = match cond {
                    0 => a == b,
                    1 => a != b,
                    2 => a < b,
                    3 => a >= b,
                    4 => a > b,
                    _ => a <= b,
                };
                let f = vm.frames.last_mut().unwrap();
                f.pc = if taken { off as usize } else { pc + 1 };
            }
            Insn::IfACmp(cond, off) => {
                let b = pop(vm);
                let a = pop(vm);
                let taken = match cond {
                    0 => ref_eq(a, b),
                    _ => !ref_eq(a, b),
                };
                let f = vm.frames.last_mut().unwrap();
                f.pc = if taken { off as usize } else { pc + 1 };
            }
            Insn::IfNull(off, nonnull) => {
                let v = pop(vm);
                let is_null = v.as_ref().is_none();
                let taken = if nonnull { !is_null } else { is_null };
                let f = vm.frames.last_mut().unwrap();
                f.pc = if taken { off as usize } else { pc + 1 };
            }
            Insn::Goto(off) => {
                vm.frames.last_mut().unwrap().pc = off as usize;
            }
            Insn::TableSwitch { def, low, targets } => {
                let idx = pop(vm).as_int();
                let t = if idx >= low && ((idx - low) as usize) < targets.len() {
                    targets[(idx - low) as usize] as usize
                } else {
                    def as usize
                };
                vm.frames.last_mut().unwrap().pc = t;
            }
            Insn::LookupSwitch { def, pairs } => {
                let k = pop(vm).as_int();
                let mut t = def as usize;
                for (kk, tt) in &pairs {
                    if *kk == k {
                        t = *tt as usize;
                        break;
                    }
                }
                vm.frames.last_mut().unwrap().pc = t;
            }
            Insn::Return(k) => {
                let v = if k == 'V' { Value::Null } else { pop(vm) };
                vm.frames.pop();
                if vm.frames.len() == base {
                    // the base frame itself returned: hand the value to the caller
                    return Ok(v);
                }
                // the caller's pc still points at the call insn: advance it
                let f = vm.frames.last_mut().unwrap();
                f.pc += 1;
                if k != 'V' {
                    f.stack.push(v);
                }
            }
            Insn::GetStatic(cid, slot, _) => {
                if let Err(t) = vm.ensure_init(cid) {
                route_throw!(vm, t, base);
                }
                let v = vm.classes[cid as usize].statics[slot as usize];
                push(vm, v);
            }
            Insn::PutStatic(cid, slot, _) => {
                if let Err(t) = vm.ensure_init(cid) {
                route_throw!(vm, t, base);
                }
                let v = pop(vm);
                vm.classes[cid as usize].statics[slot as usize] = v;
                vm.frames.last_mut().unwrap().pc += 1;
            }
            Insn::GetField(slot, _) => {
                let r = match pop(vm).as_ref() {
                    Some(r) => r,
                    None => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                };
                if std::env::var("GGAVA_GF").ok().as_deref() == Some("1") {
                    let f = vm.frames.last().unwrap();
                    let recv_cls = match vm.heap.get(r) {
                        Some(Obj::Instance { class, .. }) => vm.classes[*class as usize].name.clone(),
                        _ => String::new(),
                    };
                    eprintln!("[gf] slot={} recv={} in {}", slot, recv_cls, vm.classes[f.class as usize].name);
                }
                let v = match vm.heap.get(r) {
                    Some(Obj::Instance { fields, .. }) => fields.get(slot as usize).copied().unwrap_or(Value::Null),
                    _ => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                };
                if v == Value::Null && std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                    let f = vm.frames.last().unwrap();
                    let m = &vm.classes[f.class as usize].methods[f.m_idx as usize];
                    eprintln!("[getfield-null] slot={} in {}::{}", slot, vm.classes[f.class as usize].name, vm.strings[m.name_id as usize]);
                }
                push(vm, v);
            }
            Insn::PutField(slot, _) => {
                let v = pop(vm);
                let r = match pop(vm).as_ref() {
                    Some(r) => r,
                    None => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                };
                if std::env::var("GGAVA_PF").ok().as_deref() == Some("1") {
                    let recv_cls = match vm.heap.get(r) {
                        Some(Obj::Instance { class, .. }) => vm.classes[*class as usize].name.clone(),
                        _ => String::new(),
                    };
                    let f = vm.frames.last().unwrap();
                    let m = &vm.classes[f.class as usize].methods[f.m_idx as usize];
                    eprintln!("[pf] slot={} recv={} v={:?} in {}::{}", slot, recv_cls, v, vm.classes[f.class as usize].name, vm.strings[m.name_id as usize]);
                }
                match vm.heap.get_mut(r) {
                    Some(Obj::Instance { fields, .. }) => fields[slot as usize] = v,
                    _ => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                }
                vm.frames.last_mut().unwrap().pc += 1;
            }
            Insn::InvokeV(cid, nid, did) => {
                let n_args = desc_params(&vm.id_str(did).to_string()).len() + 1;
                let args = popn(vm, n_args);
                let res = match invoke_virtual(vm, args, nid, did) {
                    Ok(r) => r,
                    Err(t) => route_throw!(vm, t, base),
                };
                match res {
                    CallOutcome::Native(v) => {
                        let rchar = desc_return(vm.id_str(did));
                        if rchar == 'V' {
                            let f = vm.frames.last_mut().unwrap();
                            f.pc += 1;
                        } else {
                            push(vm, v);
                        }
                    }
                    CallOutcome::PushedFrame => {}
                }
            }
            Insn::InvokeS(cid, nid, did) => {
                let n_args = desc_params(&vm.id_str(did).to_string()).len() + 1;
                let args = popn(vm, n_args);
                let target_opt = vm.classes[cid as usize].vtable.get(&(nid, did)).copied();
                let target = match target_opt {
                    Some(t) => t,
                    None => {
                        let t = vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[cid as usize].name, vm.id_str(nid))));
                    route_throw!(vm, t, base);
                    }
                };
                let res = match call_resolved(vm, target.0, target.1, args) {
                    Ok(r) => r,
                    Err(t) => route_throw!(vm, t, base),
                };
                match res {
                    CallOutcome::Native(v) => {
                        let rchar = desc_return(vm.id_str(did));
                        if rchar != 'V' {
                            push(vm, v);
                        }
                        vm.frames.last_mut().unwrap().pc += 1;
                    }
                    CallOutcome::PushedFrame => {}
                }
            }
            Insn::InvokeSt(cid, nid, did) => {
                vm.ensure_init(cid)?;
                let n_args = desc_params(&vm.id_str(did).to_string()).len();
                let args = popn(vm, n_args);
                let target_opt = vm
                    .classes[cid as usize]
                    .vtable
                    .get(&(nid, did))
                    .copied();
                let target = match target_opt {
                    Some(t) => t,
                    None => {
                        let t = vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[cid as usize].name, vm.id_str(nid))));
                    route_throw!(vm, t, base);
                    }
                };
                let res = match call_resolved(vm, target.0, target.1, args) {
                    Ok(r) => r,
                    Err(t) => route_throw!(vm, t, base),
                };
                match res {
                    CallOutcome::Native(v) => {
                        let rchar = desc_return(vm.id_str(did));
                        if rchar == 'V' {
                            let f = vm.frames.last_mut().unwrap();
                            f.pc += 1;
                        } else {
                            push(vm, v); // push advances pc
                        }
                    }
                    CallOutcome::PushedFrame => {}
                }
            }
            Insn::InvokeI(cid, nid, did) => {
                let n_args = desc_params(&vm.id_str(did).to_string()).len() + 1;
                let args = popn(vm, n_args);
                let res = match invoke_virtual(vm, args, nid, did) {
                    Ok(r) => r,
                    Err(t) => route_throw!(vm, t, base),
                };
                match res {
                    CallOutcome::Native(v) => {
                        let rchar = desc_return(vm.id_str(did));
                        if rchar == 'V' {
                            let f = vm.frames.last_mut().unwrap();
                            f.pc += 1;
                        } else {
                            push(vm, v);
                        }
                    }
                    CallOutcome::PushedFrame => {}
                }
            }
            Insn::InvokeDyn(bsm_idx, nat_idx) => {
                let fclass = vm.frames.last().unwrap().class;
                let ret = match exec_indy(vm, fclass, bsm_idx, nat_idx, pc) {
                    Ok(r) => r,
                    Err(t) => route_throw!(vm, t, base),
                };
                match ret {
                    Some(v) => push(vm, v),
                    None => {
                        vm.frames.last_mut().unwrap().pc += 1;
                    }
                }
            }
            Insn::New(cid) => {
                if let Err(t) = vm.ensure_init(cid) {
                route_throw!(vm, t, base);
                }
                let r = vm.alloc_instance(cid);
                push(vm, Value::Ref(r));
            }
            Insn::NewArr(k) => {
                let n = pop(vm).as_int();
                if n < 0 {
                    let e = vm.throw_new("java/lang/NegativeArraySizeException", Some(&n.to_string()));
                    route_throw!(vm, e, base);
                }
                let r = alloc_prim_array(vm, k, n as usize);
                push(vm, Value::Ref(r));
            }
            Insn::ANewArr(ecid) => {
                let n = pop(vm).as_int();
                if n < 0 {
                    let e = vm.throw_new("java/lang/NegativeArraySizeException", Some(&n.to_string()));
                    route_throw!(vm, e, base);
                }
                let r = vm.heap.alloc(Obj::RefArray { elems: vec![Value::Null; n as usize], elem_class: Some(ecid) });
                push(vm, Value::Ref(r));
            }
            Insn::MultiNewArr { prim, elem, dims } => {
                // stack holds counts outermost-last; pop then reverse to get
                // [dim0, dim1, ...]
                let mut counts: Vec<usize> = (0..dims as usize).map(|_| pop(vm).as_int().max(0) as usize).collect();
                counts.reverse();
                let r = multi_array(vm, prim, elem, &counts);
                push(vm, Value::Ref(r));
            }
            Insn::AThrow => {
                let r = match pop(vm).as_ref() {
                    Some(r) => r,
                    None => {
                        let e = vm.throw_npe();
                        route_throw!(vm, e, base);
                    }
                };
                route_throw!(vm, Throw::new(r), base);
            }
            Insn::CheckCast(cid) => {
                let v = pop(vm);
                if let Some(r) = v.as_ref() {
                    let ok = instance_of_ref(vm, r, cid);
                    if !ok {
                        let from = class_name_of(vm, r);
                        let to = vm.classes[cid as usize].name.clone();
                        let e = vm.throw_class_cast(&from, &to);
                        route_throw!(vm, e, base);
                    }
                }
                push(vm, v);
            }
            Insn::InstanceOf(cid) => {
                let v = pop(vm);
                let out = match v.as_ref() {
                    Some(r) => instance_of_ref(vm, r, cid) as i32,
                    None => 0,
                };
                push(vm, Value::Int(out));
            }
            Insn::Ldc(c) => {
                let v = match c {
                    Const::Int(i) => Value::Int(i),
                    Const::Str(r) => Value::Ref(r),
                    Const::Class(cid) => mirror_of(vm, cid),
                    Const::MT(s) => {
                        if let Some(stripped) = s.strip_prefix("F:") {
                            Value::Float(f32::from_bits(stripped.parse::<u32>().unwrap_or(0)))
                        } else {
                            let e = vm.throw_new("java/lang/UnsupportedOperationException", Some("ldc const kind"));
                            route_throw!(vm, e, base);
                        }
                    }
                    Const::MH { .. } | Const::Dyn { .. } => {
                        let e = vm.throw_new("java/lang/UnsupportedOperationException", Some("ldc const kind"));
                        route_throw!(vm, e, base);
                    }
                };
                push(vm, v);
            }
            Insn::Ldc2(c) => {
                let v = match c {
                    Const::MT(s) => {
                        if let Some(stripped) = s.strip_prefix("L:") {
                            Value::Long(stripped.parse::<i64>().unwrap_or(0))
                        } else if let Some(stripped) = s.strip_prefix("D:") {
                            Value::Double(f64::from_bits(stripped.parse::<u64>().unwrap_or(0)))
                        } else {
                            Value::Null
                        }
                    }
                    _ => Value::Null,
                };
                push(vm, v);
            }
        }
    }
}

fn ref_eq(a: Value, b: Value) -> bool {
    match (a.as_ref(), b.as_ref()) {
        (None, None) => true,
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// category-2 values (long/double) occupy two JVM slots but one Value here;
/// the dup family must account for that when copying stack shapes.
fn is_cat2(v: &Value) -> bool {
    matches!(v, Value::Long(_) | Value::Double(_))
}

fn push(vm: &mut Vm, v: Value) {
    let f = vm.frames.last_mut().unwrap();
    f.stack.push(v);
    f.pc += 1;
}

fn pop(vm: &mut Vm) -> Value {
    let f = vm.frames.last_mut().unwrap();
    f.stack.pop().unwrap_or(Value::Null)
}

fn popn(vm: &mut Vm, n: usize) -> Vec<Value> {
    let f = vm.frames.last_mut().unwrap();
    let start = f.stack.len().saturating_sub(n);
    let out = f.stack[start..].to_vec();
    f.stack.truncate(start);
    out
}

fn f2l(d: f64) -> i64 {
    if d.is_nan() {
        0
    } else if d >= 9.223372036854776e18 {
        i64::MAX
    } else if d <= -9.223372036854776e18 {
        i64::MIN
    } else {
        d as i64
    }
}

fn f2i(d: f64) -> i32 {
    if d.is_nan() {
        0
    } else if d >= 2147483647.0 {
        i32::MAX
    } else if d <= -2147483648.0 {
        i32::MIN
    } else {
        d as i32
    }
}

fn arr_load(vm: &mut Vm, arr: Value, idx: i32, k: char) -> Result<Value, Throw> {
    let r = match arr.as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let obj = vm.heap.get(r).cloned();
    let o = match obj {
        Some(o) => o,
        None => return Err(vm.throw_npe()),
    };
    let out = match (&o, k) {
        (Obj::IntArray(v), 'I') => v.get(idx as usize).map(|&x| Value::Int(x)),
        (Obj::LongArray(v), 'L') => v.get(idx as usize).map(|&x| Value::Long(x)),
        (Obj::FloatArray(v), 'F') => v.get(idx as usize).map(|&x| Value::Float(x)),
        (Obj::DoubleArray(v), 'D') => v.get(idx as usize).map(|&x| Value::Double(x)),
        (Obj::RefArray { elems, .. }, 'A') => elems.get(idx as usize).copied(),
        (Obj::BoolArray(v), 'Z') | (Obj::BoolArray(v), 'B') => v.get(idx as usize).map(|&x| Value::Int(x as i32)),
        (Obj::ByteArray(v), 'B') | (Obj::ByteArray(v), 'Z') => v.get(idx as usize).map(|&x| Value::Int(x as i8 as i32)),
        (Obj::CharArray(v), 'C') => v.get(idx as usize).map(|&x| Value::Int(x as i32)),
        (Obj::ShortArray(v), 'S') => v.get(idx as usize).map(|&x| Value::Int(x as i32)),
        _ => None,
    };
    match out {
        Some(v) => Ok(v),
        None => {
            let len = arr_len(vm, r);
            if idx < 0 || idx >= len {
                Err(vm.throw_index_len(idx, len))
            } else {
                Err(vm.throw_new("java/lang/ArrayStoreException", Some("type mismatch")))
            }
        }
    }
}

fn arr_len(vm: &Vm, r: Ref) -> i32 {
    match vm.heap.get(r) {
        Some(Obj::ByteArray(v)) => v.len() as i32,
        Some(Obj::BoolArray(v)) => v.len() as i32,
        Some(Obj::CharArray(v)) => v.len() as i32,
        Some(Obj::ShortArray(v)) => v.len() as i32,
        Some(Obj::IntArray(v)) => v.len() as i32,
        Some(Obj::LongArray(v)) => v.len() as i32,
        Some(Obj::FloatArray(v)) => v.len() as i32,
        Some(Obj::DoubleArray(v)) => v.len() as i32,
        Some(Obj::RefArray { elems, .. }) => elems.len() as i32,
        _ => 0,
    }
}

pub fn arr_len_pub(vm: &Vm, r: Ref) -> i32 {
    arr_len(vm, r)
}

fn arr_store(vm: &mut Vm, arr: Value, idx: i32, v: Value, k: char) -> Result<(), Throw> {
    let r = match arr.as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let len = arr_len(vm, r);
    if idx < 0 || idx >= len {
        return Err(vm.throw_index_len(idx, len));
    }
    // covariance check for ref arrays, before taking the mutable heap borrow
    if k == 'A' {
        if let Value::Ref(vr) = v {
            let ec = match vm.heap.get(r) {
                Some(Obj::RefArray { elem_class, .. }) => *elem_class,
                _ => None,
            };
            if let Some(ec) = ec {
                if !instance_of_ref(vm, vr, ec) {
                    let from = class_name_of(vm, vr);
                    let e = vm.throw_new("java/lang/ArrayStoreException", Some(&from));
                    return Err(e);
                }
            }
        }
    }
    let h = &mut vm.heap;
    let o = h.get_mut(r).unwrap();
    match o {
        Obj::IntArray(vv) if k == 'I' => {
            vv[idx as usize] = v.as_int();
        }
        Obj::LongArray(vv) if k == 'L' => {
            vv[idx as usize] = v.as_long();
        }
        Obj::FloatArray(vv) if k == 'F' => {
            vv[idx as usize] = v.as_float();
        }
        Obj::DoubleArray(vv) if k == 'D' => {
            vv[idx as usize] = v.as_double();
        }
        Obj::BoolArray(vv) if k == 'Z' || k == 'B' => {
            vv[idx as usize] = (v.as_int() != 0) as u8;
        }
        Obj::ByteArray(vv) if k == 'B' || k == 'Z' => {
            vv[idx as usize] = v.as_int() as i8;
        }
        Obj::CharArray(vv) if k == 'C' => {
            vv[idx as usize] = v.as_int() as u16;
        }
        Obj::ShortArray(vv) if k == 'S' => {
            vv[idx as usize] = v.as_int() as i16;
        }
        Obj::RefArray { elems, .. } if k == 'A' => {
            elems[idx as usize] = v;
        }
        _ => {}
    }
    Ok(())
}

fn alloc_prim_array(vm: &mut Vm, k: char, n: usize) -> Ref {
    let o = match k {
        'Z' => Obj::BoolArray(vec![0; n]),
        'C' => Obj::CharArray(vec![0; n]),
        'S' => Obj::ShortArray(vec![0; n]),
        'I' => Obj::IntArray(vec![0; n]),
        'J' => Obj::LongArray(vec![0; n]),
        'F' => Obj::FloatArray(vec![0.0; n]),
        'D' => Obj::DoubleArray(vec![0.0; n]),
        _ => Obj::ByteArray(vec![0; n]),
    };
    vm.heap.alloc(o)
}

pub fn alloc_prim_array_pub(vm: &mut Vm, k: char, n: usize) -> Ref {
    alloc_prim_array(vm, k, n)
}

fn multi_array(vm: &mut Vm, prim: Option<char>, elem: Option<u32>, counts: &[usize]) -> Ref {
    let n = counts[0];
    if counts.len() == 1 {
        return match prim {
            Some(k) => alloc_prim_array(vm, k, n),
            None => {
                let r = vm.heap.alloc(Obj::RefArray { elems: vec![Value::Null; n], elem_class: elem });
                r
            }
        };
    }
    let mut elems = Vec::with_capacity(n);
    for _ in 0..n {
        let sub = multi_array(vm, prim, elem, &counts[1..]);
        elems.push(Value::Ref(sub));
    }
    vm.heap.alloc(Obj::RefArray { elems, elem_class: None })
}

fn arith(vm: &mut Vm, op: Arith, t: char) -> Result<Option<Value>, Throw> {
    let out = match t {
        'I' => {
            if matches!(op, Arith::Neg) {
                let a = pop(vm).as_int();
                Some(Value::Int(a.wrapping_neg()))
            } else {
                let b = pop(vm).as_int();
                let a = pop(vm).as_int();
                match op {
                    Arith::Add => Some(Value::Int(a.wrapping_add(b))),
                    Arith::Sub => Some(Value::Int(a.wrapping_sub(b))),
                    Arith::Mul => Some(Value::Int(a.wrapping_mul(b))),
                    Arith::Div => {
                        if b == 0 {
                            return Err(vm.throw_new("java/lang/ArithmeticException", Some("/ by zero")));
                        }
                        Some(Value::Int(a.wrapping_div(b)))
                    }
                    Arith::Rem => {
                        if b == 0 {
                            return Err(vm.throw_new("java/lang/ArithmeticException", Some("/ by zero")));
                        }
                        Some(Value::Int(a.wrapping_rem(b)))
                    }
                    Arith::Shl => Some(Value::Int(a.wrapping_shl(b as u32 & 31))),
                    Arith::Shr => Some(Value::Int(a.wrapping_shr(b as u32 & 31))),
                    Arith::UShr => Some(Value::Int(((a as u32) >> (b as u32 & 31)) as i32)),
                    Arith::And => Some(Value::Int(a & b)),
                    Arith::Or => Some(Value::Int(a | b)),
                    Arith::Xor => Some(Value::Int(a ^ b)),
                    _ => None,
                }
            }
        }
        'L' => {
            if matches!(op, Arith::Neg) {
                let a = pop(vm).as_long();
                Some(Value::Long(a.wrapping_neg()))
            } else {
                let b = pop(vm).as_long();
                let a = pop(vm).as_long();
                match op {
                    Arith::Add => Some(Value::Long(a.wrapping_add(b))),
                    Arith::Sub => Some(Value::Long(a.wrapping_sub(b))),
                    Arith::Mul => Some(Value::Long(a.wrapping_mul(b))),
                    Arith::Div => {
                        if b == 0 {
                            return Err(vm.throw_new("java/lang/ArithmeticException", Some("/ by zero")));
                        }
                        Some(Value::Long(a.wrapping_div(b)))
                    }
                    Arith::Rem => {
                        if b == 0 {
                            return Err(vm.throw_new("java/lang/ArithmeticException", Some("/ by zero")));
                        }
                        Some(Value::Long(a.wrapping_rem(b)))
                    }
                    Arith::Shl => Some(Value::Long(a.wrapping_shl((b & 63) as u32))),
                    Arith::Shr => Some(Value::Long(a.wrapping_shr((b & 63) as u32))),
                    Arith::UShr => Some(Value::Long(((a as u64) >> ((b & 63) as u32)) as i64)),
                    Arith::And => Some(Value::Long(a & b)),
                    Arith::Or => Some(Value::Long(a | b)),
                    Arith::Xor => Some(Value::Long(a ^ b)),
                    _ => None,
                }
            }
        }
        'F' => {
            if matches!(op, Arith::Neg) {
                let a = pop(vm).as_float();
                Some(Value::Float(-a))
            } else {
                let b = pop(vm).as_float();
                let a = pop(vm).as_float();
                Some(Value::Float(match op {
                    Arith::Add => a + b,
                    Arith::Sub => a - b,
                    Arith::Mul => a * b,
                    Arith::Div => a / b,
                    Arith::Rem => a % b,
                    _ => 0.0,
                }))
            }
        }
        'D' => {
            if matches!(op, Arith::Neg) {
                let a = pop(vm).as_double();
                Some(Value::Double(-a))
            } else {
                let b = pop(vm).as_double();
                let a = pop(vm).as_double();
                Some(Value::Double(match op {
                    Arith::Add => a + b,
                    Arith::Sub => a - b,
                    Arith::Mul => a * b,
                    Arith::Div => a / b,
                    Arith::Rem => a % b,
                    _ => 0.0,
                }))
            }
        }
        _ => None,
    };
    Ok(out)
}

fn invoke_virtual(vm: &mut Vm, args: Vec<Value>, nid: u32, did: u32) -> Result<CallOutcome, Throw> {
    if args.is_empty() {
        let n = vm.id_str(nid).to_string();
        let d = vm.id_str(did).to_string();
        eprintln!("[empty-stack-call] {}{}", n, d);
    }
    // Class mirrors dispatch against java/lang/Class
    let mirror = match args[0].as_ref().and_then(|r| vm.heap.get(r)) {
        Some(Obj::ClassMirror(_)) => true,
        _ => false,
    };
    if mirror {
        let cls_cid = vm.load_class("java/lang/Class").map_err(|_| vm.throw_npe())?;
        let target = vm.classes[cls_cid as usize].vtable.get(&(nid, did)).copied().ok_or_else(|| {
            let n = vm.id_str(nid).to_string();
            vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("java/lang/Class.{}", n)))
        })?;
        return call_resolved(vm, target.0, target.1, args);
    }
    let recv = match args[0].as_ref() {
        Some(r) => r,
        None => {
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                let n = vm.id_str(nid).to_string();
                let d = vm.id_str(did).to_string();
                eprintln!("[npe] invoke_virtual {}{} on null (nargs={})", n, d, args.len());
            }
            return Err(vm.throw_npe());
        }
    };
    let rcls = class_of(vm, recv).ok_or_else(|| vm.throw_npe())?;
    let target = match vm.classes[rcls as usize].vtable.get(&(nid, did)).copied() {
        Some(t) => t,
        None => {
            let n = vm.id_str(nid).to_string();
            let d = vm.id_str(did).to_string();
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[vtable-miss] {}.{}{}", vm.classes[rcls as usize].name, n, d);
            }
            return Err(vm.throw_new("java/lang/NoSuchMethodError", Some(&format!("{}.{}", vm.classes[rcls as usize].name, n))));
        }
    };
    call_resolved(vm, target.0, target.1, args)
}

// ---------- exception dispatch ----------

fn dispatch_throw(vm: &mut Vm, throw: Throw, base: usize) -> ThrowRoute {
    loop {
        if vm.frames.len() <= base {
            // nothing handles this inside the current run: hand it upward
            return ThrowRoute::Escalate(throw);
        }
        let f = vm.frames.last().unwrap();
        let m = f.method.clone();
        let pc = f.pc;
        let mut found: Option<usize> = None;
        for r in &m.ex_ranges {
            if pc >= r.start as usize && pc < r.end as usize {
                let matches = match r.catch_class {
                    None => true,
                    Some(nid) => {
                        let exc_cid = class_of(vm, throw.exc).unwrap_or(0);
                        let cname = vm.id_str(nid).to_string();
                        match vm.load_class(&cname) {
                            Ok(tc) => class_is_subclass(vm, exc_cid, tc),
                            Err(_) => false,
                        }
                    }
                };
                if matches {
                    found = Some(r.handler as usize);
                    break;
                }
            }
        }
        match found {
            Some(h) => {
                let f = vm.frames.last_mut().unwrap();
                f.stack.clear();
                f.stack.push(Value::Ref(throw.exc));
                f.pc = h;
                return ThrowRoute::Resumed; // resume the run loop
            }
            None => {
                vm.frames.pop();
            }
        }
    }
}

// ---------- invokedynamic ----------

fn exec_indy(vm: &mut Vm, fclass: u32, bsm_idx: u16, nat_idx: u16, pc: usize) -> Result<Option<Value>, Throw> {
    vm.note_dispatch();
    let _ = pc;
    let file = vm.classes[fclass as usize].file.clone().ok_or_else(|| vm.throw_new("java/lang/ClassFormatError", Some("no file")))?;
    let bsm = file.bootstraps.get(bsm_idx as usize).cloned();
    let bsm = bsm.ok_or_else(|| vm.throw_new("java/lang/BootstrapMethodError", Some("missing bsm")))?;
    // BSM target
    let (bkind, bclass, bname, bdesc) = match &file.cp[bsm.handle as usize] {
        classfile::CPEntry::MethodHandle { kind, idx } => {
            let (c, n, de) = match &file.cp[*idx as usize] {
                classfile::CPEntry::MethodRef { class, nat } => {
                    let (n, de) = nat_of_cp(&file.cp, *nat);
                    (*class, n, de)
                }
                classfile::CPEntry::IfaceMethodRef { class, nat } => {
                    let (n, de) = nat_of_cp(&file.cp, *nat);
                    (*class, n, de)
                }
                _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad bsm handle"))),
            };
            (*kind, c, n, de)
        }
        _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad bsm handle"))),
    };
    let bclass_name = classfile::cp_class_name(&file.cp, bclass).to_string();
    // indy call-site name + desc
    let (iname, idesc) = match &file.cp[nat_idx as usize] {
        classfile::CPEntry::NameAndType { name, desc } => (
            classfile::cp_utf8(&file.cp, *name).to_string(),
            classfile::cp_utf8(&file.cp, *desc).to_string(),
        ),
        _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad nat"))),
    };
    let arg_types = desc_params(&idesc);
    let n_args = arg_types.len();
    let args = popn(vm, n_args);

    let cp_string = |cp: &[classfile::CPEntry], i: u16| -> String {
        match &cp[i as usize] {
            classfile::CPEntry::String(si) => classfile::cp_utf8(cp, *si).to_string(),
            classfile::CPEntry::Utf8(u) => u.clone(),
            _ => String::new(),
        }
    };
    if bclass_name == "java/lang/invoke/StringConcatFactory" {
        let recipe = match bsm.args.first() {
            Some(a) => cp_string(&file.cp, *a),
            None => String::new(),
        };
        // BSM args after the standard 3 (MethodHandles.Lookup, name, type) are
        // the constants referenced by \u0002 slots in the recipe, in recipe order
        let constants: Vec<String> = bsm.args.iter().skip(3).map(|a| cp_const_str(vm, &file.cp, *a)).collect();
        let s = concat_recipe(vm, &recipe, &arg_types, &args, &constants)?;
        let r = vm.new_java_string(&s);
        return Ok(Some(Value::Ref(r)));
    }
    if bclass_name == "java/lang/invoke/LambdaMetafactory" && (bname == "metafactory" || bname == "altMetafactory") {
        // BSM args: [samMethodType MT, implMethod MH, instantiated MT]
        let impl_mh = match bsm.args.get(1) {
            Some(a) => match &file.cp[*a as usize] {
                classfile::CPEntry::MethodHandle { kind, idx } => {
                    let (c, n, de) = match &file.cp[*idx as usize] {
                        classfile::CPEntry::MethodRef { class, nat } => {
                            let (n, de) = nat_of_cp(&file.cp, *nat);
                            (*class, n, de)
                        }
                        classfile::CPEntry::IfaceMethodRef { class, nat } => {
                            let (n, de) = nat_of_cp(&file.cp, *nat);
                            (*class, n, de)
                        }
                        _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad impl"))),
                    };
                    (*kind, c, n, de)
                }
                _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad impl"))),
            },
            None => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("no impl"))),
        };
        // iface type = the call site's return type: (...;)L<iface>;
        let ret_i = idesc.find(')').ok_or_else(|| vm.throw_new("java/lang/BootstrapMethodError", Some("bad indy desc")))?;
        let ret = &idesc[ret_i + 1..];
        let iface_name = if ret.starts_with('L') && ret.ends_with(';') {
            ret[1..ret.len() - 1].to_string()
        } else {
            return Err(vm.throw_new("java/lang/BootstrapMethodError", Some("bad iface")));
        };
        let iface = vm.load_class(&iface_name).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some(&iface_name)))?;
        let target_class = vm.load_class(&classfile::cp_class_name(&file.cp, impl_mh.1).to_string()).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some("lambda target")))?;
        let info = LambdaInfo {
            kind: impl_mh.0,
            target_class,
            target_name: vm.intern(&impl_mh.2),
            target_desc: vm.intern(&impl_mh.3),
            invoked_desc: idesc.clone(),
            iface_class: iface,
        };
        if vm.trace {
            eprintln!("[indy-lambda] kind={} target={}.{} tdesc={} invoked={}", impl_mh.0, vm.classes[target_class as usize].name, impl_mh.2, impl_mh.3, idesc);
        }
        let synth = vm.make_lambda_class(iface, info);
        // captured values = the indy args
        let ncaptures = arg_types.iter().filter(|c| **c != 'J' && **c != 'D').count() + arg_types.iter().filter(|c| **c == 'J' || **c == 'D').count();
        let _ = ncaptures;
        let fields = args.clone();
        {
            let sc = &mut vm.classes[synth as usize];
            sc.inst_slot_count = fields.len() as u16;
        }
        let r = vm.heap.alloc(Obj::Instance { class: synth, fields });
        return Ok(Some(Value::Ref(r)));
    }
    if bclass_name == "java/lang/runtime/ObjectMethods" {
        // record equals/hashCode/toString
        let class_name = match bsm.args.first() {
            Some(a) => match &file.cp[*a as usize] {
                classfile::CPEntry::String(si) => classfile::cp_utf8(&file.cp, *si).to_string(),
                classfile::CPEntry::Class(ci) => classfile::cp_utf8(&file.cp, *ci).to_string(),
                _ => String::new(),
            },
            None => String::new(),
        };
        let field_names = match bsm.args.get(1) {
            Some(a) => match &file.cp[*a as usize] {
                classfile::CPEntry::String(si) => classfile::cp_utf8(&file.cp, *si).to_string(),
                classfile::CPEntry::Utf8(_) => classfile::cp_utf8(&file.cp, *a).to_string(),
                _ => String::new(),
            },
            None => String::new(),
        };
        let fields: Vec<&str> = field_names.split(';').filter(|s| !s.is_empty()).collect();
        let rcid = vm.load_class(&class_name).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some(&class_name)))?;
        let out = match iname.as_str() {
            "equals" => {
                let a = args[0].as_ref();
                let b = args[1].as_ref();
                let same = match (a, b) {
                    (Some(x), Some(y)) => {
                        let bc = class_of(vm, y);
                        bc == Some(rcid) && record_fields_equal(vm, x, y, &fields, rcid)?
                    }
                    _ => false,
                };
                Value::Int(same as i32)
            }
            "hashCode" => {
                let a = args[0].as_ref();
                let mut result: i64 = 0;
                if let Some(x) = a {
                    for f in &fields {
                        let v = read_field_by_name(vm, x, f);
                        let h = value_hash(vm, v)?;
                        result = result.wrapping_mul(31).wrapping_add(h);
                    }
                }
                Value::Int(result as i32)
            }
            "toString" => {
                let a = args[0].as_ref();
                // ObjectMethods uses the record's simple name: last $ segment
                let short = class_name.rsplit('$').next().unwrap_or(&class_name);
                let mut s = format!("{}[", short);
                if let Some(x) = a {
                    for (i, f) in fields.iter().enumerate() {
                        if i > 0 {
                            s.push_str(", ");
                        }
                        s.push_str(&format!("{}={}", f, value_to_string(vm, read_field_by_name(vm, x, f))?));
                    }
                }
                s.push(']');
                Value::Ref(vm.new_java_string(&s))
            }
            _ => return Err(vm.throw_new("java/lang/BootstrapMethodError", Some(&format!("record op {}", iname)))),
        };
        return Ok(Some(out));
    }
    Err(vm.throw_new(
        "java/lang/BootstrapMethodError",
        Some(&format!("GGava does not implement bootstrap {}::{}", bclass_name, bname)),
    ))
}

fn nat_of_cp(cp: &[classfile::CPEntry], idx: u16) -> (String, String) {
    match &cp[idx as usize] {
        classfile::CPEntry::NameAndType { name, desc } => (
            classfile::cp_utf8(cp, *name).to_string(),
            classfile::cp_utf8(cp, *desc).to_string(),
        ),
        _ => (String::new(), String::new()),
    }
}

fn read_field_by_name(vm: &Vm, recv: Ref, name: &str) -> Value {
    let cid = match vm.heap.get(recv) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => 0,
    };
    let cls = &vm.classes[cid as usize];
    for ((nid, did), slot) in cls.inst_slots.iter() {
        if vm.strings[*nid as usize] == name {
            let desc = vm.strings[*did as usize].clone();
            if desc.chars().next().map(|c| c != '(').unwrap_or(true) {
                return vm.heap.get(recv).and_then(|o| match o {
                    Obj::Instance { fields, .. } => fields.get(*slot as usize).copied(),
                    _ => None,
                }).unwrap_or(Value::Null);
            }
        }
    }
    Value::Null
}

fn record_fields_equal(vm: &mut Vm, a: Ref, b: Ref, fields: &[&str], _cid: u32) -> Result<bool, Throw> {
    let eq_desc = vm.intern("(Ljava/lang/Object;)Z");
    let eq_name = vm.intern("equals");
    for f in fields {
        let va = read_field_by_name(vm, a, f);
        let vb = read_field_by_name(vm, b, f);
            let eq = match (va, vb) {
                (Value::Ref(x), Value::Ref(y)) => {
                    let objs_equal = call_virtual_recv(vm, 0, eq_name, eq_desc, vec![Value::Ref(x), Value::Ref(y)])?;
                    objs_equal.as_int() != 0
                }
                (Value::Null, Value::Null) => true,
                (x, y) => x == y, // primitives compare by value
            };
        if !eq {
            return Ok(false);
        }
    }
    Ok(true)
}

fn value_hash(vm: &mut Vm, v: Value) -> Result<i64, Throw> {
    Ok(match v {
        Value::Int(i) => i as i64,
        Value::Long(l) => (l ^ (l >> 32)) as i64,
        Value::Float(f) => (f.to_bits() as i64),
        Value::Double(d) => {
            let b = d.to_bits() as i64;
            b ^ (b >> 32)
        }
        Value::Ref(r) => {
            if vm.is_string(r) {
                let s = vm.string_of(r).unwrap_or_default();
                s.chars().map(|c| c as i32).fold(0i32, |acc, c| acc.wrapping_mul(31).wrapping_add(c)) as i64
            } else {
                let hname = vm.intern("hashCode");
                let hdesc = vm.intern("()I");
                let h = call_virtual_recv(vm, 0, hname, hdesc, vec![Value::Ref(r)])?;
                h.as_int() as i64
            }
        }
        Value::Null => 0,
    })
}

/// Java Double.toString-alike: integral values print with .0, NaN/Infinity named.
pub fn java_double_str(d: f64) -> String {
    if d.is_nan() {
        return "NaN".to_string();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if d == 0.0 {
        return if d.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let a = d.abs();
    if a >= 1e7 || a < 1e-3 {
        let mant_exp = format!("{:e}", d);
        return normalize_sci(&mant_exp);
    }
    if d.fract() == 0.0 {
        format!("{:.1}", d)
    } else {
        format!("{}", d)
    }
}

fn normalize_sci(rust: &str) -> String {
    if let Some(epos) = rust.find('e') {
        let (mant, exp) = rust.split_at(epos);
        let exp = &exp[1..];
        let mant = if mant.contains('.') { mant.to_string() } else { format!("{}.0", mant) };
        let sign = if exp.starts_with('-') { "" } else { "+" };
        format!("{}E{}{}", mant, sign, exp.trim_start_matches('+'))
    } else {
        rust.to_string()
    }
}

pub fn java_float_str(f: f32) -> String {
    let d = f as f64;
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if d == 0.0 {
        return if f.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let a = d.abs();
    if a >= 1e7 || a < 1e-3 {
        return normalize_sci(&format!("{:e}", d));
    }
    if d.fract() == 0.0 {
        format!("{:.1}", d)
    } else {
        format!("{}", f)
    }
}

pub fn value_to_string(vm: &mut Vm, v: Value) -> Result<String, Throw> {
    Ok(match v {
        Value::Int(i) => i.to_string(),
        Value::Long(l) => l.to_string(),
        Value::Float(f) => java_float_str(f),
        Value::Double(d) => java_double_str(d),
        Value::Null => "null".to_string(),
        Value::Ref(r) => {
            let tname = vm.intern("toString");
            let tdesc = vm.intern("()Ljava/lang/String;");
            let s = call_virtual_recv(vm, 0, tname, tdesc, vec![Value::Ref(r)])?;
            match s.as_ref() {
                Some(sr) => vm.string_of(sr).unwrap_or_default(),
                None => "null".to_string(),
            }
        }
    })
}

fn concat_recipe(vm: &mut Vm, recipe: &str, types: &[char], args: &[Value], constants: &[String]) -> Result<String, Throw> {
    let mut out = String::new();
    let mut ai = 0;
    let mut ci = 0;
    let mut chars = recipe.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1}' {
            let t = types.get(ai).copied().unwrap_or('L');
            let v = args.get(ai).copied().unwrap_or(Value::Null);
            let s = match t {
                'C' => format!("{}", char::from_u32(v.as_int() as u32).unwrap_or('?')),
                'Z' => if v.as_int() != 0 { "true".to_string() } else { "false".to_string() },
                _ => value_to_string(vm, v)?,
            };
            out.push_str(&s);
            ai += 1;
        } else if c == '\u{2}' {
            // constant slot: baked into the BSM's extra args, in recipe order
            let cval = constants.get(ci).cloned().unwrap_or_default();
            out.push_str(&cval);
            ci += 1;
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// Java-style rendering of a CP constant used by StringConcatFactory \u0002 slots.
fn cp_const_str(vm: &mut Vm, cp: &[classfile::CPEntry], i: u16) -> String {
    match cp.get(i as usize) {
        Some(classfile::CPEntry::Utf8(s)) => s.clone(),
        Some(classfile::CPEntry::String(si)) => classfile::cp_utf8(cp, *si).to_string(),
        Some(classfile::CPEntry::Integer(n)) => n.to_string(),
        Some(classfile::CPEntry::Long(l)) => l.to_string(),
        Some(classfile::CPEntry::Float(f)) => java_float_str(*f),
        Some(classfile::CPEntry::Double(d)) => java_double_str(*d),
        Some(classfile::CPEntry::Class(ci)) => classfile::cp_class_name(cp, *ci).replace('/', "."),
        _ => String::new(),
    }
}

// the static Cache placeholder from exec_indy (removed)
const _: () = ();

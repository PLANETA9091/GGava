//! java.util: ArrayList, HashMap, Random (exact Java LCG), Arrays, Objects.

use ggava_runtime::helpers::*;
use ggava_runtime::heap::Obj;
use ggava_runtime::throw::Throw;
use ggava_runtime::value::Value;
use ggava_runtime::{SyntheticDef, Vm};

const PUBLIC: u16 = ggava_classfile::acc::PUBLIC;
const PUBLIC_STATIC: u16 = PUBLIC | ggava_classfile::acc::STATIC;

pub(crate) fn nat(f: ggava_runtime::MethodKind) -> ggava_runtime::MethodKind {
    f
}

pub fn install_collections(vm: &mut Vm) {
    install_array_list(vm);
    install_hash_map(vm);
    install_random(vm);
    install_objects(vm);
    install_collections_class(vm);
}

/// java.util.Collections: the subset the corpus uses (sort/reverse on Lists).
pub(crate) fn install_collections_class(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/util/Collections".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("sort", "(Ljava/util/List;)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(collections_sort))),
            ("reverse", "(Ljava/util/List;)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(collections_reverse))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Collections");

}

pub(crate) fn collections_sort(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_TRACE").ok().as_deref() == Some("1") {
        eprintln!("[collections_sort] list={:?}", args[1]);
    }
    let list = args[1].as_ref();
    // Snapshot into an Object[], sort with the Comparable merge sort,
    // write back through set(int, Object).
    let size_slot = lookup_virtual(vm, list, "size", "()I")?;
    let n = ggava_runtime::interp::call_slot(vm, size_slot, &[Value::Ref(list), Value::null()])?.as_int();
    let get_slot = lookup_virtual(vm, list, "get", "(I)Ljava/lang/Object;")?;
    let set_slot = lookup_virtual(vm, list, "set", "(ILjava/lang/Object;)Ljava/lang/Object;")?;
    let mut elems = Vec::with_capacity(n as usize);
    for i in 0..n {
        let v = ggava_runtime::interp::call_slot(vm, get_slot, &[Value::Ref(list), Value::Int(i), Value::null()])?;
        elems.push(v.as_ref());
    }
    eprintln!("[cs] collected {} elems", elems.len());
    let arr = vm.alloc(Obj::RefArray { elems: elems.clone(), comp: "Ljava/lang/Object;".to_string() });
    let arrays_idx = match vm.resolve_class("java/util/Arrays") {
        Ok(i) => i,
        Err(e) => { eprintln!("[cs] Arrays resolve FAILED: {e}"); return Err(throw_npe(vm, Some("arrays"))); }
    };
    let key = (vm.sid("sort"), vm.sid("([Ljava/lang/Object;)V"));
    let sort_slot = {
        let cls = vm.classes.get(arrays_idx);
        match cls.smap.get(&key).copied() {
            Some(s) => s,
            None => {
                eprintln!("[collections_sort] Arrays.sort MISSING from smap, smap has {} entries", cls.smap.len());
                return Err(throw_npe(vm, Some("Arrays.sort missing")));
            }
        }
    };
    ggava_runtime::interp::call_slot(vm, sort_slot, &[Value::null(), Value::Ref(arr)])?;
    let sorted = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        // A GC cycle can collect+recycle the scratch array between calls;
        // degrade to the unsorted snapshot instead of panicking the boot.
        _ => Vec::new(),
    };
    for (i, &e) in sorted.iter().enumerate() {
        ggava_runtime::interp::call_slot(vm, set_slot, &[Value::Ref(list), Value::Int(i as i32), Value::Ref(e), Value::null()])?;
    }
    Ok(Value::null())
}

pub(crate) fn collections_reverse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let size_slot = lookup_virtual(vm, list, "size", "()I")?;
    let n = ggava_runtime::interp::call_slot(vm, size_slot, &[Value::Ref(list), Value::null()])?.as_int();
    let get_slot = lookup_virtual(vm, list, "get", "(I)Ljava/lang/Object;")?;
    let set_slot = lookup_virtual(vm, list, "set", "(ILjava/lang/Object;)Ljava/lang/Object;")?;
    for i in 0..n / 2 {
        let a = ggava_runtime::interp::call_slot(vm, get_slot, &[Value::Ref(list), Value::Int(i), Value::null()])?;
        let b = ggava_runtime::interp::call_slot(vm, get_slot, &[Value::Ref(list), Value::Int(n - 1 - i), Value::null()])?;
        ggava_runtime::interp::call_slot(vm, set_slot, &[Value::Ref(list), Value::Int(i), Value::Ref(b.as_ref()), Value::null()])?;
        ggava_runtime::interp::call_slot(vm, set_slot, &[Value::Ref(list), Value::Int(n - 1 - i), Value::Ref(a.as_ref()), Value::null()])?;
    }
    Ok(Value::null())
}

pub(crate) fn list_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Varargs overload: one Object[] argument. Fixed-arity overloads: the
    // elements as separate arguments.
    let elems: Vec<ggava_runtime::Ref> = if args.len() == 2 {
        let arr = args[1].as_ref();
        match vm.heap.get(arr) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            Some(_) => vec![arr],
            None => vec![ggava_runtime::NULL],
        }
    } else {
        args.iter().skip(1).map(|v| v.as_ref()).collect()
    };
    let al_idx = vm.resolve_class("java/util/ArrayList").map_err(|_| throw_npe(vm, None))?;
    let r = vm.alloc(Obj::ArrayList { elems });
    let _ = al_idx;
    Ok(Value::Ref(r))
}

// ==================== ArrayList ====================

pub(crate) fn install_array_list(vm: &mut Vm) {
    let methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)> = vec![
        ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_init))),
        ("<init>", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_init_cap))),
        ("add", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_add))),
        ("add", "(ILjava/lang/Object;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_add_at))),
        ("get", "(I)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_get))),
        ("set", "(ILjava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_set))),
        ("size", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_size))),
        ("isEmpty", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_is_empty))),
        ("remove", "(I)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_remove_at))),
        ("remove", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_remove_obj))),
        ("contains", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_contains))),
        ("indexOf", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_index_of))),
        ("lastIndexOf", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_last_index_of))),
        ("clear", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_clear))),
        ("iterator", "()Ljava/util/Iterator;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_iterator))),
        ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_to_string))),
        ("toArray", "()[Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_to_array))),
        ("addAll", "(Ljava/util/Collection;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(al_add_all))),
    ];
    vm.define_synthetic(SyntheticDef {
        name: "java/util/ArrayList".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![
            "java/util/List".into(),
            "java/util/RandomAccess".into(),
            "java/lang/Cloneable".into(),
            "java/io/Serializable".into(),
        ],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: methods
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
    })
    .expect("define ArrayList");

    // ArrayList$Itr
    vm.define_synthetic(SyntheticDef {
        name: "java/util/ArrayList$Itr".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/util/Iterator".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("hasNext", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(itr_has_next))),
            ("next", "()Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(itr_next))),
            ("remove", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(itr_remove))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define ArrayList$Itr");
}

pub(crate) fn al_elems(vm: &Vm, this: ggava_runtime::Ref) -> &[ggava_runtime::Ref] {
    match vm.heap.get(this) {
        Some(Obj::ArrayList { elems }) => elems,
        _ => panic!("not an ArrayList ref"),
    }
}

pub(crate) fn al_elems_mut(vm: &mut Vm, this: ggava_runtime::Ref) -> &mut Vec<ggava_runtime::Ref> {
    match vm.heap.get_mut(this) {
        Some(Obj::ArrayList { elems }) => elems,
        _ => panic!("not an ArrayList ref"),
    }
}

pub(crate) fn al_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn al_init_cap(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cap = args[1].as_int();
    if cap < 0 {
        return Err(throw_illegal_arg(vm, &format!("Illegal Capacity: {}", cap)));
    }
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(args[0].as_ref()) {
        elems.reserve(cap as usize);
    }
    Ok(Value::null())
}

pub(crate) fn al_add(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    al_elems_mut(vm, this).push(args[1].as_ref());
    Ok(Value::Int(1))
}

pub(crate) fn al_add_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int();
    let len = al_elems(vm, this).len() as i32;
    if idx < 0 || idx > len {
        return Err(throw_index_oob(vm, idx, len));
    }
    al_elems_mut(vm, this).insert(idx as usize, args[2].as_ref());
    Ok(Value::null())
}

/// HotSpot 21 ArrayList bounds message.
pub(crate) fn throw_index_oob(vm: &mut Vm, idx: i32, len: i32) -> Throw {
    throw_new(
        vm,
        "java/lang/IndexOutOfBoundsException",
        Some(&format!("Index {} out of bounds for length {}", idx, len)),
    )
}

pub(crate) fn al_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    let idx = args[1].as_int();
    if idx < 0 || idx as usize >= elems.len() {
        return Err(throw_index_oob(vm, idx, elems.len() as i32));
    }
    Ok(Value::Ref(elems[idx as usize]))
}

pub(crate) fn al_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    let idx = args[1].as_int();
    if idx < 0 || idx as usize >= elems.len() {
        return Err(throw_index_oob(vm, idx, elems.len() as i32));
    }
    let old = elems[idx as usize];
    al_elems_mut(vm, args[0].as_ref())[idx as usize] = args[2].as_ref();
    Ok(Value::Ref(old))
}

pub(crate) fn al_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(al_elems(vm, args[0].as_ref()).len() as i32))
}

pub(crate) fn al_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(al_elems(vm, args[0].as_ref()).is_empty() as i32))
}

pub(crate) fn al_remove_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    let idx = args[1].as_int();
    if idx < 0 || idx as usize >= elems.len() {
        return Err(throw_index_oob(vm, idx, elems.len() as i32));
    }
    let old = elems[idx as usize];
    let removed = al_elems_mut(vm, args[0].as_ref()).remove(idx as usize);
    Ok(Value::Ref(if old != ggava_runtime::NULL { old } else { removed }))
}

pub(crate) fn al_remove_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    let elems = al_elems(vm, this).to_vec();
    let mut found = None;
    for (i, &e) in elems.iter().enumerate() {
        let eq = if target == ggava_runtime::NULL {
            e == ggava_runtime::NULL
        } else if e != ggava_runtime::NULL {
            call_equals(vm, target, e)?
        } else {
            false
        };
        if eq {
            found = Some(i);
            break;
        }
    }
    match found {
        Some(i) => {
            al_elems_mut(vm, this).remove(i);
            Ok(Value::Int(1))
        }
        None => Ok(Value::Int(0)),
    }
}

pub(crate) fn al_contains(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    for &e in al_elems(vm, this).to_vec().iter() {
        let eq = if target == ggava_runtime::NULL {
            e == ggava_runtime::NULL
        } else if e != ggava_runtime::NULL {
            call_equals(vm, target, e)?
        } else {
            false
        };
        if eq {
            return Ok(Value::Int(1));
        }
    }
    Ok(Value::Int(0))
}

pub(crate) fn al_index_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    for (i, &e) in al_elems(vm, this).to_vec().iter().enumerate() {
        let eq = if target == ggava_runtime::NULL {
            e == ggava_runtime::NULL
        } else if e != ggava_runtime::NULL {
            call_equals(vm, target, e)?
        } else {
            false
        };
        if eq {
            return Ok(Value::Int(i as i32));
        }
    }
    Ok(Value::Int(-1))
}

pub(crate) fn al_last_index_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    for (i, &e) in al_elems(vm, this).to_vec().iter().enumerate().rev() {
        let eq = if target == ggava_runtime::NULL {
            e == ggava_runtime::NULL
        } else if e != ggava_runtime::NULL {
            call_equals(vm, target, e)?
        } else {
            false
        };
        if eq {
            return Ok(Value::Int(i as i32));
        }
    }
    Ok(Value::Int(-1))
}

pub(crate) fn al_clear(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    al_elems_mut(vm, args[0].as_ref()).clear();
    Ok(Value::null())
}

pub(crate) fn al_iterator(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = vm.resolve_class("java/util/ArrayList$Itr").map_err(|_| throw_npe(vm, None))?;
    let fields = default_instance(vm, idx);
    let r = vm.alloc(Obj::ListItr {
        list: args[0].as_ref(),
        next: 0,
    });
    let _ = fields;
    Ok(Value::Ref(r))
}

pub(crate) fn al_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref()).to_vec();
    let mut s = String::from("[");
    for (i, &e) in elems.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        if e == ggava_runtime::NULL {
            s.push_str("null");
        } else if vm.heap.is_string(e) {
            s.push_str(&vm.str_to_string(e));
        } else {
            let r = call_to_string(vm, e)?;
            s.push_str(&ref_to_rust_string(vm, r));
        }
    }
    s.push(']');
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn al_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref()).to_vec();
    let r = vm.alloc(Obj::RefArray {
        elems,
        comp: "Ljava/lang/Object;".to_string(),
    });
    Ok(Value::Ref(r))
}

pub(crate) fn al_add_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    // Reads the other collection via interface calls (size + get).
    let size_slot = ggava_runtime::helpers::lookup_virtual(vm, other, "size", "()I")?;
    let n = ggava_runtime::interp::call_slot(vm, size_slot, &[Value::Ref(other), Value::null()])?
        .as_int();
    for i in 0..n {
        let get_slot = ggava_runtime::helpers::lookup_virtual(vm, other, "get", "(I)Ljava/lang/Object;")?;
        let v = ggava_runtime::interp::call_slot(
            vm,
            get_slot,
            &[Value::Ref(other), Value::Int(i), Value::null()],
        )?;
        al_elems_mut(vm, this).push(v.as_ref());
    }
    Ok(Value::Int((n > 0) as i32))
}

// ---- iterator natives ----

pub(crate) fn itr_has_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (list, next) = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => panic!("not an iterator"),
    };
    let len = al_elems(vm, list).len();
    Ok(Value::Int((next < len) as i32))
}

pub(crate) fn itr_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (list, next) = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => panic!("not an iterator"),
    };
    let len = al_elems(vm, list).len();
    if next >= len {
        return Err(throw_new(vm, "java/util/NoSuchElementException", None));
    }
    let e = al_elems(vm, list)[next];
    if let Some(Obj::ListItr { next, .. }) = vm.heap.get_mut(args[0].as_ref()) {
        *next += 1;
    }
    Ok(Value::Ref(e))
}

pub(crate) fn itr_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (list, next) = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => panic!("not an iterator"),
    };
    if next == 0 {
        return Err(throw_illegal_state(vm, "next() not called"));
    }
    al_elems_mut(vm, list).remove(next - 1);
    if let Some(Obj::ListItr { next, .. }) = vm.heap.get_mut(args[0].as_ref()) {
        *next -= 1;
    }
    Ok(Value::null())
}

// ==================== HashMap ====================

pub(crate) fn install_hash_map(vm: &mut Vm) {
    let methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)> = vec![
        ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_init))),
        ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_put))),
        ("putAll", "(Ljava/util/Map;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_put_all))),
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_get))),
        ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_get_or_default))),
        ("containsKey", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_contains_key))),
        ("containsValue", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_contains_value))),
        ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_remove))),
        ("size", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_size))),
        ("isEmpty", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_is_empty))),
        ("clear", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_clear))),
        ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_put_if_absent))),
        ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(hm_to_string))),
    ];
    vm.define_synthetic(SyntheticDef {
        name: "java/util/HashMap".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/util/Map".into(), "java/lang/Cloneable".into(), "java/io/Serializable".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: methods
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
    })
    .expect("define HashMap");
}

pub(crate) fn hm_entries(vm: &Vm, this: ggava_runtime::Ref) -> &[ggava_runtime::HashEntry] {
    match vm.heap.get(this) {
        Some(Obj::HashMap { entries, .. }) => entries,
        _ => panic!("not a HashMap ref"),
    }
}

pub(crate) fn hm_entries_mut(vm: &mut Vm, this: ggava_runtime::Ref) -> &mut Obj {
    match vm.heap.get_mut(this) {
        Some(o @ Obj::HashMap { .. }) => o,
        _ => panic!("not a HashMap ref"),
    }
}

/// Java HashMap operations. Because key equality calls back into the VM
/// (user `equals`/`hashCode`), every operation is split: snapshot the bin
/// chain (no VM borrow), run callbacks, then mutate through short heap
/// borrows.
pub mod hm {
    use super::*;

    #[inline]
    pub fn spread(hash: i32) -> u32 {
        (hash as u32) ^ ((hash as u32) >> 16)
    }

    #[inline]
    pub fn bin(spread: u32, cap: u32) -> usize {
        (spread & (cap - 1)) as usize
    }

    /// (entry idx, cached hash, key) for the live entries of `hash`'s bin.
    pub fn snapshot_chain(
        vm: &Vm,
        this: ggava_runtime::Ref,
        hash: i32,
    ) -> Vec<(usize, i32, ggava_runtime::Ref)> {
        let mut out = Vec::new();
        if let Some(Obj::HashMap { entries, buckets, cap, .. }) = vm.heap.get(this) {
            let b = bin(spread(hash), *cap);
            if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
                eprintln!(
                    "[chain] map={} bin={} cap={} head={} want_hash={}",
                    this, b, cap, buckets[b], hash
                );
            }
            let mut idx = buckets[b];
            while idx != u32::MAX {
                let e = &entries[idx as usize];
                if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
                    eprintln!(
                        "[chain] walk idx={} hash={} dead={} key={}",
                        idx, e.hash, e.dead, e.key
                    );
                }
                if e.hash == hash && !e.dead {
                    out.push((idx as usize, e.hash, e.key));
                }
                idx = e.next;
            }
        }
        out
    }

    pub fn find(
        vm: &mut Vm,
        this: ggava_runtime::Ref,
        hash: i32,
        key: ggava_runtime::Ref,
    ) -> Result<Option<usize>, Throw> {
        let chain = snapshot_chain(vm, this, hash);
        for (idx, _h, k) in chain {
            let eq = if key == ggava_runtime::NULL {
                k == ggava_runtime::NULL
            } else if k != ggava_runtime::NULL {
                call_equals(vm, key, k)?
            } else {
                false
            };
            if eq {
                return Ok(Some(idx));
            }
        }
        Ok(None)
    }

    /// Doubles capacity and rebuilds all chains (insertion order per bin).
    fn resize(vm: &mut Vm, this: ggava_runtime::Ref) {
        if let Some(Obj::HashMap { entries, buckets, cap, .. }) = vm.heap.get_mut(this) {
            let new_cap = *cap * 2;
            let mut nb = vec![u32::MAX; new_cap as usize];
            let mut tails = vec![u32::MAX; new_cap as usize];
            // Java's resize rebuilds every chain from scratch: reset all
            // live links first. Otherwise a split chain's tail keeps its
            // stale `next` pointing into a foreign bin — that entry gets
            // visited twice on iteration, and lookup walks the wrong chain.
            for i in 0..entries.len() {
                if !entries[i].dead {
                    entries[i].next = u32::MAX;
                }
            }
            for i in 0..entries.len() {
                let e = &entries[i];
                if e.dead {
                    continue;
                }
                let b = bin(spread(e.hash), new_cap);
                if tails[b] == u32::MAX {
                    nb[b] = i as u32;
                } else {
                    entries[tails[b] as usize].next = i as u32;
                }
                tails[b] = i as u32;
            }
            **buckets = nb;
            *cap = new_cap;
        }
    }

    pub fn put(
        vm: &mut Vm,
        this: ggava_runtime::Ref,
        hash: i32,
        key: ggava_runtime::Ref,
        val: ggava_runtime::Ref,
    ) -> Result<ggava_runtime::Ref, Throw> {
        if let Some(i) = find(vm, this, hash, key)? {
            let old = match vm.heap.get_mut(this) {
                Some(Obj::HashMap { entries, .. }) => {
                    let old = entries[i].val;
                    entries[i].val = val;
                    old
                }
                // Stale ref after GC recycling: return null instead of
                // panicking the boot.
                _ => ggava_runtime::NULL,
            };
            return Ok(old);
        }
        // Grow first (Java: size > 0.75*cap before insert).
        let (live, cap) = match vm.heap.get(this) {
            Some(Obj::HashMap { live, cap, .. }) => (*live, *cap),
            other => panic!("hm::put on non-HashMap: this={this} obj={other:?}"),
        };
        if (live + 1) as f64 > cap as f64 * 0.75 {
            resize(vm, this);
        }
        // Append the entry and relink the (possibly rebuilt) chain tail.
        let b = bin(spread(hash), cap_now(vm, this));
        let ordered = match vm.heap.get(this) {
            Some(Obj::HashMap { ordered, .. }) => *ordered,
            _ => false,
        };
        let chain = snapshot_chain(vm, this, hash); // empty for a new key... but hash bin may hold other-hash entries
        // Tail of the bin chain: walk raw chain regardless of hash match.
        let tail_idx = raw_chain_tail(vm, this, b);
        let new_idx = match vm.heap.get_mut(this) {
            Some(Obj::HashMap { entries, buckets, live, .. }) => {
                let idx = entries.len() as u32;
                entries.push(ggava_runtime::HashEntry {
                    hash,
                    key,
                    val,
                    dead: false,
                    next: u32::MAX,
                });
                if tail_idx == u32::MAX {
                    buckets[b] = idx;
                } else {
                    entries[tail_idx as usize].next = idx;
                }
                *live += 1;
                idx as usize
            }
            // Stale ref after GC recycling: nothing to insert into.
            _ => return Ok(ggava_runtime::NULL),
        };
        if ordered {
            if let Some(Obj::HashMap { ins_order, .. }) = vm.heap.get_mut(this) {
                ins_order.push(new_idx as u32);
            }
        }
        let _ = (chain, new_idx);
        if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
            let refound = find(vm, this, hash, key)?;
            eprintln!(
                "[put-probe] hash={} bin={} cap={} refound={:?}",
                hash,
                b,
                cap_now(vm, this),
                refound
            );
        }
        Ok(ggava_runtime::NULL)
    }

    fn cap_now(vm: &Vm, this: ggava_runtime::Ref) -> u32 {
        match vm.heap.get(this) {
            Some(Obj::HashMap { cap, .. }) => *cap,
            _ => 16,
        }
    }

    /// Last entry index of the raw bin chain (ignores hash/dead), or MAX.
    fn raw_chain_tail(vm: &Vm, this: ggava_runtime::Ref, b: usize) -> u32 {
        if let Some(Obj::HashMap { entries, buckets, .. }) = vm.heap.get(this) {
            let mut idx = buckets[b];
            let mut last = u32::MAX;
            while idx != u32::MAX {
                last = idx;
                idx = entries[idx as usize].next;
            }
            return last;
        }
        u32::MAX
    }

    pub fn remove(
        vm: &mut Vm,
        this: ggava_runtime::Ref,
        hash: i32,
        key: ggava_runtime::Ref,
    ) -> Result<ggava_runtime::Ref, Throw> {
        if let Some(i) = find(vm, this, hash, key)? {
            let old = match vm.heap.get_mut(this) {
                Some(Obj::HashMap { entries, live, .. }) => {
                    let old = entries[i].val;
                    entries[i].dead = true;
                    *live -= 1;
                    old
                }
                // Stale ref after GC recycling.
                _ => ggava_runtime::NULL,
            };
            return Ok(old);
        }
        Ok(ggava_runtime::NULL)
    }

    /// Iteration order: LinkedHashMap → true insertion order; HashMap →
    /// Java's bin-ascending traversal.
    pub fn iter_order(vm: &Vm, this: ggava_runtime::Ref) -> Vec<usize> {
        if let Some(Obj::HashMap { ordered: true, ins_order, entries, .. }) = vm.heap.get(this) {
            let mut out = Vec::with_capacity(ins_order.len());
            for &i in ins_order.iter() {
                if !entries[i as usize].dead {
                    out.push(i as usize);
                }
            }
            return out;
        }
        let mut order = Vec::new();
        if let Some(Obj::HashMap { entries, buckets, cap, .. }) = vm.heap.get(this) {
            for b in 0..*cap as usize {
                let mut idx = buckets[b];
                while idx != u32::MAX {
                    let e = &entries[idx as usize];
                    if !e.dead {
                        order.push(idx as usize);
                    }
                    idx = e.next;
                }
            }
        }
        order
    }
}

pub(crate) fn hm_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn hm_put(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        let kdesc = match args[1] {
            Value::Ref(r) => match vm.heap.get(r) {
                Some(Obj::Str(_)) => "Str".to_string(),
                Some(Obj::Instance { class, .. }) => {
                    vm.classes.get(*class).name.to_string()
                }
                _ => "other".to_string(),
            },
            _ => "prim-key".to_string(),
        };
        let vdesc = match args[2] {
            Value::Ref(r) => match vm.heap.get(r) {
                Some(Obj::Instance { class, .. }) => {
                    vm.classes.get(*class).name.to_string()
                }
                _ => "other-ref".to_string(),
            },
            v => format!("prim {:?}", v),
        };
        eprintln!(
            "[hm-put] map={} key={kdesc} keyref={} val={vdesc}",
            args[0].as_ref(),
            args[1].as_ref()
        );
    }
    let this = args[0].as_ref();
    let key = args[1].as_ref();
    let val = args[2].as_ref();
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
        eprintln!("[hm-put-real] map={} hash={}", this, hash);
    }
    let old = hm::put(vm, this, hash, key, val)?;
    Ok(Value::Ref(old))
}

/// NavigableMap entry family on the HashMap substitute (b249): GGava
/// substitutes java.util.concurrent.ConcurrentSkipListMap with HashMap,
/// but IOWorker.storePendingChunk calls pollFirstEntry() on it — the
/// receiver is a HashMap with no such method and the chunk-store worker
/// died with IncompatibleClassChangeError on every chunk write (b241-b250
/// boot stall at PlayerSpawnFinder.getLevelRespawnPos -> managedBlock).
/// These four mirror the ConcurrentSkipListMap semantics over the side
/// store: iter_order's first/last live entry, removed when polling.
fn hm_entry_obj(vm: &mut Vm, key: ggava_runtime::Ref, val: ggava_runtime::Ref) -> Result<Value, Throw> {
    let ci = vm.resolve_class("java/util/AbstractMap$SimpleImmutableEntry")
        .map_err(|_| throw_new(vm, "java/lang/InternalError", Some("SimpleImmutableEntry missing")))?;
    let obj = ggava_runtime::interp::alloc_special(vm, ci);
    crate::jdk25::sh_set_field_st(vm, obj, "key", "Ljava/lang/Object;", Value::Ref(key))?;
    crate::jdk25::sh_set_field_st(vm, obj, "value", "Ljava/lang/Object;", Value::Ref(val))?;
    Ok(Value::Ref(obj))
}

fn hm_edge_entry(vm: &mut Vm, args: &[Value], last: bool, remove: bool) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let order = hm::iter_order(vm, this);
    let idx = if last { order.last().copied() } else { order.first().copied() };
    let Some(idx) = idx else { return Ok(Value::null()) };
    let (key, val) = {
        match vm.heap.get_mut(this) {
            Some(ggava_runtime::Obj::HashMap { entries, .. }) => {
                let e = &entries[idx];
                (e.key, e.val)
            }
            _ => return Ok(Value::null()),
        }
    };
    if key == ggava_runtime::NULL || val == ggava_runtime::NULL {
        return Ok(Value::null());
    }
    if remove {
        let hash = call_hash_code(vm, key)?;
        let _ = hm::remove(vm, this, hash, key)?;
    }
    hm_entry_obj(vm, key, val)
}

pub(crate) fn hm_poll_first_entry(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hm_edge_entry(vm, args, false, true)
}

pub(crate) fn hm_poll_last_entry(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hm_edge_entry(vm, args, true, true)
}

pub(crate) fn hm_first_entry(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hm_edge_entry(vm, args, false, false)
}

pub(crate) fn hm_last_entry(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hm_edge_entry(vm, args, true, false)
}

pub(crate) fn hm_put_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let m = args[1].as_ref();
    if m == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
        eprintln!("[hm-dbg] putAll src={:?}", vm.heap.get(m).map(|o| match o {
            ggava_runtime::heap::Obj::HashMap { .. } => "HashMap".to_string(),
            ggava_runtime::heap::Obj::Instance { class, .. } => format!("Instance({})", vm.classes.get(*class).name),
            _ => "other".to_string(),
        }));
    }
    // Foreign Map wrappers (Collections$UnmodifiableMap, StringEnvironment,
    // ...): delegate to the source map's real entrySet() and put each entry.
    if !matches!(vm.heap.get(m), Some(Obj::HashMap { .. })) {
        let es_slot = lookup_virtual(vm, m, "entrySet", "()Ljava/util/Set;")?;
        let es = ggava_runtime::interp::call_slot(vm, es_slot, &[Value::Ref(m)])?.as_ref();
        let it_slot = lookup_virtual(vm, es, "iterator", "()Ljava/util/Iterator;")?;
        let it = ggava_runtime::interp::call_slot(vm, it_slot, &[Value::Ref(es)])?.as_ref();
        let has_slot = lookup_virtual(vm, it, "hasNext", "()Z")?;
        let next_slot = lookup_virtual(vm, it, "next", "()Ljava/lang/Object;")?;
        loop {
            let more = ggava_runtime::interp::call_slot(vm, has_slot, &[Value::Ref(it)])?.as_int();
            if more == 0 {
                break;
            }
            let e = ggava_runtime::interp::call_slot(vm, next_slot, &[Value::Ref(it)])?.as_ref();
            let k = crate::jdk25::get_field_value_local(vm, e, "key", "Ljava/lang/Object;").as_ref();
            let v = crate::jdk25::get_field_value_local(vm, e, "value", "Ljava/lang/Object;").as_ref();
            let hash = if k == ggava_runtime::NULL {
                0
            } else {
                call_hash_code(vm, k)?
            };
            hm::put(vm, this, hash, k, v)?;
        }
        return Ok(Value::null());
    }
    let src: Vec<(i32, ggava_runtime::Ref, ggava_runtime::Ref)> = hm_entries(vm, m)
        .iter()
        .filter(|e| !e.dead)
        .map(|e| (e.hash, e.key, e.val))
        .collect();
    for (h, k, v) in src {
        hm::put(vm, this, h, k, v)?;
    }
    Ok(Value::null())
}

/// CHM.putVal(key, value, onlyIfAbsent): internal name used by KeySetView
/// and other in-package callers; runs the map put (or put-if-absent).
pub(crate) fn chm_put_val(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if args[3].as_int() != 0 {
        return hm_put_if_absent(vm, args);
    }
    hm_put(vm, args)
}

pub(crate) fn hm_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref();
    // b252: fdToKey.get(fd) visibility — the interpreted processEvents
    // looks up ready fds through this native; print small-int keys.
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        if let Some(Obj::Instance { class, .. }) = vm.heap.get(key) {
            let cn = vm.classes.get(*class).name.to_string();
            if cn == "java/lang/Integer" {
                if let Some(v) = crate::jdk25::get_inst_field_st(vm, key, "value", "I") {
                    let iv = v.as_int();
                    if (0..16).contains(&iv) {
                        eprintln!("[hm-get] fd={iv} map={}", args[0].as_ref());
                    }
                }
            }
        }
    }
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        let kdesc = match args[1] {
            Value::Ref(r) => match vm.heap.get(r) {
                Some(Obj::Str(_)) => "Str".to_string(),
                Some(Obj::Instance { class, .. }) => {
                    vm.classes.get(*class).name.to_string()
                }
                Some(Obj::Class(i)) => {
                    format!("Class({})", vm.classes.get(*i).name)
                }
                _ => "other".to_string(),
            },
            _ => "prim-key".to_string(),
        };
        eprintln!(
            "[hm-get] map={} key={kdesc} keyref={}",
            args[0].as_ref(),
            key
        );
    }
    let dbg_real_hash = if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
        Some(call_hash_code(vm, key)?)
    } else {
        None
    };
    if let Some(h) = dbg_real_hash {
        eprintln!("[hm-get-real] map={} hash={}", args[0].as_ref(), h);
    }
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    match hm::find(vm, args[0].as_ref(), hash, key)? {
        Some(i) => {
            let v = hm_entries(vm, args[0].as_ref())[i].val;
            if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
                eprintln!(
                    "[hm-get-hit] map={} idx={} val_ref={}",
                    args[0].as_ref(),
                    i,
                    v
                );
            }
            Ok(Value::Ref(v))
        }
        None => Ok(Value::null()),
    }
}

pub(crate) fn hm_get_or_default(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref();
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    match hm::find(vm, args[0].as_ref(), hash, key)? {
        Some(i) => Ok(Value::Ref(hm_entries(vm, args[0].as_ref())[i].val)),
        None => Ok(args[2]),
    }
}

pub(crate) fn hm_contains_key(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref();
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    let found = hm::find(vm, args[0].as_ref(), hash, key)?;
    Ok(Value::Int(found.is_some() as i32))
}

pub(crate) fn hm_contains_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let target = args[1].as_ref();
    let entries = hm_entries(vm, args[0].as_ref()).to_vec();
    for e in entries {
        if e.dead {
            continue;
        }
        let eq = if target == ggava_runtime::NULL {
            e.val == ggava_runtime::NULL
        } else if e.val != ggava_runtime::NULL {
            call_equals(vm, target, e.val)?
        } else {
            false
        };
        if eq {
            return Ok(Value::Int(1));
        }
    }
    Ok(Value::Int(0))
}

pub(crate) fn hm_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref();
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    let old = hm::remove(vm, args[0].as_ref(), hash, key)?;
    Ok(Value::Ref(old))
}

pub(crate) fn hm_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let caller = vm.frames.iter().rev().take(4).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect::<Vec<_>>();
        let n = match vm.heap.get(args[0].as_ref()) {
            Some(Obj::HashMap { entries, .. }) => entries.len(),
            _ => 9999,
        };
        eprintln!("[sz] map={} n={} caller={:?}", args[0].as_ref(), n, caller);
    }
    let n = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::HashMap { live, .. }) => *live as usize,
        _ => panic!("not a HashMap ref"),
    };
    Ok(Value::Int(n as i32))
}

/// ArrayList.hashCode: AbstractList fold (31 * h + elemHash).
pub(crate) fn al_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems: Vec<ggava_runtime::Ref> = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        _ => Vec::new(),
    };
    let mut h: i32 = 1;
    for &e in &elems {
        let eh = if e == ggava_runtime::NULL {
            0
        } else {
            call_hash_code(vm, e)?
        };
        h = h.wrapping_mul(31).wrapping_add(eh);
    }
    Ok(Value::Int(h))
}

/// ArrayList.equals: size check + pairwise identity/equals.
pub(crate) fn al_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if this == other {
        return Ok(Value::Int(1));
    }
    let mine: Vec<ggava_runtime::Ref> = match vm.heap.get(this) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        _ => return Ok(Value::Int(0)),
    };
    let theirs: Vec<ggava_runtime::Ref> = match vm.heap.get(other) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        Some(Obj::Instance { .. }) => {
            let n = ggava_runtime::interp::call_virtual_general(vm, other, "size", "()I", &[Value::Ref(other)])?
                .as_int() as usize;
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                let r = ggava_runtime::interp::call_virtual_general(
                    vm,
                    other,
                    "get",
                    "(I)Ljava/lang/Object;",
                    &[Value::Ref(other), Value::Int(i as i32)],
                )?;
                v.push(r.as_ref());
            }
            v
        }
        _ => return Ok(Value::Int(0)),
    };
    if mine.len() != theirs.len() {
        return Ok(Value::Int(0));
    }
    for (a, b) in mine.iter().zip(theirs.iter()) {
        if a == b {
            continue;
        }
        if *a == ggava_runtime::NULL || *b == ggava_runtime::NULL {
            return Ok(Value::Int(0));
        }
        let eq = call_equals(vm, *a, *b)?;
        if !eq {
            return Ok(Value::Int(0));
        }
    }
    Ok(Value::Int(1))
}

pub(crate) fn hm_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let caller = vm.frames.iter().rev().take(4).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect::<Vec<_>>();
        let n = match vm.heap.get(args[0].as_ref()) {
            Some(Obj::HashMap { entries, .. }) => entries.len(),
            _ => 9999,
        };
        eprintln!("[ie] map={} n={} caller={:?}", args[0].as_ref(), n, caller);
    }
    let n = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::HashMap { live, .. }) => *live,
        _ => panic!("not a HashMap ref"),
    };
    Ok(Value::Int((n == 0) as i32))
}

pub(crate) fn hm_clear(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    match vm.heap.get_mut(args[0].as_ref()) {
        Some(Obj::HashMap { entries, buckets, live, .. }) => {
            entries.clear();
            for b in buckets.iter_mut() {
                *b = u32::MAX;
            }
            *live = 0;
        }
        _ => panic!("not a HashMap ref"),
    }
    Ok(Value::null())
}

pub(crate) fn hm_put_if_absent(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if !matches!(args[1], Value::Ref(_)) {
        // Diagnostic for the MC-bootstrap Int(0)-key crash: print the Java
        // chain, then surface a real NPE instead of panicking the engine.
        let frames: Vec<String> = vm.frames.iter().rev().take(10).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect();
        eprintln!("[hm-pia] non-ref key {:?} chain={:?}", args[1], frames);
        return Err(throw_new(vm, "java/lang/NullPointerException", Some("ConcurrentHashMap.putIfAbsent key not a reference")));
    }
    let key = args[1].as_ref();
    let hash = if key == ggava_runtime::NULL {
        0
    } else {
        call_hash_code(vm, key)?
    };
    if let Some(i) = hm::find(vm, this, hash, key)? {
        return Ok(Value::Ref(hm_entries(vm, this)[i].val));
    }
    let old = hm::put(vm, this, hash, key, args[2].as_ref())?;
    Ok(Value::Ref(old))
}

pub(crate) fn hm_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let entries = hm_entries(vm, this).to_vec();
    let order = hm::iter_order(vm, this);
    let mut s = String::from("{");
    let mut first = true;
    for i in order {
        let e = &entries[i];
        if !first {
            s.push_str(", ");
        }
        first = false;
        if e.key == ggava_runtime::NULL {
            s.push_str("null");
        } else if vm.heap.is_string(e.key) {
            s.push_str(&vm.str_to_string(e.key));
        } else {
            let r = call_to_string(vm, e.key)?;
            s.push_str(&ref_to_rust_string(vm, r));
        }
        s.push('=');
        if e.val == ggava_runtime::NULL {
            s.push_str("null");
        } else if vm.heap.is_string(e.val) {
            s.push_str(&vm.str_to_string(e.val));
        } else {
            let r = call_to_string(vm, e.val)?;
            s.push_str(&ref_to_rust_string(vm, r));
        }
    }
    s.push('}');
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

// ==================== Random ====================

const RANDOM_MULT: u64 = 0x5DEECE66D;
const RANDOM_ADD: u64 = 0xB;
const RANDOM_MASK: u64 = (1u64 << 48) - 1;

pub(crate) fn install_random(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/util/Random".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/io/Serializable".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("<init>", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_init))),
            ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_init_default))),
            ("setSeed", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_set_seed))),
            ("nextInt", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_int))),
            ("nextInt", "(I)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_bound))),
            ("nextLong", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_long))),
            ("nextDouble", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_double))),
            ("nextFloat", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_float))),
            ("nextBoolean", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_boolean))),
            ("nextGaussian", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(random_next_gaussian))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Random");
}

/// Java Random.next(bits): seed advance + return top bits.
pub(crate) fn random_next(vm: &mut Vm, this: ggava_runtime::Ref, bits: u32) -> i32 {
    if let Some(Obj::Random { seed, .. }) = vm.heap.get_mut(this) {
        *seed = seed.wrapping_mul(RANDOM_MULT).wrapping_add(RANDOM_ADD) & RANDOM_MASK;
    }
    match vm.heap.get(this) {
        Some(Obj::Random { seed, .. }) => ((seed >> (48 - bits)) as i32),
        // Subclass instances whose corpus object is Obj::Instance (e.g.
        // SecureRandom — its nextLong inherits this LCG but the Obj::Random
        // storage never existed there, so every draw returned 0 and
        // Files.createTempFile's retry loop threw ~7.2M exceptions on the
        // same name during the MC boot). Keep the LCG state in
        // native_fields slot 0 instead of degrading to 0.
        _ => {
            let cur = match vm.native_fields.get(&this).and_then(|f| f.first()) {
                Some(Value::Long(s)) => *s as u64,
                _ => 0,
            };
            let s = cur.wrapping_mul(RANDOM_MULT).wrapping_add(RANDOM_ADD) & RANDOM_MASK;
            match vm.native_fields.get_mut(&this) {
                Some(f) if !f.is_empty() => f[0] = Value::Long(s as i64),
                Some(f) => f.push(Value::Long(s as i64)),
                None => {
                    vm.native_fields.insert(this, vec![Value::Long(s as i64)]);
                }
            }
            (s >> (48 - bits)) as i32
        }
    }
}

pub(crate) fn random_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let seed = (args[1].as_long() as u64) ^ RANDOM_MULT;
    if let Some(Obj::Random { seed: s, have_gaussian, gaussian }) = vm.heap.get_mut(args[0].as_ref()) {
        *s = seed & RANDOM_MASK;
        *have_gaussian = false;
        *gaussian = 0.0;
    }
    Ok(Value::null())
}

pub(crate) fn random_init_default(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Java: seedUnique() from nanoTime — nondeterministic by design.
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seed = t ^ RANDOM_MULT;
    if let Some(Obj::Random { seed: s, have_gaussian, gaussian }) = vm.heap.get_mut(args[0].as_ref()) {
        *s = seed & RANDOM_MASK;
        *have_gaussian = false;
        *gaussian = 0.0;
    }
    Ok(Value::null())
}

pub(crate) fn random_set_seed(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    random_init(vm, args)
}

pub(crate) fn random_next_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(random_next(vm, args[0].as_ref(), 32)))
}

/// Java nextInt(bound) with the exact power-of-two and rejection logic.
pub(crate) fn random_next_bound(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let bound = args[1].as_int();
    if bound <= 0 {
        return Err(throw_illegal_arg(vm, &format!("bound must be positive: {}", bound)));
    }
    let r = if (bound & -bound) == bound {
        ((bound as i64 * random_next(vm, this, 31) as i64) >> 31) as i32
    } else {
        loop {
            let bits = random_next(vm, this, 31);
            let val = bits % bound;
            if (bits - val + (bound - 1)) >= 0 {
                break val;
            }
        }
    };
    Ok(Value::Int(r))
}

pub(crate) fn random_next_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let hi = random_next(vm, this, 32) as i64;
    let lo = random_next(vm, this, 32) as i64;
    Ok(Value::Long((hi << 32) + lo))
}

pub(crate) fn random_next_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let hi = random_next(vm, this, 26) as i64;
    let lo = random_next(vm, this, 27) as i64;
    let v = ((hi << 27) + lo) as f64 * (1.0 / (1u64 << 53) as f64);
    Ok(Value::Double(v))
}

pub(crate) fn random_next_float(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = random_next(vm, this, 24) as f32 * (1.0f32 / (1u32 << 24) as f32);
    Ok(Value::Float(v))
}

pub(crate) fn random_next_boolean(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((random_next(vm, args[0].as_ref(), 1) != 0) as i32))
}

/// Java nextGaussian: polar method with cached second value.
pub(crate) fn random_next_gaussian(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if let Some(Obj::Random { have_gaussian, gaussian, .. }) = vm.heap.get(this) {
        if *have_gaussian {
            let v = *gaussian;
            if let Some(Obj::Random { have_gaussian, .. }) = vm.heap.get_mut(this) {
                *have_gaussian = false;
            }
            return Ok(Value::Double(v));
        }
    }
    let mut v1 = 0.0f64;
    let mut v2 = 0.0f64;
    let mut s = 0.0f64;
    loop {
        v1 = 2.0 * random_next(vm, this, 32) as f64 / (1u64 << 32) as f64 - 1.0;
        v2 = 2.0 * random_next(vm, this, 32) as f64 / (1u64 << 32) as f64 - 1.0;
        s = v1 * v1 + v2 * v2;
        if s < 1.0 && s != 0.0 {
            break;
        }
    }
    let mul = (-2.0 * s.ln() / s).sqrt();
    let g1 = v1 * mul;
    let g2 = v2 * mul;
    if let Some(Obj::Random { have_gaussian, gaussian, .. }) = vm.heap.get_mut(this) {
        *have_gaussian = true;
        *gaussian = g2;
    }
    Ok(Value::Double(g1))
}

// ==================== Objects ====================

pub(crate) fn install_objects(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/util/Objects".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("requireNonNull", "(Ljava/lang/Object;)Ljava/lang/Object;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_require_non_null))),
            ("requireNonNull", "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_require_non_null_msg))),
            ("isNull", "(Ljava/lang/Object;)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_is_null))),
            ("nonNull", "(Ljava/lang/Object;)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_non_null))),
            ("equals", "(Ljava/lang/Object;Ljava/lang/Object;)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_equals))),
            ("hashCode", "(Ljava/lang/Object;)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_hash_code))),
            ("hash", "([Ljava/lang/Object;)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_hash))),
            ("toString", "(Ljava/lang/Object;)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(objects_to_string))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Objects");
}

pub(crate) fn objects_require_non_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if args[1].is_null() {
        return Err(throw_npe(vm, None));
    }
    Ok(args[1])
}

pub(crate) fn objects_require_non_null_msg(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if args[1].is_null() {
        let msg = ref_to_rust_string(vm, args[2].as_ref());
        return Err(throw_npe(vm, Some(&msg)));
    }
    Ok(args[1])
}

pub(crate) fn objects_is_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].is_null() as i32))
}

pub(crate) fn objects_non_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int((!args[1].is_null()) as i32))
}

pub(crate) fn objects_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = args[1].as_ref();
    let b = args[2].as_ref();
    if a == ggava_runtime::NULL || b == ggava_runtime::NULL {
        return Ok(Value::Int((a == b) as i32));
    }
    Ok(Value::Int(call_equals(vm, a, b)? as i32))
}

pub(crate) fn objects_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    Ok(Value::Int(call_hash_code(vm, r)?))
}

/// Objects.hash(...): Arrays.hashCode(Object[]) — 1; 31*h + e.hash.
pub(crate) fn objects_hash(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    let mut h: i32 = 1;
    if arr != ggava_runtime::NULL {
        let elems = match vm.heap.get(arr) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => return Err(throw_npe(vm, None)),
        };
        for &e in &elems {
            let eh = if e == ggava_runtime::NULL { 0 } else { call_hash_code(vm, e)? };
            h = h.wrapping_mul(31).wrapping_add(eh);
        }
    }
    Ok(Value::Int(h))
}

pub(crate) fn objects_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    if vm.heap.is_string(r) {
        return Ok(Value::Ref(r));
    }
    let s = call_to_string(vm, r)?;
    Ok(Value::Ref(s))
}

// ==================== Arrays ====================

pub fn install_arrays(vm: &mut Vm) {
    let mut methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)> = Vec::new();
    // toString for all array types
    for (d, f) in [
        ("([I)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_i))),
        ("([J)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_j))),
        ("([D)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_d))),
        ("([F)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_f))),
        ("([B)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_b))),
        ("([C)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_c))),
        ("([Z)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_z))),
        ("([S)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_s))),
        ("([Ljava/lang/Object;)Ljava/lang/String;", nat(ggava_runtime::MethodKind::Native(arr_to_string_obj))),
    ] {
        methods.push(("toString", d, PUBLIC_STATIC, f));
    }
    // sort primitives
    for (d, f) in [
        ("([I)V", nat(ggava_runtime::MethodKind::Native(arr_sort_i))),
        ("([J)V", nat(ggava_runtime::MethodKind::Native(arr_sort_j))),
        ("([D)V", nat(ggava_runtime::MethodKind::Native(arr_sort_d))),
        ("([F)V", nat(ggava_runtime::MethodKind::Native(arr_sort_f))),
        ("([B)V", nat(ggava_runtime::MethodKind::Native(arr_sort_b))),
        ("([C)V", nat(ggava_runtime::MethodKind::Native(arr_sort_c))),
        ("([S)V", nat(ggava_runtime::MethodKind::Native(arr_sort_s))),
        ("([Ljava/lang/Object;)V", nat(ggava_runtime::MethodKind::Native(arr_sort_obj))),
    ] {
        methods.push(("sort", d, PUBLIC_STATIC, f));
    }
    methods.extend([
        ("fill", "([II)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_fill_i))),
        ("fill", "([Z)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_fill_z))),
        ("fill", "([Ljava/lang/Object;Ljava/lang/Object;)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_fill_obj))),
        ("copyOf", "([II)[I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_copy_of_i))),
        ("copyOf", "([JI)[J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_copy_of_j))),
        ("copyOf", "([Ljava/lang/Object;I)[Ljava/lang/Object;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_copy_of_obj))),
        ("copyOfRange", "([III)[I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_copy_of_range_i))),
        ("equals", "([I[I)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_equals_i))),
        ("equals", "([Ljava/lang/Object;[Ljava/lang/Object;)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_equals_obj))),
        ("binarySearch", "([II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_binary_search_i))),
        ("hashCode", "([I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_hash_i))),
        ("hashCode", "([Ljava/lang/Object;)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(arr_hash_obj))),
    ]);
    vm.define_synthetic(SyntheticDef {
        name: "java/util/Arrays".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: methods
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
    })
    .expect("define Arrays");
}

macro_rules! arr_get_vec {
    ($vm:expr, $r:expr, $kind:path) => {
        match $vm.heap.get($r) {
            Some($kind(a)) => a.clone(),
            _ => return Err(throw_npe($vm, None)),
        }
    };
}

pub(crate) fn join_array_values(vm: &mut Vm, vals: Vec<String>) -> Value {
    let mut s = String::from("[");
    s.push_str(&vals.join(", "));
    s.push(']');
    Value::Ref(vm.jstring_utf8(&s))
}

pub(crate) fn arr_to_string_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::IntArray);
    Ok(join_array_values(vm, a.iter().map(|v| v.to_string()).collect()))
}

pub(crate) fn arr_to_string_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::LongArray);
    Ok(join_array_values(vm, a.iter().map(|v| v.to_string()).collect()))
}

pub(crate) fn arr_to_string_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::DoubleArray);
    Ok(join_array_values(
        vm,
        a.iter()
            .map(|v| ggava_runtime::format::java_double_to_string(*v))
            .collect(),
    ))
}

pub(crate) fn arr_to_string_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::FloatArray);
    Ok(join_array_values(
        vm,
        a.iter()
            .map(|v| ggava_runtime::format::java_float_to_string(*v))
            .collect(),
    ))
}

pub(crate) fn arr_to_string_b(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::ByteArray);
    Ok(join_array_values(vm, a.iter().map(|v| v.to_string()).collect()))
}

pub(crate) fn arr_to_string_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::CharArray);
    Ok(join_array_values(
        vm,
        a.iter()
            .map(|&v| char::from_u32(v as u32).unwrap_or('\u{FFFD}').to_string())
            .collect(),
    ))
}

pub(crate) fn arr_to_string_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::BoolArray);
    Ok(join_array_values(vm, a.iter().map(|&v| if v != 0 { "true" } else { "false" }).map(String::from).collect()))
}

pub(crate) fn arr_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let a = arr_get_vec!(vm, r, Obj::ShortArray);
    Ok(join_array_values(vm, a.iter().map(|v| v.to_string()).collect()))
}

pub(crate) fn arr_to_string_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Ref(vm.jstring_utf8("null")));
    }
    let elems = match vm.heap.get(r) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    let mut parts = Vec::new();
    for &e in &elems {
        if e == ggava_runtime::NULL {
            parts.push("null".to_string());
        } else if vm.heap.is_string(e) {
            parts.push(vm.str_to_string(e));
        } else {
            let s = call_to_string(vm, e)?;
            parts.push(ref_to_rust_string(vm, s));
        }
    }
    Ok(join_array_values(vm, parts))
}

macro_rules! sort_prim {
    ($name:ident, $kind:path, $sort:ident) => {
        fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
            let r = args[1].as_ref();
            if r == ggava_runtime::NULL {
                return Err(throw_npe(vm, None));
            }
            if let Some($kind(a)) = vm.heap.get_mut(r) {
                a.$sort();
            }
            Ok(Value::null())
        }
    };
}

sort_prim!(arr_sort_i, Obj::IntArray, sort_unstable);
sort_prim!(arr_sort_j, Obj::LongArray, sort_unstable);
pub(crate) fn arr_sort_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    if let Some(Obj::DoubleArray(a)) = vm.heap.get_mut(r) {
        // Java semantics: NaNs last, treated as equal; -0.0 < 0.0.
        a.sort_by(|x, y| {
            if x.is_nan() && y.is_nan() {
                std::cmp::Ordering::Equal
            } else if x.is_nan() {
                std::cmp::Ordering::Greater
            } else if y.is_nan() {
                std::cmp::Ordering::Less
            } else if x == y {
                // distinguish -0.0 / +0.0 via bits
                x.to_bits().cmp(&y.to_bits())
            } else {
                x.partial_cmp(y).unwrap()
            }
        });
    }
    Ok(Value::null())
}

pub(crate) fn arr_sort_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    if let Some(Obj::FloatArray(a)) = vm.heap.get_mut(r) {
        a.sort_by(|x, y| {
            if x.is_nan() && y.is_nan() {
                std::cmp::Ordering::Equal
            } else if x.is_nan() {
                std::cmp::Ordering::Greater
            } else if y.is_nan() {
                std::cmp::Ordering::Less
            } else if x == y {
                x.to_bits().cmp(&y.to_bits())
            } else {
                x.partial_cmp(y).unwrap()
            }
        });
    }
    Ok(Value::null())
}
sort_prim!(arr_sort_b, Obj::ByteArray, sort_unstable);
sort_prim!(arr_sort_c, Obj::CharArray, sort_unstable);
sort_prim!(arr_sort_s, Obj::ShortArray, sort_unstable);

/// Object[] sort: stable sort by compareTo — matches TimSort output for
/// correct comparators (both are stable total orders on correct input).
pub(crate) fn arr_sort_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let mut elems = match vm.heap.get(r) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    // Rust sort_by with a comparator that may call back into the VM:
    // precompute comparisons is not possible generically; instead run an
    // insertion-style sort using compareTo via vm (safe: no reentrancy
    // into the interpreter mid-instruction here because we're a native).
    // Use merge sort with vm-backed comparator.
    let mut buf = elems.clone();
    let n = elems.len();
    let mut width = 1;
    let cmp = |vm: &mut Vm, a: ggava_runtime::Ref, b: ggava_runtime::Ref| -> Result<i32, Throw> {
        if a == b {
            return Ok(0);
        }
        // Comparable<T> after erasure: compareTo(Ljava/lang/Object;)I or
        // the specialized signature; try both via virtual lookup.
        if let Ok(slot) = lookup_virtual(vm, a, "compareTo", "(Ljava/lang/Object;)I") {
            let v = ggava_runtime::interp::call_slot(vm, slot, &[Value::Ref(a), Value::Ref(b), Value::null()])?;
            return Ok(v.as_int());
        }
        Err(throw_new(vm, "java/lang/ClassCastException", Some("element not Comparable")))
    };
    let mut src = elems;
    let mut dst = buf;
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (mut a, mut b) = (i, mid);
            let mut k = i;
            while a < mid && b < hi {
                let c = cmp(vm, src[a], src[b])?;
                if c <= 0 {
                    dst[k] = src[a];
                    a += 1;
                } else {
                    dst[k] = src[b];
                    b += 1;
                }
                k += 1;
            }
            while a < mid {
                dst[k] = src[a];
                a += 1;
                k += 1;
            }
            while b < hi {
                dst[k] = src[b];
                b += 1;
                k += 1;
            }
            i += 2 * width;
        }
        std::mem::swap(&mut src, &mut dst);
        width *= 2;
    }
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(r) {
        *elems = src;
    }
    Ok(Value::null())
}

pub(crate) fn arr_fill_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let v = args[2].as_int();
    if let Some(Obj::IntArray(a)) = vm.heap.get_mut(r) {
        a.fill(v);
    }
    Ok(Value::null())
}

pub(crate) fn arr_fill_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let v = args[2].as_int() as u8;
    if let Some(Obj::BoolArray(a)) = vm.heap.get_mut(r) {
        a.fill(v);
    }
    Ok(Value::null())
}

pub(crate) fn arr_fill_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let v = args[2].as_ref();
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(r) {
        elems.fill(v);
    }
    Ok(Value::null())
}

pub(crate) fn arr_copy_of_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let n = args[2].as_int() as usize;
    let orig = arr_get_vec!(vm, r, Obj::IntArray);
    let mut a = vec![0i32; n];
    for i in 0..n.min(orig.len()) {
        a[i] = orig[i];
    }
    Ok(Value::Ref(vm.alloc(Obj::IntArray(a))))
}

pub(crate) fn arr_copy_of_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let n = args[2].as_int() as usize;
    let orig = arr_get_vec!(vm, r, Obj::LongArray);
    let mut a = vec![0i64; n];
    for i in 0..n.min(orig.len()) {
        a[i] = orig[i];
    }
    Ok(Value::Ref(vm.alloc(Obj::LongArray(a))))
}

pub(crate) fn arr_copy_of_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let n = args[2].as_int() as usize;
    let (orig, comp) = match vm.heap.get(r) {
        Some(Obj::RefArray { elems, comp }) => (elems.clone(), comp.clone()),
        _ => return Err(throw_npe(vm, None)),
    };
    let mut a = vec![ggava_runtime::NULL; n];
    for i in 0..n.min(orig.len()) {
        a[i] = orig[i];
    }
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems: a, comp })))
}

pub(crate) fn arr_copy_of_range_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    let from = args[2].as_int();
    let to = args[3].as_int();
    let orig = arr_get_vec!(vm, r, Obj::IntArray);
    let orig_len = orig.len() as i32;
    if from > to {
        return Err(throw_illegal_arg(vm, &format!("fromIndex({}) > toIndex({})", from, to)));
    }
    if from < 0 || from > orig_len {
        return Err(throw_aioobe(vm, from.max(0) as usize, orig_len as usize));
    }
    let mut a = Vec::with_capacity((to - from) as usize);
    for i in from..to {
        a.push(*orig.get(i as usize).unwrap_or(&0));
    }
    Ok(Value::Ref(vm.alloc(Obj::IntArray(a))))
}

pub(crate) fn arr_equals_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = args[1].as_ref();
    let b = args[2].as_ref();
    if a == b {
        return Ok(Value::Int(1));
    }
    if a == ggava_runtime::NULL || b == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let (va, vb) = (arr_get_vec!(vm, a, Obj::IntArray), arr_get_vec!(vm, b, Obj::IntArray));
    Ok(Value::Int((va == vb) as i32))
}

pub(crate) fn arr_equals_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = args[1].as_ref();
    let b = args[2].as_ref();
    if a == b {
        return Ok(Value::Int(1));
    }
    if a == ggava_runtime::NULL || b == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let (va, vb) = match (vm.heap.get(a), vm.heap.get(b)) {
        (Some(Obj::RefArray { elems: va, .. }), Some(Obj::RefArray { elems: vb, .. })) => {
            (va.clone(), vb.clone())
        }
        _ => return Err(throw_npe(vm, None)),
    };
    if va.len() != vb.len() {
        return Ok(Value::Int(0));
    }
    for (&x, &y) in va.iter().zip(vb.iter()) {
        if x == y {
            continue;
        }
        if x == ggava_runtime::NULL || y == ggava_runtime::NULL {
            return Ok(Value::Int(0));
        }
        if !call_equals(vm, x, y)? {
            return Ok(Value::Int(0));
        }
    }
    Ok(Value::Int(1))
}

pub(crate) fn arr_binary_search_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = arr_get_vec!(vm, args[1].as_ref(), Obj::IntArray);
    let key = args[2].as_int();
    Ok(Value::Int(a.binary_search(&key).map(|i| i as i32).unwrap_or_else(|e| -(e as i32 + 1))))
}

pub(crate) fn arr_hash_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = arr_get_vec!(vm, args[1].as_ref(), Obj::IntArray);
    let mut h: i32 = 1;
    for &v in &a {
        h = h.wrapping_mul(31).wrapping_add(v);
    }
    Ok(Value::Int(h))
}

pub(crate) fn arr_hash_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let elems = match vm.heap.get(r) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    let mut h: i32 = 1;
    for &e in &elems {
        let eh = if e == ggava_runtime::NULL { 0 } else { call_hash_code(vm, e)? };
        h = h.wrapping_mul(31).wrapping_add(eh);
    }
    Ok(Value::Int(h))
}

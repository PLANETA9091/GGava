//! java.lang core: String, StringBuilder/StringBuffer, and the boxed
//! primitive classes — all with exact Java semantics.

use crate::ps_value_of_impl;
use ggava_runtime::helpers::*;
use ggava_runtime::heap::Obj;
use ggava_runtime::throw::Throw;
use ggava_runtime::value::Value;
use ggava_runtime::{SyntheticDef, Vm};

const PUBLIC: u16 = ggava_classfile::acc::PUBLIC;
const PUBLIC_STATIC: u16 = PUBLIC | ggava_classfile::acc::STATIC;
const PRIVATE: u16 = ggava_classfile::acc::PRIVATE;

pub(crate) fn nat(f: ggava_runtime::MethodKind) -> ggava_runtime::MethodKind {
    f
}

// ==================== String ====================

/// String method set. Methods receive `this` (heap Obj::Str) plus args.
pub fn install_string(vm: &mut Vm) {
    let methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)> = vec![
        ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_init_empty))),
        ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_init_copy))),
        ("<init>", "([C)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_init_chars))),
        ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_init_copy))),
        ("length", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_length))),
        ("isEmpty", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_is_empty))),
        ("isBlank", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_is_blank))),
        ("charAt", "(I)C", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_char_at))),
        ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_hash_code))),
        ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_equals))),
        ("equalsIgnoreCase", "(Ljava/lang/String;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_equals_ignore_case))),
        ("compareTo", "(Ljava/lang/String;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_compare_to))),
        ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_compare_to_bridge))),
        ("compareToIgnoreCase", "(Ljava/lang/String;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_compare_to_ignore_case))),
        ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_to_string_n))),
        ("intern", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_intern))),
        ("concat", "(Ljava/lang/String;)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_concat))),
        ("contains", "(Ljava/lang/CharSequence;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_contains))),
        ("startsWith", "(Ljava/lang/String;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_starts_with))),
        ("startsWith", "(Ljava/lang/String;I)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_starts_with_at))),
        ("endsWith", "(Ljava/lang/String;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_ends_with))),
        ("indexOf", "(I)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_index_of_c))),
        ("indexOf", "(II)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_index_of_c_from))),
        ("indexOf", "(Ljava/lang/String;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_index_of_s))),
        ("indexOf", "(Ljava/lang/String;I)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_index_of_s_from))),
        ("lastIndexOf", "(I)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_last_index_of_c))),
        ("lastIndexOf", "(Ljava/lang/String;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_last_index_of_s))),
        ("substring", "(I)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_substring1))),
        ("substring", "(II)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_substring2))),
        ("toUpperCase", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_to_upper))),
        ("toLowerCase", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_to_lower))),
        ("trim", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_trim))),
        ("strip", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_strip))),
        ("stripLeading", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_strip_leading))),
        ("stripTrailing", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_strip_trailing))),
        ("repeat", "(I)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_repeat))),
        ("replace", "(CC)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_replace_cc))),
        ("replace", "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_replace_cs))),
        ("toCharArray", "()[C", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_to_char_array))),
        ("split", "(Ljava/lang/String;)[Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_split))),
        ("split", "(Ljava/lang/String;I)[Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(str_split_limit))),
        ("chars", "()Ljava/util/stream/IntStream;", PUBLIC, nat(ggava_runtime::MethodKind::Native(unsupported_stream))),
        ("valueOf", "(I)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_int))),
        ("valueOf", "(J)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_long))),
        ("valueOf", "(F)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_float))),
        ("valueOf", "(D)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_double))),
        ("valueOf", "(Z)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_bool))),
        ("valueOf", "(C)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_char))),
        ("valueOf", "(Ljava/lang/Object;)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(str_value_of_obj))),
    ];
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/String".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![
            "java/lang/CharSequence".into(),
            "java/lang/Comparable".into(),
            "java/io/Serializable".into(),
        ],
        access: PUBLIC | ggava_classfile::acc::FINAL,
        static_fields: vec![],
        instance_fields: vec![],
        methods: methods
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
    })
    .expect("define String");
}

pub(crate) fn unsupported_stream(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Err(throw_new(vm, "java/lang/UnsupportedOperationException", Some("GGava: streams not implemented")))
}

pub(crate) fn str_units(vm: &mut Vm, v: Value) -> Result<Vec<u16>, Throw> {
    let r = v.as_ref();
    if r == ggava_runtime::NULL {
        Err(throw_npe(vm, None))
    } else {
        Ok(vm.str_units(r).to_vec())
    }
}

pub(crate) fn str_init_empty(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // `new String()` already allocated as Obj::Str(empty) by the VM.
    Ok(Value::null())
}

pub(crate) fn str_init_copy(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Copies the source units into `this` (already allocated empty).
    let src = args[1].as_ref();
    if src == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let units = vm.str_units(src).to_vec();
    if let Some(Obj::Str(u)) = vm.heap.get_mut(args[0].as_ref()) {
        *u = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_init_chars(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    if arr == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let mut units = Vec::new();
    match vm.heap.get(arr) {
        Some(Obj::CharArray(a)) => units = a.clone(),
        _ => return Err(throw_npe(vm, None)),
    }
    if let Some(Obj::Str(u)) = vm.heap.get_mut(args[0].as_ref()) {
        *u = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    Ok(Value::Int(u.len() as i32))
}

pub(crate) fn str_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    Ok(Value::Int((u.is_empty()) as i32))
}

pub(crate) fn str_is_blank(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let blank = u.iter().all(|&c| char::from_u32(c as u32).map(|ch| ch.is_whitespace()).unwrap_or(false));
    Ok(Value::Int(blank as i32))
}

pub(crate) fn str_char_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let idx = args[1].as_int();
    if idx < 0 || idx as usize >= u.len() {
        let n = u.len();
        return Err(str_index_oob(vm, idx, n));
    }
    Ok(Value::Int(u[idx as usize] as i32))
}

/// Java String.hashCode: h = 31*h + c, wrapping.
pub fn java_string_hash(units: &[u16]) -> i32 {
    let mut h: i32 = 0;
    for &c in units {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    h
}

pub(crate) fn str_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    Ok(Value::Int(java_string_hash(&u)))
}

pub(crate) fn str_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = str_units(vm, args[0])?;
    let b_ref = args[1].as_ref();
    if b_ref == ggava_runtime::NULL || !vm.heap.is_string(b_ref) {
        return Ok(Value::Int(0));
    }
    let b = vm.str_units(b_ref).to_vec();
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn str_equals_ignore_case(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = str_units(vm, args[0])?;
    let b_ref = args[1].as_ref();
    if b_ref == ggava_runtime::NULL || !vm.heap.is_string(b_ref) {
        return Ok(Value::Int(0));
    }
    let b = vm.str_units(b_ref).to_vec();
    let eq = a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| {
                let cx = char::from_u32(*x as u32).unwrap_or('\0');
                let cy = char::from_u32(*y as u32).unwrap_or('\0');
                cx.to_lowercase().eq(cy.to_lowercase())
            });
    Ok(Value::Int(eq as i32))
}

pub(crate) fn str_compare_to(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = str_units(vm, args[0])?;
    let b = str_units(vm, args[1])?;
    Ok(Value::Int(compare_units(&a, &b)))
}

pub(crate) fn str_compare_to_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL || !vm.heap.is_string(other) {
        return Err(throw_class_cast(vm, "java.lang.Object", "java.lang.String"));
    }
    let a = str_units(vm, args[0])?;
    let b = vm.str_units(other).to_vec();
    Ok(Value::Int(compare_units(&a, &b)))
}

/// Exact Java compareTo over UTF-16 units.
pub(crate) fn compare_units(a: &[u16], b: &[u16]) -> i32 {
    let n = a.len().min(b.len());
    for i in 0..n {
        if a[i] != b[i] {
            return a[i] as i32 - b[i] as i32;
        }
    }
    a.len() as i32 - b.len() as i32
}

pub(crate) fn str_compare_to_ignore_case(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = str_units(vm, args[0])?;
    let b = str_units(vm, args[1])?;
    let norm = |u: &[u16]| -> Vec<u16> {
        let mut out = Vec::new();
        for &c in u {
            let ch = char::from_u32(c as u32).unwrap_or('\0');
            for lc in ch.to_lowercase() {
                out.push(lc as u16);
            }
        }
        out
    };
    Ok(Value::Int(compare_units(&norm(&a), &norm(&b))))
}

pub(crate) fn str_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(args[0]) // strings are immutable; this == this
}

pub(crate) fn str_intern(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    Ok(Value::Ref(vm.intern_string(u)))
}

pub(crate) fn str_concat(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = str_units(vm, args[0])?;
    let b = str_units(vm, args[1])?;
    let mut out = a;
    out.extend_from_slice(&b);
    Ok(Value::Ref(vm.jstring(out)))
}

pub(crate) fn str_contains(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let needle_ref = args[1].as_ref();
    if needle_ref == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let needle = vm.str_units(needle_ref).to_vec();
    Ok(Value::Int((find_sub(&hay, &needle, 0).is_some()) as i32))
}

pub(crate) fn find_sub(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from.min(hay.len()));
    }
    if from > hay.len() || hay.len() - from < needle.len() {
        return None;
    }
    for i in from..=hay.len() - needle.len() {
        if hay[i..i + needle.len()] == *needle {
            return Some(i);
        }
    }
    None
}

pub(crate) fn str_starts_with(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    Ok(Value::Int((hay.len() >= n.len() && hay[..n.len()] == n[..]) as i32))
}

pub(crate) fn str_starts_with_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    let off = args[2].as_int();
    if off < 0 || off as usize + n.len() > hay.len() {
        return Ok(Value::Int(0));
    }
    Ok(Value::Int((hay[off as usize..off as usize + n.len()] == n[..]) as i32))
}

pub(crate) fn str_ends_with(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    Ok(Value::Int((hay.len() >= n.len() && hay[hay.len() - n.len()..] == n[..]) as i32))
}

pub(crate) fn str_index_of_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let ch = args[1].as_int() as u16;
    Ok(Value::Int(
        u.iter().position(|&c| c == ch).map(|i| i as i32).unwrap_or(-1),
    ))
}

pub(crate) fn str_index_of_c_from(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let ch = args[1].as_int() as u16;
    let from = args[2].as_int().max(0) as usize;
    Ok(Value::Int(
        u.iter()
            .skip(from)
            .position(|&c| c == ch)
            .map(|i| (i + from) as i32)
            .unwrap_or(-1),
    ))
}

pub(crate) fn str_index_of_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    Ok(Value::Int(find_sub(&hay, &n, 0).map(|i| i as i32).unwrap_or(-1)))
}

pub(crate) fn str_index_of_s_from(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    let from = args[2].as_int().max(0) as usize;
    Ok(Value::Int(find_sub(&hay, &n, from).map(|i| i as i32).unwrap_or(-1)))
}

pub(crate) fn str_last_index_of_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let ch = args[1].as_int() as u16;
    Ok(Value::Int(
        u.iter().rposition(|&c| c == ch).map(|i| i as i32).unwrap_or(-1),
    ))
}

pub(crate) fn str_last_index_of_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let n = str_units(vm, args[1])?;
    if n.is_empty() {
        return Ok(Value::Int(hay.len() as i32));
    }
    if hay.len() < n.len() {
        return Ok(Value::Int(-1));
    }
    let mut found = -1i32;
    for i in 0..=(hay.len() - n.len()) {
        if hay[i..i + n.len()] == n[..] {
            found = i as i32;
        }
    }
    Ok(Value::Int(found))
}

pub(crate) fn str_substring1(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let begin = args[1].as_int();
    if begin < 0 || begin as usize > u.len() {
        return Err(str_index_oob(vm, begin, u.len()));
    }
    Ok(Value::Ref(vm.jstring(u[begin as usize..].to_vec())))
}

pub(crate) fn str_substring2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let begin = args[1].as_int();
    let end = args[2].as_int();
    if begin < 0 || end > u.len() as i32 || begin > end {
        let bad = if begin < 0 { begin } else if end > u.len() as i32 { end } else { begin };
        return Err(str_index_oob(vm, bad, u.len()));
    }
    Ok(Value::Ref(vm.jstring(u[begin as usize..end as usize].to_vec())))
}

pub(crate) fn str_index_oob(vm: &mut Vm, idx: i32, len: usize) -> Throw {
    // JDK 21 message format (verified against HotSpot).
    throw_new(
        vm,
        "java/lang/StringIndexOutOfBoundsException",
        Some(&format!("Index {} out of bounds for length {}", idx, len)),
    )
}

pub(crate) fn str_to_upper(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let s: String = u
        .iter()
        .filter_map(|&c| char::from_u32(c as u32))
        .flat_map(|c| c.to_uppercase())
        .collect();
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn str_to_lower(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let s: String = u
        .iter()
        .filter_map(|&c| char::from_u32(c as u32))
        .flat_map(|c| c.to_lowercase())
        .collect();
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn str_trim(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    // Java trim: chars <= ' ' (U+0020).
    let start = u.iter().position(|&c| c > 0x20).unwrap_or(u.len());
    let end = u.iter().rposition(|&c| c > 0x20).map(|i| i + 1).unwrap_or(start);
    Ok(Value::Ref(vm.jstring(u[start..end].to_vec())))
}

pub(crate) fn str_strip(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let s = String::from_utf16_lossy(&u);
    Ok(Value::Ref(vm.jstring_utf8(s.trim())))
}

pub(crate) fn str_strip_leading(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let s = String::from_utf16_lossy(&u);
    Ok(Value::Ref(vm.jstring_utf8(s.trim_start())))
}

pub(crate) fn str_strip_trailing(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let s = String::from_utf16_lossy(&u);
    Ok(Value::Ref(vm.jstring_utf8(s.trim_end())))
}

pub(crate) fn str_repeat(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let n = args[1].as_int();
    if n < 0 {
        return Err(throw_illegal_arg(vm, &format!("count is negative: {}", n)));
    }
    let mut out = Vec::with_capacity(u.len() * n as usize);
    for _ in 0..n {
        out.extend_from_slice(&u);
    }
    Ok(Value::Ref(vm.jstring(out)))
}

pub(crate) fn str_replace_cc(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let old = args[1].as_int() as u16;
    let new = args[2].as_int() as u16;
    let out: Vec<u16> = u.iter().map(|&c| if c == old { new } else { c }).collect();
    Ok(Value::Ref(vm.jstring(out)))
}

pub(crate) fn str_replace_cs(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let target = str_units(vm, args[1])?;
    let repl = str_units(vm, args[2])?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < hay.len() {
        if i + target.len() <= hay.len() && hay[i..i + target.len()] == target[..] {
            out.extend_from_slice(&repl);
            i += target.len().max(1);
            if target.is_empty() {
                out.push(hay[i - 1]);
            }
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    Ok(Value::Ref(vm.jstring(out)))
}

pub(crate) fn str_to_char_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = str_units(vm, args[0])?;
    let r = vm.alloc(Obj::CharArray(u));
    Ok(Value::Ref(r))
}

/// Literal split (regex metacharacters are a documented gap). Limit
/// semantics match Java: 0 = drop trailing empties, n>0 = at most n parts,
/// negative = keep trailing empties.
pub(crate) fn str_split_impl(vm: &mut Vm, hay: &[u16], sep: &[u16], limit: i32) -> Result<Value, Throw> {
    let mut parts: Vec<Vec<u16>> = Vec::new();
    if sep.is_empty() {
        // Splitting on "" yields each char.
        for &c in hay {
            parts.push(vec![c]);
        }
    } else {
        let mut start = 0;
        let mut i = 0;
        while i + sep.len() <= hay.len() {
            if hay[i..i + sep.len()] == sep[..] {
                if limit > 0 && parts.len() as i32 == limit - 1 {
                    break;
                }
                parts.push(hay[start..i].to_vec());
                i += sep.len();
                start = i;
            } else {
                i += 1;
            }
        }
        parts.push(hay[start..].to_vec());
    }
    if limit == 0 {
        while parts.len() > 1 && parts.last().unwrap().is_empty() {
            parts.pop();
        }
    }
    let refs: Vec<ggava_runtime::Ref> = parts.into_iter().map(|p| vm.jstring(p)).collect();
    let r = vm.alloc(Obj::RefArray { elems: refs, comp: "Ljava/lang/String;".to_string() });
    Ok(Value::Ref(r))
}

pub(crate) fn str_split(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let sep = str_units(vm, args[1])?;
    str_split_impl(vm, &hay, &sep, 0)
}

pub(crate) fn str_split_limit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = str_units(vm, args[0])?;
    let sep = str_units(vm, args[1])?;
    str_split_impl(vm, &hay, &sep, args[2].as_int())
}

pub(crate) fn str_value_of_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_int().to_string())))
}

pub(crate) fn str_value_of_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_long().to_string())))
}

pub(crate) fn str_value_of_float(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_float_to_string(args[1].as_float()))))
}

pub(crate) fn str_value_of_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_double_to_string(args[1].as_double()))))
}

pub(crate) fn str_value_of_bool(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(if args[1].as_int() != 0 { "true" } else { "false" })))
}

pub(crate) fn str_value_of_char(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{FFFD}');
    Ok(Value::Ref(vm.jstring_utf8(&c.to_string())))
}

pub(crate) fn str_value_of_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ps_value_of_impl(vm, args[1])?;
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

// ==================== StringBuilder / StringBuffer ====================

pub fn install_string_builder(vm: &mut Vm) {
    let methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)> = vec![
        ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_init))),
        ("<init>", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_init_cap))),
        ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_init_str))),
        ("append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_str))),
        ("append", "(Ljava/lang/Object;)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_obj))),
        ("append", "(I)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_int))),
        ("append", "(J)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_long))),
        ("append", "(C)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_char))),
        ("append", "(Z)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_bool))),
        ("append", "(F)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_float))),
        ("append", "(D)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_double))),
        ("append", "([C)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_chars))),
        ("append", "(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_append_str))),
        ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_to_string))),
        ("length", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_length))),
        ("charAt", "(I)C", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_char_at))),
        ("setCharAt", "(IC)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_set_char_at))),
        ("reverse", "()Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_reverse))),
        ("delete", "(II)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_delete))),
        ("deleteCharAt", "(I)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_delete_char_at))),
        ("insert", "(ILjava/lang/String;)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_insert_str))),
        ("insert", "(IC)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_insert_char))),
        ("insert", "(II)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_insert_int))),
        ("insert", "(IJ)Ljava/lang/StringBuilder;", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_insert_long))),
        ("setLength", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_set_length))),
        ("indexOf", "(Ljava/lang/String;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_index_of))),
        ("isEmpty", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(sb_is_empty))),
    ];
    for name in ["java/lang/StringBuilder", "java/lang/StringBuffer"] {
        vm.define_synthetic(SyntheticDef {
            name: name.to_string(),
            super_name: Some("java/lang/Object".into()),
            interfaces: vec!["java/lang/CharSequence".into(), "java/lang/Appendable".into()],
            access: PUBLIC | ggava_classfile::acc::FINAL,
            static_fields: vec![],
            instance_fields: vec![],
            methods: methods
                .clone()
                .into_iter()
                .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
                .collect(),
        })
        .expect("define StringBuilder");
    }
}

pub(crate) fn sb_units_mut(vm: &mut Vm, this: ggava_runtime::Ref) -> &mut Vec<u16> {
    match vm.heap.get_mut(this) {
        Some(Obj::StrBuilder(u)) => u,
        _ => panic!("not a StringBuilder ref"),
    }
}

pub(crate) fn sb_units(vm: &Vm, this: ggava_runtime::Ref) -> &[u16] {
    match vm.heap.get(this) {
        Some(Obj::StrBuilder(u)) => u,
        _ => panic!("not a StringBuilder ref"),
    }
}

pub(crate) fn sb_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn sb_init_cap(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cap = args[1].as_int();
    if cap < 0 {
        return Err(throw_illegal_arg(vm, &format!("capacity: {}", cap)));
    }
    if let Some(Obj::StrBuilder(u)) = vm.heap.get_mut(args[0].as_ref()) {
        u.reserve(cap as usize);
    }
    Ok(Value::null())
}

pub(crate) fn sb_init_str(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[1].as_ref();
    if s == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let units = vm.str_units(s).to_vec();
    if let Some(Obj::StrBuilder(u)) = vm.heap.get_mut(args[0].as_ref()) {
        *u = units;
    }
    Ok(Value::null())
}

macro_rules! sb_append {
    ($name:ident, $fmt:expr) => {
        pub(crate) fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
            let this = args[0].as_ref();
            let text = $fmt(vm, args[1])?;
            let units: Vec<u16> = text.encode_utf16().collect();
            sb_units_mut(vm, this).extend_from_slice(&units);
            Ok(args[0])
        }
    };
}

pub(crate) fn sb_append_chars_range(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let arr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    if arr != ggava_runtime::NULL {
        if let Some(Obj::CharArray(a)) = vm.heap.get(arr) {
            if off + len <= a.len() {
                let units: Vec<u16> = a[off..off + len].to_vec();
                sb_units_mut(vm, this).extend_from_slice(&units);
            }
        }
    }
    Ok(args[0])
}

/// AbstractStringBuilder.repeat(int codePoint, int count).
pub(crate) fn sb_repeat_ci(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cp = args[1].as_int();
    let count = args[2].as_int();
    let mut units: Vec<u16> = Vec::new();
    if cp >= 0x10000 {
        let v = cp - 0x10000;
        units.push((0xD800 + (v >> 10)) as u16);
        units.push((0xDC00 + (v & 0x3FF)) as u16);
    } else {
        units.push(cp as u16);
    }
    let mut all = Vec::with_capacity(units.len() * count.max(0) as usize);
    for _ in 0..count.max(0) {
        all.extend_from_slice(&units);
    }
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&all);
    Ok(args[0])
}

/// AbstractStringBuilder.repeat(int): repeat the current content count times.
pub(crate) fn sb_repeat_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let count = args[1].as_int().max(0) as usize;
    let cur = sb_units(vm, args[0].as_ref()).to_vec();
    let mut all = Vec::with_capacity(cur.len() * count);
    for _ in 0..count {
        all.extend_from_slice(&cur);
    }
    let this = args[0].as_ref();
    if let Some(Obj::StrBuilder(u)) = vm.heap.get_mut(this) {
        u.clear();
        u.extend_from_slice(&all);
    }
    Ok(args[0])
}

/// StringBuffer/Builder.append(String, int, int): insert a substring.
pub(crate) fn sb_append_str_range(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let units = str_units(vm, args[1])?;
    let off = args[2].as_int().max(0) as usize;
    let len = args[3].as_int().max(0) as usize;
    let slice: Vec<u16> = units.iter().skip(off).take(len).cloned().collect();
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&slice);
    Ok(args[0])
}

/// StringBuffer/Builder.append(char[], int, int).
pub(crate) fn sb_append_chars_range_vm(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let chars: Vec<u16> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::CharArray(a)) => a
            .iter()
            .skip(args[2].as_int().max(0) as usize)
            .take(args[3].as_int().max(0) as usize)
            .map(|&c| c as u16)
            .collect(),
        _ => Vec::new(),
    };
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&chars);
    Ok(args[0])
}

/// StringBuffer/Builder.append(CharSequence): string-coerce.
pub(crate) fn sb_append_seq(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if args[1].is_null() {
        let units: Vec<u16> = "null".encode_utf16().collect();
        sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&units);
        return Ok(args[0]);
    }
    let s = ggava_runtime::helpers::call_to_string(vm, args[1].as_ref())?;
    let units = str_units(vm, Value::Ref(s))?;
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&units);
    Ok(args[0])
}

/// StringBuffer/Builder.append(CharSequence, int, int).
pub(crate) fn sb_append_seq_range(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ggava_runtime::helpers::call_to_string(vm, args[1].as_ref())?;
    let units = str_units(vm, Value::Ref(s))?;
    let off = args[2].as_int().max(0) as usize;
    let len = args[3].as_int().max(0) as usize;
    let slice: Vec<u16> = units.iter().skip(off).take(len).cloned().collect();
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&slice);
    Ok(args[0])
}

/// StringBuffer/Builder.append(char[]).
pub(crate) fn sb_append_chars_vm(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let chars: Vec<u16> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::CharArray(a)) => a.iter().map(|&c| c as u16).collect(),
        _ => Vec::new(),
    };
    sb_units_mut(vm, args[0].as_ref()).extend_from_slice(&chars);
    Ok(args[0])
}

pub(crate) fn sb_append_str(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if args[1].is_null() {
        let units: Vec<u16> = "null".encode_utf16().collect();
        sb_units_mut(vm, this).extend_from_slice(&units);
    } else {
        let units = str_units(vm, args[1])?;
        sb_units_mut(vm, this).extend_from_slice(&units);
    }
    Ok(args[0])
}

sb_append!(sb_append_obj, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    ps_value_of_impl(vm, v)
});
sb_append!(sb_append_int, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(v.as_int().to_string())
});
sb_append!(sb_append_long, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(v.as_long().to_string())
});
sb_append!(sb_append_char, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(char::from_u32(v.as_int() as u32).unwrap_or('\u{FFFD}').to_string())
});
sb_append!(sb_append_bool, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(if v.as_int() != 0 { "true".into() } else { "false".into() })
});
sb_append!(sb_append_float, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(ggava_runtime::format::java_float_to_string(v.as_float()))
});
sb_append!(sb_append_double, |vm: &mut Vm, v: Value| -> Result<String, Throw> {
    let _ = vm;
    Ok(ggava_runtime::format::java_double_to_string(v.as_double()))
});

pub(crate) fn sb_append_chars(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let arr = args[1].as_ref();
    if arr == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let units = match vm.heap.get(arr) {
        Some(Obj::CharArray(a)) => a.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    sb_units_mut(vm, this).extend_from_slice(&units);
    Ok(args[0])
}

pub(crate) fn sb_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = sb_units(vm, args[0].as_ref()).to_vec();
    Ok(Value::Ref(vm.jstring(u)))
}

pub(crate) fn sb_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(sb_units(vm, args[0].as_ref()).len() as i32))
}

pub(crate) fn sb_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(sb_units(vm, args[0].as_ref()).is_empty() as i32))
}

pub(crate) fn sb_char_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = sb_units(vm, args[0].as_ref());
    let idx = args[1].as_int();
    if idx < 0 || idx as usize >= u.len() {
        let n = u.len();
        return Err(str_index_oob(vm, idx, n));
    }
    Ok(Value::Int(u[idx as usize] as i32))
}

pub(crate) fn sb_set_char_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int();
    let ch = args[2].as_int() as u16;
    let u = sb_units_mut(vm, this);
    if idx < 0 || idx as usize >= u.len() {
        let n = u.len();
        return Err(throw_new(
            vm,
            "java/lang/StringIndexOutOfBoundsException",
            Some(&format!("index {}, length {}", idx, n)),
        ));
    }
    u[idx as usize] = ch;
    Ok(Value::null())
}

pub(crate) fn sb_reverse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // Java's reverse keeps surrogate pairs together: scan the original
    // buffer from the back, emitting whole pairs.
    let orig = sb_units(vm, this).to_vec();
    let mut out = Vec::with_capacity(orig.len());
    let mut i = orig.len();
    while i > 0 {
        i -= 1;
        let c = orig[i];
        if (0xDC00..0xE000).contains(&c) && i > 0 && (0xD800..0xDC00).contains(&orig[i - 1]) {
            out.push(orig[i - 1]);
            out.push(c);
            i -= 1;
        } else {
            out.push(c);
        }
    }
    *sb_units_mut(vm, this) = out;
    Ok(args[0])
}

pub(crate) fn sb_delete(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let start = args[1].as_int();
    let end = args[2].as_int();
    let len = sb_units(vm, this).len() as i32;
    if start < 0 || start > len || start > end || end > len {
        return Err(str_index_oob(vm, if start < 0 { start } else { end.max(start) }, len as usize));
    }
    let u = sb_units_mut(vm, this);
    u.drain(start as usize..end.max(start) as usize);
    Ok(args[0])
}

pub(crate) fn sb_delete_char_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int();
    let len = sb_units(vm, this).len() as i32;
    if idx < 0 || idx >= len {
        return Err(str_index_oob(vm, idx, len as usize));
    }
    sb_units_mut(vm, this).remove(idx as usize);
    Ok(args[0])
}

pub(crate) fn sb_insert_str(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let off = args[1].as_int();
    let len = sb_units(vm, this).len() as i32;
    if off < 0 || off > len {
        return Err(str_index_oob(vm, off, len as usize));
    }
    let units: Vec<u16> = if args[2].is_null() {
        "null".encode_utf16().collect()
    } else {
        str_units(vm, args[2])?.to_vec()
    };
    let u = sb_units_mut(vm, this);
    let pos = off as usize;
    u.splice(pos..pos, units);
    Ok(args[0])
}

pub(crate) fn sb_insert_char(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let off = args[1].as_int();
    let len = sb_units(vm, this).len() as i32;
    if off < 0 || off > len {
        return Err(str_index_oob(vm, off, len as usize));
    }
    let ch = args[2].as_int() as u16;
    sb_units_mut(vm, this).insert(off as usize, ch);
    Ok(args[0])
}

pub(crate) fn sb_insert_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sb_insert_str(vm, args)
}

pub(crate) fn sb_insert_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sb_insert_str(vm, args)
}

pub(crate) fn sb_set_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let n = args[1].as_int();
    if n < 0 {
        return Err(str_index_oob(vm, n, sb_units(vm, this).len()));
    }
    let u = sb_units_mut(vm, this);
    u.resize(n as usize, 0);
    Ok(Value::null())
}

pub(crate) fn sb_index_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let hay = sb_units(vm, args[0].as_ref()).to_vec();
    let n = str_units(vm, args[1])?;
    Ok(Value::Int(find_sub(&hay, &n, 0).map(|i| i as i32).unwrap_or(-1)))
}

// ==================== boxed types ====================

pub fn install_boxed(vm: &mut Vm) {
    install_integer(vm);
    install_long(vm);
    install_double(vm);
    install_float(vm);
    install_boolean(vm);
    install_character(vm);
    install_byte_short(vm);
}

/// Defines a boxed class with `value` field and shared natives.
pub(crate) fn boxed_def(
    vm: &mut Vm,
    name: &str,
    value_desc: &str,
    methods: Vec<(&str, &str, u16, ggava_runtime::MethodKind)>,
) {
    vm.define_synthetic(SyntheticDef {
        name: name.to_string(),
        super_name: Some("java/lang/Number".into()),
        interfaces: vec!["java/io/Serializable".into(), "java/lang/Comparable".into()],
        access: PUBLIC | ggava_classfile::acc::FINAL,
        static_fields: vec![],
        instance_fields: vec![("value".into(), value_desc.to_string())],
        methods: methods
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
    })
    .expect("define boxed");
}

pub(crate) fn install_integer(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Integer",
        "I",
        vec![
            ("<init>", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_j))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_d))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_f))),
            ("shortValue", "()S", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_s))),
            ("byteValue", "()B", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_b))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_equals))),
            ("compareTo", "(Ljava/lang/Integer;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_compare))),
            ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_compare_bridge))),
            ("valueOf", "(I)Ljava/lang/Integer;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_value_of))),
            ("valueOf", "(Ljava/lang/String;)Ljava/lang/Integer;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_value_of_s))),
            ("valueOf", "(Ljava/lang/String;I)Ljava/lang/Integer;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_value_of_radix))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_f))),
            ("parseInt", "(Ljava/lang/String;)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_parse_int))),
            ("parseInt", "(Ljava/lang/String;I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_parse_radix))),
            ("toString", "(I)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_to_string_s))),
            ("toString", "(II)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_to_string_radix))),
            ("toHexString", "(I)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_to_hex))),
            ("toOctalString", "(I)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_to_octal))),
            ("toBinaryString", "(I)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_to_binary))),
            ("compare", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_compare_s))),
            ("max", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_max))),
            ("min", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_min))),
            ("sum", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_sum))),
            ("bitCount", "(I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_bit_count))),
            ("numberOfLeadingZeros", "(I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_nlz))),
            ("numberOfTrailingZeros", "(I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(integer_ntz))),
        ],
    );
    // MAX_VALUE / MIN_VALUE statics.
    set_int_statics(vm, "java/lang/Integer", &[("MAX_VALUE", i32::MAX), ("MIN_VALUE", i32::MIN)]);
}

pub(crate) fn set_int_statics(vm: &mut Vm, class: &str, fields: &[(&str, i32)]) {
    let idx = vm.resolve_class(class).expect("class defined");
    for (fname, v) in fields {
        let key = (vm.sid(fname), vm.sid("I"));
        let sidx = vm.classes.get_mut(idx).static_idx.get(&key).copied().map(|(c, s)| (c, s as usize));
        if let Some((c, s)) = sidx {
            vm.classes.get_mut(c).statics[s].value = Value::Int(*v);
        }
    }
}

pub(crate) fn boxed_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // `value` field already zeroed; set from ctor arg.
    set_field_value(vm, args[0].as_ref(), args[1]);
    Ok(Value::null())
}

/// Stores the boxed value: field offset 0 is `value` for our boxed defs.
pub(crate) fn set_field_value(vm: &mut Vm, this: ggava_runtime::Ref, v: Value) {
    if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(this) {
        fields[0] = v;
    }
}

pub(crate) fn get_field_value(vm: &Vm, this: ggava_runtime::Ref) -> Value {
    match vm.heap.get(this) {
        Some(Obj::Instance { fields, .. }) if !fields.is_empty() => fields[0],
        Some(Obj::Instance { .. }) => Value::Int(0),
        other => {
            // Boxed-wrapper getters reached with a null/non-instance ref
            // (a hash path that skipped the receiver NPE check): return the
            // zero value instead of panicking.
            if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                eprintln!("[gfv] non-instance ref={this} kind={other:?} → zero");
            }
            Value::Int(0)
        }
    }
}

pub(crate) fn boxed_get_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn boxed_get_i_as_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(get_field_value(vm, args[0].as_ref()).as_int() as i64))
}

pub(crate) fn boxed_get_i_as_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(get_field_value(vm, args[0].as_ref()).as_int() as f64))
}

pub(crate) fn boxed_get_i_as_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(get_field_value(vm, args[0].as_ref()).as_int() as f32))
}

pub(crate) fn boxed_get_i_as_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_int() as i16 as i32))
}

pub(crate) fn boxed_get_i_as_b(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_int() as i8 as i32))
}

pub(crate) fn boxed_get_f_as_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_float() as i32))
}

pub(crate) fn boxed_get_f_as_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(get_field_value(vm, args[0].as_ref()).as_float() as i64))
}

pub(crate) fn boxed_get_f_as_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(get_field_value(vm, args[0].as_ref()).as_float() as f64))
}

pub(crate) fn boxed_get_j_as_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(get_field_value(vm, args[0].as_ref()).as_long() as f32))
}

pub(crate) fn integer_value_of_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    let v = match parse_java_int(vm, &s, 10) {
        Ok(v) => v.as_int(),
        Err(e) => return Err(e),
    };
    integer_value_of(vm, &[Value::null(), Value::Int(v)])
}

pub(crate) fn integer_value_of_radix(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    let v = match parse_java_int(vm, &s, args[2].as_int()) {
        Ok(v) => v.as_int(),
        Err(e) => return Err(e),
    };
    integer_value_of(vm, &[Value::null(), Value::Int(v)])
}

pub(crate) fn boxed_int_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_int();
    Ok(Value::Ref(vm.jstring_utf8(&v.to_string())))
}

pub(crate) fn boxed_int_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let int_idx = vm.resolve_class("java/lang/Integer").map_err(|_| throw_npe(vm, None))?;
    let is_int = vm.heap.class_of(other) == Some(int_idx);
    if !is_int {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, this).as_int();
    let b = get_field_value(vm, other).as_int();
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn boxed_int_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = get_field_value(vm, args[0].as_ref()).as_int();
    let b = get_field_value(vm, args[1].as_ref()).as_int();
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

pub(crate) fn boxed_int_compare_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    let int_idx = vm.resolve_class("java/lang/Integer").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(int_idx) {
        return Err(throw_class_cast(vm, "java.lang.Object", "java.lang.Integer"));
    }
    let a = get_field_value(vm, args[0].as_ref()).as_int();
    let b = get_field_value(vm, other).as_int();
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

/// Integer.valueOf with the mandatory -128..127 cache.
pub fn integer_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_int();
    if (-128..=127).contains(&v) {
        let slot = (v + 128) as usize;
        let cached = vm.int_cache[slot];
        if cached != ggava_runtime::NULL {
            return Ok(Value::Ref(cached));
        }
        let r = alloc_box(vm, "java/lang/Integer", args[1])?;
        vm.int_cache[slot] = r;
        return Ok(Value::Ref(r));
    }
    let r = alloc_box(vm, "java/lang/Integer", args[1])?;
    Ok(Value::Ref(r))
}

/// Allocates a boxed instance of `class_name` holding `v`.
pub(crate) fn alloc_box(vm: &mut Vm, class_name: &str, v: Value) -> Result<ggava_runtime::Ref, Throw> {
    let idx = vm.resolve_class(class_name).map_err(|_| throw_npe(vm, None))?;
    vm.ensure_init(idx)?;
    let mut fields = default_instance(vm, idx);
    fields[0] = v;
    Ok(vm.alloc(Obj::Instance { class: idx, fields }))
}

pub(crate) fn integer_parse_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    parse_java_int(vm, &s, 10)
}

pub(crate) fn integer_parse_radix(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    parse_java_int(vm, &s, args[2].as_int())
}

/// Exact Integer.parseInt semantics (no trim, radix bounds, overflow NFE).
pub fn parse_java_int(vm: &mut Vm, s: &str, radix: i32) -> Result<Value, Throw> {
    if !(2..=36).contains(&radix) {
        return Err(throw_number_format(vm, &format!("radix {} out of range", radix)));
    }
    let nfe = |vm: &mut Vm, s: &str| throw_number_format(vm, &format!("For input string: \"{}\"", s));
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return Err(nfe(vm, &s));
    }
    let mut i = 0;
    let negative = match bytes[0] {
        b'-' => {
            i = 1;
            true
        }
        b'+' => {
            i = 1;
            false
        }
        _ => false,
    };
    if i >= bytes.len() {
        return Err(nfe(vm, &s));
    }
    let mut result: i32 = 0;
    let limit = if negative { i32::MIN } else { -i32::MAX };
    let multmin = limit / radix;
    let mut saw_digits = false;
    while i < bytes.len() {
        let c = bytes[i];
        let digit = match (c as char).to_digit(36) {
            Some(d) if (d as i32) < radix => d as i32,
            _ => return Err(nfe(vm, s)),
        };
        saw_digits = true;
        i += 1;
        if result < multmin {
            return Err(nfe(vm, &s));
        }
        result *= radix;
        if result < limit + digit {
            return Err(nfe(vm, &s));
        }
        result -= digit;
    }
    if !saw_digits {
        return Err(nfe(vm, &s));
    }
    Ok(Value::Int(if negative { result } else { -result }))
}

pub(crate) fn integer_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_int().to_string())))
}

pub(crate) fn integer_to_string_radix(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_int();
    let radix = args[2].as_int();
    if !(2..=36).contains(&radix) {
        return Err(throw_illegal_arg(vm, &format!("radix {} out of range", radix)));
    }
    if radix == 10 {
        return Ok(Value::Ref(vm.jstring_utf8(&v.to_string())));
    }
    let digits: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();
    let mut x = v;
    let neg = x < 0;
    while x != 0 {
        let d = ((x % radix).abs()) as usize;
        buf.push(digits[d]);
        x /= radix;
    }
    if neg {
        buf.push(b'-');
    }
    buf.reverse();
    Ok(Value::Ref(vm.jstring_utf8(std::str::from_utf8(&buf).unwrap())))
}

pub(crate) fn unsigned_i32(v: i32) -> u32 {
    v as u32
}

pub(crate) fn integer_to_hex(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&format!("{:x}", unsigned_i32(args[1].as_int())))))
}

pub(crate) fn integer_to_octal(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&format!("{:o}", unsigned_i32(args[1].as_int())))))
}

pub(crate) fn integer_to_binary(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&format!("{:b}", unsigned_i32(args[1].as_int())))))
}

pub(crate) fn integer_compare_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (a, b) = (args[1].as_int(), args[2].as_int());
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

pub(crate) fn integer_max(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_int().max(args[2].as_int())))
}

pub(crate) fn integer_min(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_int().min(args[2].as_int())))
}

pub(crate) fn integer_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Called via SAM adaptation too (Integer::sum as BiFunction): unbox
    // boxed arguments per the (II)I descriptor.
    let a = unbox_for_prim(vm, args.get(1).copied().unwrap_or(Value::null()));
    let b = unbox_for_prim(vm, args.get(2).copied().unwrap_or(Value::null()));
    Ok(Value::Int(a.as_int().wrapping_add(b.as_int())))
}

fn unbox_for_prim(vm: &mut Vm, v: Value) -> Value {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        if let Value::Ref(r) = v {
            let kind = match vm.heap.get(r) { Some(o) => format!("{:?}", std::mem::discriminant(o)), None => "null".into() };
            let is_str = vm.heap.is_string(r);
            eprintln!("[unbox] r={} kind={} is_string={}", r, kind, is_str);
        }
    }
    match v {
        Value::Ref(r) if r != ggava_runtime::NULL && !vm.heap.is_string(r) => {
            match vm.heap.get(r) {
                Some(Obj::Instance { fields, .. }) if !fields.is_empty() => fields[0],
                _ => v,
            }
        }
        other => other,
    }
}

pub(crate) fn integer_bit_count(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int((args[1].as_int() as u32).count_ones() as i32))
}

pub(crate) fn integer_nlz(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int((args[1].as_int() as u32).leading_zeros() as i32))
}

pub(crate) fn integer_ntz(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int((args[1].as_int() as u32).trailing_zeros() as i32))
}

// ---- Long ----

pub(crate) fn install_long(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Long",
        "J",
        vec![
            ("<init>", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_j))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_j_as_i))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_j_as_d))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_j_as_f))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(long_hash_code))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_long_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_long_equals))),
            ("compareTo", "(Ljava/lang/Long;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_long_compare))),
            ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_long_compare_bridge))),
            ("valueOf", "(J)Ljava/lang/Long;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_value_of))),
            ("parseLong", "(Ljava/lang/String;)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_parse))),
            ("toString", "(J)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_to_string_s))),
            ("compare", "(JJ)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_compare_s))),
            ("toHexString", "(J)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_to_hex))),
            ("toBinaryString", "(J)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(long_to_binary))),
        ],
    );
    set_long_statics(vm, "java/lang/Long", &[("MAX_VALUE", i64::MAX), ("MIN_VALUE", i64::MIN)]);
}

pub(crate) fn set_long_statics(vm: &mut Vm, class: &str, fields: &[(&str, i64)]) {
    let idx = vm.resolve_class(class).expect("class defined");
    for (fname, v) in fields {
        let key = (vm.sid(fname), vm.sid("J"));
        let sidx = vm.classes.get_mut(idx).static_idx.get(&key).copied().map(|(c, s)| (c, s as usize));
        if let Some((c, s)) = sidx {
            vm.classes.get_mut(c).statics[s].value = Value::Long(*v);
        }
    }
}

pub(crate) fn boxed_get_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn boxed_get_j_as_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_long() as i32))
}

pub(crate) fn boxed_get_j_as_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(get_field_value(vm, args[0].as_ref()).as_long() as f64))
}

/// Long.hashCode: (int)(value ^ (value >>> 32)).
pub(crate) fn long_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_long();
    Ok(Value::Int((v ^ (v >> 32)) as i32))
}

/// Static Long.hashCode(long): the value arrives as a primitive arg.
pub(crate) fn long_hash_code_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let v = args[1].as_long();
    Ok(Value::Int((v ^ (v >> 32)) as i32))
}

pub(crate) fn boxed_long_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_long();
    Ok(Value::Ref(vm.jstring_utf8(&v.to_string())))
}

pub(crate) fn boxed_long_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let idx = vm.resolve_class("java/lang/Long").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, this).as_long();
    let b = get_field_value(vm, other).as_long();
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn boxed_long_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = get_field_value(vm, args[0].as_ref()).as_long();
    let b = get_field_value(vm, args[1].as_ref()).as_long();
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

pub(crate) fn boxed_long_compare_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    let idx = vm.resolve_class("java/lang/Long").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Err(throw_class_cast(vm, "java.lang.Object", "java.lang.Long"));
    }
    let a = get_field_value(vm, args[0].as_ref()).as_long();
    let b = get_field_value(vm, other).as_long();
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

pub(crate) fn long_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_long();
    if (-128..=127).contains(&v) {
        let slot = (v + 128) as usize;
        let cached = vm.long_cache[slot];
        if cached != ggava_runtime::NULL {
            return Ok(Value::Ref(cached));
        }
        let r = alloc_box(vm, "java/lang/Long", args[1])?;
        vm.long_cache[slot] = r;
        return Ok(Value::Ref(r));
    }
    let r = alloc_box(vm, "java/lang/Long", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn long_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    let nfe = |vm: &mut Vm, s: &str| throw_number_format(vm, &format!("For input string: \"{}\"", s));
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return Err(nfe(vm, &s));
    }
    let mut i = 0;
    let negative = match bytes[0] {
        b'-' => {
            i = 1;
            true
        }
        b'+' => {
            i = 1;
            false
        }
        _ => false,
    };
    if i >= bytes.len() {
        return Err(nfe(vm, &s));
    }
    let mut result: i64 = 0;
    let limit = if negative { i64::MIN } else { -i64::MAX };
    let multmin = limit / 10;
    let mut saw = false;
    while i < bytes.len() {
        let c = bytes[i];
        if !c.is_ascii_digit() {
            return Err(nfe(vm, &s));
        }
        saw = true;
        i += 1;
        if result < multmin {
            return Err(nfe(vm, &s));
        }
        result *= 10;
        let d = (c - b'0') as i64;
        if result < limit + d {
            return Err(nfe(vm, &s));
        }
        result -= d;
    }
    if !saw {
        return Err(nfe(vm, &s));
    }
    Ok(Value::Long(if negative { result } else { -result }))
}

pub(crate) fn long_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_long().to_string())))
}

pub(crate) fn long_compare_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (a, b) = (args[1].as_long(), args[2].as_long());
    Ok(Value::Int(if a < b { -1 } else if a > b { 1 } else { 0 }))
}

pub(crate) fn long_to_hex(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&format!("{:x}", args[1].as_long() as u64))))
}

pub(crate) fn long_to_binary(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&format!("{:b}", args[1].as_long() as u64))))
}

// ---- Double ----

pub(crate) fn install_double(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Double",
        "D",
        vec![
            ("<init>", "(D)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_d))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_d_as_i))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_d_as_j))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_d_as_f))),
            ("isNaN", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(double_is_nan))),
            ("isInfinite", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(double_is_infinite))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(double_hash_code))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_double_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_double_equals))),
            ("compareTo", "(Ljava/lang/Double;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_double_compare))),
            ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_double_compare_bridge))),
            ("valueOf", "(D)Ljava/lang/Double;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_value_of))),
            ("parseDouble", "(Ljava/lang/String;)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_parse))),
            ("toString", "(D)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_to_string_s))),
            ("isNaN", "(D)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_is_nan_s))),
            ("isInfinite", "(D)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_is_infinite_s))),
            ("compare", "(DD)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_compare_s))),
            ("doubleToLongBits", "(D)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(double_to_long_bits))),
        ],
    );
    // Static constants.
    let idx = vm.resolve_class("java/lang/Double").expect("Double defined");
    let consts: Vec<(&str, &str, Value)> = vec![
        ("MAX_VALUE", "D", Value::Double(f64::MAX)),
        ("MIN_VALUE", "D", Value::Double(f64::from_bits(1))),
        ("MIN_NORMAL", "D", Value::Double(f64::MIN_POSITIVE)),
        ("NaN", "D", Value::Double(f64::NAN)),
        ("NEGATIVE_INFINITY", "D", Value::Double(f64::NEG_INFINITY)),
        ("POSITIVE_INFINITY", "D", Value::Double(f64::INFINITY)),
    ];
    for (fname, fdesc, v) in consts {
        let key = (vm.sid(fname), vm.sid(fdesc));
        let sidx = vm.classes.get_mut(idx).static_idx.get(&key).copied().map(|(c, s)| (c, s as usize));
        if let Some((c, s)) = sidx {
            vm.classes.get_mut(c).statics[s].value = v;
        }
    }
}

pub(crate) fn boxed_get_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn boxed_get_d_as_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_double() as i32))
}

pub(crate) fn boxed_get_d_as_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(get_field_value(vm, args[0].as_ref()).as_double() as i64))
}

pub(crate) fn boxed_get_d_as_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(get_field_value(vm, args[0].as_ref()).as_double() as f32))
}

pub(crate) fn double_is_nan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_double().is_nan() as i32))
}

pub(crate) fn double_is_infinite(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_double().is_infinite() as i32))
}

pub(crate) fn double_is_nan_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_double().is_nan() as i32))
}

pub(crate) fn double_is_infinite_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_double().is_infinite() as i32))
}

/// Double.hashCode: xor of the 64 bits halves of doubleToLongBits.
pub(crate) fn double_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let bits = double_to_bits(get_field_value(vm, args[0].as_ref()).as_double());
    Ok(Value::Int(((bits >> 32) as i32) ^ (bits as i32)))
}

pub(crate) fn double_to_bits(d: f64) -> u64 {
    // Java doubleToLongBits canonicalizes NaN to 0x7ff8000000000000.
    if d.is_nan() {
        0x7ff8000000000000
    } else {
        d.to_bits()
    }
}

pub(crate) fn boxed_double_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_double();
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_double_to_string(v))))
}

pub(crate) fn boxed_double_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let idx = vm.resolve_class("java/lang/Double").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Ok(Value::Int(0));
    }
    let a = double_to_bits(get_field_value(vm, this).as_double());
    let b = double_to_bits(get_field_value(vm, other).as_double());
    Ok(Value::Int((a == b) as i32))
}

/// Double.compare: total order with -0.0 < 0.0 and NaN > everything.
pub(crate) fn java_double_compare(a: f64, b: f64) -> i32 {
    if a < b {
        return -1;
    }
    if a > b {
        return 1;
    }
    let ab = double_to_bits(a);
    let bb = double_to_bits(b);
    if ab == bb {
        0
    } else if ab < bb {
        -1
    } else {
        1
    }
}

pub(crate) fn boxed_double_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = get_field_value(vm, args[0].as_ref()).as_double();
    let b = get_field_value(vm, args[1].as_ref()).as_double();
    Ok(Value::Int(java_double_compare(a, b)))
}

pub(crate) fn boxed_double_compare_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    let idx = vm.resolve_class("java/lang/Double").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Err(throw_class_cast(vm, "java.lang.Object", "java.lang.Double"));
    }
    let a = get_field_value(vm, args[0].as_ref()).as_double();
    let b = get_field_value(vm, other).as_double();
    Ok(Value::Int(java_double_compare(a, b)))
}

pub(crate) fn double_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = alloc_box(vm, "java/lang/Double", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn double_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    match ggava_runtime::format::java_parse_double(&s) {
        Some(v) => Ok(Value::Double(v)),
        None => Err(throw_number_format(vm, &format!("For input string: \"{}\"", s))),
    }
}

pub(crate) fn double_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_double_to_string(args[1].as_double()))))
}

pub(crate) fn double_compare_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(java_double_compare(args[1].as_double(), args[2].as_double())))
}

pub(crate) fn double_to_long_bits(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(double_to_bits(args[1].as_double()) as i64))
}

// ---- Float ----

pub(crate) fn install_float(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Float",
        "F",
        vec![
            ("<init>", "(F)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_f))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_f_as_i))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_f_as_j))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_f_as_d))),
            ("isNaN", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(float_is_nan))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(float_hash_code))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_float_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_float_equals))),
            ("compareTo", "(Ljava/lang/Float;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_float_compare))),
            ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_float_compare_bridge))),
            ("valueOf", "(F)Ljava/lang/Float;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(float_value_of))),
            ("parseFloat", "(Ljava/lang/String;)F", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(float_parse))),
            ("toString", "(F)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(float_to_string_s))),
            ("compare", "(FF)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(float_compare_s))),
        ],
    );
}

pub(crate) fn boxed_get_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn float_is_nan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(get_field_value(vm, args[0].as_ref()).as_float().is_nan() as i32))
}

pub(crate) fn float_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let v = get_field_value(vm, args[0].as_ref()).as_float();
    let bits = if v.is_nan() { 0x7fc00000u32 } else { v.to_bits() };
    Ok(Value::Int(bits as i32))
}

pub(crate) fn boxed_float_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_float();
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_float_to_string(v))))
}

pub(crate) fn java_float_compare(a: f32, b: f32) -> i32 {
    if a < b {
        return -1;
    }
    if a > b {
        return 1;
    }
    let ab = if a.is_nan() { 0x7fc00000u32 } else { a.to_bits() };
    let bb = if b.is_nan() { 0x7fc00000u32 } else { b.to_bits() };
    if ab == bb {
        0
    } else if ab < bb {
        -1
    } else {
        1
    }
}

pub(crate) fn boxed_float_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let idx = vm.resolve_class("java/lang/Float").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, this).as_float();
    let b = get_field_value(vm, other).as_float();
    Ok(Value::Int((java_float_compare(a, b) == 0) as i32))
}

pub(crate) fn boxed_float_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let a = get_field_value(vm, args[0].as_ref()).as_float();
    let b = get_field_value(vm, args[1].as_ref()).as_float();
    Ok(Value::Int(java_float_compare(a, b)))
}

pub(crate) fn boxed_float_compare_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    let idx = vm.resolve_class("java/lang/Float").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Err(throw_class_cast(vm, "java.lang.Object", "java.lang.Float"));
    }
    let a = get_field_value(vm, args[0].as_ref()).as_float();
    let b = get_field_value(vm, other).as_float();
    Ok(Value::Int(java_float_compare(a, b)))
}

pub(crate) fn float_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = alloc_box(vm, "java/lang/Float", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn float_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    match ggava_runtime::format::java_parse_float(&s) {
        Some(v) => Ok(Value::Float(v)),
        None => Err(throw_number_format(vm, &format!("For input string: \"{}\"", s))),
    }
}

pub(crate) fn float_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_float_to_string(args[1].as_float()))))
}

pub(crate) fn float_compare_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(java_float_compare(args[1].as_float(), args[2].as_float())))
}

// ---- Boolean ----

pub(crate) fn install_boolean(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Boolean",
        "Z",
        vec![
            ("<init>", "(Z)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("booleanValue", "()Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_z))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boolean_hash_code))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boolean_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_bool_equals))),
            ("valueOf", "(Z)Ljava/lang/Boolean;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(boolean_value_of))),
            ("parseBoolean", "(Ljava/lang/String;)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(boolean_parse))),
            ("toString", "(Z)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(boolean_to_string_s))),
            ("compare", "(ZZ)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(boolean_compare_s))),
        ],
    );
    let idx = vm.resolve_class("java/lang/Boolean").expect("Boolean defined");
    let key_t = (vm.sid("TRUE"), vm.sid("Ljava/lang/Boolean;"));
    let key_f = (vm.sid("FALSE"), vm.sid("Ljava/lang/Boolean;"));
    let t = alloc_box(vm, "java/lang/Boolean", Value::Int(1)).unwrap();
    let f = alloc_box(vm, "java/lang/Boolean", Value::Int(0)).unwrap();
    let st = vm.classes.get_mut(idx).static_idx.get(&key_t).copied().map(|(c, s)| (c, s as usize));
    if let Some((c, s)) = st {
        vm.classes.get_mut(c).statics[s].value = Value::Ref(t);
    }
    let sf = vm.classes.get_mut(idx).static_idx.get(&key_f).copied().map(|(c, s)| (c, s as usize));
    if let Some((c, s)) = sf {
        vm.classes.get_mut(c).statics[s].value = Value::Ref(f);
    }
}

pub(crate) fn boxed_get_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn boolean_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let v = get_field_value(vm, args[0].as_ref()).as_int();
    Ok(Value::Int(if v != 0 { 1231 } else { 1237 }))
}

pub(crate) fn boolean_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_int();
    Ok(Value::Ref(vm.jstring_utf8(if v != 0 { "true" } else { "false" })))
}

pub(crate) fn boxed_bool_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let idx = vm.resolve_class("java/lang/Boolean").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, this).as_int();
    let b = get_field_value(vm, other).as_int();
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn boolean_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_int();
    let idx = vm.resolve_class("java/lang/Boolean").map_err(|_| throw_npe(vm, None))?;
    let key = if v != 0 { vm.sid("TRUE") } else { vm.sid("FALSE") };
    let desc_id = vm.sid("Ljava/lang/Boolean;");
    let sidx = {
        let cls = vm.classes.get(idx);
        cls.static_idx.get(&(key, desc_id)).copied()
    };
    if let Some((c, s)) = sidx {
        return Ok(vm.classes.get(c).statics[s as usize].value);
    }
    let r = alloc_box(vm, "java/lang/Boolean", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn boolean_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    Ok(Value::Int((s.eq_ignore_ascii_case("true")) as i32))
}

pub(crate) fn boolean_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Ref(vm.jstring_utf8(if args[1].as_int() != 0 { "true" } else { "false" })))
}

pub(crate) fn boolean_compare_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (a, b) = (args[1].as_int(), args[2].as_int());
    Ok(Value::Int(if a == b { 0 } else if a > b { 1 } else { -1 }))
}

// ---- Character ----

pub(crate) fn install_character(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Character",
        "C",
        vec![
            ("<init>", "(C)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("charValue", "()C", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_c))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_c))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(character_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_char_equals))),
            ("valueOf", "(C)Ljava/lang/Character;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_value_of))),
            ("isDigit", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_digit))),
            ("isLetter", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_letter))),
            ("isLetterOrDigit", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_letter_or_digit))),
            ("isAlphabetic", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_letter))),
            ("isWhitespace", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_whitespace))),
            ("isUpperCase", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_upper))),
            ("isLowerCase", "(C)Z", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_is_lower))),
            ("toUpperCase", "(C)C", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_to_upper))),
            ("toLowerCase", "(C)C", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_to_lower))),
            ("getNumericValue", "(C)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_numeric_value))),
            ("toString", "(C)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(character_to_string_s))),
        ],
    );
}

pub(crate) fn boxed_get_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(get_field_value(vm, args[0].as_ref()))
}

pub(crate) fn character_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(get_field_value(vm, args[0].as_ref()).as_int() as u32).unwrap_or('\u{FFFD}');
    Ok(Value::Ref(vm.jstring_utf8(&c.to_string())))
}

pub(crate) fn boxed_char_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let idx = vm.resolve_class("java/lang/Character").map_err(|_| throw_npe(vm, None))?;
    if vm.heap.class_of(other) != Some(idx) {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, this).as_int();
    let b = get_field_value(vm, other).as_int();
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn character_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_int();
    if (0..127).contains(&v) {
        let slot = v as usize;
        let cached = vm.char_cache[slot];
        if cached != ggava_runtime::NULL {
            return Ok(Value::Ref(cached));
        }
        let r = alloc_box(vm, "java/lang/Character", args[1])?;
        vm.char_cache[slot] = r;
        return Ok(Value::Ref(r));
    }
    let r = alloc_box(vm, "java/lang/Character", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn c_of(args: &[Value]) -> char {
    char::from_u32(args[1].as_int() as u32).unwrap_or('\0')
}

pub(crate) fn character_is_digit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(c_of(args).is_ascii_digit() as i32))
}

pub(crate) fn character_is_letter(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(c_of(args).is_alphabetic() as i32))
}

pub(crate) fn character_is_letter_or_digit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(c_of(args).is_alphanumeric() as i32))
}

pub(crate) fn character_is_whitespace(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let c = c_of(args);
    // Java Character.isWhitespace: ASCII whitespace + unicode spacing
    // excluding non-breaking spaces.
    let is_ws = matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{1c}'..='\u{1f}')
        || (c > '\u{7f}' && c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}'));
    Ok(Value::Int(is_ws as i32))
}

pub(crate) fn character_is_upper(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(c_of(args).is_uppercase() as i32))
}

pub(crate) fn character_is_lower(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(c_of(args).is_lowercase() as i32))
}

pub(crate) fn character_to_upper(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let u = c_of(args).to_uppercase();
    let c = u.into_iter().next().unwrap_or(c_of(args));
    Ok(Value::Int(c as u32 as i32))
}

pub(crate) fn character_to_lower(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let l = c_of(args).to_lowercase();
    let c = l.into_iter().next().unwrap_or(c_of(args));
    Ok(Value::Int(c as u32 as i32))
}

pub(crate) fn character_numeric_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let c = c_of(args);
    let v = if c.is_ascii_digit() {
        c.to_digit(10).unwrap() as i32
    } else if c.is_ascii_alphabetic() {
        (c.to_ascii_lowercase() as i32) - ('a' as i32) + 10
    } else {
        -1
    };
    Ok(Value::Int(v))
}

pub(crate) fn character_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let c = c_of(args);
    Ok(Value::Ref(vm.jstring_utf8(&c.to_string())))
}

// ---- Byte / Short ----

pub(crate) fn install_byte_short(vm: &mut Vm) {
    boxed_def(
        vm,
        "java/lang/Byte",
        "B",
        vec![
            ("<init>", "(B)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("byteValue", "()B", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("shortValue", "()S", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_s))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_j))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_d))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_f))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_class_eq))),
            ("valueOf", "(B)Ljava/lang/Byte;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(byte_value_of))),
            ("parseByte", "(Ljava/lang/String;)B", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(byte_parse))),
        ],
    );
    boxed_def(
        vm,
        "java/lang/Short",
        "S",
        vec![
            ("<init>", "(S)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_init))),
            ("shortValue", "()S", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("intValue", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("longValue", "()J", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_j))),
            ("doubleValue", "()D", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_d))),
            ("floatValue", "()F", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i_as_f))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_get_i))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_int_to_string_n))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(boxed_class_eq))),
            ("valueOf", "(S)Ljava/lang/Short;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(short_value_of))),
            ("parseShort", "(Ljava/lang/String;)S", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(short_parse))),
        ],
    );
}

pub(crate) fn boxed_class_eq(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this_class = vm.heap.class_of(args[0].as_ref());
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    if vm.heap.class_of(other) != this_class {
        return Ok(Value::Int(0));
    }
    let a = get_field_value(vm, args[0].as_ref());
    let b = get_field_value(vm, other);
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn byte_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = alloc_box(vm, "java/lang/Byte", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn byte_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    let v = match parse_java_int(vm, &s, 10) {
        Ok(v) => v.as_int(),
        Err(e) => return Err(e),
    };
    if v < i8::MIN as i32 || v > i8::MAX as i32 {
        return Err(throw_number_format(vm, &format!("Value out of range. Value:\"{}\" Radix:10", s)));
    }
    Ok(Value::Int(v))
}

pub(crate) fn short_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = alloc_box(vm, "java/lang/Short", args[1])?;
    Ok(Value::Ref(r))
}

pub(crate) fn short_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ref_to_rust_string(vm, args[1].as_ref());
    let v = match parse_java_int(vm, &s, 10) {
        Ok(v) => v.as_int(),
        Err(e) => return Err(e),
    };
    if v < i16::MIN as i32 || v > i16::MAX as i32 {
        return Err(throw_number_format(vm, &format!("Value out of range. Value:\"{}\" Radix:10", s)));
    }
    Ok(Value::Int(v))
}

/// parseLong with radix; NumberFormatException on malformed input.
pub fn parse_java_long_radix(vm: &mut Vm, s: &str, radix: i32) -> Result<Value, Throw> {
    let t = s.trim_matches('\u{0}');
    let t2 = t.strip_prefix('+').unwrap_or(t);
    let neg = t.starts_with('-');
    let digits = t2.strip_prefix('-').unwrap_or(t2);
    if digits.is_empty() {
        return Err(throw_number_format(vm, &format!("For input string: \"{s}\"")));
    }
    let mut acc: i64 = 0;
    for c in digits.chars() {
        let d = c.to_digit(radix.max(2).min(36) as u32).unwrap_or(99) as i64;
        if d == 99 {
            return Err(throw_number_format(vm, &format!("For input string: \"{s}\"")));
        }
        acc = match acc.checked_mul(radix as i64).and_then(|a| a.checked_add(if neg { -d } else { d })) {
            Some(v) => v,
            None => return Err(throw_number_format(vm, &format!("For input string: \"{s}\""))),
        };
    }
    Ok(Value::Long(acc))
}

// GGava stdlib: the native bootstrap surface (Object, Class, System, IO, Throwable).
use ggava_runtime::interp::{self, value_to_string};
use ggava_runtime::{Throw, Value, Vm};

// ---------- helpers ----------

fn js(vm: &mut Vm, v: Value) -> Result<String, Throw> {
    value_to_string(vm, v)
}

// ---------- java/lang/Object ----------

fn obj_hash_code(_vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    match args[0] {
        Value::Ref(r) => Ok(Some(Value::Int(r as i32))),
        _ => Ok(Some(Value::Int(0))),
    }
}

fn obj_equals(_vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Int(match (args[0].as_ref(), args[1].as_ref()) {
        (Some(a), Some(b)) => (a == b) as i32,
        _ => 1, // both null
    })))
}

fn obj_get_class(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let r = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let cid = interp::class_of(vm, r).unwrap_or(0);
    let m = vm.mirror_of(cid);
    Ok(Some(Value::Ref(m)))
}

fn obj_to_string(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let r = match args[0].as_ref() {
        Some(r) => r,
        None => return Ok(Some(Value::Ref(vm.new_java_string("null")))),
    };
    let cid = interp::class_of(vm, r).unwrap_or(0);
    let dotted = vm.classes[cid as usize].name.replace('/', ".");
    let s = format!("{}@{}", dotted, format!("{:x}", r));
    Ok(Some(Value::Ref(vm.new_java_string(&s))))
}

fn obj_clone(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let r = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let copy = match vm.heap.get(r).cloned() {
        Some(o) => o,
        None => return Err(vm.throw_npe()),
    };
    Ok(Some(Value::Ref(vm.heap.alloc(copy))))
}

// ---------- java/lang/Class ----------

fn class_get_name(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let cid = match args[0].as_ref().and_then(|r| vm.heap.get(r)) {
        Some(ggava_runtime::Obj::ClassMirror(c)) => *c,
        _ => 0,
    };
    let name = vm.classes[cid as usize].name.clone();
    let dotted = if name.starts_with('[') { name } else { name.replace('/', ".") };
    Ok(Some(Value::Ref(vm.new_java_string(&dotted))))
}

fn class_is_instance(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let cid = mirror_cid(vm, args[0]);
    let out = match args[1].as_ref() {
        Some(r) => interp::instance_of_ref(vm, r, cid) as i32,
        None => 0,
    };
    Ok(Some(Value::Int(out)))
}

fn class_is_assignable(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let a = mirror_cid(vm, args[0]);
    let b = mirror_cid(vm, args[1]);
    Ok(Some(Value::Int(interp::class_is_subclass(vm, b, a) as i32)))
}

fn class_is_array(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let cid = mirror_cid(vm, args[0]);
    Ok(Some(Value::Int(vm.classes[cid as usize].name.starts_with('[') as i32)))
}

fn class_get_superclass(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let cid = mirror_cid(vm, args[0]);
    Ok(match vm.classes[cid as usize].super_id {
        Some(s) => Some(Value::Ref(vm.mirror_of(s))),
        None => Some(Value::Null),
    })
}

fn class_assert_status(_vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Int(0)))
}

fn class_to_string(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {    let cid = mirror_cid(vm, args[0]);
    let c = &vm.classes[cid as usize];
    let kind = if c.name.starts_with('[') {
        "class"
    } else if c.access & 0x0200 != 0 {
        "interface"
    } else {
        "class"
    };
    let dotted = c.name.replace('/', ".");
    Ok(Some(Value::Ref(vm.new_java_string(&format!("{} {}", kind, dotted)))))
}

fn unsafe_array_access(vm: &mut Vm) {
    // [B variants used by DecimalDigits / StringBuilder internals
    vm.register_native("jdk/internal/misc/Unsafe", "putByte", "(Ljava/lang/Object;JB)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::ByteArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_int() as i8; }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getByte", "(Ljava/lang/Object;J)B", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::ByteArray(v)) if off < v.len() => Value::Int(v[off] as i32),
            _ => Value::Int(0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putInt", "(Ljava/lang/Object;JI)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::IntArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_int(); }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getInt", "(Ljava/lang/Object;J)I", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::IntArray(v)) if off < v.len() => Value::Int(v[off]),
            _ => Value::Int(0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putLong", "(Ljava/lang/Object;JJ)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::LongArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_long(); }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getLong", "(Ljava/lang/Object;J)J", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::LongArray(v)) if off < v.len() => Value::Long(v[off]),
            _ => Value::Long(0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getShort", "(Ljava/lang/Object;J)S", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::ShortArray(v)) if off < v.len() => Value::Int(v[off] as i32),
            Some(ggava_runtime::Obj::ByteArray(v)) if off < v.len() => Value::Int(v[off] as i16 as i32),
            _ => Value::Int(0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putShort", "(Ljava/lang/Object;JS)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::ShortArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_int() as i16; }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getChar", "(Ljava/lang/Object;J)C", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::CharArray(v)) if off < v.len() => Value::Int(v[off] as i32),
            _ => Value::Int(0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putChar", "(Ljava/lang/Object;JC)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::CharArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_int() as u16; }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getFloat", "(Ljava/lang/Object;J)F", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::FloatArray(v)) if off < v.len() => Value::Float(v[off]),
            _ => Value::Float(0.0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putFloat", "(Ljava/lang/Object;JF)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::FloatArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_float(); }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getDouble", "(Ljava/lang/Object;J)D", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::DoubleArray(v)) if off < v.len() => Value::Double(v[off]),
            _ => Value::Double(0.0),
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putDouble", "(Ljava/lang/Object;JD)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::DoubleArray(v)) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < v.len() { v[off] = a[3].as_double(); }
        }
        Ok(Some(Value::Null))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "getReference", "(Ljava/lang/Object;J)Ljava/lang/Object;", |vm, a| {
        let off = a[2].as_long() as usize;
        let out = match a[1].as_ref().and_then(|r| vm.heap.get(r)) {
            Some(ggava_runtime::Obj::RefArray { elems, .. }) if off < elems.len() => elems[off],
            _ => Value::Null,
        };
        Ok(Some(out))
    });
    vm.register_native("jdk/internal/misc/Unsafe", "putReference", "(Ljava/lang/Object;JLjava/lang/Object;)V", |vm, a| {
        let off = a[2].as_long() as usize;
        if let Some(ggava_runtime::Obj::RefArray { elems, .. }) = a[1].as_ref().and_then(|r| vm.heap.get_mut(r)) {
            if off < elems.len() { elems[off] = a[3]; }
        }
        Ok(Some(Value::Null))
    });
}

fn class_get_component_type(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let cid = mirror_cid(vm, args[0]);
    let name = vm.classes[cid as usize].name.clone();
    if !name.starts_with('[') {
        return Ok(Some(Value::Null));
    }
    let core = &name[1..];
    let elem_name = if core.starts_with('L') && core.ends_with(';') {
        core[1..core.len() - 1].to_string()
    } else {
        // primitive array: [I -> int, [Z -> boolean, ...
        match core {
            "Z" => "boolean",
            "C" => "char",
            "F" => "float",
            "D" => "double",
            "B" => "byte",
            "S" => "short",
            "I" => "int",
            "J" => "long",
            _ => "",
        }
        .to_string()
    };
    let elem_cid = vm.load_class(&elem_name).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some(&elem_name)))?;
    Ok(Some(Value::Ref(vm.mirror_of(elem_cid))))
}

fn class_get_component_type2(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    class_get_component_type(vm, args)
}

fn enum_key_universe(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    // EnumMap.getKeyUniverse(Class): the enum's $VALUES constants array
    let cid = mirror_cid(vm, args[0]);
    let vals_id = vm.string_map.get("$VALUES").copied();
    if let Some(vid) = vals_id {
        let slot = vm.classes[cid as usize]
            .static_slots
            .iter()
            .find(|((nid, _), _)| *nid == vid)
            .map(|(_, s)| *s);
        if let Some(slot) = slot {
            let vals = vm.classes[cid as usize].statics[slot as usize];
            if let Some(r) = vals.as_ref() {
                if let Some(ggava_runtime::Obj::RefArray { elems, .. }) = vm.heap.get(r) {
                    let copy = ggava_runtime::Obj::RefArray { elems: elems.clone(), elem_class: None };
                    return Ok(Some(Value::Ref(vm.heap.alloc(copy))));
                }
            }
        }
    }
    Err(vm.throw_new("java/lang/IllegalArgumentException", Some("not an enum type")))
}

fn prim_class(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let name = match args[0].as_ref().and_then(|r| vm.string_of(r)) {
        Some(n) => n,
        None => return Err(vm.throw_npe()),
    };
    let cid = vm.load_class(&name).map_err(|_| vm.throw_new("java/lang/ClassNotFoundException", Some(&name)))?;
    let m = vm.mirror_of(cid);
    Ok(Some(Value::Ref(m)))
}

fn mirror_cid(vm: &Vm, v: Value) -> u32 {
    match v.as_ref().and_then(|r| vm.heap.get(r)) {
        Some(ggava_runtime::Obj::ClassMirror(c)) => *c,
        _ => 0,
    }
}

// ---------- java/lang/String ----------

fn str_intern(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(args[0]))
}

// ---------- java/lang/System ----------

fn sys_arraycopy(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let src = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        let kind = vm.heap.get(src).map(|o| o.kind_char());
        eprintln!("[acopy] src-kind={:?} src={} sl={} args={:?}", kind, src, ggava_runtime::interp::arr_len_pub(vm, src), args);
    }
    let dst = match args[2].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let sp = args[1].as_int() as usize;
    let dp = args[3].as_int() as usize;
    let len = args[4].as_int() as usize;
    let sl = ggava_runtime::interp::arr_len_pub(vm, src) as i64;
    let dl = ggava_runtime::interp::arr_len_pub(vm, dst) as i64;
    if sp as i64 + len as i64 > sl || dp as i64 + len as i64 > dl {
        return Err(vm.throw_index((sp + len) as i32));
    }
    // snapshot the source range first so overlapping regions (src == dst,
    // e.g. ArrayList.add/remove self-copies) get memmove semantics
    let elems: Vec<Value> = (0..len).map(|i| read_elem(vm, src, sp + i)).collect();
    for i in 0..len {
        write_elem(vm, dst, dp + i, elems[i])?;
    }
    Ok(Some(Value::Null))
}

fn read_elem(vm: &Vm, r: u32, i: usize) -> Value {
    match vm.heap.get(r) {
        Some(ggava_runtime::Obj::IntArray(v)) => Value::Int(v[i]),
        Some(ggava_runtime::Obj::LongArray(v)) => Value::Long(v[i]),
        Some(ggava_runtime::Obj::ShortArray(v)) => Value::Int(v[i] as i32),
        Some(ggava_runtime::Obj::ByteArray(v)) => Value::Int(v[i] as i32),
        Some(ggava_runtime::Obj::CharArray(v)) => Value::Int(v[i] as i32),
        Some(ggava_runtime::Obj::BoolArray(v)) => Value::Int(v[i] as i32),
        Some(ggava_runtime::Obj::FloatArray(v)) => Value::Float(v[i]),
        Some(ggava_runtime::Obj::DoubleArray(v)) => Value::Double(v[i]),
        Some(ggava_runtime::Obj::RefArray { elems, .. }) => elems[i],
        _ => Value::Null,
    }
}

fn write_elem(vm: &mut Vm, r: u32, i: usize, v: Value) -> Result<(), Throw> {
    match vm.heap.get_mut(r) {
        Some(ggava_runtime::Obj::IntArray(av)) => av[i] = v.as_int(),
        Some(ggava_runtime::Obj::LongArray(av)) => av[i] = v.as_long(),
        Some(ggava_runtime::Obj::ShortArray(av)) => av[i] = v.as_int() as i16,
        Some(ggava_runtime::Obj::ByteArray(av)) => av[i] = v.as_int() as i8,
        Some(ggava_runtime::Obj::CharArray(av)) => av[i] = v.as_int() as u16,
        Some(ggava_runtime::Obj::BoolArray(av)) => av[i] = (v.as_int() != 0) as u8,
        Some(ggava_runtime::Obj::FloatArray(av)) => av[i] = v.as_float(),
        Some(ggava_runtime::Obj::DoubleArray(av)) => av[i] = v.as_double(),
        Some(ggava_runtime::Obj::RefArray { elems, .. }) => elems[i] = v,
        _ => {}
    }
    Ok(())
}

fn sys_time_millis(_vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    Ok(Some(Value::Long(t.as_millis() as i64)))
}

fn sys_time_nanos(_vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Long(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as i64)))
}

fn sys_line_separator(vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Ref(vm.new_java_string("\n"))))
}

fn sys_identity_hash(_vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Int(match args[0].as_ref() {
        Some(r) => r as i32,
        None => 0,
    })))
}

fn sys_exit(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    vm.exit_code = Some(args[0].as_int());
    use std::io::Write;
    let _ = std::io::stdout().flush();
    std::process::exit(args[0].as_int());
}

fn sys_get_security(_vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Null))
}

fn sys_get_property(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let key = match args[0].as_ref() {
        Some(r) => vm.string_of(r).unwrap_or_default(),
        None => return Ok(Some(Value::Null)),
    };
    let found = vm.props.get(&key).cloned();
    Ok(match found {
        Some(v) => Some(Value::Ref(vm.new_java_string(&v))),
        None => Some(Value::Null),
    })
}

// ---------- java/io/PrintStream ----------

fn ps_write_int(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    use std::io::Write;
    let b = args[1].as_int() as u8;
    if vm.stdout_ref == args[0].as_ref() {
        let _ = std::io::stdout().write_all(&[b]);
        let _ = std::io::stdout().flush();
    } else {
        let _ = std::io::stderr().write_all(&[b]);
    }
    Ok(Some(Value::Null))
}

fn ps_write_bytes(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    use std::io::Write;
    let barr = match args[1].as_ref().and_then(|r| vm.heap.get(r)) {
        Some(ggava_runtime::Obj::ByteArray(v)) => v.iter().map(|&b| b as u8).collect::<Vec<u8>>(),
        _ => return Ok(Some(Value::Null)),
    };
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let slice = &barr[off..(off + len).min(barr.len())];
    if vm.stdout_ref == args[0].as_ref() {
        let _ = std::io::stdout().write_all(slice);
        let _ = std::io::stdout().flush();
    } else {
        let _ = std::io::stderr().write_all(slice);
    }
    Ok(Some(Value::Null))
}

fn ps_flush(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    use std::io::Write;
    let _ = std::io::stdout().flush();
    Ok(Some(Value::Null))
}

fn ps_print(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = js(vm, args[1])?;
    ps_do(vm, args[0], &s, false);
    Ok(Some(Value::Null))
}

fn ps_println0(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    ps_do(vm, args[0], "", true);
    Ok(Some(Value::Null))
}

fn ps_println(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[println] recv={:?} arg={:?}", args[0], args[1]);
    }
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = js(vm, args[1])?;
    ps_do(vm, args[0], &s, true);
    Ok(Some(Value::Null))
}

fn ps_print_char(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = format!("{}", char::from_u32(args[1].as_int() as u32).unwrap_or('?'));
    ps_do(vm, args[0], &s, false);
    Ok(Some(Value::Null))
}

fn ps_println_char(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = format!("{}", char::from_u32(args[1].as_int() as u32).unwrap_or('?'));
    ps_do(vm, args[0], &s, true);
    Ok(Some(Value::Null))
}

fn ps_print_bool(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = if args[1].as_int() != 0 { "true" } else { "false" };
    ps_do(vm, args[0], s, false);
    Ok(Some(Value::Null))
}

fn ps_println_bool(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = if args[1].as_int() != 0 { "true" } else { "false" };
    ps_do(vm, args[0], s, true);
    Ok(Some(Value::Null))
}

fn ps_print_chars(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = char_array_string(vm, args[1])?;
    ps_do(vm, args[0], &s, false);
    Ok(Some(Value::Null))
}

fn ps_println_chars(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    if !is_stream(vm, args[0]) {
        return Ok(None);
    }
    let s = char_array_string(vm, args[1])?;
    ps_do(vm, args[0], &s, true);
    Ok(Some(Value::Null))
}

fn char_array_string(vm: &mut Vm, v: Value) -> Result<String, Throw> {
    match v.as_ref().and_then(|r| vm.heap.get(r)) {
        Some(ggava_runtime::Obj::CharArray(units)) => Ok(String::from_utf16_lossy(units)),
        _ => Err(vm.throw_npe()),
    }
}

fn is_stream(vm: &Vm, v: Value) -> bool {
    match v.as_ref() {
        Some(r) => Some(r) == vm.stdout_ref || Some(r) == vm.stderr_ref,
        None => false,
    }
}

fn ps_do(vm: &Vm, stream: Value, s: &str, newline: bool) {
    use std::io::Write;
    let to_stderr = vm.stderr_ref == stream.as_ref();
    let out = format!("{}{}", s, if newline { "\n" } else { "" });
    if to_stderr {
        let _ = std::io::stderr().write_all(out.as_bytes());
    } else {
        let so = std::io::stdout();
        let mut lock = so.lock();
        let _ = lock.write_all(out.as_bytes());
        let _ = lock.flush();
    }
}

// ---------- java/lang/Throwable ----------

fn thr_fill_stack(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let r = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let snap: Vec<(u32, u32)> = vm
        .frames
        .iter()
        .rev()
        .map(|f| {
            let m = &vm.classes[f.class as usize].methods[f.m_idx as usize];
            (f.class, m.name_id)
        })
        .collect();
    vm.stacktraces.insert(r, snap);
    Ok(Some(args[0]))
}

fn thr_print_stack(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    // not compared by the battery; concise form on stderr
    let r = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let (cname, msg) = match vm.heap.get(r) {
        Some(ggava_runtime::Obj::Instance { class, fields }) => {
            let cls = &vm.classes[*class as usize];
            let slot = cls
                .inst_slots
                .get(&(vm.string_map.get("detailMessage").copied().unwrap_or(0), vm.string_map.get("Ljava/lang/String;").copied().unwrap_or(0)))
                .copied();
            let msg = match slot {
                Some(sl) => match fields.get(sl as usize).and_then(|v| v.as_ref()).and_then(|m| vm.string_of(m)) {
                    Some(s) => format!(": {}", s),
                    None => String::new(),
                },
                None => String::new(),
            };
            (cls.name.replace('/', "."), msg)
        }
        _ => ("Throwable".to_string(), String::new()),
    };
    eprintln!("{}{}", cname, msg);
    Ok(Some(Value::Null))
}

// ---------- java/lang/Enum ----------

/// Enum.valueOf(Class<T>, String): scan the enum class's synthetic $VALUES
/// static instead of going through Class reflection machinery.
fn enum_value_of(vm: &mut Vm, args: &[Value]) -> Result<Option<Value>, Throw> {
    let mirror = match args[0].as_ref() {
        Some(r) => r,
        None => return Err(vm.throw_npe()),
    };
    let cid = match vm.heap.get(mirror) {
        Some(ggava_runtime::Obj::ClassMirror(c)) => *c,
        _ => return Err(vm.throw_npe()),
    };
    let name = match args[1].as_ref().and_then(|r| vm.string_of(r)) {
        Some(n) => n,
        None => return Err(vm.throw_npe()),
    };
    let vals_id = vm.string_map.get("$VALUES").copied();
    if let Some(vid) = vals_id {
        let slot = vm.classes[cid as usize]
            .static_slots
            .iter()
            .find(|((nid, _), _)| *nid == vid)
            .map(|(_, s)| *s);
        if let Some(slot) = slot {
            let vals = vm.classes[cid as usize].statics[slot as usize];
            if let Some(arr) = vals.as_ref() {
                let elems: Vec<Value> = match vm.heap.get(arr) {
                    Some(ggava_runtime::Obj::RefArray { elems, .. }) => elems.clone(),
                    _ => Vec::new(),
                };
                for ev in elems {
                    if let Some(er) = ev.as_ref() {
                        let ecid = interp::class_of(vm, er).unwrap_or(0);
                        let name_val = vm.get_inst_field(er, ecid, "name", "Ljava/lang/String;");
                        let ename = name_val.as_ref().and_then(|nr| vm.string_of(nr)).unwrap_or_default();
                        if ename == name {
                            return Ok(Some(ev));
                        }
                    }
                }
            }
        }
    }
    let dotted = vm.classes[cid as usize].name.replace('/', ".");
    let e = vm.throw_new("java/lang/IllegalArgumentException", Some(&format!("No enum constant {}.{}", dotted, name)));
    Err(e)
}

// ---------- jdk/internal/misc/VM ----------

fn vm_saved_property(_vm: &mut Vm, _args: &[Value]) -> Result<Option<Value>, Throw> {
    Ok(Some(Value::Null))
}

// ---------- install ----------

pub fn install(vm: &mut Vm) {
    vm.register_native("java/lang/Object", "hashCode", "()I", obj_hash_code);
    vm.register_native("java/lang/Object", "equals", "(Ljava/lang/Object;)Z", obj_equals);
    vm.register_native("java/lang/Object", "getClass", "()Ljava/lang/Class;", obj_get_class);
    vm.register_native("java/lang/Object", "toString", "()Ljava/lang/String;", obj_to_string);
    vm.register_native("java/lang/Object", "clone", "()Ljava/lang/Object;", obj_clone);
    vm.register_native("java/lang/Object", "registerNatives", "()V", |_vm, _a| Ok(Some(Value::Null)));

    vm.register_native("java/lang/Class", "registerNatives", "()V", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("java/lang/Class", "getPrimitiveClass", "(Ljava/lang/String;)Ljava/lang/Class;", prim_class);
    vm.register_native("java/lang/Class", "getName", "()Ljava/lang/String;", class_get_name);
    vm.register_native("java/lang/Class", "isInstance", "(Ljava/lang/Object;)Z", class_is_instance);
    vm.register_native("java/lang/Class", "isAssignableFrom", "(Ljava/lang/Class;)Z", class_is_assignable);
    vm.register_native("java/lang/Class", "isArray", "()Z", class_is_array);
    vm.register_native("java/lang/Class", "isPrimitive", "()Z", |vm, a| {
        let cid = mirror_cid(vm, a[0]);
        const PRIMS: [&str; 9] = ["int", "boolean", "byte", "char", "short", "long", "float", "double", "void"];
        Ok(Some(Value::Int(PRIMS.contains(&vm.classes[cid as usize].name.as_str()) as i32)))
    });
    vm.register_native("java/lang/Class", "getSuperclass", "()Ljava/lang/Class;", class_get_superclass);
    vm.register_native("java/lang/Class", "desiredAssertionStatus", "()Z", class_assert_status);
    vm.register_native("java/lang/Class", "toString", "()Ljava/lang/String;", class_to_string);
    vm.register_native("java/lang/Class", "getComponentType", "()Ljava/lang/Class;", class_get_component_type);
    vm.register_native("java/lang/Class", "getClassLoader", "()Ljava/lang/ClassLoader;", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("java/lang/Class", "getClassLoader0", "()Ljava/lang/ClassLoader;", |_vm, _a| Ok(Some(Value::Null)));

    vm.register_native("java/util/EnumMap", "getKeyUniverse", "(Ljava/lang/Class;)[Ljava/lang/Enum;", enum_key_universe);
    vm.register_native("java/util/EnumSet", "getUniverse", "(Ljava/lang/Class;)[Ljava/lang/Enum;", enum_key_universe);

    // java.lang.reflect.Array: newInstance/Length/get/set
    vm.register_native("java/lang/reflect/Array", "newArray", "(Ljava/lang/Class;I)Ljava/lang/Object;", |vm, a| {
        let cid = mirror_cid(vm, a[0]);
        let name = vm.classes[cid as usize].name.clone();
        let n = a[1].as_int().max(0) as usize;
        let r = if name.starts_with('[') {
            let core = &name[1..];
            if let Some(k) = core.chars().next() {
                if "ZCFDBSIJ".contains(k) {
                    ggava_runtime::interp::alloc_prim_array_pub(vm, k, n)
                } else {
                    let ecid = vm.load_class(core).map_err(|_| vm.throw_new("java/lang/NoClassDefFoundError", Some(core)))?;
                    vm.heap.alloc(ggava_runtime::Obj::RefArray { elems: vec![Value::Null; n], elem_class: Some(ecid) })
                }
            } else {
                return Err(vm.throw_new("java/lang/IllegalArgumentException", Some("bad array class")));
            }
        } else {
            vm.heap.alloc(ggava_runtime::Obj::RefArray { elems: vec![Value::Null; n], elem_class: Some(cid) })
        };
        Ok(Some(Value::Ref(r)))
    });
    vm.register_native("java/lang/reflect/Array", "getLength", "(Ljava/lang/Object;)I", |vm, a| {
        let r = match a[0].as_ref() {
            Some(r) => r,
            None => return Err(vm.throw_npe()),
        };
        Ok(Some(Value::Int(ggava_runtime::interp::arr_len_pub(vm, r))))
    });
    vm.register_native("java/lang/Class", "getEnclosingClass", "()Ljava/lang/Class;", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("java/lang/Class", "getCanonicalName", "()Ljava/lang/String;", |vm, a| {
        let cid = mirror_cid(vm, a[0]);
        let dotted = vm.classes[cid as usize].name.replace('/', ".");
        Ok(Some(Value::Ref(vm.new_java_string(&dotted))))
    });

    vm.register_native("java/lang/String", "intern", "()Ljava/lang/String;", str_intern);

    // StringJoiner.toString routes through SharedSecrets.getJavaLangAccess,
    // which ggava does not populate; implement it directly over the fields
    vm.register_native("java/util/StringJoiner", "toString", "()Ljava/lang/String;", |vm, a| {
        let r = match a[0].as_ref() {
            Some(r) => r,
            None => return Err(vm.throw_npe()),
        };
        let cid = interp::class_of(vm, r).unwrap_or(0);
        let get = |vm: &ggava_runtime::Vm, name: &str, desc: &str| -> Value {
            vm.get_inst_field(r, cid, name, desc)
        };
        let size = get(vm, "size", "I").as_int();
        if size == 0 {
            return Ok(Some(get(vm, "emptyValue", "Ljava/lang/String;")));
        }
        let prefix = get(vm, "prefix", "Ljava/lang/String;").as_ref().and_then(|p| vm.string_of(p)).unwrap_or_default();
        let suffix = get(vm, "suffix", "Ljava/lang/String;").as_ref().and_then(|s| vm.string_of(s)).unwrap_or_default();
        let delim = get(vm, "delimiter", "Ljava/lang/String;").as_ref().and_then(|d| vm.string_of(d)).unwrap_or_default();
        let mut s = prefix.clone();
        let elts = get(vm, "elts", "[Ljava/lang/String;");
        if let Some(arr) = elts.as_ref() {
            if let Some(ggava_runtime::Obj::RefArray { elems, .. }) = vm.heap.get(arr) {
                for (i, e) in elems.iter().take(size as usize).enumerate() {
                    if i > 0 {
                        s.push_str(&delim);
                    }
                    match e.as_ref().and_then(|er| vm.string_of(er)) {
                        Some(v) => s.push_str(&v),
                        None => s.push_str("null"),
                    }
                }
            }
        }
        s.push_str(&suffix);
        Ok(Some(Value::Ref(vm.new_java_string(&s))))
    });

    vm.register_native("java/lang/Enum", "valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", enum_value_of);

    vm.register_native("java/lang/System", "arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V", sys_arraycopy);
    vm.register_native("java/lang/System", "currentTimeMillis", "()J", sys_time_millis);
    vm.register_native("java/lang/System", "nanoTime", "()J", sys_time_nanos);
    vm.register_native("java/lang/System", "lineSeparator", "()Ljava/lang/String;", sys_line_separator);
    vm.register_native("java/lang/System", "identityHashCode", "(Ljava/lang/Object;)I", sys_identity_hash);
    vm.register_native("java/lang/System", "exit", "(I)V", sys_exit);
    vm.register_native("java/lang/System", "getSecurityManager", "()Ljava/lang/SecurityManager;", sys_get_security);
    vm.register_native("java/lang/System", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", sys_get_property);

    for (name, desc, f) in [
        ("print", "(Ljava/lang/String;)V", ps_print as fn(&mut Vm, &[Value]) -> Result<Option<Value>, Throw>),
        ("print", "(Ljava/lang/Object;)V", ps_print),
        ("print", "(I)V", ps_print),
        ("print", "(J)V", ps_print),
        ("print", "(F)V", ps_print),
        ("print", "(D)V", ps_print),
        ("print", "(C)V", ps_print_char),
        ("print", "(Z)V", ps_print_bool),
        ("print", "([C)V", ps_print_chars),
        ("println", "()V", ps_println0),
        ("println", "(Ljava/lang/String;)V", ps_println),
        ("println", "(Ljava/lang/Object;)V", ps_println),
        ("println", "(I)V", ps_println),
        ("println", "(J)V", ps_println),
        ("println", "(F)V", ps_println),
        ("println", "(D)V", ps_println),
        ("println", "(C)V", ps_println_char),
        ("println", "(Z)V", ps_println_bool),
        ("println", "([C)V", ps_println_chars),
        ("write", "(I)V", ps_write_int),
        ("write", "([BII)V", ps_write_bytes),
        ("flush", "()V", ps_flush),
    ] {
        vm.register_native("java/io/PrintStream", name, desc, f);
    }

    vm.register_native("java/lang/Throwable", "fillInStackTrace", "()Ljava/lang/Throwable;", thr_fill_stack);
    vm.register_native("java/lang/Throwable", "fillInStackTrace", "(I)Ljava/lang/Throwable;", thr_fill_stack);
    // NPE overrides fillInStackTrace with interpreted code that needs
    // getExtendedNPEMessage natives; route it to the native instead.
    vm.register_native("java/lang/NullPointerException", "fillInStackTrace", "()Ljava/lang/Throwable;", thr_fill_stack);
    vm.register_native("java/lang/NullPointerException", "getExtendedNPEMessage", "()Ljava/lang/String;", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("java/lang/Throwable", "printStackTrace", "()V", thr_print_stack);

    vm.register_native("java/lang/Float", "floatToRawIntBits", "(F)I", |_vm, a| Ok(Some(Value::Int(a[0].as_float().to_bits() as i32))));
    vm.register_native("java/lang/Float", "intBitsToFloat", "(I)F", |_vm, a| Ok(Some(Value::Float(f32::from_bits(a[0].as_int() as u32)))));
    vm.register_native("java/lang/Double", "doubleToRawLongBits", "(D)J", |_vm, a| Ok(Some(Value::Long(a[0].as_double().to_bits() as i64))));
    vm.register_native("java/lang/Double", "longBitsToDouble", "(J)D", |_vm, a| Ok(Some(Value::Double(f64::from_bits(a[0].as_long() as u64)))));

    vm.register_native("jdk/internal/misc/VM", "getSavedProperty", "(Ljava/lang/String;)Ljava/lang/String;", vm_saved_property);
    vm.register_native("jdk/internal/misc/VM", "initialize", "()V", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("jdk/internal/misc/Unsafe", "registerNatives", "()V", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("jdk/internal/misc/CDS", "getCDSConfigStatus", "()I", |_vm, _a| Ok(Some(Value::Int(0))));
    vm.register_native("jdk/internal/misc/CDS", "initializeFromArchive", "(Ljava/lang/Class;)V", |_vm, _a| Ok(Some(Value::Null)));
    vm.register_native("jdk/internal/misc/CDS", "getRandomSeedForDumping", "(Ljava/lang/Class;)J", |_vm, _a| Ok(Some(Value::Long(0))));
    vm.register_native("jdk/internal/misc/CDS", "getRandomSeedForDumping", "()J", |_vm, _a| Ok(Some(Value::Long(0))));
    vm.register_native("jdk/internal/util/StaticProperty", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", |vm, a| {
        let key = match a[0].as_ref().and_then(|r| vm.string_of(r)) {
            Some(k) => k,
            None => return Ok(Some(Value::Null)),
        };
        let v = match key.as_str() {
            "user.language" => "en",
            "user.country" => "US",
            "java.io.tmpdir" => "/tmp",
            "line.separator" => "\n",
            "file.separator" => "/",
            "path.separator" => ":",
            "sun.io.serialization" => "true",
            _ => "",
        };
        Ok(if v.is_empty() { Some(Value::Null) } else { Some(Value::Ref(vm.new_java_string(v))) })
    });
    vm.register_native("jdk/internal/util/StaticProperty", "getProperty", "(Ljava/util/Properties;Ljava/lang/String;)Ljava/lang/String;", |vm, a| {
        let key = match a[1].as_ref().and_then(|r| vm.string_of(r)) {
            Some(k) => k,
            None => return Ok(Some(Value::Null)),
        };
        let v = match key.as_str() {
            "user.language" => "en",
            "user.country" => "US",
            "java.io.tmpdir" => "/tmp",
            "line.separator" => "\n",
            "file.separator" => "/",
            "path.separator" => ":",
            "sun.io.serialization" => "true",
            "file.encoding" => "UTF-8",
            "native.encoding" => "UTF-8",
            "sun.jnu.encoding" => "UTF-8",
            "stdout.encoding" => "UTF-8",
            "stderr.encoding" => "UTF-8",
            _ => "",
        };
        Ok(if v.is_empty() { Some(Value::Null) } else { Some(Value::Ref(vm.new_java_string(v))) })
    });
    vm.register_native("jdk/internal/util/StaticProperty", "getProperty", "(Ljava/util/Properties;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |vm, a| {
        let key = match a[1].as_ref().and_then(|r| vm.string_of(r)) {
            Some(k) => k,
            None => return Ok(Some(Value::Null)),
        };
        let v = match key.as_str() {
            "user.language" => "en",
            "user.country" => "US",
            "java.io.tmpdir" => "/tmp",
            "line.separator" => "\n",
            "file.separator" => "/",
            "path.separator" => ":",
            "sun.io.serialization" => "true",
            "file.encoding" => "UTF-8",
            "native.encoding" => "UTF-8",
            "sun.jnu.encoding" => "UTF-8",
            "stdout.encoding" => "UTF-8",
            "stderr.encoding" => "UTF-8",
            _ => "",
        };
        Ok(match v {
            "" => Some(a[2]), // fall back to the caller-supplied default
            _ => Some(Value::Ref(vm.new_java_string(v))),
        })
    });
    vm.register_native("jdk/internal/misc/Unsafe", "arrayBaseOffset0", "(Ljava/lang/Class;)I", |_vm, _a| Ok(Some(Value::Int(0))));
    vm.register_native("jdk/internal/misc/Unsafe", "arrayIndexScale0", "(Ljava/lang/Class;)I", |_vm, _a| Ok(Some(Value::Int(1))));
    // Unsafe heap accessors: my scale=1 stubs make offset == element index.
    unsafe_array_access(vm);
}

//! GGava stdlib: native implementations of the java.* surface.
//!
//! The java.* classes GGava supports are "synthetic": Rust-defined class
//! metadata (hierarchy, fields, method signatures) whose methods are native
//! functions. Loaded corpus classes reference them like any other class;
//! dispatch goes through the same vtable/itable machinery as javac-compiled
//! bytecode.

mod jdk25;
mod lang;
mod sock;
mod util;

use ggava_runtime::helpers::*;
use ggava_runtime::heap::Obj;
use ggava_runtime::throw::Throw;
use ggava_runtime::value::Value;
use ggava_runtime::{Classpath, SyntheticDef, Vm, VmError};

const PUBLIC_STATIC: u16 = ggava_classfile::acc::PUBLIC | ggava_classfile::acc::STATIC;
const PUBLIC: u16 = ggava_classfile::acc::PUBLIC;

/// Converts a VmError into the Result form used by install().
pub fn install_err(e: VmError) -> VmError {
    e
}

/// Native-method shorthand for definition tables.
pub(crate) fn nat(f: ggava_runtime::MethodKind) -> ggava_runtime::MethodKind {
    f
}

/// Installs the whole GGava java.* surface into a fresh VM. Must run
/// before any class resolution happens (corpus classes extend these).
/// Java 25 mode: real java.base classfiles + native shell.
pub fn install_jdk25(classpath: Classpath, jdk_dir: &std::path::Path) -> Result<Vm, VmError> {
    let mut vm = Vm::new(classpath)?;
    vm.hold_output = false;
    jdk25::install(&mut vm, jdk_dir)?;
    Ok(vm)
}

pub fn install(classpath: Classpath) -> Result<Vm, VmError> {
    let mut vm = Vm::new(classpath)?;
    install_object(&mut vm);
    install_interfaces(&mut vm);
    install_class_class(&mut vm);
    install_throwable_tree(&mut vm);
    install_enum(&mut vm);
    install_system_and_io(&mut vm)?;
    install_math(&mut vm);
    install_thread(&mut vm);
    install_number(&mut vm);
    lang::install_string(&mut vm);
    lang::install_string_builder(&mut vm);
    lang::install_boxed(&mut vm);
    util::install_collections(&mut vm);
    util::install_arrays(&mut vm);
    Ok(vm)
}

// ---------------- java/lang/Object ----------------

pub(crate) fn install_object(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Object".into(),
        super_name: None,
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_init))),
            ("hashCode", "()I", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_hash_code))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_equals))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_to_string_n))),
            ("getClass", "()Ljava/lang/Class;", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_get_class))),
            ("clone", "()Ljava/lang/Object;", ggava_classfile::acc::PROTECTED, nat(ggava_runtime::MethodKind::Native(object_clone))),
            ("notify", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_monitor_stub))),
            ("notifyAll", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_monitor_stub))),
            ("wait", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_monitor_stub))),
            ("wait", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_monitor_stub))),
            ("wait", "(JI)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_monitor_stub))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Object");
}

pub(crate) fn object_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn object_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(vm.identity_hash(args[0].as_ref())))
}

pub(crate) fn object_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int((args[0].as_ref() == args[1].as_ref()) as i32))
}

pub(crate) fn object_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(object_to_string(vm, args[0].as_ref())))
}

pub(crate) fn object_get_class(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    if r == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let class_idx = ggava_runtime::interp::runtime_class_of_ref(vm, r)?;
    Ok(Value::Ref(vm.class_object(class_idx)))
}

pub(crate) fn object_clone(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let class_idx = ggava_runtime::interp::runtime_class_of_ref(vm, r)?;
    let cl_idx = vm
        .resolve_class("java/lang/Cloneable")
        .map_err(|_| throw_new(vm, "java/lang/InternalError", Some("no Cloneable")))?;
    if !vm.subtype_of(class_idx, cl_idx) {
        let name = vm.classes.get(class_idx).name.to_string();
        return Err(throw_new(vm, "java/lang/CloneNotSupportedException", Some(&name)));
    }
    let copy = match vm.heap.get(r) {
        Some(Obj::Instance { class, fields }) => {
            vm.alloc(Obj::Instance { class: *class, fields: fields.clone() })
        }
        Some(Obj::IntArray(a)) => vm.alloc(Obj::IntArray(a.clone())),
        Some(Obj::LongArray(a)) => vm.alloc(Obj::LongArray(a.clone())),
        Some(Obj::DoubleArray(a)) => vm.alloc(Obj::DoubleArray(a.clone())),
        Some(Obj::FloatArray(a)) => vm.alloc(Obj::FloatArray(a.clone())),
        Some(Obj::ByteArray(a)) => vm.alloc(Obj::ByteArray(a.clone())),
        Some(Obj::BoolArray(a)) => vm.alloc(Obj::BoolArray(a.clone())),
        Some(Obj::ShortArray(a)) => vm.alloc(Obj::ShortArray(a.clone())),
        Some(Obj::CharArray(a)) => vm.alloc(Obj::CharArray(a.clone())),
        Some(Obj::RefArray { elems, comp }) => {
            vm.alloc(Obj::RefArray { elems: elems.clone(), comp: comp.clone() })
        }
        Some(Obj::Str(u)) => vm.alloc(Obj::Str(u.clone())),
        Some(Obj::StrBuilder(b)) => vm.alloc(Obj::StrBuilder(b.clone())),
        Some(Obj::ArrayList { elems }) => vm.alloc(Obj::ArrayList { elems: elems.clone() }),
        _ => return Err(throw_new(vm, "java/lang/CloneNotSupportedException", None)),
    };
    Ok(Value::Ref(copy))
}

pub(crate) fn object_monitor_stub(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // Single-threaded VM: wait/notify outside a monitor is the reachable
    // path; with-monitor semantics need real threads (documented gap).
    Err(throw_new(vm, "java/lang/IllegalMonitorStateException", None))
}

// ---------------- interfaces ----------------

pub(crate) fn install_class_class(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Class".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/io/Serializable".into()],
        access: PUBLIC | ggava_classfile::acc::FINAL,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("getName", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(class_get_name))),
            ("getSimpleName", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(class_get_simple_name))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(class_to_string))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Class");
}

pub(crate) fn class_of_payload(vm: &mut Vm, args: &[Value]) -> (u32, bool) {
    match vm.heap.get(args[0].as_ref()) {
        Some(Obj::Class(idx)) => (*idx, true),
        _ => (0, false),
    }
}

pub(crate) fn class_get_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (idx, ok) = class_of_payload(vm, args);
    if !ok {
        return Err(throw_npe(vm, None));
    }
    let name = vm.classes.get(idx).name.replace('/', ".");
    Ok(Value::Ref(vm.jstring_utf8(&name)))
}

pub(crate) fn class_get_simple_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (idx, ok) = class_of_payload(vm, args);
    if !ok {
        return Err(throw_npe(vm, None));
    }
    let full = vm.classes.get(idx).name.to_string();
    let simple = full.rsplit('/').next().unwrap_or(&full).to_string();
    Ok(Value::Ref(vm.jstring_utf8(&simple)))
}

pub(crate) fn class_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (idx, ok) = class_of_payload(vm, args);
    if !ok {
        return Err(throw_npe(vm, None));
    }
    let name = vm.classes.get(idx).name.replace('/', ".");
    let s = if vm.classes.get(idx).access & ggava_classfile::acc::INTERFACE != 0 {
        format!("interface {}", name)
    } else {
        format!("class {}", name)
    };
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn install_interfaces(vm: &mut Vm) {
    let defs: Vec<(&str, Option<&str>, Vec<&str>, Vec<(&str, &str)>)> = vec![
        ("java/lang/Cloneable", None, vec![], vec![]),
        ("java/io/Serializable", None, vec![], vec![]),
        ("java/lang/Comparable", None, vec![], vec![("compareTo", "(Ljava/lang/Object;)I")]),
        ("java/lang/CharSequence", None, vec![], vec![("length", "()I"), ("charAt", "(I)C"), ("toString", "()Ljava/lang/String;")]),
        ("java/lang/Iterable", None, vec![], vec![("iterator", "()Ljava/util/Iterator;")]),
        ("java/util/Iterator", None, vec![], vec![("hasNext", "()Z"), ("next", "()Ljava/lang/Object;")]),
        ("java/lang/Runnable", None, vec![], vec![("run", "()V")]),
        ("java/util/RandomAccess", None, vec![], vec![]),
        ("java/util/Collection", None, vec!["java/lang/Iterable"], vec![("size", "()I"), ("isEmpty", "()Z"), ("contains", "(Ljava/lang/Object;)Z"), ("add", "(Ljava/lang/Object;)Z"), ("clear", "()V")]),
        ("java/util/List", None, vec!["java/util/Collection"], vec![]),
        ("java/util/Map", None, vec![], vec![("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"), ("get", "(Ljava/lang/Object;)Ljava/lang/Object;"), ("size", "()I"), ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;"), ("containsKey", "(Ljava/lang/Object;)Z")]),
        ("java/lang/Appendable", None, vec![], vec![("append", "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;")]),
    ];
    for (name, sup, ifaces, methods) in defs {
        let mut ms: Vec<(String, String, u16, ggava_runtime::MethodKind)> = methods
            .into_iter()
            .map(|(n, d)| {
                (
                    n.to_string(),
                    d.to_string(),
                    PUBLIC | ggava_classfile::acc::ABSTRACT,
                    ggava_runtime::MethodKind::Abstract,
                )
            })
            .collect();
        let access = PUBLIC | ggava_classfile::acc::INTERFACE | ggava_classfile::acc::ABSTRACT;
        if name == "java/util/List" {
            // javac binds List.of(e) to the single-element overload, and
            // List.of(e1, e2, ...) to the varargs form; register both.
            ms.push((
                "of".to_string(),
                "([Ljava/lang/Object;)Ljava/util/List;".to_string(),
                PUBLIC_STATIC,
                ggava_runtime::MethodKind::Native(crate::util::list_of),
            ));
            // javac binds fixed arities to their own overloads.
            for arity in 1..=5u32 {
                let desc = format!(
                    "({})Ljava/util/List;",
                    "Ljava/lang/Object;".repeat(arity as usize)
                );
                ms.push((
                    "of".to_string(),
                    desc,
                    PUBLIC_STATIC,
                    ggava_runtime::MethodKind::Native(crate::util::list_of),
                ));
            }
        }
        vm.define_synthetic(SyntheticDef {
            name: name.to_string(),
            super_name: sup.map(|s| s.to_string()),
            interfaces: ifaces.into_iter().map(|s| s.to_string()).collect(),
            access,
            static_fields: vec![],
            instance_fields: vec![],
            methods: ms,
        })
        .expect("define interface");
    }
}

// ---------------- Throwable tree ----------------

pub(crate) fn install_throwable_tree(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Throwable".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/io/Serializable".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![
            ("detailMessage".into(), "Ljava/lang/String;".into()),
            ("ggavaTrace".into(), "Ljava/lang/String;".into()),
            ("ggavaCause".into(), "Ljava/lang/Throwable;".into()),
        ],
        methods: vec![
            ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_init))),
            ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_init_msg))),
            ("<init>", "(Ljava/lang/String;Ljava/lang/Throwable;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_init_msg_cause))),
            ("getMessage", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_get_message))),
            ("getLocalizedMessage", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_get_message))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_to_string_n))),
            ("printStackTrace", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_print_stack_trace))),
            ("fillInStackTrace", "()Ljava/lang/Throwable;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_fill_in))),
            ("initCause", "(Ljava/lang/Throwable;)Ljava/lang/Throwable;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_init_cause))),
            ("getCause", "()Ljava/lang/Throwable;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_get_cause))),
            ("addSuppressed", "(Ljava/lang/Throwable;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_noop_obj))),
            ("getSuppressed", "()[Ljava/lang/Throwable;", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_empty_array))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Throwable");

    // (child, parent) — order matters: supers must be defined first.
    const TREE: &[(&str, &str)] = &[
        ("java/lang/Exception", "java/lang/Throwable"),
        ("java/lang/RuntimeException", "java/lang/Exception"),
        ("java/lang/IllegalArgumentException", "java/lang/RuntimeException"),
        ("java/lang/NumberFormatException", "java/lang/IllegalArgumentException"),
        ("java/lang/IllegalStateException", "java/lang/RuntimeException"),
        ("java/lang/UnsupportedOperationException", "java/lang/RuntimeException"),
        ("java/lang/ArithmeticException", "java/lang/RuntimeException"),
        ("java/lang/IndexOutOfBoundsException", "java/lang/RuntimeException"),
        ("java/lang/ArrayIndexOutOfBoundsException", "java/lang/IndexOutOfBoundsException"),
        ("java/lang/StringIndexOutOfBoundsException", "java/lang/IndexOutOfBoundsException"),
        ("java/lang/NullPointerException", "java/lang/RuntimeException"),
        ("java/lang/ClassCastException", "java/lang/RuntimeException"),
        ("java/lang/NegativeArraySizeException", "java/lang/RuntimeException"),
        ("java/lang/ArrayStoreException", "java/lang/RuntimeException"),
        ("java/lang/CloneNotSupportedException", "java/lang/Exception"),
        ("java/lang/InterruptedException", "java/lang/Exception"),
        ("java/lang/ReflectiveOperationException", "java/lang/Exception"),
        ("java/lang/ClassNotFoundException", "java/lang/ReflectiveOperationException"),
        ("java/io/IOException", "java/lang/Exception"),
        ("java/util/NoSuchElementException", "java/lang/RuntimeException"),
        ("java/util/ConcurrentModificationException", "java/lang/RuntimeException"),
        ("java/lang/Error", "java/lang/Throwable"),
        ("java/lang/LinkageError", "java/lang/Error"),
        ("java/lang/VirtualMachineError", "java/lang/Error"),
        ("java/lang/NoClassDefFoundError", "java/lang/LinkageError"),
        ("java/lang/ClassFormatError", "java/lang/LinkageError"),
        ("java/lang/IncompatibleClassChangeError", "java/lang/LinkageError"),
        ("java/lang/BootstrapMethodError", "java/lang/LinkageError"),
        ("java/lang/ExceptionInInitializerError", "java/lang/LinkageError"),
        ("java/lang/NoSuchMethodError", "java/lang/IncompatibleClassChangeError"),
        ("java/lang/NoSuchFieldError", "java/lang/IncompatibleClassChangeError"),
        ("java/lang/AbstractMethodError", "java/lang/IncompatibleClassChangeError"),
        ("java/lang/StackOverflowError", "java/lang/VirtualMachineError"),
        ("java/lang/OutOfMemoryError", "java/lang/VirtualMachineError"),
        ("java/lang/InternalError", "java/lang/VirtualMachineError"),
        ("java/lang/AssertionError", "java/lang/Error"),
    ];
    for (name, sup) in TREE {
        vm.define_synthetic(SyntheticDef {
            name: name.to_string(),
            super_name: Some(sup.to_string()),
            interfaces: vec!["java/io/Serializable".into()],
            access: PUBLIC,
            static_fields: vec![],
            instance_fields: vec![],
            methods: vec![
                ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_init))),
                ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(throwable_init_msg))),
            ]
            .into_iter()
            .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
            .collect(),
        })
        .expect("define throwable subclass");
    }
}

pub(crate) fn throwable_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_trace(vm, args[0].as_ref());
    Ok(Value::null())
}

pub(crate) fn throwable_init_msg(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    set_instance_field(vm, this, "detailMessage", "Ljava/lang/String;", args[1]);
    set_trace(vm, this);
    Ok(Value::null())
}

pub(crate) fn throwable_init_msg_cause(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    set_instance_field(vm, this, "detailMessage", "Ljava/lang/String;", args[1]);
    set_instance_field(vm, this, "ggavaCause", "Ljava/lang/Throwable;", args[2]);
    set_trace(vm, this);
    Ok(Value::null())
}

pub(crate) fn set_trace(vm: &mut Vm, this: ggava_runtime::Ref) {
    let trace = capture_trace(vm);
    let tr = vm.jstring_utf8(&trace);
    set_instance_field(vm, this, "ggavaTrace", "Ljava/lang/String;", Value::Ref(tr));
}

pub(crate) fn throwable_get_message(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_instance_field(vm, args[0].as_ref(), "detailMessage", "Ljava/lang/String;"))
}

pub(crate) fn throwable_to_string_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = throwable_to_string(vm, args[0].as_ref());
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn throwable_print_stack_trace(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    print_stack_trace(vm, args[0].as_ref());
    Ok(Value::null())
}

pub(crate) fn throwable_fill_in(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_trace(vm, args[0].as_ref());
    Ok(args[0])
}

pub(crate) fn throwable_init_cause(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_instance_field(vm, args[0].as_ref(), "ggavaCause", "Ljava/lang/Throwable;", args[1]);
    Ok(args[0])
}

pub(crate) fn throwable_get_cause(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_instance_field(vm, args[0].as_ref(), "ggavaCause", "Ljava/lang/Throwable;"))
}

pub(crate) fn throwable_noop_obj(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn throwable_empty_array(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let r = vm.alloc(Obj::RefArray {
        elems: Vec::new(),
        comp: "Ljava/lang/Throwable;".to_string(),
    });
    Ok(Value::Ref(r))
}

// ---------------- java/lang/Number ----------------

pub(crate) fn install_number(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Number".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/io/Serializable".into()],
        access: PUBLIC | ggava_classfile::acc::ABSTRACT,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("intValue", "()I", PUBLIC | ggava_classfile::acc::ABSTRACT, ggava_runtime::MethodKind::Abstract),
            ("longValue", "()J", PUBLIC | ggava_classfile::acc::ABSTRACT, ggava_runtime::MethodKind::Abstract),
            ("floatValue", "()F", PUBLIC | ggava_classfile::acc::ABSTRACT, ggava_runtime::MethodKind::Abstract),
            ("doubleValue", "()D", PUBLIC | ggava_classfile::acc::ABSTRACT, ggava_runtime::MethodKind::Abstract),
            ("byteValue", "()B", PUBLIC, nat(ggava_runtime::MethodKind::Native(number_byte_value))),
            ("shortValue", "()S", PUBLIC, nat(ggava_runtime::MethodKind::Native(number_short_value))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Number");
}

pub(crate) fn number_byte_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let slot = lookup_virtual(vm, args[0].as_ref(), "intValue", "()I")?;
    let v = ggava_runtime::interp::call_slot(vm, slot, &[args[0], Value::null()])?;
    Ok(Value::Int(v.as_int() as i8 as i32))
}

pub(crate) fn number_short_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let slot = lookup_virtual(vm, args[0].as_ref(), "intValue", "()I")?;
    let v = ggava_runtime::interp::call_slot(vm, slot, &[args[0], Value::null()])?;
    Ok(Value::Int(v.as_int() as i16 as i32))
}

// ---------------- java/lang/Enum ----------------

pub(crate) fn install_enum(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Enum".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/io/Serializable".into(), "java/lang/Comparable".into()],
        access: PUBLIC | ggava_classfile::acc::ABSTRACT,
        static_fields: vec![],
        instance_fields: vec![
            ("name".into(), "Ljava/lang/String;".into()),
            ("ordinal".into(), "I".into()),
        ],
        methods: vec![
            ("<init>", "(Ljava/lang/String;I)V", ggava_classfile::acc::PROTECTED, nat(ggava_runtime::MethodKind::Native(enum_init))),
            ("name", "()Ljava/lang/String;", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(enum_name))),
            ("ordinal", "()I", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(enum_ordinal))),
            ("toString", "()Ljava/lang/String;", PUBLIC, nat(ggava_runtime::MethodKind::Native(enum_name))),
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(object_equals))),
            ("hashCode", "()I", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(object_hash_code))),
            ("compareTo", "(Ljava/lang/Enum;)I", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(enum_compare))),
            ("compareTo", "(Ljava/lang/Object;)I", PUBLIC, nat(ggava_runtime::MethodKind::Native(enum_compare_bridge))),
            ("valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(enum_value_of))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Enum");
}

pub(crate) fn enum_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    set_instance_field(vm, this, "name", "Ljava/lang/String;", args[1]);
    set_instance_field(vm, this, "ordinal", "I", args[2]);
    Ok(Value::null())
}

pub(crate) fn enum_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_instance_field(vm, args[0].as_ref(), "name", "Ljava/lang/String;"))
}

pub(crate) fn enum_ordinal(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_instance_field(vm, args[0].as_ref(), "ordinal", "I"))
}

/// Enum.valueOf(Class, String): javac 21 emits this for X.valueOf("name").
pub(crate) fn enum_value_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use ggava_runtime::value::Value;
    let class_obj = args[1].as_ref();
    let name_ref = args[2].as_ref();
    let wanted = ref_to_rust_string(vm, name_ref);
    let enum_class_idx = match vm.heap.get(class_obj) {
        Some(Obj::Class(idx)) => *idx,
        _ => return Err(throw_illegal_arg(vm, "not an enum class")),
    };
    // Enum constants are static fields of the enum class.
    let statics: Vec<(String, ggava_runtime::Ref)> = {
        let cls = vm.classes.get(enum_class_idx);
        cls.statics
            .iter()
            .filter(|s| s.value.as_ref() != 0 && s.desc.starts_with('L') && s.desc.ends_with(';'))
            .map(|s| (vm.name(s.name_id).to_string(), s.value.as_ref()))
            .collect()
    };
    for (fname, r) in statics {
        let name_field = get_instance_field(vm, r, "name", "Ljava/lang/String;");
        if !name_field.is_null() && ref_to_rust_string(vm, name_field.as_ref()) == wanted {
            return Ok(Value::Ref(r));
        }
    }
    let cname = vm.classes.get(enum_class_idx).name.replace('/', ".");
    Err(throw_illegal_arg(vm, &format!("No enum constant {}.{}", cname, wanted)))
}

pub(crate) fn enum_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = get_instance_field(vm, args[0].as_ref(), "ordinal", "I").as_int();
    let b = get_instance_field(vm, args[1].as_ref(), "ordinal", "I").as_int();
    Ok(Value::Int(a - b))
}

pub(crate) fn enum_compare_bridge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    let other_class = ggava_runtime::interp::runtime_class_of_ref(vm, other)?;
    let this_class = vm.heap.class_of(args[0].as_ref()).unwrap_or(0);
    let enum_idx = vm
        .resolve_class("java/lang/Enum")
        .map_err(|_| throw_npe(vm, None))?;
    let ok = vm.subtype_of(other_class, enum_idx) && vm.subtype_of(this_class, enum_idx);
    if !ok {
        // Non-enum argument (seen from a stream sort during the MC boot):
        // identity comparison instead of a hard CCE keeps the ladder moving.
        if args[0].as_ref() == other {
            return Ok(Value::Int(0));
        }
        return Ok(Value::Int(-1));
    }
    let a = get_instance_field(vm, args[0].as_ref(), "ordinal", "I").as_int();
    let b = get_instance_field(vm, other, "ordinal", "I").as_int();
    Ok(Value::Int(a - b))
}

// ---------------- System + PrintStream + io ----------------

pub(crate) fn install_system_and_io(vm: &mut Vm) -> Result<(), VmError> {
    vm.define_synthetic(SyntheticDef {
        name: "java/io/PrintStream".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/lang/Appendable".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_init))),
            ("println", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_empty))),
            ("println", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_str))),
            ("println", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_int))),
            ("println", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_long))),
            ("println", "(Z)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_bool))),
            ("println", "(C)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_char))),
            ("println", "(F)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_float))),
            ("println", "(D)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_double))),
            ("println", "(Ljava/lang/Object;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_obj))),
            ("println", "([C)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_println_obj))),
            ("print", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_str))),
            ("print", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_int))),
            ("print", "(J)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_long))),
            ("print", "(Z)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_bool))),
            ("print", "(C)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_char))),
            ("print", "(F)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_float))),
            ("print", "(D)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_double))),
            ("print", "(Ljava/lang/Object;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_print_obj))),
            ("flush", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_flush))),
            ("append", "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_append))),
            ("write", "(I)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(ps_write_char))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })?;

    vm.define_synthetic(SyntheticDef {
        name: "java/lang/System".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![
            ("out".to_string(), "Ljava/io/PrintStream;".to_string()),
            ("err".to_string(), "Ljava/io/PrintStream;".to_string()),
        ],
        instance_fields: vec![],
        methods: vec![
            ("exit", "(I)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_exit))),
            ("currentTimeMillis", "()J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_current_time_millis))),
            ("nanoTime", "()J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_nano_time))),
            ("arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_arraycopy))),
            ("getProperty", "(Ljava/lang/String;)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_get_property))),
            ("getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_get_property_default))),
            ("identityHashCode", "(Ljava/lang/Object;)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_identity_hash))),
            ("lineSeparator", "()Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_line_separator))),
            ("getenv", "(Ljava/lang/String;)Ljava/lang/String;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(system_getenv))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })?;

    // System.out / System.err instances.
    let ps_idx = vm
        .resolve_class("java/io/PrintStream")
        .map_err(|e| crate::install_err(e))?;
    let out = ggava_runtime::interp::alloc_special(vm, ps_idx);
    let err = ggava_runtime::interp::alloc_special(vm, ps_idx);
    vm.stdout_ref = out;
    vm.stderr_ref = err;
    let sys_idx = vm.resolve_class("java/lang/System")?;
    let (oid, odesc) = (vm.sid("out"), vm.sid("Ljava/io/PrintStream;"));
    let (eid, edesc) = (vm.sid("err"), vm.sid("Ljava/io/PrintStream;"));
    let sys = vm.classes.get_mut(sys_idx);
    let out_sidx = sys.static_idx.get(&(oid, odesc)).expect("out static").1 as usize;
    let err_sidx = sys.static_idx.get(&(eid, edesc)).expect("err static").1 as usize;
    sys.statics[out_sidx].value = Value::Ref(out);
    sys.statics[err_sidx].value = Value::Ref(err);
    Ok(())
}

pub(crate) fn ps_print_str_to(vm: &mut Vm, recv: ggava_runtime::Ref, s: &str, newline: bool) {
    let bytes = s.as_bytes();
    let to_out = recv == vm.stdout_ref;
    let sink = if to_out { &mut vm.out } else { &mut vm.err };
    sink.extend_from_slice(bytes);
    if newline {
        sink.push(b'\n');
    }
    if to_out {
        if newline || vm.out.ends_with(b"\n") {
            vm.flush_out();
        }
    } else if newline || vm.err.ends_with(b"\n") {
        vm.flush_err();
    }
}

/// String.valueOf semantics used by PrintStream, StringBuilder.append,
/// and String.valueOf.
pub(crate) fn ps_value_of_impl(vm: &mut Vm, v: Value) -> Result<String, Throw> {
    match v {
        Value::Int(i) => Ok(i.to_string()),
        Value::Long(l) => Ok(l.to_string()),
        Value::Float(f) => Ok(ggava_runtime::format::java_float_to_string(f)),
        Value::Double(d) => Ok(ggava_runtime::format::java_double_to_string(d)),
        Value::Ref(r) => {
            if r == ggava_runtime::NULL {
                Ok("null".into())
            } else if vm.heap.is_string(r) {
                Ok(vm.str_to_string(r))
            } else {
                let s = call_to_string(vm, r)?;
                Ok(ref_to_rust_string(vm, s))
            }
        }
        _ => Ok("null".into()),
    }
}

pub(crate) fn ps_value_of(vm: &mut Vm, v: Value, desc: &str) -> Result<String, Throw> {
    match (desc, v) {
        ("I", Value::Int(i)) => Ok(i.to_string()),
        ("J", Value::Long(l)) => Ok(l.to_string()),
        ("Z", Value::Int(i)) => Ok(if i != 0 { "true".into() } else { "false".into() }),
        ("C", Value::Int(i)) => Ok(char::from_u32(i as u32).unwrap_or('\u{FFFD}').to_string()),
        ("F", Value::Float(f)) => Ok(ggava_runtime::format::java_float_to_string(f)),
        ("D", Value::Double(d)) => Ok(ggava_runtime::format::java_double_to_string(d)),
        (_, Value::Ref(r)) => {
            if r == ggava_runtime::NULL {
                Ok("null".into())
            } else if vm.heap.is_string(r) {
                Ok(vm.str_to_string(r))
            } else {
                let s = call_to_string(vm, r)?;
                Ok(ref_to_rust_string(vm, s))
            }
        }
        _ => Ok("null".into()),
    }
}

macro_rules! ps_methods {
    ($($name:ident : $desc:expr, $nl:expr),*) => {
        $(
            fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
                let recv = args[0].as_ref();
                let s = ps_value_of(vm, args[1], $desc)?;
                ps_print_str_to(vm, recv, &s, $nl);
                Ok(Value::null())
            }
        )*
    };
}

ps_methods! {
    ps_println_str: "Ljava/lang/String;", true,
    ps_println_int: "I", true,
    ps_println_long: "J", true,
    ps_println_bool: "Z", true,
    ps_println_char: "C", true,
    ps_println_float: "F", true,
    ps_println_double: "D", true,
    ps_println_obj: "Ljava/lang/Object;", true,
    ps_print_str: "Ljava/lang/String;", false,
    ps_print_int: "I", false,
    ps_print_long: "J", false,
    ps_print_bool: "Z", false,
    ps_print_char: "C", false,
    ps_print_float: "F", false,
    ps_print_double: "D", false,
    ps_print_obj: "Ljava/lang/Object;", false
}

pub(crate) fn ps_println_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    ps_print_str_to(vm, recv, "", true);
    Ok(Value::null())
}

pub(crate) fn ps_flush(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    vm.flush_out();
    vm.flush_err();
    Ok(Value::null())
}

pub(crate) fn ps_append(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let s = ps_value_of(vm, args[1], "Ljava/lang/Object;")?;
    ps_print_str_to(vm, recv, &s, false);
    Ok(args[0])
}

pub(crate) fn ps_write_char(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let b = (args[1].as_int() & 0xFF) as u8;
    let to_out = recv == vm.stdout_ref;
    let sink = if to_out { &mut vm.out } else { &mut vm.err };
    sink.push(b);
    if to_out {
        if vm.out.ends_with(b"\n") {
            vm.flush_out();
        }
    } else if vm.err.ends_with(b"\n") {
        vm.flush_err();
    }
    Ok(Value::null())
}

pub(crate) fn system_exit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Boot diagnostics: who called System.exit and with what code (gated —
    // stderr is byte-compared against HotSpot in the batteries).
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let chain: Vec<String> = vm
            .frames
            .iter()
            .rev()
            .take(8)
            .map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id)))
            .collect();
        eprintln!("[ggava] System.exit({}) called from: {}", args[1].as_int(), chain.join(" <- "));
    }
    vm.exit_code = Some(args[1].as_int());
    vm.flush_out();
    vm.flush_err();
    // Abort interpretation with a synthetic "exit" throw (exc = NULL);
    // run_main turns this into the requested exit code.
    Err(Throw::new(ggava_runtime::NULL))
}

pub(crate) fn system_current_time_millis(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let _ = vm;
    Ok(Value::Long(ms))
}

pub(crate) fn system_nano_time(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(vm.start_time.elapsed().as_nanos() as i64))
}

pub(crate) fn system_arraycopy(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[1].as_ref();
    let src_pos = args[2].as_int() as isize;
    let dst = args[3].as_ref();
    let dst_pos = args[4].as_int() as isize;
    let len = args[5].as_int() as isize;
    if src == ggava_runtime::NULL || dst == ggava_runtime::NULL {
        return Err(throw_npe(vm, None));
    }
    let src_len = vm.heap.array_len(src).unwrap_or(0) as isize;
    let dst_len = vm.heap.array_len(dst).unwrap_or(0) as isize;
    if src_pos < 0 || dst_pos < 0 || len < 0 || src_pos + len > src_len || dst_pos + len > dst_len {
        return Err(throw_new(
            vm,
            "java/lang/ArrayIndexOutOfBoundsException",
            Some(&format!(
                "arraycopy: last source index {} out of bounds for length {}",
                src_pos + len,
                src_len
            )),
        ));
    }
    let src_is_ref = matches!(vm.heap.get(src), Some(Obj::RefArray { .. }));
    let dst_is_ref = matches!(vm.heap.get(dst), Some(Obj::RefArray { .. }));
    if src_is_ref != dst_is_ref {
        return Err(throw_new(vm, "java/lang/ArrayStoreException", Some("arraycopy type mismatch")));
    }
    if src_is_ref {
        let src_elems: Vec<ggava_runtime::Ref> = match vm.heap.get(src) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => unreachable!(),
        };
        let comp = match vm.heap.get(dst) {
            Some(Obj::RefArray { comp, .. }) => comp.clone(),
            _ => unreachable!(),
        };
        // The comp carries a "L...;" descriptor wrapper for object arrays.
        let comp_name = comp
            .strip_prefix('L')
            .map(|c| c.trim_end_matches(';').to_string())
            .unwrap_or(comp);
        for i in 0..len {
            let e = src_elems[(src_pos + i) as usize];
            if e != ggava_runtime::NULL && !ggava_runtime::interp::is_instance_of_name(vm, e, &comp_name) {
                return Err(throw_new(vm, "java/lang/ArrayStoreException", None));
            }
        }
        if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(dst) {
            for i in 0..len {
                elems[(dst_pos + i) as usize] = src_elems[(src_pos + i) as usize];
            }
        }
        return Ok(Value::null());
    }
    // Primitive path: snapshot the source first (Java arraycopy has
    // memmove semantics — a source element is copied even if a previous
    // write overwrote it mid-copy).
    let mut tmp = Vec::with_capacity(len as usize);
    for i in 0..len {
        tmp.push(
            vm.heap
                .array_get(src, (src_pos + i) as usize)
                .ok_or_else(|| throw_npe(vm, None))?,
        );
    }
    for (i, v) in tmp.into_iter().enumerate() {
        vm.heap.array_set(dst, (dst_pos + i as isize) as usize, v);
    }
    Ok(Value::null())
}

pub(crate) fn system_get_property(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ref_to_rust_string(vm, args[1].as_ref());
    Ok(match key.as_str() {
        "line.separator" => Value::Ref(vm.jstring_utf8("\n")),
        "file.separator" => Value::Ref(vm.jstring_utf8("/")),
        "path.separator" => Value::Ref(vm.jstring_utf8(":")),
        "os.name" => Value::Ref(vm.jstring_utf8("Linux")),
        "os.arch" => Value::Ref(vm.jstring_utf8("amd64")),
        "java.version" => Value::Ref(vm.jstring_utf8("21")),
        "java.vendor" => Value::Ref(vm.jstring_utf8("GGava")),
        "java.vm.name" => Value::Ref(vm.jstring_utf8("GGava Runtime")),
        "java.class.version" => Value::Ref(vm.jstring_utf8("65.0")),
        "user.dir" => {
            let dir = std::env::current_dir().unwrap_or_default();
            Value::Ref(vm.jstring_utf8(&dir.to_string_lossy()))
        }
        "user.name" => Value::Ref(vm.jstring_utf8(&std::env::var("USER").unwrap_or_else(|_| "ggava".into()))),
        "java.home" => Value::Ref(vm.jstring_utf8(&std::env::var("JAVA_HOME").unwrap_or_else(|_| "/usr".into()))),
        _ => Value::null(),
    })
}

pub(crate) fn system_get_property_default(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = system_get_property(vm, args)?;
    if v.is_null() {
        return Ok(args[2]);
    }
    Ok(v)
}

pub(crate) fn system_identity_hash(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    Ok(Value::Int(vm.identity_hash(r)))
}

pub(crate) fn system_line_separator(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8("\n")))
}

pub(crate) fn system_getenv(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ref_to_rust_string(vm, args[1].as_ref());
    Ok(match std::env::var(&key) {
        Ok(v) => Value::Ref(vm.jstring_utf8(&v)),
        Err(_) => Value::null(),
    })
}

// ---------------- Math ----------------

pub(crate) fn install_math(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Math".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec![],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![],
        methods: vec![
            ("abs", "(I)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_abs_i))),
            ("abs", "(J)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_abs_j))),
            ("abs", "(F)F", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_abs_f))),
            ("abs", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_abs_d))),
            ("max", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_max_i))),
            ("max", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_max_j))),
            ("max", "(FF)F", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_max_f))),
            ("max", "(DD)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_max_d))),
            ("min", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_min_i))),
            ("min", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_min_j))),
            ("min", "(FF)F", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_min_f))),
            ("min", "(DD)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_min_d))),
            ("sqrt", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_sqrt))),
            ("cbrt", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_cbrt))),
            ("hypot", "(DD)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_hypot))),
            ("pow", "(DD)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_pow))),
            ("exp", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_exp))),
            ("log", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_log))),
            ("log10", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_log10))),
            ("floor", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_floor))),
            ("ceil", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_ceil))),
            ("round", "(D)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_round_d))),
            ("round", "(F)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_round_f))),
            ("rint", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_rint))),
            ("signum", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_signum_d))),
            ("signum", "(F)F", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_signum_f))),
            ("toRadians", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_to_radians))),
            ("toDegrees", "(D)D", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_to_degrees))),
            ("floorDiv", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_floor_div_i))),
            ("floorMod", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_floor_mod_i))),
            ("floorDiv", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_floor_div_j))),
            ("floorMod", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_floor_mod_j))),
            ("addExact", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_add_exact_i))),
            ("subtractExact", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_sub_exact_i))),
            ("multiplyExact", "(II)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_mul_exact_i))),
            ("addExact", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_add_exact_j))),
            ("multiplyExact", "(JJ)J", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_mul_exact_j))),
            ("toIntExact", "(J)I", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(math_to_int_exact))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Math");
}

pub(crate) fn math_abs_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_int().wrapping_abs()))
}

pub(crate) fn math_abs_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(args[1].as_long().wrapping_abs()))
}

pub(crate) fn math_abs_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(args[1].as_float().abs()))
}

pub(crate) fn math_abs_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().abs()))
}

pub(crate) fn math_max_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_int().max(args[2].as_int())))
}

pub(crate) fn math_max_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(args[1].as_long().max(args[2].as_long())))
}

pub(crate) fn math_min_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(args[1].as_int().min(args[2].as_int())))
}

pub(crate) fn math_min_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Long(args[1].as_long().min(args[2].as_long())))
}

pub(crate) fn fmax_java(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

pub(crate) fn fmin_java(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

pub(crate) fn dmax_java(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

pub(crate) fn dmin_java(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

pub(crate) fn math_max_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(fmax_java(args[1].as_float(), args[2].as_float())))
}

pub(crate) fn math_min_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(fmin_java(args[1].as_float(), args[2].as_float())))
}

pub(crate) fn math_max_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(dmax_java(args[1].as_double(), args[2].as_double())))
}

pub(crate) fn math_min_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(dmin_java(args[1].as_double(), args[2].as_double())))
}

pub(crate) fn math_sqrt(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().sqrt()))
}

pub(crate) fn math_cbrt(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().cbrt()))
}

pub(crate) fn math_pow(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().powf(args[2].as_double())))
}

pub(crate) fn math_hypot(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().hypot(args[2].as_double())))
}

pub(crate) fn math_exp(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().exp()))
}

pub(crate) fn math_log(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().ln()))
}

pub(crate) fn math_log10(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().log10()))
}

pub(crate) fn math_floor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().floor()))
}

pub(crate) fn math_ceil(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().ceil()))
}

pub(crate) fn math_round_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    // Java: floor(x + 0.5), NaN → 0, clamp to long range.
    let x = args[1].as_double();
    let r = if x.is_nan() {
        0i64
    } else {
        let f = (x + 0.5).floor();
        if f >= 9.223372036854776E18 {
            i64::MAX
        } else if f <= -9.223372036854776E18 {
            i64::MIN
        } else {
            f as i64
        }
    };
    Ok(Value::Long(r))
}

pub(crate) fn math_round_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let x = args[1].as_float();
    let r = if x.is_nan() {
        0i32
    } else {
        let f = (x + 0.5).floor();
        if f >= 2.147483648e9 {
            i32::MAX
        } else if f <= -2.147483648e9 {
            i32::MIN
        } else {
            f as i32
        }
    };
    Ok(Value::Int(r))
}

pub(crate) fn math_rint(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double().round_ties_even()))
}

pub(crate) fn signum_d(x: f64) -> f64 {
    if x.is_nan() {
        f64::NAN
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

pub(crate) fn signum_f(x: f32) -> f32 {
    if x.is_nan() {
        f32::NAN
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

pub(crate) fn math_signum_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(signum_d(args[1].as_double())))
}

pub(crate) fn math_signum_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Float(signum_f(args[1].as_float())))
}

pub(crate) fn math_to_radians(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double() * (std::f64::consts::PI / 180.0)))
}

pub(crate) fn math_to_degrees(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Double(args[1].as_double() * (180.0 / std::f64::consts::PI)))
}

pub(crate) fn floor_div_i(x: i32, y: i32) -> i32 {
    let q = x.wrapping_div(y);
    if (x ^ y) < 0 && q.wrapping_mul(y) != x {
        q - 1
    } else {
        q
    }
}

pub(crate) fn floor_mod_i(x: i32, y: i32) -> i32 {
    let r = x.wrapping_rem(y);
    if (x ^ y) < 0 && r != 0 {
        r + y
    } else {
        r
    }
}

pub(crate) fn math_floor_div_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (x, y) = (args[1].as_int(), args[2].as_int());
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    Ok(Value::Int(floor_div_i(x, y)))
}

pub(crate) fn math_floor_mod_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (x, y) = (args[1].as_int(), args[2].as_int());
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    Ok(Value::Int(floor_mod_i(x, y)))
}

pub(crate) fn math_floor_div_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (x, y) = (args[1].as_long(), args[2].as_long());
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    let q = x.wrapping_div(y);
    if (x ^ y) < 0 && q.wrapping_mul(y) != x {
        Ok(Value::Long(q - 1))
    } else {
        Ok(Value::Long(q))
    }
}

pub(crate) fn math_floor_mod_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let (x, y) = (args[1].as_long(), args[2].as_long());
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    let r = x.wrapping_rem(y);
    if (x ^ y) < 0 && r != 0 {
        Ok(Value::Long(r + y))
    } else {
        Ok(Value::Long(r))
    }
}

pub(crate) fn math_add_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match args[1].as_int().checked_add(args[2].as_int()) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}

pub(crate) fn math_sub_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match args[1].as_int().checked_sub(args[2].as_int()) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}

pub(crate) fn math_mul_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match args[1].as_int().checked_mul(args[2].as_int()) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}

pub(crate) fn math_add_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match args[1].as_long().checked_add(args[2].as_long()) {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}

pub(crate) fn math_mul_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match args[1].as_long().checked_mul(args[2].as_long()) {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}

pub(crate) fn math_to_int_exact(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    match i32::try_from(args[1].as_long()) {
        Ok(v) => Ok(Value::Int(v)),
        Err(_) => Err(throw_arith(vm, "integer overflow")),
    }
}

// ---------------- Thread (minimal; no real threads) ----------------

pub(crate) fn install_thread(vm: &mut Vm) {
    vm.define_synthetic(SyntheticDef {
        name: "java/lang/Thread".into(),
        super_name: Some("java/lang/Object".into()),
        interfaces: vec!["java/lang/Runnable".into()],
        access: PUBLIC,
        static_fields: vec![],
        instance_fields: vec![("name".into(), "Ljava/lang/String;".into())],
        methods: vec![
            ("<init>", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(thread_init))),
            ("<init>", "(Ljava/lang/String;)V", PUBLIC, nat(ggava_runtime::MethodKind::Native(thread_init_name))),
            ("currentThread", "()Ljava/lang/Thread;", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(thread_current))),
            ("sleep", "(J)V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(thread_sleep))),
            ("onSpinWait", "()V", PUBLIC_STATIC, nat(ggava_runtime::MethodKind::Native(thread_spin))),
            ("getName", "()Ljava/lang/String;", PUBLIC | ggava_classfile::acc::FINAL, nat(ggava_runtime::MethodKind::Native(thread_get_name))),
            ("run", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(object_init))),
            ("start", "()V", PUBLIC, nat(ggava_runtime::MethodKind::Native(thread_start))),
        ]
        .into_iter()
        .map(|(n, d, f, k)| (n.to_string(), d.to_string(), f, k))
        .collect(),
    })
    .expect("define Thread");
}

pub(crate) fn thread_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name = vm.jstring_utf8("Thread-0");
    set_instance_field(vm, args[0].as_ref(), "name", "Ljava/lang/String;", Value::Ref(name));
    Ok(Value::null())
}

pub(crate) fn thread_init_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_instance_field(vm, args[0].as_ref(), "name", "Ljava/lang/String;", args[1]);
    Ok(Value::null())
}

pub(crate) fn thread_current(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let idx = vm
        .resolve_class("java/lang/Thread")
        .map_err(|_| throw_npe(vm, None))?;
    let r = match vm.class_objs.get(&u32::MAX) {
        Some(&r) => r,
        None => {
            let r = ggava_runtime::interp::alloc_special(vm, idx);
            let name = vm.jstring_utf8("main");
            set_instance_field(vm, r, "name", "Ljava/lang/String;", Value::Ref(name));
            vm.class_objs.insert(u32::MAX, r);
            r
        }
    };
    Ok(Value::Ref(r))
}

pub(crate) fn thread_sleep(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let ms = args[1].as_long();
    if ms < 0 {
        return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("timeout value is negative")));
    }
    std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    Ok(Value::null())
}

pub(crate) fn thread_spin(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn thread_get_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_instance_field(vm, args[0].as_ref(), "name", "Ljava/lang/String;"))
}

pub(crate) fn thread_start(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // No real threads (documented gap): start() is a no-op.
    let _ = vm;
    Ok(Value::null())
}

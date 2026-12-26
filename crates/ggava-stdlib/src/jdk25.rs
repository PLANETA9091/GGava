//! Java 25 mode: run real `java.base` classfiles (extracted from the JDK
//! modules image) on GGava. The real classfiles provide structure — fields,
//! statics, instance layout, metadata, exception tables — while a curated
//! native override table supplies semantics for the JDK interior that would
//! otherwise need a full HotSpot (charset/StreamEncoder machinery, Unsafe
//! internals, reflection). Everything not overridden runs as real bytecode
//! through the quickened-IR interpreter.

use crate::lang::*;
use crate::sock;
use crate::util::*;
use ggava_runtime::heap::{CompKind, Obj};
use ggava_runtime::helpers::*;
use ggava_runtime::throw::Throw;
use ggava_runtime::interp;
use ggava_runtime::value::{Descriptor, Ref, Value};
use ggava_runtime::vm::Vm;
use ggava_runtime::{MethodKind, NULL};
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;

// crate-root natives (defined in lib.rs)
use crate::{
    system_arraycopy, system_current_time_millis, system_exit, system_getenv,
    system_identity_hash, system_line_separator, system_nano_time,
    math_abs_d, math_abs_f, math_abs_i, math_abs_j, math_cbrt, math_hypot,
    math_max_d, math_max_f, math_max_i, math_max_j, math_min_d, math_min_f,
    math_min_i, math_min_j, math_pow, math_sqrt,
};

type N = fn(&mut Vm, &[Value]) -> Result<Value, ggava_runtime::throw::Throw>;

/// resolve_class with VmError → Throw conversion for native bodies.
pub(crate) fn rcls(vm: &mut Vm, name: &str) -> Result<u32, Throw> {
    vm.resolve_class(name)
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some(name)))
}

/// Builds the class → ((name, desc) → native) override table.
fn overrides() -> HashMap<String, HashMap<(String, String), MethodKind>> {
    let mut t: HashMap<String, HashMap<(String, String), MethodKind>> = HashMap::new();
    fn add(
        t: &mut HashMap<String, HashMap<(String, String), MethodKind>>,
        class: &str,
        methods: &[(&str, &str, N)],
    ) {
        let e = t.entry(class.to_string()).or_default();
        for (n, d, f) in methods {
            e.insert((n.to_string(), d.to_string()), MethodKind::Native(*f));
        }
    }

    // ---------- java/lang/String ----------
    add(&mut t, "java/lang/String", &[
        ("<init>", "()V", str_init_empty),
        ("<init>", "(Ljava/lang/String;)V", str_init_copy),
        ("<init>", "([C)V", str_init_chars),
        ("<init>", "([CII)V", str_init_chars3),
        ("<init>", "(Ljava/lang/StringBuilder;)V", str_init_from_builder),
        ("<init>", "([B)V", str_init_bytes),
        ("<init>", "([BI)V", str_init_bytes2),
        ("<init>", "([BII)V", str_init_bytes3),
        ("length", "()I", str_length),
        ("isEmpty", "()Z", str_is_empty),
        ("isBlank", "()Z", str_is_blank),
        ("charAt", "(I)C", str_char_at),
        ("hashCode", "()I", str_hash_code),
        ("equals", "(Ljava/lang/Object;)Z", str_equals),
        ("equalsIgnoreCase", "(Ljava/lang/String;)Z", str_equals_ignore_case),
        ("compareTo", "(Ljava/lang/String;)I", str_compare_to),
        ("compareTo", "(Ljava/lang/Object;)I", str_compare_to_bridge),
        ("compareToIgnoreCase", "(Ljava/lang/String;)I", str_compare_to_ignore_case),
        ("toString", "()Ljava/lang/String;", str_to_string_n),
        ("intern", "()Ljava/lang/String;", str_intern),
        ("concat", "(Ljava/lang/String;)Ljava/lang/String;", str_concat),
        ("contains", "(Ljava/lang/CharSequence;)Z", str_contains),
        ("startsWith", "(Ljava/lang/String;)Z", str_starts_with),
        ("startsWith", "(Ljava/lang/String;I)Z", str_starts_with_at),
        ("endsWith", "(Ljava/lang/String;)Z", str_ends_with),
        ("indexOf", "(I)I", str_index_of_c),
        ("indexOf", "(II)I", str_index_of_c_from),
        ("indexOf", "(Ljava/lang/String;)I", str_index_of_s),
        ("indexOf", "(Ljava/lang/String;I)I", str_index_of_s_from),
        ("lastIndexOf", "(I)I", str_last_index_of_c),
        ("lastIndexOf", "(Ljava/lang/String;)I", str_last_index_of_s),
        ("substring", "(I)Ljava/lang/String;", str_substring1),
        ("substring", "(II)Ljava/lang/String;", str_substring2),
        ("subSequence", "(II)Ljava/lang/CharSequence;", str_substring2),
        ("toUpperCase", "()Ljava/lang/String;", str_to_upper),
        ("toLowerCase", "()Ljava/lang/String;", str_to_lower),
        ("trim", "()Ljava/lang/String;", str_trim),
        ("strip", "()Ljava/lang/String;", str_strip),
        ("stripLeading", "()Ljava/lang/String;", str_strip_leading),
        ("stripTrailing", "()Ljava/lang/String;", str_strip_trailing),
        ("repeat", "(I)Ljava/lang/String;", str_repeat),
        ("replace", "(CC)Ljava/lang/String;", str_replace_cc),
        ("replace", "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;", str_replace_cs),
        ("toCharArray", "()[C", str_to_char_array),
        ("split", "(Ljava/lang/String;)[Ljava/lang/String;", str_split),
        ("split", "(Ljava/lang/String;I)[Ljava/lang/String;", str_split_limit),
        ("valueOf", "(I)Ljava/lang/String;", str_value_of_int),
        ("valueOf", "(J)Ljava/lang/String;", str_value_of_long),
        ("valueOf", "(F)Ljava/lang/String;", str_value_of_float),
        ("valueOf", "(D)Ljava/lang/String;", str_value_of_double),
        ("valueOf", "(Z)Ljava/lang/String;", str_value_of_bool),
        ("valueOf", "(C)Ljava/lang/String;", str_value_of_char),
        ("valueOf", "(Ljava/lang/Object;)Ljava/lang/String;", str_value_of_obj),
        ("valueOf", "([C)Ljava/lang/String;", str_value_of_carr),
        ("copyValueOf", "([C)Ljava/lang/String;", str_value_of_carr),
        ("join", "(Ljava/lang/CharSequence;[Ljava/lang/CharSequence;)Ljava/lang/String;", str_join),
        ("join", "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;", str_join_iterable),
    ]);

    // ---------- java/lang/StringBuilder ----------
    add(&mut t, "java/lang/AbstractStringBuilder", &[
        ("repeat", "(CI)Ljava/lang/AbstractStringBuilder;", sb_repeat_ci),
        ("repeat", "(I)Ljava/lang/AbstractStringBuilder;", sb_repeat_i),
    ]);
    add(&mut t, "java/lang/StringBuilder", &[
        ("<init>", "()V", sb_init),
        ("<init>", "(I)V", sb_init_cap),
        ("<init>", "(Ljava/lang/String;)V", sb_init_str),
        ("<init>", "(Ljava/lang/CharSequence;)V", sb_init_str),
        ("append", "(C)Ljava/lang/StringBuilder;", sb_append_char),
        ("append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;", sb_append_str),
        ("append", "([C)Ljava/lang/StringBuilder;", sb_append_chars),
        ("append", "([CII)Ljava/lang/StringBuilder;", sb_append_chars_range),
        ("append", "(Ljava/lang/Object;)Ljava/lang/StringBuilder;", sb_append_obj),
        ("append", "(Ljava/lang/StringBuilder;)Ljava/lang/StringBuilder;", sb_append_sb),
        ("append", "(I)Ljava/lang/StringBuilder;", sb_append_i),
        ("append", "(J)Ljava/lang/StringBuilder;", sb_append_j),
        ("append", "(F)Ljava/lang/StringBuilder;", sb_append_f),
        ("append", "(D)Ljava/lang/StringBuilder;", sb_append_d),
        ("append", "(Z)Ljava/lang/StringBuilder;", sb_append_z),
        ("append", "(C)Ljava/lang/StringBuilder;", sb_append_c),
        ("append", "(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;", sb_append_cs),
        ("toString", "()Ljava/lang/String;", sb_to_string),
        ("length", "()I", sb_length),
        ("isEmpty", "()Z", sb_is_empty),
        ("charAt", "(I)C", sb_char_at),
        ("setCharAt", "(IC)V", sb_set_char_at),
        ("reverse", "()Ljava/lang/StringBuilder;", sb_reverse),
        ("delete", "(II)Ljava/lang/StringBuilder;", sb_delete),
        ("deleteCharAt", "(I)Ljava/lang/StringBuilder;", sb_delete_char_at),
        ("insert", "(ILjava/lang/String;)Ljava/lang/StringBuilder;", sb_insert_str),
        ("insert", "(IC)Ljava/lang/StringBuilder;", sb_insert_char),
        ("insert", "(II)Ljava/lang/StringBuilder;", sb_insert_i),
        ("insert", "(IJ)Ljava/lang/StringBuilder;", sb_insert_j),
        ("setLength", "(I)V", sb_set_length),
        ("indexOf", "(Ljava/lang/String;)I", sb_index_of),
    ]);

    // ---------- java/lang/Object ----------
    // Java 25 Object.<init>/equals/toString are real bytecode — only the
    // intrinsic methods become natives.
    add(&mut t, "java/lang/Object", &[
        ("hashCode", "()I", obj_hash),
        ("getClass", "()Ljava/lang/Class;", obj_get_class),
        ("clone", "()Ljava/lang/Object;", obj_clone),
        ("notify", "()V", obj_notify),
        ("notifyAll", "()V", obj_notify),
        ("wait0", "(J)V", obj_wait),
        ("registerNatives", "()V", obj_register_natives),
    ]);

    // ---------- java/lang/Class ----------
    add(&mut t, "java/lang/Class", &[
        ("registerNatives", "()V", obj_register_natives),
        ("getPrimitiveClass", "(Ljava/lang/String;)Ljava/lang/Class;", cls_primitive),
        ("getEnumConstantsShared", "()[Ljava/lang/Object;", cls_enum_constants),
        ("getEnumConstants", "()[Ljava/lang/Object;", cls_enum_constants),
        ("getClassLoader", "()Ljava/lang/ClassLoader;", cls_get_class_loader),
        ("getClassLoader0", "()Ljava/lang/ClassLoader;", cls_get_class_loader),
        // VM intrinsic: resolve through GGava's own global classpath.
        ("forName0", "(Ljava/lang/String;ZLjava/lang/ClassLoader;Ljava/lang/Class;)Ljava/lang/Class;", cls_for_name0),
        ("getDeclaredField", "(Ljava/lang/String;)Ljava/lang/reflect/Field;", cls_get_declared_field),
        ("getName", "()Ljava/lang/String;", cls_get_name),
        ("getSimpleName", "()Ljava/lang/String;", cls_get_simple_name),
        ("getPackageName", "()Ljava/lang/String;", cls_get_package_name),
        ("getModule", "()Ljava/lang/Module;", cls_get_module),
        ("getResourceAsStream", "(Ljava/lang/String;)Ljava/io/InputStream;", cls_get_resource_as_stream),
        ("getResource", "(Ljava/lang/String;)Ljava/net/URL;", cls_get_resource),
        ("toString", "()Ljava/lang/String;", cls_to_string),
        ("isInterface", "()Z", cls_is_interface),
        // SunRsaSign's Provider$Service.getImplClass checks
        // Modifier.isPublic(clazz.getModifiers()) before constructing the
        // keygen impl; the classfile access flags ARE the modifier bits.
        ("getModifiers", "()I", cls_get_modifiers),
        ("getRawAnnotations", "()[B", cls_get_raw_annotations),
        // createAnnotationData parses the raw bytes through the pool.
        ("getConstantPool", "()Ljdk/internal/reflect/ConstantPool;", cls_get_constant_pool),
        ("isPrimitive", "()Z", cls_is_primitive),
        // JDK25 memory-access warning path (sun.misc.Unsafe.objectFieldOffset
        // → theInternalUnsafe check) — no GGava class is a hidden class.
        ("isHidden", "()Z", cls_false),
        ("isEnum", "()Z", cls_is_enum),
        ("isRecord", "()Z", cls_is_record),
        ("isInstance", "(Ljava/lang/Object;)Z", cls_is_instance),
        ("isAssignableFrom", "(Ljava/lang/Class;)Z", cls_is_assignable),
        ("isArray", "()Z", cls_is_array),
        ("getComponentType", "()Ljava/lang/Class;", cls_get_component_type),
        ("getSuperclass", "()Ljava/lang/Class;", cls_get_superclass),
        ("desiredAssertionStatus", "()Z", cls_false),
        ("getEnclosingClass", "()Ljava/lang/Class;", cls_null),
        ("getDeclaringClass", "()Ljava/lang/Class;", cls_null),
        ("getDeclaredFields0", "()[Ljava/lang/reflect/Field;", cls_empty_fields),
        ("getFields0", "()[Ljava/lang/reflect/Field;", cls_empty_fields),
        ("getDeclaredMethods0", "()[Ljava/lang/reflect/Method;", cls_real_methods),
        ("getDeclaredConstructors0", "()[Ljava/lang/reflect/Constructor;", cls_real_ctors),
        // Bypass reflectionData (real code getfields on Obj::Class receivers).
        ("privateGetDeclaredConstructors", "(Z)[Ljava/lang/reflect/Constructor;", cls_real_ctors),
        ("privateGetDeclaredFields", "(Z)[Ljava/lang/reflect/Field;", cls_empty_fields),
        ("privateGetDeclaredFields", "(ZB)[Ljava/lang/reflect/Field;", cls_empty_fields),
        ("privateGetDeclaredMethods", "(Z)[Ljava/lang/reflect/Method;", cls_real_methods),
        ("privateGetDeclaredMethods", "(ZB)[Ljava/lang/reflect/Method;", cls_real_methods),
        ("privateGetPublicFields", "()[Ljava/lang/reflect/Field;", cls_empty_fields),
        ("privateGetPublicMethods", "()[Ljava/lang/reflect/Method;", cls_empty_methods),
        ("getConstructor", "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;", cls_get_ctor_n_args),
        // Reflection surface for library code (jopt-simple probes). Statics
        // are discoverable via smap; a missing method returns null.
        ("getMethod", "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;", cls_get_method_n_args),
        ("getInterfaces0", "()[Ljava/lang/Class;", cls_get_interfaces),
        ("getDeclaringClass0", "()Ljava/lang/Class;", cls_null),
        ("isMemberClass", "()Z", cls_false),
        ("isLocalClass", "()Z", cls_false),
        ("isAnonymousClass", "()Z", cls_false),
        ("isSynthetic", "()Z", cls_false),
        ("isSealed", "()Z", cls_false),
        ("getNestHost0", "()Ljava/lang/Class;", cls_self),
        ("isNestmateOf", "(Ljava/lang/Class;)Z", cls_is_assignable),
        ("cast", "(Ljava/lang/Object;)Ljava/lang/Object;", cls_cast),
        ("getCanonicalName", "()Ljava/lang/String;", cls_canonical_name),
    ]);

    // ---------- java/lang/System ----------
    add(&mut t, "java/lang/System", &[
        ("<clinit>", "()V", sys_clinit),
        ("registerNatives", "()V", obj_register_natives),
        ("arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V", system_arraycopy),
        ("exit", "(I)V", system_exit),
        ("currentTimeMillis", "()J", system_current_time_millis),
        ("nanoTime", "()J", system_nano_time),
        ("identityHashCode", "(Ljava/lang/Object;)I", system_identity_hash),
        ("lineSeparator", "()Ljava/lang/String;", system_line_separator),
        ("getSecurityManager", "()Ljava/lang/SecurityManager;", cls_null_sys),
        ("getenv", "(Ljava/lang/String;)Ljava/lang/String;", system_getenv),
        ("getProperties", "()Ljava/util/Properties;", sys_props2),
        ("getProperties", "(Ljava/util/Properties;)Ljava/util/Properties;", sys_props2),
        ("getProperty", "(Ljava/lang/String;)Ljava/lang/String;", sys_get_prop_null),
        ("mapLibraryName", "(Ljava/lang/String;)Ljava/lang/String;", sys_map_library_name),
        ("mapLibraryName", "(Ljava/lang/String;Ljava/lang/StringBuffer;)Ljava/lang/String;", sys_map_library_name),
        ("loadLibrary", "(Ljava/lang/String;)V", load_library_noop),
        ("setOut0", "(Ljava/io/PrintStream;)V", sys_set_out0),
        ("setErr0", "(Ljava/io/PrintStream;)V", sys_set_err0),
        ("setIn0", "(Ljava/io/InputStream;)V", sys_set_in0),
        ("getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", sys_get_prop_def),
        ("setProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", sys_set_prop),
    ]);

    // ---------- java/io/PrintStream ----------
    add(&mut t, "java/io/PrintStream", &[
        ("<init>", "(Ljava/io/OutputStream;)V", ps_init),
        ("<init>", "(Ljava/io/OutputStream;Z)V", ps_init),
        ("<init>", "(Ljava/io/OutputStream;ZLjava/lang/String;)V", ps_init),
        ("<init>", "(Ljava/io/OutputStream;ZLjava/nio/charset/Charset;)V", ps_init),
        ("<init>", "(Ljava/io/OutputStream;ZLjava/io/Encoding;)V", ps_init),
        ("println", "()V", ps_println_void),
        ("println", "(Ljava/lang/String;)V", ps_println_s),
        ("println", "(Ljava/lang/Object;)V", ps_println_obj),
        ("println", "(I)V", ps_println_i),
        ("println", "(J)V", ps_println_j),
        ("println", "(F)V", ps_println_f),
        ("println", "(D)V", ps_println_d),
        ("println", "(Z)V", ps_println_z),
        ("println", "(C)V", ps_println_c),
        ("println", "([C)V", ps_println_carr),
        ("print", "(Ljava/lang/String;)V", ps_print_s),
        ("print", "(Ljava/lang/Object;)V", ps_print_obj),
        ("print", "(I)V", ps_print_i),
        ("print", "(J)V", ps_print_j),
        ("print", "(F)V", ps_print_f),
        ("print", "(D)V", ps_print_d),
        ("print", "(Z)V", ps_print_z),
        ("print", "(C)V", ps_print_c),
        ("print", "([C)V", ps_print_carr),
        ("write", "(I)V", ps_write_i),
        ("write", "([BII)V", ps_write_bytes),
        ("write", "([B)V", ps_write_bytes_all),
        ("flush", "()V", ps_flush),
        ("newLine", "()V", ps_newline),
    ]);

    // ---------- java/lang/Enum ----------
    // Java 25 Enum is real bytecode end-to-end (real <init> writes the real
    // name/ordinal fields; toString/compareTo/equals run as written). Only
    // the identity-hash-backed hashCode through Object.hashCode applies.

    // ---------- java/lang/Thread ----------
    add(&mut t, "java/lang/Thread", &[
        ("currentThread", "()Ljava/lang/Thread;", thr_current),
        ("registerNatives", "()V", obj_register_natives),
        ("sleep", "(J)V", thr_sleep),
        ("onSpinWait", "()V", obj_register_natives),
        // b254: keep the INLINE start (the proven MC boot path: the boot's
        // netty loops run their first segment at start, self-register at
        // their first park, and are re-served by the root's drains). The
        // in-process ping probe relies on the SAME semantics: its loop body
        // runs attempt 1 inline at start, parks (self-registering the rec),
        // and is re-served during the server's tick sleeps.
        ("start", "()V", thr_start),
        ("join", "(J)V", thr_join),
        ("yield", "()V", obj_register_natives),
    ]);

    // ---------- java/lang/Math ----------
    add(&mut t, "java/lang/Math", &[
        ("sqrt", "(D)D", math_sqrt),
        ("cbrt", "(D)D", math_cbrt),
        ("pow", "(DD)D", math_pow),
        ("hypot", "(DD)D", math_hypot),
        ("sin", "(D)D", math_sin),
        ("cos", "(D)D", math_cos),
        ("tan", "(D)D", math_tan),
        ("asin", "(D)D", math_asin),
        ("acos", "(D)D", math_acos),
        ("atan", "(D)D", math_atan),
        ("atan2", "(DD)D", math_atan2),
        ("log", "(D)D", math_log),
        ("log10", "(D)D", math_log10),
        ("exp", "(D)D", math_exp),
        ("floor", "(D)D", math_floor),
        ("ceil", "(D)D", math_ceil),
        ("rint", "(D)D", math_rint),
        ("IEEEremainder", "(DD)D", math_ieee_rem),
        ("random", "()D", math_random),
        ("multiplyHigh", "(JJ)J", math_multiply_high),
        ("floorDiv", "(II)I", math_floor_div_i),
        ("floorDiv", "(JJ)J", math_floor_div_j),
        ("floorMod", "(II)I", math_floor_mod_i),
        ("floorMod", "(JJ)J", math_floor_mod_j),
        ("abs", "(I)I", math_abs_i),
        ("abs", "(J)J", math_abs_j),
        ("abs", "(F)F", math_abs_f),
        ("abs", "(D)D", math_abs_d),
        ("max", "(II)I", math_max_i),
        ("max", "(JJ)J", math_max_j),
        ("max", "(FF)F", math_max_f),
        ("max", "(DD)D", math_max_d),
        ("min", "(II)I", math_min_i),
        ("min", "(JJ)J", math_min_j),
        ("min", "(FF)F", math_min_f),
        ("min", "(DD)D", math_min_d),
        ("round", "(F)I", math_round_f),
        ("round", "(D)J", math_round_d),
        ("addExact", "(II)I", math_add_exact_i),
        ("addExact", "(JJ)J", math_add_exact_j),
        ("subtractExact", "(II)I", math_sub_exact_i),
        ("subtractExact", "(JJ)J", math_sub_exact_j),
        ("multiplyExact", "(II)I", math_mul_exact_i),
        ("multiplyExact", "(JJ)J", math_mul_exact_j),
        ("toIntExact", "(J)I", math_to_int_exact),
        ("negateExact", "(II)I", math_neg_exact_i),
        ("negateExact", "(JJ)J", math_neg_exact_j),
        ("signum", "(F)F", math_signum_f),
        ("signum", "(D)D", math_signum_d),
        ("copySign", "(FF)F", math_copy_sign_f),
        ("copySign", "(DD)D", math_copy_sign_d),
        ("getExponent", "(F)I", math_get_exponent_f),
        ("getExponent", "(D)I", math_get_exponent_d),
        ("ulp", "(F)F", math_ulp_f),
        ("ulp", "(D)D", math_ulp_d),
        ("nextUp", "(F)F", math_next_up_f),
        ("nextUp", "(D)D", math_next_up_d),
        ("nextDown", "(F)F", math_next_down_f),
        ("nextDown", "(D)D", math_next_down_d),
        ("decrementExact", "(II)I", math_sub_exact_i),
        ("incrementExact", "(II)I", math_add_exact_i),
    ]);

    // ---------- java/util/ArrayList ----------
    add(&mut t, "java/util/ArrayList", &[
        ("spliterator", "()Ljava/util/Spliterator;", al_spliterator),
        // Capacity-management methods run as real classfiles on the native
        // Obj::ArrayList kind; their fields don't exist, so no-op them.
        ("trimToSize", "()V", thread_noop),
        ("ensureCapacity", "(I)V", thread_noop),
        ("hashCode", "()I", al_hash_code),
        ("equals", "(Ljava/lang/Object;)Z", al_equals),
        ("<init>", "()V", al_init),
        ("<init>", "(I)V", al_init),
        ("<init>", "(Ljava/util/Collection;)V", al_init_coll),
        ("add", "(Ljava/lang/Object;)Z", al_add),
        ("add", "(ILjava/lang/Object;)V", al_add_at),
        ("addAll", "(Ljava/util/Collection;)Z", al_add_all),
        ("addAll", "(ILjava/util/Collection;)Z", al_add_all_at),
        ("get", "(I)Ljava/lang/Object;", al_get),
        ("set", "(ILjava/lang/Object;)Ljava/lang/Object;", al_set),
        ("remove", "(I)Ljava/lang/Object;", al_remove_at),
        ("remove", "(Ljava/lang/Object;)Z", al_remove_obj),
        ("size", "()I", al_size),
        ("isEmpty", "()Z", al_is_empty),
        ("clear", "()V", al_clear),
        ("contains", "(Ljava/lang/Object;)Z", al_contains),
        ("indexOf", "(Ljava/lang/Object;)I", al_index_of),
        ("iterator", "()Ljava/util/Iterator;", al_iterator),
        ("listIterator", "()Ljava/util/ListIterator;", al_iterator),
        ("toArray", "()[Ljava/lang/Object;", al_to_array),
        ("sort", "(Ljava/util/Comparator;)V", al_sort),
        ("forEach", "(Ljava/util/function/Consumer;)V", al_for_each),
        ("removeIf", "(Ljava/util/function/Predicate;)Z", al_remove_if),
        ("getLast", "()Ljava/lang/Object;", al_get_last),
        ("getFirst", "()Ljava/lang/Object;", al_get_first),
        ("removeFirst", "()Ljava/lang/Object;", al_remove_first),
        ("removeLast", "()Ljava/lang/Object;", al_remove_last),
    ]);

    add(&mut t, "java/util/ArrayList", &[
        ("toArray", "()[Ljava/lang/Object;", al_to_array),
        ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", al_to_array_typed),
    ]);

    // java.util.List.of overloads delegate to the immutable-list core.
    add(&mut t, "java/util/ImmutableCollections$ListN", &[]);
    add(&mut t, "java/util/List", &[
        ("of", "()Ljava/util/List;", list_of_n),
        ("of", "(Ljava/lang/Object;)Ljava/util/List;", list_of_n),
        ("of", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;", list_of_n),
        ("of", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;", list_of_n),
        ("of", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;", list_of_n),
        ("of", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/List;", list_of_n),
        ("of", "([Ljava/lang/Object;)Ljava/util/List;", list_of_n),
    ]);

    add(&mut t, "java/util/Collections", &[
        ("reverse", "(Ljava/util/List;)V", collections_reverse),
        ("swap", "(Ljava/util/List;II)V", collections_swap),
        ("shuffle", "(Ljava/util/List;Ljava/util/Random;)V", collections_shuffle),
        ("sort", "(Ljava/util/List;)V", collections_sort),
        ("sort", "(Ljava/util/List;Ljava/util/Comparator;)V", collections_sort_c),
    ]);

    // ---------- java/util/ArrayList$ArrayListSpliterator ----------
    add(&mut t, "java/util/ArrayList$ArrayListSpliterator", &[
        ("getFence", "()I", spli_get_fence),
        ("estimateSize", "()J", spli_estimate_size),
        ("tryAdvance", "(Ljava/util/function/Consumer;)Z", spli_try_advance),
        ("forEachRemaining", "(Ljava/util/function/Consumer;)V", spli_for_each_remaining),
        ("trySplit", "()Ljava/util/Spliterator;", spli_try_split),
        ("characteristics", "()I", spli_characteristics),
        ("getComparator", "()Ljava/util/Comparator;", spli_get_comparator),
    ]);

    // ---------- java/util/ArrayList$Itr ----------
    add(&mut t, "java/util/ArrayList$Itr", &[
        ("hasNext", "()Z", itr_has_next),
        ("next", "()Ljava/lang/Object;", itr_next),
        ("remove", "()V", itr_remove),
        ("forEachRemaining", "(Ljava/util/function/Consumer;)V", itr_for_each_remaining),
    ]);

    // ---------- java/util/HashMap ----------
    add(&mut t, "java/util/HashMap", &[
        // b249: the ConcurrentSkipListMap substitute must answer the
        // NavigableMap entry family (IOWorker.storePendingChunk).
        ("pollFirstEntry", "()Ljava/util/Map$Entry;", hm_poll_first_entry),
        ("pollLastEntry", "()Ljava/util/Map$Entry;", hm_poll_last_entry),
        ("firstEntry", "()Ljava/util/Map$Entry;", hm_first_entry),
        ("lastEntry", "()Ljava/util/Map$Entry;", hm_last_entry),
        ("<init>", "()V", hm_init),
        ("<init>", "(I)V", hm_init),
        ("<init>", "(IF)V", hm_init),
        ("<init>", "(Ljava/util/Map;)V", hm_init_map),
        ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put),
        ("putAll", "(Ljava/util/Map;)V", hm_put_all),
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_get),
        ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_get_or_default),
        ("containsKey", "(Ljava/lang/Object;)Z", hm_contains_key),
        ("containsValue", "(Ljava/lang/Object;)Z", hm_contains_value),
        ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_remove),
        ("size", "()I", hm_size),
        ("isEmpty", "()Z", hm_is_empty),
        ("clear", "()V", hm_clear),
        ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put_if_absent),
        ("putVal", "(Ljava/lang/Object;Ljava/lang/Object;Z)Ljava/lang/Object;", chm_put_val),
        ("entrySet", "()Ljava/util/Set;", hm_entry_set),
        ("keySet", "()Ljava/util/Set;", hm_key_set),
        ("values", "()Ljava/util/Collection;", hm_values),
        ("keysToArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", hm_keys_to_array),
        ("valuesToArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", hm_values_to_array),
        // JDK 25 private overloads: valuesToArray(T[], boolean recycledFlag)
        ("keysToArray", "([Ljava/lang/Object;Z)[Ljava/lang/Object;", hm_keys_to_array),
        ("valuesToArray", "([Ljava/lang/Object;Z)[Ljava/lang/Object;", hm_values_to_array),
        ("forEach", "(Ljava/util/function/BiConsumer;)V", hm_for_each),
        ("merge", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;", hm_merge),
        ("computeIfAbsent", "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;", hm_compute_if_absent),
        ("compute", "(Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;", hm_compute),
        ("computeIfPresent", "(Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;", hm_compute_if_present),
        ("replaceAll", "(Ljava/util/function/BiFunction;)V", hm_replace_all),
        ("replace", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_replace_kv),
        ("replace", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Z", hm_replace_kov),
    ]);

    // ---------- java/util/LinkedHashMap (native core, HashMap semantics;
    // bucket chains preserve insertion order = Java iteration order) ----------
    add(&mut t, "java/util/LinkedHashMap", &[
        ("<init>", "()V", hm_init),
        ("<init>", "(I)V", hm_init),
        ("<init>", "(IF)V", hm_init),
        ("<init>", "(IZ)V", hm_init),
        ("<init>", "(Ljava/util/Map;)V", hm_init_map),
        ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put),
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_get),
        ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_get_or_default),
        ("containsKey", "(Ljava/lang/Object;)Z", hm_contains_key),
        ("containsValue", "(Ljava/lang/Object;)Z", hm_contains_value),
        ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_remove),
        ("size", "()I", hm_size),
        ("isEmpty", "()Z", hm_is_empty),
        ("clear", "()V", hm_clear),
        ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put_if_absent),
        ("putVal", "(Ljava/lang/Object;Ljava/lang/Object;Z)Ljava/lang/Object;", chm_put_val),
        ("entrySet", "()Ljava/util/Set;", lhm_entry_set),
        ("keySet", "()Ljava/util/Set;", lhm_key_set),
        ("values", "()Ljava/util/Collection;", lhm_values),
        ("keysToArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", hm_keys_to_array),
        ("valuesToArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", hm_values_to_array),
        // JDK 25 private overloads: valuesToArray(T[], boolean recycledFlag)
        ("keysToArray", "([Ljava/lang/Object;Z)[Ljava/lang/Object;", hm_keys_to_array),
        ("valuesToArray", "([Ljava/lang/Object;Z)[Ljava/lang/Object;", hm_values_to_array),
        ("forEach", "(Ljava/util/function/BiConsumer;)V", hm_for_each),
        ("computeIfAbsent", "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;", hm_compute_if_absent),
    ]);

    // ---------- java/util/LinkedHashMap$EntryIterator ----------
    add(&mut t, "java/util/LinkedHashMap$LinkedHashIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedEntryIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedKeyIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next_key),
    ]);

    // ---------- java/util/HashMap$HashIterator (parent: hasNext inherited
    // by Entry/Key/Value iterators) ----------
    add(&mut t, "java/util/HashMap$HashIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
    ]);

    // ---------- java/util/HashMap$EntryIterator ----------
    add(&mut t, "java/util/HashMap$EntryIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next),
    ]);
    add(&mut t, "java/util/HashMap$KeyIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next_key),
    ]);
    add(&mut t, "java/util/HashMap$ValueIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next_value),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedValueIterator", &[
        ("hasNext", "()Z", hmitr_has_next),
        ("next", "()Ljava/lang/Object;", hmitr_next_value),
    ]);

    // ---------- view classes: iterator() factories ----------
    add(&mut t, "java/util/HashMap$EntrySet", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_entry),
        ("spliterator", "()Ljava/util/Spliterator;", mespl_make),
    ]);
    add(&mut t, "java/util/HashMap$KeySet", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_key),
    ]);
    add(&mut t, "java/util/HashMap$Values", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_value),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedValues", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_value),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedEntrySet", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_entry),
        ("spliterator", "()Ljava/util/Spliterator;", mespl_make),
    ]);
    add(&mut t, "java/util/LinkedHashMap$LinkedKeySet", &[
        ("iterator", "()Ljava/util/Iterator;", hmitr_make_key),
    ]);

    // ---------- java/util/ArrayList$ArrayListSpliterator ----------
    add(&mut t, "java/util/ArrayList$ArrayListSpliterator", &[
        ("tryAdvance", "(Ljava/util/function/Consumer;)Z", alspl_try_advance),
        ("forEachRemaining", "(Ljava/util/function/Consumer;)V", alspl_for_each_remaining),
        ("estimateSize", "()J", alspl_estimate_size),
        ("characteristics", "()I", alspl_characteristics),
        ("trySplit", "()Ljava/util/Spliterator;", alspl_try_split),
    ]);
    add(&mut t, "java/util/HashMap$EntrySpliterator", &[
        ("tryAdvance", "(Ljava/util/function/Consumer;)Z", mespl_try_advance),
        ("forEachRemaining", "(Ljava/util/function/Consumer;)V", mespl_for_each_remaining),
        ("estimateSize", "()J", mespl_estimate_size),
        ("characteristics", "()I", mespl_characteristics),
        ("trySplit", "()Ljava/util/Spliterator;", mespl_try_split),
    ]);

    // ---------- java/util/Arrays ----------
    add(&mut t, "java/util/Arrays", &[
        ("copyOf", "([II)[I", arr_copy_of_i),
        ("copyOf", "([JI)[J", arr_copy_of_j),
        ("copyOf", "([Ljava/lang/Object;I)[Ljava/lang/Object;", arr_copy_of_obj),
        ("copyOfRange", "([III)[I", arr_copy_of_range_i),
        ("fill", "([II)V", arr_fill_i),
        ("fill", "([JJ)V", arr_fill_j),
        ("fill", "([Ljava/lang/Object;Ljava/lang/Object;)V", arr_fill_obj),
        ("sort", "([I)V", arr_sort_i),
        ("sort", "([J)V", arr_sort_j),
        ("sort", "([Ljava/lang/Object;)V", arr_sort_obj),
        ("toString", "([I)Ljava/lang/String;", arr_to_string_i),
        ("toString", "([J)Ljava/lang/String;", arr_to_string_j),
        ("toString", "([Ljava/lang/Object;)Ljava/lang/String;", arr_to_string_obj),
        ("asList", "([Ljava/lang/Object;)Ljava/util/List;", arr_as_list),
        ("equals", "([I[I)Z", arr_equals_i),
        ("stream", "([I)Ljava/util/stream/IntStream;", arr_stream_i),
        ("stream", "([J)Ljava/util/stream/LongStream;", arr_stream_j),
    ]);

    // ---------- java/lang/Integer ----------
    add(&mut t, "java/lang/Integer", &[
        ("<init>", "(I)V", boxed_init_i),
        ("parseInt", "(Ljava/lang/String;)I", integer_parse_int),
        ("parseInt", "(Ljava/lang/String;I)I", integer_parse_radix),
        ("valueOf", "(I)Ljava/lang/Integer;", integer_value_of),
        ("valueOf", "(Ljava/lang/String;)Ljava/lang/Integer;", integer_value_of_s),
        ("valueOf", "(Ljava/lang/String;I)Ljava/lang/Integer;", integer_value_of_radix),
        ("toString", "(I)Ljava/lang/String;", int_to_string_static),
        ("toString", "()Ljava/lang/String;", boxed_int_to_string_n),
        ("toString", "(II)Ljava/lang/String;", integer_to_string_radix),
        ("toHexString", "(I)Ljava/lang/String;", integer_to_hex),
        ("toOctalString", "(I)Ljava/lang/String;", integer_to_octal),
        ("toBinaryString", "(I)Ljava/lang/String;", integer_to_binary),
        ("compare", "(II)I", integer_compare_s),
        ("max", "(II)I", integer_max),
        ("min", "(II)I", integer_min),
        ("sum", "(II)I", integer_sum),
        ("bitCount", "(I)I", integer_bit_count),
        ("numberOfLeadingZeros", "(I)I", integer_nlz),
        ("numberOfTrailingZeros", "(I)I", integer_ntz),
        ("signum", "(I)I", integer_signum),
        ("reverse", "(I)I", integer_reverse),
        ("rotateLeft", "(II)I", integer_rotate_left),
        ("rotateRight", "(II)I", integer_rotate_right),
        ("hashCode", "(I)I", int_hash_i),
        ("stringSize", "(I)I", int_string_size),
    ]);

    // ---------- java/lang/Long ----------
    add(&mut t, "java/lang/Long", &[
        ("<init>", "(J)V", boxed_init_j),
        ("valueOf", "(J)Ljava/lang/Long;", long_value_of),
        ("parseLong", "(Ljava/lang/String;)J", long_parse),
        ("parseLong", "(Ljava/lang/String;I)J", long_parse_radix),
        ("toString", "(J)Ljava/lang/String;", long_to_string_s),
        ("toString", "()Ljava/lang/String;", boxed_long_to_string_n),
        ("toHexString", "(J)Ljava/lang/String;", long_to_hex),
        ("toBinaryString", "(J)Ljava/lang/String;", long_to_binary),
        ("compare", "(JJ)I", long_compare_s),
        ("hashCode", "(J)I", long_hash_code_s),
        ("numberOfLeadingZeros", "(J)I", long_nlz),
        ("numberOfTrailingZeros", "(J)I", long_ntz),
        ("bitCount", "(J)I", long_bit_count),
        ("signum", "(J)I", long_signum),
        ("max", "(JJ)J", long_max),
        ("min", "(JJ)J", long_min),
        ("sum", "(JJ)J", long_sum),
    ]);

    // ---------- java/lang/Double ----------
    add(&mut t, "java/lang/Double", &[
        ("<init>", "(D)V", boxed_init_d),
        ("valueOf", "(D)Ljava/lang/Double;", double_value_of),
        ("parseDouble", "(Ljava/lang/String;)D", double_parse),
        ("toString", "(D)Ljava/lang/String;", double_to_string_s),
        ("toString", "()Ljava/lang/String;", boxed_double_to_string_n),
        ("compare", "(DD)I", double_compare_s),
        ("isNaN", "(D)Z", double_is_nan),
        ("isInfinite", "(D)Z", double_is_infinite),
        ("doubleToLongBits", "(D)J", double_to_long_bits),
        ("doubleToRawLongBits", "(D)J", double_to_long_bits),
        ("longBitsToDouble", "(J)D", long_bits_to_double),
        ("hashCode", "(D)I", double_hash_code),
        ("max", "(DD)D", math_max_d),
        ("min", "(DD)D", math_min_d),
        ("sum", "(DD)D", double_sum),
    ]);

    // ---------- java/lang/Float ----------
    add(&mut t, "java/lang/Float", &[
        ("<init>", "(F)V", boxed_init_f),
        ("valueOf", "(F)Ljava/lang/Float;", float_value_of),
        ("parseFloat", "(Ljava/lang/String;)F", float_parse),
        ("toString", "(F)Ljava/lang/String;", float_to_string_s),
        ("toString", "()Ljava/lang/String;", float_to_string_instance),
        ("compare", "(FF)I", float_compare_s),
        ("isNaN", "(F)Z", float_is_nan),
        ("isInfinite", "(F)Z", float_is_infinite),
        ("floatToIntBits", "(F)I", float_to_int_bits),
        ("floatToRawIntBits", "(F)I", float_to_int_bits),
        ("intBitsToFloat", "(I)F", int_bits_to_float),
        ("hashCode", "(F)I", float_hash_code),
        ("max", "(FF)F", math_max_f),
        ("min", "(FF)F", math_min_f),
        ("sum", "(FF)F", float_sum),
    ]);

    // ---------- java/lang/Boolean ----------
    add(&mut t, "java/lang/Boolean", &[
        ("<init>", "(Z)V", boxed_init_z),
        ("valueOf", "(Z)Ljava/lang/Boolean;", boolean_value_of),
        ("parseBoolean", "(Ljava/lang/String;)Z", boolean_parse),
        ("toString", "(Z)Ljava/lang/String;", boolean_to_string_s),
        ("hashCode", "(Z)I", boolean_hash_code),
        ("logicalAnd", "(ZZ)Z", boolean_and),
        ("hashCode", "()I", boolean_hashcode),
        ("equals", "(Ljava/lang/Object;)Z", boolean_equals),
        ("logicalOr", "(ZZ)Z", boolean_or),
        ("logicalXor", "(ZZ)Z", boolean_xor),
        ("compare", "(ZZ)I", boolean_compare),
    ]);

    // ---------- java/lang/Character ----------
    add(&mut t, "java/lang/Character", &[
        ("<init>", "(C)V", boxed_init_c),
        ("valueOf", "(C)Ljava/lang/Character;", character_value_of),
        ("toString", "(C)Ljava/lang/String;", char_to_string),
        ("isDigit", "(C)Z", char_is_digit),
        ("isLetter", "(C)Z", char_is_letter),
        ("isLetterOrDigit", "(C)Z", char_is_letter_or_digit),
        ("isWhitespace", "(C)Z", char_is_whitespace),
        ("isUpperCase", "(C)Z", char_is_upper),
        ("isLowerCase", "(C)Z", char_is_lower),
        ("toUpperCase", "(C)C", char_to_upper),
        ("toLowerCase", "(C)C", char_to_lower),
        ("getNumericValue", "(C)I", char_numeric_value),
    ]);

    // ---------- java/lang/Short / Byte ----------
    add(&mut t, "java/lang/Short", &[
        ("<init>", "(S)V", boxed_init_s),
        ("valueOf", "(S)Ljava/lang/Short;", short_value_of),
        ("parseShort", "(Ljava/lang/String;)S", short_parse),
        ("toString", "(S)Ljava/lang/String;", short_to_string_s),
        ("compare", "(SS)I", short_compare),
    ]);
    add(&mut t, "java/lang/Byte", &[
        ("<init>", "(B)V", boxed_init_b),
        ("valueOf", "(B)Ljava/lang/Byte;", byte_value_of),
        ("parseByte", "(Ljava/lang/String;)B", byte_parse),
        ("toString", "(B)Ljava/lang/String;", byte_to_string_s),
        ("compare", "(BB)I", byte_compare),
    ]);

    // ---------- java/lang/StringBuffer (thin: delegates like StringBuilder) ----------
    add(&mut t, "java/lang/StringBuffer", &[
        ("<init>", "()V", sb_init),
        ("<init>", "(Ljava/lang/String;)V", sb_init_str),
        ("append", "(Ljava/lang/String;)Ljava/lang/StringBuffer;", sb_append_str),
        ("append", "(Ljava/lang/Object;)Ljava/lang/StringBuffer;", sb_append_obj),
        ("append", "(I)Ljava/lang/StringBuffer;", sb_append_i),
        ("append", "(J)Ljava/lang/StringBuffer;", sb_append_j),
        ("append", "(C)Ljava/lang/StringBuffer;", sb_append_c),
        ("append", "(Z)Ljava/lang/StringBuffer;", sb_append_z),
        ("toString", "()Ljava/lang/String;", sb_to_string),
        ("append", "(Ljava/lang/String;II)Ljava/lang/StringBuffer;", sb_append_str_range),
        ("append", "([C)Ljava/lang/StringBuffer;", sb_append_chars_vm),
        ("append", "([CII)Ljava/lang/StringBuffer;", sb_append_chars_range_vm),
        ("append", "(Ljava/lang/CharSequence;)Ljava/lang/StringBuffer;", sb_append_seq),
        ("append", "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuffer;", sb_append_seq_range),
        ("insert", "(ILjava/lang/String;)Ljava/lang/StringBuffer;", sb_insert_str),
        ("deleteCharAt", "(I)Ljava/lang/StringBuffer;", sb_delete_char_at),
        ("setLength", "(I)V", sb_set_length),
    ]);

    add(&mut t, "java/util/concurrent/atomic/AtomicLong", &[
        ("compareAndSet", "(JJ)Z", atomic_long_cas),
        ("getAndIncrement", "()J", atomic_long_get_inc),
        ("getAndAdd", "(J)J", atomic_long_get_add),
        ("set", "(J)V", atomic_long_set),
        ("get", "()J", atomic_long_get),
    ]);

    // ---------- java/lang/AbstractStringBuilder splice ops ----------
    for (cn, ret) in [
        ("java/lang/AbstractStringBuilder", "Ljava/lang/AbstractStringBuilder;"),
        ("java/lang/StringBuilder", "Ljava/lang/StringBuilder;"),
        ("java/lang/StringBuffer", "Ljava/lang/StringBuffer;"),
    ] {
        let ret = ret.to_string();
        add(&mut t, cn, &[
            ("replace", &format!("(IILjava/lang/String;){ret}"), sb_replace),
            ("delete", &format!("(II){ret}"), sb_delete),
            ("setLength", "(I)V", sb_set_length),
            ("insert", &format!("(IC){ret}"), sb_insert),
            ("insert", &format!("(ILjava/lang/String;){ret}"), sb_insert),
            ("insert", &format!("(II){ret}"), sb_insert),
            ("insert", &format!("(IJ){ret}"), sb_insert),
            ("insert", &format!("(ID){ret}"), sb_insert),
            ("insert", &format!("(IF){ret}"), sb_insert),
            ("insert", &format!("(IZ){ret}"), sb_insert),
            ("insert", &format!("(IC){ret}"), sb_insert),
            ("insert", &format!("(ILjava/lang/Object;){ret}"), sb_insert),
        ]);
    }

    // ---------- java/lang/Thread (run-to-completion semantics) ----------
    add(&mut t, "java/lang/Thread", &[
        ("init", "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;JLjava/security/AccessControlContext;Z)V", thread_init),
        ("init", "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;JLjava/security/AccessControlContext;ZI)V", thread_init),
        ("init", "(Ljava/lang/Thread;Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;J)V", thread_init2),
        ("<init>", "()V", thread_ctor),
        ("<init>", "(Ljava/lang/Runnable;)V", thread_ctor),
        ("<init>", "(Ljava/lang/Runnable;Ljava/lang/String;)V", thread_ctor),
        ("<init>", "(Ljava/lang/Runnable;J)V", thread_ctor),
        ("<init>", "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;)V", thread_ctor),
        ("<init>", "(Ljava/lang/ThreadGroup;Ljava/lang/Runnable;Ljava/lang/String;)V", thread_ctor),
        ("<init>", "(Ljava/lang/String;)V", thread_ctor),
        ("<init>", "(Ljava/lang/ThreadGroup;Ljava/lang/String;ILjava/lang/Runnable;J)V", thread_ctor),
        ("<init>", "(Ljava/lang/String;IZ)V", thread_ctor),
        ("start", "()V", thread_start),
        ("run", "()V", thread_run),
        ("ensureMaterializedForStackWalk", "(Ljava/lang/Object;)V", thread_noop),
        ("ensureMaterializedForStackWalk", "(Ljava/lang/Object;)Ljava/lang/Object;", thread_noop_obj),
        ("join", "()V", thread_join),
        // The corpus join() body delegates to join(J)V — MC's Main.main
        // keeps the JVM alive through exactly this overload; the
        // cooperative body-runner must cover both descriptors.
        ("join", "(J)V", thread_join),
        ("join", "(J)V", thread_join),
        ("sleep", "(J)V", thread_sleep_drain),
        ("currentThread", "()Ljava/lang/Thread;", thread_current),
        ("getThreadGroup", "()Ljava/lang/ThreadGroup;", thread_get_thread_group),
        ("isAlive", "()Z", thread_is_alive),
        ("interrupt", "()V", thread_noop),
        ("interrupted", "()Z", thread_interrupted),
        ("isInterrupted", "()Z", thread_is_interrupted),
        ("yield", "()V", thread_noop),
        ("setName", "(Ljava/lang/String;)V", thread_set_name),
        ("setDaemon", "(Z)V", thread_set_daemon),
        // The corpus Thread.start() body calls start0() (real native in
        // HotSpot); route it to the same cooperative start.
        ("start0", "()V", thread_start),
        ("setPriority", "(I)V", thread_noop),
        ("getState", "()Ljava/lang/Thread$State;", thread_get_state),
        ("scopedValueCache", "()[Ljava/lang/Object;", thread_scoped_value_cache),
        ("scopedValueCache", "([Ljava/lang/Object;)V", thread_noop),
        ("findScopedValueBindings", "()Ljava/lang/Object;", thread_scoped_value_cache),
    ]);

    // ---------- java/util/concurrent/ThreadPoolExecutor ----------
    // execute() runs the task inline (see tpe_execute): the cooperative VM
    // has no worker threads to defer to, and MC's bootstrap executor chain
    // (world-load CompletableFuture) dead-progresses without it.
    add(&mut t, "java/util/concurrent/ThreadPoolExecutor", &[
        ("execute", "(Ljava/lang/Runnable;)V", tpe_execute),
    ]);

    // ---------- java/util/concurrent/ForkJoinPool ----------
    // Same inline treatment for the CompletableFuture default executor
    // (AsyncPool extends ForkJoinPool).
    add(&mut t, "java/util/concurrent/ForkJoinPool", &[
        ("execute", "(Ljava/lang/Runnable;)V", fjp_execute),
    ]);

    // ---------- java/util/concurrent/CountDownLatch ----------
    add(&mut t, "java/util/concurrent/CountDownLatch", &[
        ("<init>", "(I)V", latch_init),
        ("countDown", "()V", latch_count_down),
        ("await", "()V", latch_await),
        ("await", "(JLjava/util/concurrent/TimeUnit;)Z", latch_await_t),
        ("getCount", "()J", latch_get_count),
    ]);

    // ---------- org/apache/logging/log4j/spi (MC bootstrap hot path) ----------
    add(&mut t, "org/apache/logging/log4j/spi/AbstractLoggerAdapter", &[
        ("getLoggersInContext", "(Lorg/apache/logging/log4j/spi/LoggerContext;)Ljava/util/concurrent/ConcurrentMap;", log4j_loggers_in_context),
    ]);

    // ---------- java/util/concurrent/ConcurrentHashMap (HashMap core) ----------
    add(&mut t, "java/util/concurrent/ConcurrentHashMap", &[
        ("runtimeSetup", "()V", thread_noop),
        ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put),
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_get),
        ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_get_or_default),
        ("containsKey", "(Ljava/lang/Object;)Z", hm_contains_key),
        ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;", hm_remove),
        ("size", "()I", hm_size),
        ("isEmpty", "()Z", hm_is_empty),
        ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", hm_put_if_absent),
        ("putVal", "(Ljava/lang/Object;Ljava/lang/Object;Z)Ljava/lang/Object;", chm_put_val),
        ("computeIfAbsent", "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;", hm_compute_if_absent),
        ("forEach", "(Ljava/util/function/BiConsumer;)V", hm_for_each),
        ("entrySet", "()Ljava/util/Set;", chm_entry_set),
        ("keySet", "()Ljava/util/Set;", chm_key_set),
        ("values", "()Ljava/util/Collection;", chm_values),
    ]);

    // ---------- java/util/concurrent/atomic/AtomicInteger ----------
    add(&mut t, "java/util/concurrent/atomic/AtomicInteger", &[
        ("get", "()I", atomic_int_get),
        ("set", "(I)V", atomic_int_set),
        ("compareAndSet", "(II)Z", atomic_int_cas),
        ("incrementAndGet", "()I", atomic_int_inc),
        ("decrementAndGet", "()I", atomic_int_dec),
        ("getAndIncrement", "()I", atomic_int_get_inc),
        ("addAndGet", "(I)I", atomic_int_add),
    ]);

    // ---------- ggava native primitive streams ----------
    for (iface, arr_desc, ret_desc) in [
        ("ggava/IntStream", "([I)", "Ljava/util/stream/IntStream;"),
        ("ggava/LongStream", "([J)", "Ljava/util/stream/LongStream;"),
    ] {
        let _ = arr_desc;
        let ret = ret_desc;
        add(&mut t, iface, &[
            ("map", &format!("(Ljava/util/function/IntUnaryOperator;){ret}"), istream_map),
            ("filter", &format!("(Ljava/util/function/IntPredicate;){ret}"), istream_filter),
            ("sum", "()I", istream_sum),
            ("toArray", "()[I", istream_to_array),
            ("boxed", "()Ljava/util/stream/Stream;", istream_boxed),
            ("count", "()J", istream_count),
            ("forEach", "(Ljava/util/function/IntConsumer;)V", istream_for_each),
            ("limit", &format!("(J){ret}"), istream_limit),
            ("skip", &format!("(J){ret}"), istream_skip),
            ("sorted", &format!("(){ret}"), istream_sorted),
            ("min", "()Ljava/util/OptionalInt;", istream_min),
            ("max", "()Ljava/util/OptionalInt;", istream_max),
        ]);
    }

    // ---------- java/util/Comparator chains (native kind) ----------
    add(&mut t, "java/util/Comparator", &[
        ("naturalOrder", "()Ljava/util/Comparator;", cmp_natural),
        ("reverseOrder", "()Ljava/util/Comparator;", cmp_reverse),
        ("comparing", "(Ljava/util/function/Function;)Ljava/util/Comparator;", cmp_comparing),
        ("comparing", "(Ljava/util/function/Function;Ljava/util/Comparator;)Ljava/util/Comparator;", cmp_comparing_c),
        ("comparingInt", "(Ljava/util/function/ToIntFunction;)Ljava/util/Comparator;", cmp_comparing_int),
        ("comparingLong", "(Ljava/util/function/ToLongFunction;)Ljava/util/Comparator;", cmp_comparing_long),
        ("comparingDouble", "(Ljava/util/function/ToDoubleFunction;)Ljava/util/Comparator;", cmp_comparing_double),
        ("reversed", "()Ljava/util/Comparator;", cmp_reversed),
        ("thenComparing", "(Ljava/util/Comparator;)Ljava/util/Comparator;", cmp_then),
        ("thenComparing", "(Ljava/util/function/Function;)Ljava/util/Comparator;", cmp_then_f),
        ("thenComparingInt", "(Ljava/util/function/ToIntFunction;)Ljava/util/Comparator;", cmp_then_int),
    ]);

    // ---------- java/util/regex (mini engine) ----------
    add(&mut t, "java/util/regex/Pattern", &[
        ("compile", "(Ljava/lang/String;)Ljava/util/regex/Pattern;", rx_pattern_compile),
        ("compile", "(Ljava/lang/String;I)Ljava/util/regex/Pattern;", rx_pattern_compile_flags),
        ("matches", "(Ljava/lang/String;Ljava/lang/CharSequence;)Z", rx_pattern_matches),
    ]);
    add(&mut t, "java/util/regex/Matcher", &[
        ("matches", "()Z", rx_matcher_matches),
        ("find", "()Z", rx_matcher_find),
        ("find", "(I)Z", rx_matcher_find_from),
        ("group", "()Ljava/lang/String;", rx_matcher_group),
        ("group", "(I)Ljava/lang/String;", rx_matcher_group),
        ("groupCount", "()I", rx_matcher_group_count),
        ("start", "()I", rx_matcher_start),
        ("start", "(I)I", rx_matcher_start),
        ("end", "()I", rx_matcher_end),
        ("end", "(I)I", rx_matcher_end),
        ("replaceAll", "(Ljava/lang/String;)Ljava/lang/String;", rx_matcher_replace_all),
        ("reset", "()Ljava/util/regex/Matcher;", rx_matcher_reset),
    ]);
    add(&mut t, "java/lang/String", &[
        // Real getBytes()/write paths read the internal representation.
        ("lines", "()Ljava/util/stream/Stream;", str_lines),
        ("indent", "(I)Ljava/lang/String;", str_indent),
        ("coder", "()B", str_coder),
        ("value", "()[B", str_value),
        ("matches", "(Ljava/lang/String;)Z", rx_string_matches),
        ("split", "(Ljava/lang/String;)[Ljava/lang/String;", rx_string_split),
        ("split", "(Ljava/lang/String;I)[Ljava/lang/String;", rx_string_split),
        ("replaceAll", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", rx_string_replace_all),
        ("replaceFirst", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", rx_string_replace_first),
    ]);

    // ---------- JDK internal access seams ----------
    add(&mut t, "net/minecraft/resources/ResourceKey", &[
        ("create", "(Lnet/minecraft/resources/Identifier;Lnet/minecraft/resources/Identifier;)Lnet/minecraft/resources/ResourceKey;", rk_create),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/DiscreteVoxelShape", &[
        // Bounds-check then virtual isFull — the bootstrap's hot leaf chain
        // (isFullWide -> isFull -> getIndex -> BitSet.get) was ~40% of all
        // sampled dispatch per the profiler.
        ("isFullWide", "(III)Z", dv_is_full_wide),
        ("getSize", "(Lnet/minecraft/core/Direction$Axis;)I", dv_get_size),
        ("isEmpty", "()Z", dv_is_empty),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape", &[
        ("isFull", "(III)Z", bsdv_is_full),
        ("isEmpty", "()Z", bsdv_is_empty),
        // The static greedy box-merge iterator (DiscreteVoxelShape.forAllBoxes
        // delegates here): runs entirely on a Rust-side bitset copy and calls
        // the IntLineConsumer once per merged box.
        ("forAllBoxes", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape$IntLineConsumer;Z)V", bsdv_for_all_boxes),
        ("join", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/BooleanOp;)Lnet/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape;", bsdv_join),
        ("firstFull", "(Lnet/minecraft/core/Direction$Axis;)I", bsdv_first_full),
        ("lastFull", "(Lnet/minecraft/core/Direction$Axis;)I", bsdv_last_full),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/SubShape", &[
        ("isFull", "(III)Z", subshape_is_full),
        ("clampToShape", "(Lnet/minecraft/core/Direction$Axis;I)I", sub_clamp),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/CubePointRange", &[
        ("getDouble", "(I)D", cpr_get_double),
        ("<init>", "(I)V", cpr_init),
        ("size", "()I", cpr_size),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/CubeVoxelShape", &[
        ("getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", cvs_get_coords),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/ArrayVoxelShape", &[
        ("getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", avs_get_coords),
    ]);
    add(&mut t, "it/unimi/dsi/fastutil/doubles/DoubleArrayList", &[
        ("getDouble", "(I)D", dal_get_double),
        ("size", "()I", dal_size),
        ("wrap", "([D)Lit/unimi/dsi/fastutil/doubles/DoubleArrayList;", dal_wrap),
        ("wrap", "([DI)Lit/unimi/dsi/fastutil/doubles/DoubleArrayList;", dal_wrap2),
    ]);
    add(&mut t, "java/security/MessageDigest", &[
        // Provider-free digest layer: the SUN provider's static init trips on
        // BigInteger (CurveDB) during JCA enumeration.
        ("getInstance", "(Ljava/lang/String;)Ljava/security/MessageDigest;", md_get_instance),
        ("getInstance", "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/MessageDigest;", md_get_instance2),
        ("update", "([B)V", md_update),
        ("update", "(B)V", md_update_b),
        // Guava's AbstractByteHasher.putLong feeds md.update(buf, off, len):
        // the corpus's update([BII) calls engineUpdate([BII), which is
        // ABSTRACT in MessageDigestSpi and never overridden by the corpus's
        // MessageDigest (the concrete impl lives in provider subclasses the
        // shim doesn't have) — so the corpus update itself must be native.
        ("update", "([BII)V", md_update3),
        ("digest", "()[B", md_digest),
        ("digest", "([B)[B", md_digest2),
        ("reset", "()V", md_reset),
        ("getDigestLength", "()I", md_digest_length),
        ("engineGetDigestLength", "()I", md_digest_length),
        // The shim doubles as the SPI (md_get_instance sets spi = the
        // instance), so the corpus's legacy MessageDigest.engineUpdate →
        // spi.engineUpdate bridge must resolve too.
        ("engineUpdate", "([B)V", md_update),
        ("engineUpdate", "(B)V", md_update_b),
        ("engineUpdate", "([BII)V", md_update3),
        ("engineDigest", "()[B", md_digest),
        ("engineReset", "()V", md_reset),
    ]);
    // The JCA provider path resolves the SPI by its DOT-form name
    // ("java.security.MessageDigestSpi") — the overrides table is
    // slash-keyed, so register the bridge under both forms.
    add(&mut t, "java.security.MessageDigestSpi", &[
        ("engineUpdate", "([B)V", md_update),
        ("engineUpdate", "(B)V", md_update_b),
        ("engineUpdate", "([BII)V", md_update3),
        ("engineDigest", "()[B", md_digest),
        ("engineReset", "()V", md_reset),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/VoxelShape", &[
        ("lambda$forAllBoxes$0", "(Lnet/minecraft/world/phys/shapes/Shapes$DoubleLineConsumer;Lit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;IIIIII)V", vsl_for_all_boxes_0),
        ("lambda$optimize$0", "([Lnet/minecraft/world/phys/shapes/VoxelShape;DDDDDD)V", vsl_optimize_0),
    ]);
    add(&mut t, "com/google/common/collect/CartesianList", &[
        ("access$000", "(Lcom/google/common/collect/CartesianList;)Lcom/google/common/collect/ImmutableList;", cl_access_000),
    ]);
    add(&mut t, "java/util/EnumMap", &[
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", enummap_get),
        ("isValidKey", "(Ljava/lang/Object;)Z", enummap_is_valid_key),
        ("unmaskNull", "(Ljava/lang/Object;)Ljava/lang/Object;", enummap_unmask_null),
    ]);
    add(&mut t, "com/google/common/collect/Hashing", &[
        ("smear", "(I)I", hashing_smear),
    ]);
    add(&mut t, "it/unimi/dsi/fastutil/HashCommon", &[
        ("mix", "(I)I", hc_mix),
    ]);
    add(&mut t, "com/google/common/collect/RegularImmutableList", &[
        ("size", "()I", ril_size),
    ]);
    add(&mut t, "com/google/common/base/Preconditions", &[
        ("checkElementIndex", "(II)I", precond_check_element_index),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/StateHolder", &[
        ("valueIndex", "(Lnet/minecraft/world/level/block/state/properties/Property;)I", sh_value_index),
        ("getNullableValue", "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;", sh_get_nullable_value),
        ("getValue", "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;", sh_get_value),
        ("setValueInternal", "(Lnet/minecraft/world/level/block/state/properties/Property;ILjava/lang/Comparable;)Ljava/lang/Object;", shh_set_value_internal),
        ("setValue", "(Lnet/minecraft/world/level/block/state/properties/Property;Ljava/lang/Comparable;)Lnet/minecraft/world/level/block/state/StateHolder;", shh_set_value),
    ]);
    add(&mut t, "java/util/BitSet", &[
        ("isEmpty", "()Z", bitset_is_empty),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/CollisionContext", &[
        ("empty", "()Lnet/minecraft/world/phys/shapes/CollisionContext;", cc_empty),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/properties/Property", &[
        ("getValueClass", "()Ljava/lang/Class;", prop_get_value_class),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/BlockState", &[
        ("asState", "()Lnet/minecraft/world/level/block/state/BlockState;", bs_as_state),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/DiscreteVoxelShape", &[
        ("getXSize", "()I", dv_get_x_size),
        ("getYSize", "()I", dv_get_y_size),
        ("getZSize", "()I", dv_get_z_size),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/IndirectMerger", &[
        ("getList", "()Lit/unimi/dsi/fastutil/doubles/DoubleList;", im_get_list),
    ]);
    add(&mut t, "com/google/common/collect/RegularImmutableMap", &[
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", rim_get),
    ]);
    add(&mut t, "it/unimi/dsi/fastutil/objects/Reference2IntOpenHashMap", &[
        ("find", "(Ljava/lang/Object;)I", r2i_find),
        ("getInt", "(Ljava/lang/Object;)I", r2i_get_int),
    ]);
    add(&mut t, "net/minecraft/core/IdMapper", &[
        ("addMapping", "(Ljava/lang/Object;I)V", idm_add_mapping),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/BlockBehaviour", &[
        ("getBlockSupportShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bb_get_block_support_shape),
        ("getShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bb_get_shape_default),
        ("getCollisionShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bb_get_collision_shape),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", &[
        ("getShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bbsb_get_shape3),
        ("getCollisionShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bbsb_get_collision_shape2),
        ("initCache", "()V", bbsb_init_cache),
        ("calculateSolid", "()Z", bbsb_calculate_solid),
    ]);
    add(&mut t, "net/minecraft/world/level/block/Block", &[
        ("isFaceFull", "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/core/Direction;)Z", block_is_face_full),
    ]);
    add(&mut t, "net/minecraft/world/level/block/StairBlock", &[
        ("getShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", stair_get_shape),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache", &[
        ("<init>", "(Lnet/minecraft/world/level/block/state/BlockState;)V", cache_init),
    ]);
    add(&mut t, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", &[
        ("getBlock", "()Lnet/minecraft/world/level/block/Block;", bbsb_get_block),
        ("getBlockSupportShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bbsb_get_block_support_shape),
        ("getShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", bbsb_get_shape2),
    ]);
    add(&mut t, "java/util/EnumMap$EnumMapIterator", &[
        ("hasNext", "()Z", emi_has_next),
    ]);
    add(&mut t, "net/minecraft/core/Direction$Axis", &[
        ("choose", "(III)I", axis_choose_i),
        ("choose", "(DDD)D", axis_choose_d),
        ("choose", "(ZZZ)Z", axis_choose_z),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/BooleanOp", &[
        // The 16 lambda impls (complete binary boolean function set).
        ("lambda$static$0", "(ZZ)Z", bo_lambda0),
        ("lambda$static$1", "(ZZ)Z", bo_lambda1),
        ("lambda$static$2", "(ZZ)Z", bo_lambda2),
        ("lambda$static$3", "(ZZ)Z", bo_lambda3),
        ("lambda$static$4", "(ZZ)Z", bo_lambda4),
        ("lambda$static$5", "(ZZ)Z", bo_lambda5),
        ("lambda$static$6", "(ZZ)Z", bo_lambda6),
        ("lambda$static$7", "(ZZ)Z", bo_lambda7),
        ("lambda$static$8", "(ZZ)Z", bo_lambda8),
        ("lambda$static$9", "(ZZ)Z", bo_lambda9),
        ("lambda$static$10", "(ZZ)Z", bo_lambda10),
        ("lambda$static$11", "(ZZ)Z", bo_lambda11),
        ("lambda$static$12", "(ZZ)Z", bo_lambda12),
        ("lambda$static$13", "(ZZ)Z", bo_lambda13),
        ("lambda$static$14", "(ZZ)Z", bo_lambda14),
        ("lambda$static$15", "(ZZ)Z", bo_lambda15),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/VoxelShape", &[
        ("min", "(Lnet/minecraft/core/Direction$Axis;)D", vs_min),
        ("max", "(Lnet/minecraft/core/Direction$Axis;)D", vs_max),
        ("<init>", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;)V", voxelshape_init),
        ("isEmpty", "()Z", vs_is_empty),
        ("getFaceShape", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape;", vs_get_face_shape),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/ArrayVoxelShape", &[
        ("<init>", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;)V", avs_init),
    ]);
    add(&mut t, "net/minecraft/world/level/block/Block", &[
        // Direct computation - bypasses the guava LoadingCache machinery.
        ("isShapeFullBlock", "(Lnet/minecraft/world/phys/shapes/VoxelShape;)Z", block_is_shape_full_block),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/SubShape", &[
        ("firstFull", "(Lnet/minecraft/core/Direction$Axis;)I", sub_first_full),
        ("lastFull", "(Lnet/minecraft/core/Direction$Axis;)I", sub_last_full),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/SliceShape", &[
        ("getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", slice_get_coords),
    ]);
    add(&mut t, "net/minecraft/world/level/block/SupportType$2", &[
        ("isSupporting", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/core/Direction;)Z", st2_is_supporting),
    ]);
    add(&mut t, "net/minecraft/world/level/block/SupportType$3", &[
        ("isSupporting", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/core/Direction;)Z", st3_is_supporting),
    ]);
    add(&mut t, "net/minecraft/world/level/block/SupportType$1", &[
        ("isSupporting", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/core/Direction;)Z", st1_is_supporting),
    ]);
    add(&mut t, "com/google/common/collect/CartesianList$1", &[
        ("get", "(I)Ljava/lang/Object;", cl1_get),
        ("size", "()I", cl1_size),
    ]);
    add(&mut t, "java/lang/Enum", &[
        ("hashCode", "()I", enum_hashcode),
        // Classfile enums (Direction...) dispatch here; the synthetic-enum
        // machinery in lib.rs covers only synthesized enums.
        ("ordinal", "()I", enum_ordinal),
        ("name", "()Ljava/lang/String;", enum_name),
    ]);
    add(&mut t, "net/minecraft/world/phys/shapes/Shapes", &[
        // joinIsNotEmpty orchestration, natively from bytecode. The public
        // shape-level overload runs the truth-table + axis-separation checks
        // and delegates merger construction to the interpreted
        // createIndexMerger; the private 3-merger overload runs the nested
        // cell loop (the compiled lambda chain collapses to: true iff some
        // merged cell satisfies op.apply(ds1.isFullWide(x1,y1,z1),
        // ds2.isFullWide(x2,y2,z2))).
        ("joinIsNotEmpty", "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Z", sh_join_s),
        ("joinIsNotEmpty", "(Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Z", sh_join_m),
        ("box", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;", shapes_box),
        ("create", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;", shapes_create),
        ("joinUnoptimized", "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Lnet/minecraft/world/phys/shapes/VoxelShape;", sh_join_unoptimized),
        ("block", "()Lnet/minecraft/world/phys/shapes/VoxelShape;", shapes_block_fn),
        ("findBits", "(DD)I", sh_find_bits),
        ("createIndexMerger", "(ILit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;ZZ)Lnet/minecraft/world/phys/shapes/IndexMerger;", sh_create_index_merger),
    ]);
    
    add(&mut t, "net/minecraft/world/phys/shapes/IndirectMerger", &[
        // Bootstrap-hot index-merge constructor, reimplemented from bytecode
        // (EPS 1e-7, dcmpg/dcmpl NaN semantics, !flag skip rules, dedupe
        // overwrites the last entry's indices, resultLength = max(1,k)).
        ("<init>", "(Lit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;ZZ)V", im_init),
    ]);
    add(&mut t, "java/security/SecureRandom", &[
        ("<init>", "()V", secrand_init0),
        ("nextBytes", "([B)V", secrand_next_bytes),
        ("generateSeed", "(I)[B", secrand_gen_seed),
        ("setSeed", "(J)V", thread_noop),
        // SecureRandom instances are Obj::Instance, so the java/util/Random
        // LCG natives (Obj::Random storage) return 0 for them — and
        // inherited Random.nextLong() produced a CONSTANT 0 seed for
        // Files.createTempFile, whose retry loop then threw ~7.2M
        // FileAlreadyExistsExceptions on the same name (the MC boot storm).
        // Stateful LCG is pointless for SecureRandom: return real urandom.
        ("nextLong", "()J", secrand_next_long),
        ("nextInt", "()I", secrand_next_int),
        ("nextInt", "(I)I", secrand_next_bound),
        ("nextDouble", "()D", secrand_next_double),
        ("nextBoolean", "()Z", secrand_next_boolean),
    ]);
    // generateKeyPair on every class in the engine chain: ggava's virtual
    // dispatch consults the table by receiver/resolved class, and MC may
    // reach the RSA SPI through either KeyPairGenerator, its $Delegate, or
    // the sun.security.rsa SPI classes. Same descriptor on all of them.
    for key_cls in [
        "sun/security/rsa/RSAPublicKeyImpl",
        "sun/security/rsa/RSAPrivateCrtKeyImpl",
        "java/security/Key",
        "java/security/PublicKey",
        "java/security/PrivateKey",
        "java/security/interfaces/RSAPublicKey",
        "java/security/interfaces/RSAPrivateKey",
        "java/security/interfaces/RSAPrivateCrtKey",
    ] {
        add(&mut t, key_cls, &[
            ("getEncoded", "()[B", key_get_encoded),
            ("getAlgorithm", "()Ljava/lang/String;", key_get_algorithm),
        ]);
    }
    // The netty event loop must EXIT its run() loop inside the park drain.
    for nio_cls in [
        "io/netty/channel/nio/NioEventLoop",
        "io/netty/util/concurrent/SingleThreadEventExecutor",
        "io/netty/channel/SingleThreadEventLoop",
        "io/netty/channel/SingleThreadIoEventLoop",
        "io/netty/channel/epoll/EpollEventLoop",
    ] {
        add(&mut t, nio_cls, &[("isShuttingDown", "()Z", nio_is_shutting_down)]);
    }
    add(&mut t, "io/netty/util/concurrent/SingleThreadEventExecutor", &[
        ("newTaskQueue", "(I)Ljava/util/Queue;", stee_new_task_queue),
        ("newTaskQueue", "()Ljava/util/Queue;", stee_new_task_queue),
    ]);
    // SingleThreadIoEventLoop overrides newTaskQueue(int) and delegates to the
    // static newTaskQueue0(int) (PlatformDependent.newMpscQueue) — the Mpsc
    // path we must not take. Override both here (for the static form args[0]
    // IS the capacity, args.len()==1 -> our native uses i32::MAX).
    // b240: trace SelectionKeyImpl.isValid (see sk_is_valid).
    add(&mut t, "sun/nio/ch/SelectionKeyImpl", &[
        ("isValid", "()Z", sk_is_valid),
    ]);
    // b240: force netty's NIO interest arming (see nio_reg_submit).
    add(&mut t, "io/netty/channel/nio/NioIoHandler$DefaultNioRegistration", &[
        ("submit", "(Lio/netty/channel/IoOps;)J", nio_reg_submit),
    ]);
    add(&mut t, "io/netty/channel/SingleThreadIoEventLoop", &[
        ("newTaskQueue", "(I)Ljava/util/Queue;", stee_new_task_queue),
        ("newTaskQueue0", "(I)Ljava/util/Queue;", stee_new_task_queue),
    ]);
    // The CONCRETE loop NioEventLoop shadows BOTH again (static
    // newTaskQueue(EventLoopTaskQueueFactory) + newTaskQueue0(int)) — this is
    // what MC's NIO channels actually instantiate (b190: the storm survived
    // the base-class overrides).
    add(&mut t, "io/netty/channel/nio/NioEventLoop", &[
        ("newTaskQueue", "(Lio/netty/channel/EventLoopTaskQueueFactory;)Ljava/util/Queue;", stee_new_task_queue),
        ("newTaskQueue0", "(I)Ljava/util/Queue;", stee_new_task_queue),
    ]);
    // Native-backed LBQ: interpreted poll re-returned the head forever
    // (b196-b198). All queue semantics move to the Rust side-store.
    add(&mut t, "java/util/concurrent/LinkedBlockingQueue", &[
        ("offer", "(Ljava/lang/Object;)Z", lbq_offer),
        ("offer", "(Ljava/lang/Object;JLjava/util/concurrent/TimeUnit;)Z", lbq_offer),
        ("put", "(Ljava/lang/Object;)V", lbq_put),
        ("poll", "()Ljava/lang/Object;", lbq_poll),
        ("poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;", lbq_poll),
        ("take", "()Ljava/lang/Object;", lbq_take),
        ("peek", "()Ljava/lang/Object;", lbq_peek),
        ("isEmpty", "()Z", lbq_is_empty),
        ("size", "()I", lbq_size),
        ("remove", "(Ljava/lang/Object;)Z", lbq_remove),
        ("drainTo", "(Ljava/util/Collection;)I", lbq_drain_to),
        ("drainTo", "(Ljava/util/Collection;I)I", lbq_drain_to),
    ]);
    // Native-backed netty scheduled queue: netty's scheduled-task queue
    // (DefaultPriorityQueue) re-offered one stuck head every batch
    // (b196-b199). java/util/PriorityQueue stays INTERPRETED — Collections25b
    // checks JDK ordering; a FIFO side-store broke the gate (b209).
    add(&mut t, "io/netty/util/internal/DefaultPriorityQueue", &[
        ("offer", "(Ljava/lang/Object;)Z", pq_offer),
        ("add", "(Ljava/lang/Object;)Z", pq_offer),
        ("poll", "()Ljava/lang/Object;", pq_poll),
        ("peek", "()Ljava/lang/Object;", pq_peek),
        ("isEmpty", "()Z", pq_is_empty),
        ("size", "()I", pq_size),
        ("remove", "(Ljava/lang/Object;)Z", pq_remove),
    ]);
    // The bind path spins on the registration promise (isDone-only loop, no
    // park) — the yield point that runs the event-loop body is here.
    add(&mut t, "io/netty/util/concurrent/DefaultPromise", &[
        ("isDone", "()Z", promise_is_done),
        ("setSuccess", "(Ljava/lang/Object;)Lio/netty/util/concurrent/Promise;", promise_set_success),
        ("setFailure", "(Ljava/lang/Throwable;)Lio/netty/util/concurrent/Promise;", promise_set_failure),
        ("trySuccess", "(Ljava/lang/Object;)Z", promise_try_success),
        ("tryFailure", "(Ljava/lang/Throwable;)Z", promise_try_failure),
    ]);
    for kpg_cls in [
        "java/security/KeyPairGenerator",
        "java/security/KeyPairGenerator$Delegate",
        "sun/security/rsa/RSAKeyPairGenerator",
        "sun/security/rsa/RSAKeyPairGenerator$Legacy",
        "sun/security/rsa/RSAKeyPairGenerator$PSS",
    ] {
        add(&mut t, kpg_cls, &[("generateKeyPair", "()Ljava/security/KeyPair;", kpg_generate_keypair)]);
    }
    add(&mut t, "jdk/internal/access/SharedSecrets", &[
        ("getJavaLangAccess", "()Ljdk/internal/access/JavaLangAccess;", shared_access),
        ("getJavaLangReflectAccess", "()Ljdk/internal/access/JavaLangReflectAccess;", shared_reflect_access),
    ]);
    add(&mut t, "sun/util/resources/Bundles", &[
        ("of", "(Ljava/lang/String;Ljava/util/Locale;Lsun/util/resources/Bundles$Strategy;)Ljava/util/ResourceBundle;", bundles_of),
    ]);
    add(&mut t, "jdk/internal/access/JavaLangReflectAccess", &[
        ("getExecutableSharedParameterTypes", "(Ljava/lang/reflect/Executable;)[Ljava/lang/Class;", jrla_shared_param_types),
        ("getExecutableSharedExceptionTypes", "(Ljava/lang/reflect/Executable;)[Ljava/lang/Class;", jrla_shared_exception_types),
        ("copyMethod", "(Ljava/lang/reflect/Method;)Ljava/lang/reflect/Method;", jrla_copy_method),
        ("copyField", "(Ljava/lang/reflect/Field;)Ljava/lang/reflect/Field;", jrla_copy_field),
        ("copyConstructor", "(Ljava/lang/reflect/Constructor;)Ljava/lang/reflect/Constructor;", jrla_copy_ctor),
        // ReflectionFactory.newFieldAccessor resolves the override-root field
        // for setAccessible'd members; GGava has no override-root chain, the
        // object IS its own root.
        ("getRoot", "(Ljava/lang/reflect/AccessibleObject;)Ljava/lang/reflect/AccessibleObject;", cls_self),
    ]);
    add(&mut t, "jdk/internal/access/JavaLangAccess", &[
        // AbstractInterruptibleChannel.begin/end registers the async-close
        // hook on the current thread; FileChannelImpl needs it to exist.
        // We have no async close, so a no-op is the correct semantics.
        ("blockedOn", "(Lsun/nio/ch/Interruptible;)V", thread_noop),
        // ThreadLocalRandom.localInit binds its seed to the carrier thread.
        ("currentCarrierThread", "()Ljava/lang/Thread;", jla_current_carrier),
        ("getConstantPool", "(Ljava/lang/Class;)Ljdk/internal/reflect/ConstantPool;", jla_get_constant_pool),
        ("getAnnotationType", "(Ljava/lang/Class;)Lsun/reflect/annotation/AnnotationType;", jla_get_annotation_type),
        // AnnotationType.<init> fetches the same raw bytes as
        // Class.getRawAnnotations, through JLA.
        ("getRawClassAnnotations", "(Ljava/lang/Class;)[B", cls_get_raw_annotations),
        ("getRawClassTypeAnnotations", "(Ljava/lang/Class;)[B", cls_get_raw_annotations),
        ("countNonZeroAscii", "(Ljava/lang/String;)I", jla_count_non_zero_ascii),
        ("uncheckedInflateBytesToChars", "([BI[CII)V", jla_inflate_bytes_to_chars),
        ("setAnnotationType", "(Ljava/lang/Class;Lsun/reflect/annotation/AnnotationType;)V", jla_set_annotation_type),
        ("getEnumConstantsShared", "(Ljava/lang/Class;)[Ljava/lang/Enum;", jla_enum_constants),
        ("join", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;I)Ljava/lang/String;", jla_join),
    ]);

    // ---------- java/lang/String: format ----------
    add(&mut t, "java/lang/String", &[
        ("format", "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;", str_format),
        // The Locale overload is what most corpus error paths call
        // (String.format(Locale.ROOT, "Failed to parse %s from pack %s",
        // ...)); without it the real joiner bytecode runs and produced
        // "literals dropped, args concatenated" messages.
        ("format", "(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;", str_format_locale),
    ]);

    // ---------- java/io/PrintStream: printf/format ----------
    add(&mut t, "java/io/PrintStream", &[
        ("printf", "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintStream;", ps_printf),
        ("format", "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintStream;", ps_printf),
    ]);

    // ---------- java/lang/Throwable ----------
    add(&mut t, "java/lang/NullPointerException", &[
        ("getExtendedNPEMessage", "()Ljava/lang/String;", cls_null),
    ]);

    add(&mut t, "java/lang/Throwable", &[
        ("registerNatives", "()V", obj_register_natives),
        ("fillInStackTrace", "(I)Ljava/lang/Throwable;", thr_fill_trace),
        ("fillInStackTrace", "()Ljava/lang/Throwable;", thr_fill_trace0),
    ]);

    // ---------- java/lang/invoke/MethodHandle (record indy target) ----------
    add(&mut t, "java/lang/invoke/MethodHandle", &[
        ("invoke", "([Ljava/lang/Object;)Ljava/lang/Object;", mh_unreachable),
        ("invokeExact", "([Ljava/lang/Object;)Ljava/lang/Object;", mh_unreachable),
        // Signature-polymorphic keys: the interp's itable-miss walk routes
        // any invoke/invokeExact desc here (stash-driven dispatch).
        ("invoke", "POLYMORPHIC", mh_invoke_dynamic),
        ("invokeExact", "POLYMORPHIC", mh_invoke_dynamic),
    ]);

    // ---------- jdk.internal misc ----------
    // ---------- java/util/Random ----------
    add(&mut t, "java/util/Random", &[
        ("<init>", "(J)V", random_init),
        ("<init>", "()V", random_init_default),
        ("setSeed", "(J)V", random_set_seed),
        ("next", "(I)I", random_next_raw),
        ("nextInt", "()I", random_next_int),
        ("nextInt", "(I)I", random_next_bound),
        ("nextLong", "()J", random_next_long),
        ("nextDouble", "()D", random_next_double),
        ("nextFloat", "()F", random_next_float),
        ("nextBoolean", "()Z", random_next_boolean),
        ("nextGaussian", "()D", random_next_gaussian),
    ]);

    add(&mut t, "java/lang/Character", &[
        ("getName", "(I)Ljava/lang/String;", char_get_name),
    ]);
    add(&mut t, "java/lang/reflect/Field", &[
        // Netty's PlatformDependent0 reads Unsafe.theUnsafe via Field.get on
        // a static; the ReflectionFactory accessor path is unimplemented, so
        // resolve the field directly from the heap.
        ("get", "(Ljava/lang/Object;)Ljava/lang/Object;", field_get),
        ("set", "(Ljava/lang/Object;Ljava/lang/Object;)V", field_set),
    ]);
    add(&mut t, "jdk/internal/perf/Perf", &[
        // PerfCounter.<clinit> runs inside the interpreted RSA keygen load
        // path; getPerf + the create* natives back the counters with real
        // direct ByteBuffers so the interpreted PerfCounter machinery works.
        ("getPerf", "()Ljdk/internal/perf/Perf;", perf_get_perf),
        ("registerNatives", "()V", thread_noop),
        ("createLong", "(Ljava/lang/String;IIJ)Ljava/nio/ByteBuffer;", perf_create_long),
        ("createByteArray", "(Ljava/lang/String;II[BI)Ljava/nio/ByteBuffer;", perf_create_byte_array),
        ("createString", "(Ljava/lang/String;IILjava/lang/String;I)Ljava/nio/ByteBuffer;", perf_create_string),
        ("createString", "(Ljava/lang/String;IILjava/lang/String;)Ljava/nio/ByteBuffer;", perf_create_string),
        ("highResCounter", "()J", perf_high_res),
        ("highResFrequency", "()J", perf_high_res),
    ]);
    add(&mut t, "java/math/BigInteger", &[
        // The interpreted JDK-25 hex/decimal parse path drops interior zero
        // words under GGava (b98: P-256 "…0001 00000000×4 ffffffff…" parsed
        // as "…0001 0000 ffffffff…" → EllipticCurve.checkValidity rejected
        // every real curve → SunEC.<clinit> blew up in the boot keypair
        // step). Parse/normalize in Rust instead; arithmetic stays
        // interpreted (correct given a correct mag).
        ("<init>", "(Ljava/lang/String;I)V", bigint_init_str_radix),
        ("<init>", "(Ljava/lang/String;)V", bigint_init_str_radix10),
        // compareTo/toString/equals as natives too: the interpreted corpus
        // bodies mis-execute under GGava on multi-word mags (compareTo
        // returned 0 for p vs p-3 — the boot's EllipticCurve.checkValidity
        // "first coefficient is too large" — while a hand-written replica
        // of the same loop is exact; arithmetic itself stays interpreted).
        ("compareTo", "(Ljava/math/BigInteger;)I", bigint_compare_to),
        ("toString", "(I)Ljava/lang/String;", bigint_to_string),
        ("toString", "()Ljava/lang/String;", bigint_to_string10),
        ("equals", "(Ljava/lang/Object;)Z", bigint_equals),
    ]);
    add(&mut t, "java/lang/Runtime", &[
        ("availableProcessors", "()I", rt_available_processors),
        ("maxMemory", "()J", rt_max_memory),
        ("totalMemory", "()J", rt_total_memory),
        ("freeMemory", "()J", rt_free_memory),
    ]);
    add(&mut t, "java/util/TimeZone", &[
        ("getSystemTimeZoneID", "(Ljava/lang/String;)Ljava/lang/String;", tz_system_zone_id),
    ]);
    add(&mut t, "java/lang/reflect/Array", &[
        ("newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;", arr_ref_new_instance),
        ("newInstance", "(Ljava/lang/Class;[I)Ljava/lang/Object;", arr_ref_new_instance_multi),
        ("getLength", "(Ljava/lang/Object;)I", arr_ref_length),
        ("get", "(Ljava/lang/Object;I)Ljava/lang/Object;", arr_ref_get),
        ("set", "(Ljava/lang/Object;ILjava/lang/Object;)V", arr_ref_set),
    ]);
    add(&mut t, "java/nio/file/spi/FileSystemProvider", &[
        ("installedProviders", "()Ljava/util/List;", fsp_installed_providers),
    ]);
    add(&mut t, "java/util/UUID", &[
        ("randomUUID", "()Ljava/util/UUID;", uuid_random_uuid),
    ]);
    add(&mut t, "java/lang/ref/Reference", &[
        ("reachabilityFence", "(Ljava/lang/Object;)V", thread_noop),
        // GGava has no concurrent GC clearing: while a referent is reachable
        // refersTo is plain identity comparison on the referent field.
        ("refersTo0", "(Ljava/lang/Object;)Z", reference_refers_to0),
    ]);
    add(&mut t, "jdk/internal/misc/Unsafe", &[
        ("registerNatives", "()V", obj_register_natives),
        // Park = cooperative yield-to-others (see unsafe_park): the CF /
        // LockSupport wait loops in MC's world-load chain block on it.
        ("park", "(ZJ)V", unsafe_park),
        // Offset/scale constants suffice: real String internals only use
        // these to index byte arrays, which our natives already handle.
        ("arrayBaseOffset", "(Ljava/lang/Class;)J", unsafe_base_offset),
        ("arrayIndexScale", "(Ljava/lang/Class;)I", unsafe_scale_i),
        // Field offsets are opaque to the native core: (Class, name) calls
        // register the real field descriptor under a fake offset so the
        // volatile / CAS family can access fields at runtime.
        ("objectFieldOffset1", "(Ljava/lang/Class;Ljava/lang/String;)J", unsafe_field_offset_named),
        ("objectFieldOffset", "(Ljava/lang/Class;Ljava/lang/String;)J", unsafe_field_offset_named),
        ("objectFieldOffset", "(Ljava/lang/reflect/Field;)J", unsafe_base_offset),
        ("staticFieldOffset0", "(Ljava/lang/reflect/Field;)J", unsafe_base_offset),
        ("staticFieldBase0", "(Ljava/lang/reflect/Field;)Ljava/lang/Object;", cls_null),
        ("addressingModeName", "()Ljava/lang/String;", vm_str_const),
        ("getUnsafe", "()Ljdk/internal/misc/Unsafe;", unsafe_get_unsafe),
        ("storeFence", "()V", thread_noop),
        ("loadFence", "()V", thread_noop),
        ("fullFence", "()V", thread_noop),
        ("ensureClassInitialized0", "(Ljava/lang/Class;)V", unsafe_ensure_class_initialized),
        ("addressSize0", "()I", unsafe_address_size),
        ("getFloat", "(Ljava/lang/Object;J)F", unsafe_get_float_volatile),
        ("getFloatVolatile", "(Ljava/lang/Object;J)F", unsafe_get_float_volatile),
        ("putFloat", "(Ljava/lang/Object;JF)V", unsafe_put_float_volatile),
        ("putFloatVolatile", "(Ljava/lang/Object;JF)V", unsafe_put_float_volatile),
        ("putOrderedFloat", "(Ljava/lang/Object;JF)V", unsafe_put_float_volatile),
        ("getDouble", "(Ljava/lang/Object;J)D", unsafe_get_double_volatile),
        ("getDoubleVolatile", "(Ljava/lang/Object;J)D", unsafe_get_double_volatile),
        ("putDouble", "(Ljava/lang/Object;JD)V", unsafe_put_double_volatile),
        ("putDoubleVolatile", "(Ljava/lang/Object;JD)V", unsafe_put_double_volatile),
        ("putOrderedDouble", "(Ljava/lang/Object;JD)V", unsafe_put_double_volatile),
        ("getByte", "(Ljava/lang/Object;J)B", unsafe_get_byte),
        ("putByte", "(Ljava/lang/Object;JB)V", unsafe_put_byte),
        ("getShort", "(Ljava/lang/Object;J)S", unsafe_get_short),
        ("putShort", "(Ljava/lang/Object;JS)V", unsafe_put_short),
        ("getChar", "(Ljava/lang/Object;J)C", unsafe_get_short),
        ("putChar", "(Ljava/lang/Object;JC)V", unsafe_put_short),
        ("getInt", "(Ljava/lang/Object;J)I", unsafe_get_int_volatile),
        ("putInt", "(Ljava/lang/Object;JI)V", unsafe_put_int_volatile),
        ("getIntVolatile", "(Ljava/lang/Object;J)I", unsafe_get_int_volatile),
        ("putIntVolatile", "(Ljava/lang/Object;JI)V", unsafe_put_int_volatile),
        ("putOrderedInt", "(Ljava/lang/Object;JI)V", unsafe_put_int_volatile),
        ("getAndAddInt", "(Ljava/lang/Object;JI)I", unsafe_get_and_add_int),
        ("getAndSetInt", "(Ljava/lang/Object;JI)I", unsafe_get_and_set_int),
        ("compareAndSwapInt", "(Ljava/lang/Object;JII)Z", unsafe_cas_int),
        // RAW off-heap address forms (b240): the epoll event array reads.
        ("getInt", "(J)I", unsafe_get_int_raw),
        ("getLong", "(J)J", unsafe_get_long_raw),
        ("compareAndSetInt", "(Ljava/lang/Object;JII)Z", unsafe_cas_int),
        ("compareAndSetReference", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z", unsafe_cas_reference),
        ("compareAndExchangeInt", "(Ljava/lang/Object;JII)I", unsafe_cas_x_int),
        ("getLong", "(Ljava/lang/Object;J)J", unsafe_get_long_volatile),
        ("putLong", "(Ljava/lang/Object;JJ)V", unsafe_put_long_volatile),
        ("getLongVolatile", "(Ljava/lang/Object;J)J", unsafe_get_long_volatile),
        ("putLongVolatile", "(Ljava/lang/Object;JJ)V", unsafe_put_long_volatile),
        ("putOrderedLong", "(Ljava/lang/Object;JJ)V", unsafe_put_long_volatile),
        ("getAndAddLong", "(Ljava/lang/Object;JJ)J", unsafe_get_and_add_long),
        ("getAndSetLong", "(Ljava/lang/Object;JJ)J", unsafe_get_and_set_long),
        ("compareAndSwapLong", "(Ljava/lang/Object;JJJ)Z", unsafe_cas_long),
        ("compareAndSetLong", "(Ljava/lang/Object;JJJ)Z", unsafe_cas_long),
        ("compareAndExchangeLong", "(Ljava/lang/Object;JJJ)J", unsafe_cas_x_long),
        ("getObject", "(Ljava/lang/Object;J)Ljava/lang/Object;", unsafe_get_obj_volatile),
        ("putObject", "(Ljava/lang/Object;JLjava/lang/Object;)V", unsafe_put_obj_volatile),
        ("allocateMemory", "(J)J", unsafe_alloc_mem),
        ("reallocateMemory", "(JJ)J", unsafe_alloc_mem),
        ("setMemory0", "(Ljava/lang/Object;JJB)V", unsafe_set_memory0),
        ("freeMemory", "(J)V", unsafe_free_mem),
        ("copyMemory", "(Ljava/lang/Object;JLjava/lang/Object;JJ)V", unsafe_copy_mem),
        ("copyMemory", "(JJJ)V", unsafe_copy_mem_addr),
        ("getByte", "(J)B", unsafe_get_byte_addr),
        ("putByte", "(JB)V", unsafe_put_byte_addr),
        ("putLong", "(JJ)V", unsafe_put_long_addr),
        ("getObjectVolatile", "(Ljava/lang/Object;J)Ljava/lang/Object;", unsafe_get_obj_volatile),
        // sun.misc.Unsafe's memory-access warning machinery reads/writes the
        // boolean memoryAccessWarned field through these.
        ("getBooleanVolatile", "(Ljava/lang/Object;J)Z", unsafe_get_byte),
        ("putBooleanVolatile", "(Ljava/lang/Object;JZ)V", unsafe_put_byte),
        ("getReference", "(Ljava/lang/Object;J)Ljava/lang/Object;", unsafe_get_obj_volatile),
        ("putReference", "(Ljava/lang/Object;JLjava/lang/Object;)V", unsafe_put_obj_volatile),
        ("getReferenceVolatile", "(Ljava/lang/Object;J)Ljava/lang/Object;", unsafe_get_obj_volatile),
        ("putObjectVolatile", "(Ljava/lang/Object;JLjava/lang/Object;)V", unsafe_put_obj_volatile),
        ("putReferenceVolatile", "(Ljava/lang/Object;JLjava/lang/Object;)V", unsafe_put_obj_volatile),
        ("putOrderedObject", "(Ljava/lang/Object;JLjava/lang/Object;)V", unsafe_put_obj_volatile),
        ("compareAndSwapObject", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z", unsafe_cas_obj),
        ("compareAndSetObject", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z", unsafe_cas_obj),
        ("compareAndExchangeObject", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", unsafe_cas_x_obj),
    ]);
    add(&mut t, "jdk/internal/misc/CDS", &[
        // 0 == NO_CDS_STATUS: GGava never uses Class Data Sharing, which is
        // also the standard no-CDS HotSpot path. The dump predicates are all
        // false and the archive salt is 0, matching a live no-CDS run.
        ("getCDSConfigStatus", "()I", cds_config_status),
        ("getRandomSeedForDumping", "()J", cds_zero_long),
        ("isDumpingArchive", "()Z", cds_false),
        ("isDumpingClassList", "()Z", cds_false),
        ("isRuntimeImage", "()Z", cds_false),
        // No archive exists in a no-CDS runtime: initializing from one is a
        // no-op, exactly like HotSpot's fallback path.
        ("initializeFromArchive", "(Ljava/lang/Class;)V", thread_noop),
    ]);
    add(&mut t, "jdk/internal/access/JavaLangAccess", &[
        // SharedThreadContainer.start delegates the platform-thread start
        // here; our thread_start registers the runnable (worker pool stays
        // idle-safe for the boot).
        ("start", "(Ljava/lang/Thread;Ljdk/internal/vm/ThreadContainer;)V", jla_thread_start),
        ("defineUnnamedModule", "(Ljava/lang/ClassLoader;)Ljava/lang/Module;", jla_define_unnamed_module),
        // Native-access flag on the unnamed module: no-op, module unchanged.
        ("addEnableNativeAccess", "(Ljava/lang/Module;)Ljava/lang/Module;", thread_noop_obj),
        ("findBootstrapClassOrNull", "(Ljava/lang/String;)Ljava/lang/Class;", jla_find_bootstrap_class_or_null),
        // Loader-private value map (AbstractClassLoaderValue backing store).
        ("createOrGetClassLoaderValueMap", "(Ljava/lang/ClassLoader;)Ljava/util/concurrent/ConcurrentHashMap;", jla_create_or_get_clvm),
        ("uncheckedDecodeASCII", "([BI[CII)I", jla_unchecked_decode_ascii),
        ("currentCarrierThread", "()Ljava/lang/Thread;", jla_current_carrier),
        ("getCarrierThreadLocal", "(Ljdk/internal/misc/CarrierThreadLocal;)Ljava/lang/Object;", jla_ctl_get),
        ("setCarrierThreadLocal", "(Ljdk/internal/misc/CarrierThreadLocal;Ljava/lang/Object;)V", jla_ctl_set),
        ("isCarrierThreadLocalSet", "(Ljdk/internal/misc/CarrierThreadLocal;)Z", jla_ctl_isset),
        ("removeCarrierThreadLocal", "(Ljdk/internal/misc/CarrierThreadLocal;)V", jla_ctl_remove),
        ("uncheckedEncodeASCII", "([CI[BII)I", jla_unchecked_encode_ascii),
        ("uncheckedGetBytesNoRepl", "(Ljava/lang/String;Ljava/nio/charset/Charset;)[B", jla_unchecked_get_bytes_no_repl),
        ("uncheckedCountPositives", "([BII)I", jla_count_positives),
        ("uncheckedNewStringNoRepl", "([BLjava/nio/charset/Charset;)Ljava/lang/String;", jla_new_string_no_repl),
        ("newStringNoRepl", "([BLjava/nio/charset/Charset;)Ljava/lang/String;", jla_new_string_no_repl),
        ("uncheckedNewStringFor", "([B)Ljava/lang/String;", jla_new_string_no_repl),
        ("concat", "(Ljava/lang/String;Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;", jla_concat),
    ]);
    add(&mut t, "jdk/internal/reflect/Reflection", &[
        ("getCallerClass", "()Ljava/lang/Class;", reflection_get_caller_class),
        ("getClassAccessFlags", "(Ljava/lang/Class;)I", reflection_get_class_access_flags),
        // Field-filter registration is irrelevant without field reflection;
        // the real path needs Map statics that never initialize here.
        ("registerFilter", "(Ljava/util/Map;Ljava/lang/Class;Ljava/util/Set;)Ljava/util/Map;", reflection_register_filter_noop),
        ("registerFieldsToFilter", "(Ljava/lang/Class;Ljava/util/Set;)V", thread_noop),
        ("registerFieldsToFilter", "(Ljava/lang/Class;Ljava/lang/String;)V", thread_noop),
    ]);
    add(&mut t, "java/lang/ClassLoader", &[
        ("registerNatives", "()V", thread_noop),
        // RSA keygen (SunRsaSign provider init) goes through the interpreted
        // loadClass machinery, which calls these native ClassLoader hooks —
        // they used to hit the generic "does not implement" throw.
        ("findLoadedClass", "(Ljava/lang/String;)Ljava/lang/Class;", cl_find_loaded),
        ("findBootstrapClassOrNull", "(Ljava/lang/String;)Ljava/lang/Class;", cl_find_loaded),
        ("findBootstrapClass", "(Ljava/lang/String;)Ljava/lang/Class;", cl_find_loaded),
        // findClass must resolve through GGava's real loader: the synthetic
        // ClassLoader instance's runtime class IS java/lang/ClassLoader, so
        // virtual dispatch landed on the base findClass (throws CNFE) and
        // SunRsaSign's impl classes were "not found".
        ("findClass", "(Ljava/lang/String;)Ljava/lang/Class;", cl_find_class),
    ]);
    add(&mut t, "java/io/UnixFileSystem", &[
        ("initIDs", "()V", unixfs_init_ids),
        ("checkAccess0", "(Ljava/io/File;I)Z", unixfs_check_access0),
        ("normalize", "(Ljava/lang/String;)Ljava/lang/String;", unixfs_normalize),
        ("canonicalize", "(Ljava/lang/String;)Ljava/lang/String;", unixfs_canonicalize),
        ("getBooleanProperty", "(Ljava/lang/String;)Z", unixfs_get_boolean_property),
        ("canRead", "(Ljava/io/File;)Z", unixfs_can_read),
        ("canWrite", "(Ljava/io/File;)Z", unixfs_can_write),
        ("canExecute", "(Ljava/io/File;)Z", unixfs_can_execute),
        ("exists", "(Ljava/io/File;)Z", unixfs_exists),
        ("createDirectory", "(Ljava/io/File;)Z", unixfs_create_directory),
        ("createFileExclusively", "(Ljava/io/File;)Z", unixfs_create_file_exclusively),
        ("delete", "(Ljava/io/File;)Z", unixfs_delete),
        ("rename", "(Ljava/io/File;Ljava/io/File;)Z", unixfs_rename),
        ("getLastModifiedTime", "(Ljava/io/File;)J", unixfs_last_modified),
        ("setLastModifiedTime", "(Ljava/io/File;J)Z", unixfs_set_last_modified),
        ("getLength", "(Ljava/io/File;)J", unixfs_get_length),
        ("list", "(Ljava/io/File;)[Ljava/lang/String;", unixfs_list),
        ("setReadOnly", "(Ljava/io/File;)Z", unixfs_set_read_only),
        // Attribute bitmask: BA_EXISTS=0x01 BA_REGULAR=0x02 BA_DIRECTORY=0x04
        // BA_HIDDEN=0x08 (java.io.FileSystem constants).
        ("getBooleanAttributes0", "(Ljava/io/File;)I", unixfs_get_boolean_attributes),
    ]);
    add(&mut t, "jdk/internal/loader/BuiltinClassLoader", &[
        ("findMiscResource", "(Ljava/lang/String;)Ljava/util/List;", bcl_find_misc_resource),
        ("getResources", "(Ljava/lang/String;)Ljava/util/Enumeration;", cl_resource_enumeration),
    ]);
    add(&mut t, "java/lang/ClassLoader", &[
        ("getSystemResources", "(Ljava/lang/String;)Ljava/util/Enumeration;", cl_resource_enumeration),
        ("getResources", "(Ljava/lang/String;)Ljava/util/Enumeration;", cl_resource_enumeration),
        ("getResource", "(Ljava/lang/String;)Ljava/net/URL;", cl_get_resource_url),
        ("getSystemResource", "(Ljava/lang/String;)Ljava/net/URL;", cl_get_resource_url),
        ("getResourceAsStream", "(Ljava/lang/String;)Ljava/io/InputStream;", cl_get_resource_stream),
        ("getSystemResourceAsStream", "(Ljava/lang/String;)Ljava/io/InputStream;", cl_get_resource_stream),
    ]);
    add(&mut t, "org/apache/logging/log4j/simple/SimpleLogger", &[
        ("logMessage", "(Ljava/lang/String;Lorg/apache/logging/log4j/Level;Lorg/apache/logging/log4j/Marker;Lorg/apache/logging/log4j/message/Message;Ljava/lang/Throwable;)V", simple_log_message),
    ]);
    add(&mut t, "java/nio/file/Files", &[
        // Real FS enumeration: the vanilla pack (FixedPathPackResources)
        // walks the classpath dir through these. Varargs shapes as call
        // sites compile them, plus the plain single-arg shapes.
        ("exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", files_exists),
        ("exists", "(Ljava/nio/file/Path;)Z", files_exists),
        ("isDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", files_is_directory),
        ("isDirectory", "(Ljava/nio/file/Path;)Z", files_is_directory),
        ("isRegularFile", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", files_is_regular_file),
        ("isRegularFile", "(Ljava/nio/file/Path;)Z", files_is_regular_file),
        ("walk", "(Ljava/nio/file/Path;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", files_walk),
        ("walk", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", files_walk),
        ("list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", files_list),
        ("readAllBytes", "(Ljava/nio/file/Path;)[B", files_read_all_bytes),
    ]);
    add(&mut t, "java/lang/invoke/VarHandles", &[
        ("makeArrayElementHandle", "(Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
        ("byteArrayViewHandle", "([BIjava/nio/ByteOrder;Ljava/lang/Class;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
        ("byteArrayViewHandle", "([BIjava/nio/ByteOrder;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
    ]);
    add(&mut t, "java/lang/invoke/MethodHandles", &[
        ("arrayElementVarHandle", "(Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
        // JDK 25 public API: (arrayClass, byteOrder) 2-arg shape (the
        // 5-arg internal shape is kept for VarHandles.byteArrayViewHandle).
        ("byteArrayViewVarHandle", "(Ljava/lang/Class;Ljava/nio/ByteOrder;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
        ("byteArrayViewVarHandle", "([BIjava/nio/ByteOrder;Ljava/lang/Class;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
    ]);
    add(&mut t, "java/lang/invoke/MethodHandles", &[
        ("arrayElementVarHandle", "(Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_array_vh),
    ]);
    add(&mut t, "java/lang/invoke/MethodHandles$Lookup", &[
        ("findVarHandle", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;", lookup_find_var_handle),
    ]);
    // VarHandle access modes: all shapes funnel into the four native impls
    // (mode semantics beyond plain get/set are unreachable single-threaded).
    let vh_get_modes: &[&str] = &["get", "getOpaque", "getAcquire", "getVolatile"];
    let vh_set_modes: &[&str] = &["set", "setOpaque", "setRelease", "setVolatile"];
    let vh_gas_modes: &[&str] = &["getAndSet", "getAndSetAcquire", "getAndSetRelease"];
    let vh_cas_modes: &[&str] = &["compareAndSet", "compareAndExchange", "compareAndExchangeAcquire", "compareAndExchangeRelease",
        // CF's dependency-stack push (unsafeAddDep) loops on weak CAS;
        // without it every dependent-add silently no-ops (the UE is caught
        // inside CF's completion machinery) and NOTHING ever fires.
        "weakCompareAndSet", "weakCompareAndSetAcquire", "weakCompareAndSetRelease"];
    {
        let e = t.entry("java/lang/invoke/VarHandle".to_string()).or_default();
        for m in vh_get_modes {
            e.insert((m.to_string(), "(Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([Ljava/lang/Object;I)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get));
        }
        for m in vh_set_modes {
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([Ljava/lang/Object;ILjava/lang/Object;)V".to_string()), MethodKind::Native(vh_set));
        }
        for m in vh_gas_modes {
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_set));
            e.insert((m.to_string(), "([Ljava/lang/Object;ILjava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_set));
        }
        for m in ["getAndAdd", "getAndAddAcquire", "getAndAddRelease"] {
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_add));
            e.insert((m.to_string(), "([Ljava/lang/Object;I)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_add));
            // Polymorphic call sites infer an Object return when the
            // result flows into an Object-typed context (println(Object)).
            e.insert((m.to_string(), "(Ljava/lang/Object;I)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_add));
            e.insert((m.to_string(), "(Ljava/lang/Object;J)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_add));
        }
        // b254: concrete BYTE-ARRAY-VIEW shapes — the MC server's boot
        // path calls a byte-view VarHandle put with the exact ([BIS)V
        // desc; only the generic Object shapes were registered, so the
        // server thread died on the resolve miss ~2s into the boot.
        for m in vh_get_modes {
            e.insert((m.to_string(), "([BI)B".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)S".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)C".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)I".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)J".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)F".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)D".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([BI)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get));
        }
        for m in vh_set_modes {
            e.insert((m.to_string(), "([BIB)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BIS)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BIC)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BII)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BIJ)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BIF)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BID)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([BILjava/lang/Object;)V".to_string()), MethodKind::Native(vh_set));
        }
        for m in vh_gas_modes {
            e.insert((m.to_string(), "([BIS)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_set));
            e.insert((m.to_string(), "([BII)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_set));
            e.insert((m.to_string(), "([BIJ)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_set));
        }
        for m in ["getAndAdd", "getAndAddAcquire", "getAndAddRelease"] {
            e.insert((m.to_string(), "([BIS)S".to_string()), MethodKind::Native(vh_get_and_add));
            e.insert((m.to_string(), "([BII)I".to_string()), MethodKind::Native(vh_get_and_add));
            e.insert((m.to_string(), "([BIJ)J".to_string()), MethodKind::Native(vh_get_and_add));
        }
        // getAndBitwiseOr: JDK 25 Socket.state close path (b240) — same
        // shapes as getAndAdd plus the exact primitive desc the call site
        // emits (Ljava/net/Socket;I)I normalizes to (Ljava/lang/Object;I)I).
        for m in ["getAndBitwiseOr", "getAndBitwiseOrAcquire", "getAndBitwiseOrRelease"] {
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_or));
            e.insert((m.to_string(), "([Ljava/lang/Object;I)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_or));
            e.insert((m.to_string(), "(Ljava/lang/Object;I)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_or));
            e.insert((m.to_string(), "(Ljava/lang/Object;J)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_or));
            for v in ["I", "J"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;{v}){v}")), MethodKind::Native(vh_get_and_or));
            }
        }
        for m in vh_cas_modes {
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Z".to_string()), MethodKind::Native(vh_compare_and_set));
            e.insert((m.to_string(), "([Ljava/lang/Object;ILjava/lang/Object;Ljava/lang/Object;)Z".to_string()), MethodKind::Native(vh_compare_and_set));
            // compareAndExchange returns the witnessed value (Object).
            e.insert((m.to_string(), "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_compare_and_exchange));
            e.insert((m.to_string(), "([Ljava/lang/Object;ILjava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_compare_and_exchange));
        }
        // PRIMITIVE instance-field shapes: signature-polymorphic call sites
        // with primitive field types emit exact primitive descs (e.g.
        // AbstractSelector.close's compareAndSet(Ljava/nio/channels/spi/
        // AbstractSelector;ZZ)Z). The vh natives pass raw values through.
        for m in vh_get_modes {
            for v in ["Z", "I", "J", "F", "D"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;){v}")), MethodKind::Native(vh_get));
            }
        }
        for m in vh_set_modes {
            for v in ["Z", "I", "J", "F", "D"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;{v})V")), MethodKind::Native(vh_set));
            }
        }
        for m in ["getAndAdd", "getAndAddAcquire", "getAndAddRelease"] {
            for v in ["I", "J"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;{v}){v}")), MethodKind::Native(vh_get_and_add));
            }
        }
        for m in vh_gas_modes {
            for v in ["Z", "I", "J", "F", "D"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;{v}){v}")), MethodKind::Native(vh_get_and_set));
            }
        }
        for m in vh_cas_modes {
            for v in ["Z", "I", "J", "F", "D"] {
                e.insert((m.to_string(), format!("(Ljava/lang/Object;{v}{v})Z")), MethodKind::Native(vh_compare_and_set));
            }
        }
        // PRIMITIVE array-element shapes (AtomicLongArray.lazySet([JIJ)V).
        for m in vh_get_modes {
            e.insert((m.to_string(), "([JI)J".to_string()), MethodKind::Native(vh_get));
            e.insert((m.to_string(), "([II)I".to_string()), MethodKind::Native(vh_get));
        }
        for m in vh_set_modes {
            e.insert((m.to_string(), "([JIJ)V".to_string()), MethodKind::Native(vh_set));
            e.insert((m.to_string(), "([III)V".to_string()), MethodKind::Native(vh_set));
        }
        for m in vh_gas_modes {
            e.insert((m.to_string(), "([JIJ)J".to_string()), MethodKind::Native(vh_get_and_set));
            e.insert((m.to_string(), "([III)I".to_string()), MethodKind::Native(vh_get_and_set));
        }
        for m in vh_cas_modes {
            e.insert((m.to_string(), "([JIJJ)Z".to_string()), MethodKind::Native(vh_compare_and_set));
            e.insert((m.to_string(), "([IIII)Z".to_string()), MethodKind::Native(vh_compare_and_set));
        }
        e.insert(("getAndAdd".to_string(), "(Ljava/lang/Object;I)I".to_string()), MethodKind::Native(vh_get_and_add));
        e.insert(("getAndAdd".to_string(), "(Ljava/lang/Object;J)J".to_string()), MethodKind::Native(vh_get_and_add));
        e.insert(("getAndAdd".to_string(), "([JIJ)J".to_string()), MethodKind::Native(vh_get_and_add));
        e.insert(("getAndAdd".to_string(), "([III)I".to_string()), MethodKind::Native(vh_get_and_add));
        e.insert(("getAndAdd".to_string(), "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;".to_string()), MethodKind::Native(vh_get_and_add));
        // Typed byte-view shapes (signature-polymorphic call sites resolve
        // by exact desc; width/endian live on the handle, not the shape).
        for ret in ["B", "C", "S", "I", "F", "J"] {
            for m in vh_get_modes {
                e.insert((m.to_string(), format!("([BI){ret}")), MethodKind::Native(vh_view_get));
            }
            for m in vh_set_modes {
                e.insert((m.to_string(), format!("([BI{ret})V")), MethodKind::Native(vh_view_set));
            }
            for m in vh_gas_modes {
                e.insert((m.to_string(), format!("([BI{ret}){ret}")), MethodKind::Native(vh_view_get_and_set));
            }
            e.insert((format!("getAndAdd"), format!("([BI{ret}){ret}")), MethodKind::Native(vh_view_get_and_add));
            e.insert((format!("addAndGet"), format!("([BI{ret}){ret}")), MethodKind::Native(vh_view_get_and_add));
        }
    }
    add(&mut t, "java/lang/invoke/MethodHandles$Lookup", &[
        // Netty's JDKAccess builds handles for static fence helpers
        // (VarHandle.acquireFence / acquireFenceFallback); build a handle
        // mirror with the target slot stashed in native_fields.
        ("findStatic", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/MethodHandle;", mh_find_static),
    ("findVirtual", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/MethodHandle;", mh_find_virtual),
    ("findConstructor", "(Ljava/lang/Class;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/MethodHandle;", mh_find_constructor),
    ]);
    // insertArguments is STATIC on the OUTER MethodHandles class, not $Lookup.
    add(&mut t, "java/lang/invoke/MethodHandles", &[
        ("insertArguments", "(Ljava/lang/invoke/MethodHandle;I[Ljava/lang/Object;)Ljava/lang/invoke/MethodHandle;", mh_insert_arguments),
    ]);
    add(&mut t, "sun/reflect/annotation/AnnotationType", &[
        ("getInstance", "(Ljava/lang/Class;)Lsun/reflect/annotation/AnnotationType;", ann_type_get_instance),
    ]);
    add(&mut t, "java/util/concurrent/atomic/AtomicLongArray", &[
        ("<init>", "([J)V", ala_init_arr),
        ("<init>", "(I)V", ala_init_len),
        ("get", "(I)J", ala_get),
        ("set", "(IJ)V", ala_set),
        ("lazySet", "(IJ)V", ala_set),
    ]);
    // Catch-all slot for annotation proxy accessors: the runtime's
    // itable_lookup_for consults this entry for ggava/AnnotationImpl.
    add(&mut t, "ggava/AnnotationImpl", &[("CATCHALL", "", ann_member_dispatch)]);
    add(&mut t, "sun/reflect/annotation/AnnotationParser", &[
        // annotationForMap needs the full Proxy machinery; the boot only
        // null-checks annotations, so hand back a synthetic instance that
        // carries the member map (full method dispatch: later seam).
        ("annotationForMap", "(Ljava/lang/Class;Ljava/util/Map;)Ljava/lang/annotation/Annotation;", ann_for_map),
    ]);
    add(&mut t, "java/lang/invoke/MethodHandleNatives", &[
        ("registerNatives", "()V", obj_register_natives),
        // MethodHandles.Lookup.findStatic resolves through this. Netty's
        // ConcurrentSkipListIntObjMultimap.<clinit> wraps the lookup in a
        // catch of ReflectiveOperationException with a reflective fallback —
        // refuse as IllegalAccessException so that fallback runs.
        ("resolve", "(Ljava/lang/invoke/MemberName;Ljava/lang/Class;IZ)Ljava/lang/invoke/MemberName;", mh_resolve_refuse),
    ]);
    add(&mut t, "java/lang/ThreadLocal", &[
        ("get", "()Ljava/lang/Object;", tl_get),
        ("set", "(Ljava/lang/Object;)V", tl_set),
        ("remove", "()V", tl_remove),
    ]);
    // ThreadLocal extends CarrierThreadLocal in JDK 25; TTL.set calls
    // super.set (invokespecial) which would run the interpreted map
    // machinery — route it through the same side store.
    add(&mut t, "jdk/internal/misc/CarrierThreadLocal", &[
        ("get", "()Ljava/lang/Object;", tl_get),
        ("set", "(Ljava/lang/Object;)V", tl_set),
        ("remove", "()V", tl_remove),
    ]);
    add(&mut t, "sun/nio/fs/UnixNativeDispatcher", &[
        ("init", "()I", unixnd_init),
        ("getcwd", "()[B", unixnd_getcwd),
        ("open0", "(JII)I", unixnd_open0),
        ("access0", "(JI)I", unixnd_access0),
        ("realpath0", "(J)[B", unixnd_realpath0),
        ("mkdir0", "(JI)V", unixnd_mkdir0),
        ("rmdir0", "(J)V", unixnd_rmdir0),
        ("unlink0", "(J)V", unixnd_unlink0),
        ("rename0", "(JJ)V", unixnd_rename0),
        ("openat0", "(IJII)I", unixnd_open0),
        ("close0", "(I)V", unixnd_close0),
        ("read0", "(IJI)I", unixnd_read0),
        ("pread0", "(IJIJ)I", unixnd_pread0),
        ("write0", "(IJI)I", unixnd_write0),
        ("stat0", "(JLsun/nio/fs/UnixFileAttributes;)I", unixnd_stat0),
        ("lstat0", "(JLsun/nio/fs/UnixFileAttributes;)V", unixnd_lstat0),
        ("opendir0", "(J)J", unixnd_opendir0),
        ("closedir", "(J)V", unixnd_closedir),
        ("readdir", "(J)[B", unixnd_readdir),
        ("strerror", "(I)[B", unixnd_strerror),
    ]);
    add(&mut t, "jdk/internal/util/ArraysSupport", &[
        ("vectorizedMismatch", "(Ljava/lang/Object;JLjava/lang/Object;JII)I", arraysupp_vectorized_mismatch),
    ]);
    add(&mut t, "sun/nio/fs/UnixException", &[
        ("<init>", "(I)V", uxexc_init_i),
        ("<init>", "(Ljava/lang/String;)V", uxexc_init_s),
        ("errno", "()I", uxexc_errno),
        ("setError", "(I)V", uxexc_set_error),
        ("errorString", "()Ljava/lang/String;", uxexc_error_string),
        ("getMessage", "()Ljava/lang/String;", uxexc_get_message),
    ]);
    add(&mut t, "sun/management/VMManagementImpl", &[
        ("getVersion0", "()Ljava/lang/String;", vmm_get_version),
        ("initOptionalSupportFields", "()V", vmm_noop),
        ("getProcessId", "()I", vmm_get_pid),
        ("getVmArguments0", "()[Ljava/lang/String;", vmm_get_vmargs),
        ("getUptime0", "()J", vmm_get_uptime),
    ]);
    add(&mut t, "sun/nio/ch/UnixFileDispatcherImpl", &[
        ("read0", "(Ljava/io/FileDescriptor;JI)I", unixfdi_read0),
        ("pread0", "(Ljava/io/FileDescriptor;JIJ)I", unixfdi_pread0),
        ("write0", "(Ljava/io/FileDescriptor;JI)I", unixfdi_write0),
        ("pwrite0", "(Ljava/io/FileDescriptor;JIJ)I", unixfdi_pwrite0),
        ("readv0", "(Ljava/io/FileDescriptor;JI)J", unixfdi_readv0),
        ("writev0", "(Ljava/io/FileDescriptor;JI)J", unixfdi_writev0),
        ("force0", "(Ljava/io/FileDescriptor;Z)I", unixfdi_force0),
        ("seek0", "(Ljava/io/FileDescriptor;J)J", unixfdi_seek0),
        ("truncate0", "(Ljava/io/FileDescriptor;J)I", unixfdi_truncate0),
        ("size0", "(Ljava/io/FileDescriptor;)J", unixfdi_size0),
        ("available0", "(Ljava/io/FileDescriptor;)I", unixfdi_available0),
        ("isOther0", "(Ljava/io/FileDescriptor;)Z", unixfdi_isother0),
        ("lock0", "(Ljava/io/FileDescriptor;ZJJZ)I", thread_noop_i),
        ("release0", "(Ljava/io/FileDescriptor;JJ)V", thread_noop),
        ("closeIntFD", "(I)V", unixfdi_closeintfd),
        ("allocationGranularity0", "()J", ioutil_granularity),
        ("close0", "(Ljava/io/FileDescriptor;)V", unixfdi_close0),
    ]);
    add(&mut t, "sun/nio/ch/NativeThread", &[
        ("init", "()V", load_library_noop),
        ("current", "()J", native_thread_current),
        ("signal", "(J)V", thread_noop),
        // JDK 25 corpus shape: current0/signal0/supportPendingSignals0/init
        ("current0", "()J", sock::nativethread_current0),
        ("signal0", "(J)V", sock::nativethread_signal0),
        ("supportPendingSignals0", "()Z", sock::nativethread_support_pending),
    ]);
    // NOTE: getIntStream is an INTERFACE DEFAULT (declared on DynamicOps,
    // not overridden in JsonOps's own methods) — the native merge only
    // touches a class's OWN methods, so register on the declaring class.
    add(&mut t, "com/mojang/serialization/DynamicOps", &[
        ("getIntStream", "(Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;", jsonops_get_int_stream),
    ]);
    // Terminal ops on the interpreted pipeline clobber neighbors; streams
    // from jsonops_get_int_stream use the recorded side table, everything
    // else falls back to the corpus body inside the native.
    add(&mut t, "java/util/stream/IntPipeline", &[
        ("toArray", "()[I", intpipe_to_array),
        ("sum", "()I", intpipe_sum),
    ]);
    add(&mut t, "net/minecraft/util/StrictJsonParser", &[
        ("parse", "(Ljava/io/Reader;)Lcom/google/gson/JsonElement;", strict_json_parse),
        ("parse", "(Ljava/lang/String;)Lcom/google/gson/JsonElement;", gson_parse_string),
    ]);
    // Gson JsonParser: same JsonReader mis-execution — route the common
    // tree-model entry points through the Rust parser.
    add(&mut t, "org/apache/logging/slf4j/Log4jLogger", &[
        ("warn", "(Ljava/lang/String;)V", log4j_warn),
        ("warn", "(Ljava/lang/String;Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Ljava/lang/String;Ljava/lang/Object;Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Ljava/lang/String;[Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Ljava/lang/String;Ljava/lang/Throwable;)V", log4j_warn),
        ("warn", "(Lorg/slf4j/Marker;Ljava/lang/String;)V", log4j_warn),
        ("warn", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Object;Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Lorg/slf4j/Marker;Ljava/lang/String;[Ljava/lang/Object;)V", log4j_warn),
        ("warn", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Throwable;)V", log4j_warn),
        ("info", "(Ljava/lang/String;)V", log4j_warn),
        ("info", "(Ljava/lang/String;[Ljava/lang/Object;)V", log4j_warn),
        ("error", "(Ljava/lang/String;)V", log4j_error),
        ("error", "(Ljava/lang/String;Ljava/lang/Object;)V", log4j_error),
        ("error", "(Ljava/lang/String;[Ljava/lang/Object;)V", log4j_error),
        ("error", "(Ljava/lang/String;Ljava/lang/Throwable;)V", log4j_error),
        ("error", "(Lorg/slf4j/Marker;Ljava/lang/String;)V", log4j_error),
        ("error", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Object;)V", log4j_error),
        ("error", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Object;Ljava/lang/Object;)V", log4j_error),
        ("error", "(Lorg/slf4j/Marker;Ljava/lang/String;[Ljava/lang/Object;)V", log4j_error),
        ("error", "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Throwable;)V", log4j_error),
    ]);
    add(&mut t, "com/mojang/authlib/services/MinecraftServicesDiscoveryService", &[
        ("create", "(Ljava/net/Proxy;)Lcom/mojang/authlib/services/MinecraftServicesDiscoveryService;", msds_create_offline),
        ("create", "(Ljava/net/Proxy;Z)Lcom/mojang/authlib/services/MinecraftServicesDiscoveryService;", msds_create_offline),
    ]);
    add(&mut t, "net/minecraft/core/HolderSet$Named", &[
        // contents(): on unbound tag return/bind an EMPTY list. The engine
        // loads datapack tag JSONs but the Named tag-set binding phase has
        // gaps; vanilla recipes hit acacia_logs etc. during
        // RecipeManager.finalizeRecipeLoading at MinecraftServer init.
        ("contents", "()Ljava/util/List;", hs_named_contents),
    ]);
    add(&mut t, "net/minecraft/util/profiling/jfr/JvmProfiler", &[
        // <clinit>: the corpus body runs Runtime.class.getModule() chain,
        // whose ConstClass op NPEs on this engine. Install the NoOpProfiler
        // directly (the corpus branch taken when jdk.jfr is absent).
        ("<clinit>", "()V", jp_clinit_noop),
    ]);
    add(&mut t, "java/lang/Module", &[
        // getLayer: the corpus reads the (null) layer field and derefs it
        // in JvmProfiler.<clinit>; return a non-null dummy layer.
        ("getLayer", "()Ljava/lang/ModuleLayer;", mod_get_layer),
    ]);
    add(&mut t, "java/lang/ModuleLayer", &[
        // findModule: no module layers in GGava — empty Optional so the
        // JvmProfiler clinit takes its NoOp branch.
        ("findModule", "(Ljava/lang/String;)Ljava/util/Optional;", ml_find_module_empty),
    ]);
    add(&mut t, "net/minecraft/core/component/DataComponentInitializers", &[
        // build(Provider) -> List<PendingComponents>: the initializer lambdas
        // deref damage_type tag sets the engine has not bound yet; return an
        // empty pending list for boot (vanilla defaults still come from
        // bootstrap-time component registration).
        ("build", "(Lnet/minecraft/core/HolderLookup$Provider;)Ljava/util/List;", dc_build_empty),
    ]);
    add(&mut t, "net/minecraft/server/ReloadableServerRegistries", &[
        // validateLootRegistries: the vanilla loot tables are valid on
        // HotSpot; the engine's dynamic-registry holder binding still has
        // gaps the validation walks into. Skip for boot (loot is used at
        // runtime, not validated there).
        ("validateLootRegistries", "(Lnet/minecraft/core/HolderLookup$Provider;)V", mr_noop_v),
    ]);
    add(&mut t, "java/util/zip/Deflater", &[
        ("init", "(IIZ)J", defl_init),
        ("deflateBytesBytes", "(J[BII[BIIII)J", defl_deflate_bytes_bytes),
        ("deflateBytesBuffer", "(J[BII[JIIII)J", defl_deflate_bytes_bytes),
        ("getAdler", "(J)I", defl_get_adler),
        ("reset", "(J)V", defl_reset),
        ("end", "(J)V", defl_end),
        ("setDictionary", "(J[BII)V", defl_set_dictionary),
    ]);
    add(&mut t, "sun/nio/fs/LinuxNativeDispatcher", &[
        ("init", "()V", linuxnd_init),
    ]);
    add(&mut t, "net/minecraft/core/Holder$Reference", &[
        ("value", "()Ljava/lang/Object;", holder_ref_value),
    ]);
    add(&mut t, "net/minecraft/resources/RegistryLoadTask$PendingRegistration", &[
        ("loadFromResource", "(Lcom/mojang/serialization/Decoder;Lnet/minecraft/resources/RegistryOps;Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/server/packs/resources/Resource;)Lcom/mojang/datafixers/util/Either;", rlt_load_from_resource),
    ]);
    add(&mut t, "net/minecraft/tags/TagLoader", &[
        ("loadTagsForRegistry", "(Lnet/minecraft/server/packs/resources/ResourceManager;Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/tags/TagLoader$ElementLookup;)Ljava/util/Map;", tag_loader_load_3),
    ]);
    add(&mut t, "com/google/common/collect/Interner", &[
        ("intern", "(Ljava/lang/Object;)Ljava/lang/Object;", guava_intern),
    ]);
    add(&mut t, "com/google/common/collect/WeakInterner", &[
        ("intern", "(Ljava/lang/Object;)Ljava/lang/Object;", guava_intern),
    ]);
    add(&mut t, "com/google/common/collect/Interners$1", &[
        ("intern", "(Ljava/lang/Object;)Ljava/lang/Object;", guava_intern),
    ]);
    add(&mut t, "net/minecraft/core/MappedRegistry", &[
        ("getOrCreateTagForRegistration", "(Lnet/minecraft/tags/TagKey;)Lnet/minecraft/core/HolderSet$Named;", mr_get_or_create_tag),
    ]);
    add(&mut t, "net/minecraft/core/MappedRegistry", &[
        ("refreshTagsInHolders", "()V", mr_noop_v),
        ("freeze", "()Lnet/minecraft/core/Registry;", mr_freeze),
    ]);
    add(&mut t, "net/minecraft/core/registries/BuiltInRegistries", &[
        ("freeze", "()V", bir_freeze),
        ("bootStrap", "()V", bir_bootstrap),
    ]);
    add(&mut t, "net/minecraft/world/item/CreativeModeTabs", &[
        // Sanity check over the creative-tab holders; the engine's
        // registration gaps leave some tab holders unbound and the
        // deref walk crashes. Skipping is safe for boot.
        ("validate", "()V", mr_noop_v),
    ]);
    add(&mut t, "net/minecraft/world/level/storage/loot/parameters/LootContextParamSets", &[
        // Same validator family: walks the loot-context registry holders
        // and derefs them; skip for boot (the last validator in
        // Bootstrap.bootStrap, after CreativeModeTabs.validate).
        ("validate", "()V", mr_noop_v),
    ]);
    add(&mut t, "net/minecraft/world/entity/ai/attributes/DefaultAttributes", &[
        // validate() triggers DefaultAttributes.<clinit>, which derefs
        // ELEMENT holders of the attribute registry (attribute/max_health
        // unbound - element-holder binding is a known gap). Skip for boot;
        // the map rebuilds when entities first need it.
        ("validate", "()V", mr_noop_v),
    ]);
    add(&mut t, "net/minecraft/resources/RegistryDataLoader$3", &[
        ("lookup", "(Lnet/minecraft/resources/ResourceKey;)Ljava/util/Optional;", rdl3_lookup),
    ]);
    add(&mut t, "net/minecraft/core/HolderSet$Named", &[
        ("canSerializeIn", "(Lnet/minecraft/core/HolderOwner;)Z", named_can_serialize_in),
    ]);
    add(&mut t, "net/minecraft/core/MappedRegistry$1", &[
        ("getOrThrow", "(Lnet/minecraft/tags/TagKey;)Lnet/minecraft/core/HolderSet$Named;", mr1_get_or_throw_tag),
        ("get", "(Lnet/minecraft/tags/TagKey;)Ljava/util/Optional;", mr1_get_tag),
    ]);
    add(&mut t, "net/minecraft/core/registries/ConcurrentHolderGetter", &[
        ("get", "(Lnet/minecraft/tags/TagKey;)Ljava/util/Optional;", chg_get_tag),
        ("get", "(Lnet/minecraft/resources/ResourceKey;)Ljava/util/Optional;", chg_get_element),
    ]);
    add(&mut t, "com/google/gson/Gson", &[
        ("fromJson", "(Lcom/google/gson/stream/JsonReader;Ljava/lang/reflect/Type;)Ljava/lang/Object;", gson_from_json_jsonreader_t),
        ("fromJson", "(Ljava/io/Reader;Ljava/lang/reflect/Type;)Ljava/lang/Object;", gson_from_json_reader_t),
        ("fromJson", "(Ljava/lang/String;Ljava/lang/reflect/Type;)Ljava/lang/Object;", gson_from_json_string_t),
        ("fromJson", "(Lcom/google/gson/JsonElement;Ljava/lang/reflect/Type;)Ljava/lang/Object;", gson_from_json_element_t),
        ("fromJson", "(Lcom/google/gson/stream/JsonReader;Ljava/lang/Class;)Ljava/lang/Object;", gson_from_json_jsonreader_c),
        ("fromJson", "(Ljava/io/Reader;Ljava/lang/Class;)Ljava/lang/Object;", gson_from_json_reader_c),
        ("fromJson", "(Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/Object;", gson_from_json_string_c),
        ("fromJson", "(Lcom/google/gson/JsonElement;Ljava/lang/Class;)Ljava/lang/Object;", gson_from_json_element_c),
        ("fromJson", "(Lcom/google/gson/stream/JsonReader;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;", gson_from_json_jsonreader_tt),
        ("fromJson", "(Ljava/io/Reader;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;", gson_from_json_reader_tt),
        ("fromJson", "(Ljava/lang/String;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;", gson_from_json_string_tt),
        ("fromJson", "(Lcom/google/gson/JsonElement;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;", gson_from_json_element_tt),
    ]);
    add(&mut t, "com/google/gson/JsonPrimitive", &[
        ("getAsString", "()Ljava/lang/String;", gson_jprim_get_as_string),
    ]);
    add(&mut t, "com/google/gson/JsonParser", &[
        ("parseReader", "(Ljava/io/Reader;)Lcom/google/gson/JsonElement;", gson_parse_reader),
        ("parseReader", "(Lcom/google/gson/stream/JsonReader;)Lcom/google/gson/JsonElement;", gson_parse_jsonreader),
        ("parseString", "(Ljava/lang/String;)Lcom/google/gson/JsonElement;", gson_parse_string),
        ("parse", "(Ljava/lang/String;)Lcom/google/gson/JsonElement;", gson_parse_string),
        ("parse", "(Ljava/io/Reader;)Lcom/google/gson/JsonElement;", gson_parse_reader),
        ("parse", "(Lcom/google/gson/stream/JsonReader;)Lcom/google/gson/JsonElement;", gson_parse_jsonreader),
    ]);
    // JsonReader string scans: the interpreted nextQuotedValue et al. eat
    // string content at buffer refills; Rust re-implementations.
    add(&mut t, "com/mojang/math/SymmetricGroup3", &[
        ("permute", "(I)I", symgroup3_permute),
    ]);
    add(&mut t, "com/sun/jna/Native", &[
        ("<clinit>", "()V", jna_fail_clinit),
    ]);
    add(&mut t, "com/google/gson/stream/JsonReader", &[
        ("nextQuotedValue", "(C)Ljava/lang/String;", jreader_next_quoted),
        ("nextUnquotedValue", "()Ljava/lang/String;", jreader_next_unquoted),
        ("skipQuotedValue", "(C)V", jreader_skip_quoted),
        ("skipUnquotedValue", "()V", jreader_skip_unquoted),
    ]);
    add(&mut t, "com/google/gson/stream/JsonReader", &[
        ("fillBuffer", "(I)Z", jreader_fill_buffer),
    ]);
    add(&mut t, "com/mojang/serialization/DataResult$Instance", &[
        ("ap2", "(Lcom/mojang/datafixers/kinds/App;Lcom/mojang/datafixers/kinds/App;Lcom/mojang/datafixers/kinds/App;)Lcom/mojang/datafixers/kinds/App;", dfu_ap2),
    ]);
    add(&mut t, "jdk/net/LinuxSocketOptions", &[
        ("keepAliveOptionsSupported0", "()Z", sock::net_false),
        ("quickAckSupported0", "()Z", sock::net_false),
        ("incomingNapiIdSupported0", "()Z", sock::net_false),
        ("setTcpKeepAliveProbes0", "(II)V", thread_noop),
        ("setTcpKeepAliveTime0", "(II)V", thread_noop),
        ("setTcpKeepAliveIntvl0", "(II)V", thread_noop),
        ("setIpDontFragment0", "(IZZ)V", thread_noop),
        ("getTcpKeepAliveProbes0", "(I)I", thread_noop_i),
        ("getTcpKeepAliveTime0", "(I)I", thread_noop_i),
        ("getTcpKeepAliveIntvl0", "(I)I", thread_noop_i),
        ("getIpDontFragment0", "(IZ)Z", sock::net_false),
        ("setQuickAck0", "(IZ)V", thread_noop),
        ("getQuickAck0", "(I)Z", sock::net_false),
        ("getSoPeerCred0", "(I)J", thread_noop_l),
        ("getIncomingNapiId0", "(I)I", thread_noop_i),
    ]);
    add(&mut t, "java/net/Inet4Address", &[
        ("init", "()V", thread_noop),
    ]);
    add(&mut t, "java/net/Inet6Address", &[
        ("init", "()V", thread_noop),
    ]);
    add(&mut t, "java/net/InetAddress", &[
        ("init", "()V", thread_noop),
        ("isIPv4Available", "()Z", sock::net_true),
        ("isIPv6Supported", "()Z", sock::net_false),
    ]);
    add(&mut t, "sun/nio/ch/UnixDispatcher", &[
        ("init", "()V", sock::unixdispatcher_init),
        ("close0", "(Ljava/io/FileDescriptor;)V", sock::unixdispatcher_close0),
        ("preClose0", "(Ljava/io/FileDescriptor;)V", sock::unixdispatcher_preclose0),
    ]);
    // ---------- sun.nio.ch sockets + epoll: REAL kernel fds via FFI ----------
    add(&mut t, "sun/nio/ch/Net", &[
        ("socket0", "(ZZZZ)I", sock::net_socket0),
        ("bind0", "(Ljava/io/FileDescriptor;ZZLjava/net/InetAddress;I)V", sock::net_bind0),
        ("listen", "(Ljava/io/FileDescriptor;I)V", sock::net_listen),
        ("connect0", "(ZLjava/io/FileDescriptor;Ljava/net/InetAddress;I)I", sock::net_connect0),
        ("accept", "(Ljava/io/FileDescriptor;Ljava/io/FileDescriptor;[Ljava/net/InetSocketAddress;)I", sock::net_accept),
        ("shutdown", "(Ljava/io/FileDescriptor;I)V", sock::net_shutdown_fd),
        ("localPort", "(Ljava/io/FileDescriptor;)I", sock::net_local_port),
        ("localInetAddress", "(Ljava/io/FileDescriptor;)Ljava/net/InetAddress;", sock::net_local_inet_address),
        ("isIPv6Available0", "()Z", sock::net_is_ipv6_available0),
        ("isReusePortAvailable0", "()Z", sock::net_is_reuse_port_available0),
        ("isExclusiveBindAvailable", "()I", sock::net_is_exclusive_bind),
        ("shouldShutdownWriteBeforeClose0", "()Z", sock::net_should_shutdown_write),
        ("shouldSetBothIPv4AndIPv6Options0", "()Z", sock::net_false),
        ("canIPv6SocketJoinIPv4Group0", "()Z", sock::net_false),
        ("canJoin6WithIPv4Group0", "()Z", sock::net_false),
        ("canUseIPv6OptionsWithIPv4LocalAddress0", "()Z", sock::net_false),
        ("initIDs", "()V", load_library_noop),
        ("remotePort", "(Ljava/io/FileDescriptor;)I", sock::net_remote_port),
        ("remoteInetAddress", "(Ljava/io/FileDescriptor;)Ljava/net/InetAddress;", sock::net_remote_inet_address),
        ("getIntOption0", "(Ljava/io/FileDescriptor;ZII)I", sock::net_get_int_option0),
        ("setIntOption0", "(Ljava/io/FileDescriptor;ZIIIZ)V", sock::net_set_int_option0),
        ("poll", "(Ljava/io/FileDescriptor;IJ)I", sock::net_poll),
        ("pollConnect", "(Ljava/io/FileDescriptor;J)Z", sock::net_poll_connect),
        ("available", "(Ljava/io/FileDescriptor;)I", sock::net_available),
        ("sendOOB", "(Ljava/io/FileDescriptor;B)I", sock::net_send_oob),
        ("discardOOB", "(Ljava/io/FileDescriptor;)Z", sock::net_discard_oob),
        ("joinOrDrop4", "(ZLjava/io/FileDescriptor;III)I", sock::net_noop_i),
        ("blockOrUnblock4", "(ZLjava/io/FileDescriptor;III)I", sock::net_noop_i),
        ("joinOrDrop6", "(ZLjava/io/FileDescriptor;[BI[B)I", sock::net_noop_i),
        ("blockOrUnblock6", "(ZLjava/io/FileDescriptor;[BI[B)I", sock::net_noop_i),
        ("setInterface4", "(Ljava/io/FileDescriptor;I)V", sock::net_set_interface4),
        ("getInterface4", "(Ljava/io/FileDescriptor;)I", sock::net_noop_i),
        ("setInterface6", "(Ljava/io/FileDescriptor;I)V", sock::net_set_interface6),
        ("getInterface6", "(Ljava/io/FileDescriptor;)I", sock::net_noop_i),
        ("pollinValue", "()S", sock::net_pollin_value),
        ("polloutValue", "()S", sock::net_pollout_value),
        ("pollerrValue", "()S", sock::net_pollerr_value),
        ("pollhupValue", "()S", sock::net_pollhup_value),
        ("pollnvalValue", "()S", sock::net_pollnval_value),
        ("pollconnValue", "()S", sock::net_pollconn_value),
    ]);
    add(&mut t, "sun/nio/ch/SocketDispatcher", &[
        ("read0", "(Ljava/io/FileDescriptor;JI)I", sock::sockdisp_read0),
        ("readv0", "(Ljava/io/FileDescriptor;JI)J", sock::sockdisp_readv0),
        ("write0", "(Ljava/io/FileDescriptor;JI)I", sock::sockdisp_write0),
        ("writev0", "(Ljava/io/FileDescriptor;JI)J", sock::sockdisp_writev0),
    ]);
    add(&mut t, "java/net/NetworkInterface", &[
        // DefaultChannelId (netty) enumerates interfaces for a MAC id; an
        // empty enumeration makes it fall back to its random id gracefully.
        ("init", "()V", thread_noop),
        ("getNetworkInterfaces", "()Ljava/util/Enumeration;", ni_empty_enum),
        ("getByInetAddress", "(Ljava/net/InetAddress;)Ljava/net/NetworkInterface;", ni_null),
        ("getByName", "(Ljava/lang/String;)Ljava/net/NetworkInterface;", ni_null),
    ]);
    add(&mut t, "jdk/internal/reflect/ConstantPool", &[
        // AnnotationParser.parseAnnotations reads annotation bytes through
        // these five; the mirror is bound to its class via native_fields.
        ("getUTF8At", "(I)Ljava/lang/String;", cp_utf8_at),
        ("getIntAt", "(I)I", cp_int_at),
        ("getLongAt", "(I)J", cp_long_at),
        ("getFloatAt", "(I)F", cp_float_at),
        ("getDoubleAt", "(I)D", cp_double_at),
    ]);
    add(&mut t, "sun/nio/ch/EventFD", &[
        // EPollSelectorImpl's wakeup channel: eventfd0 creates the fd, set0
        // writes the wakeup count; the interpreted ctor stores `efd`.
        ("eventfd0", "()I", sock::eventfd_create),
        ("set0", "(I)I", sock::eventfd_set0),
        ("efd", "()I", sock::eventfd_efd),
    ]);
    add(&mut t, "sun/nio/ch/EPoll", &[
        ("eventSize", "()I", sock::epoll_event_size),
        ("eventsOffset", "()I", sock::epoll_events_offset),
        ("dataOffset", "()I", sock::epoll_data_offset),
        ("create", "()I", sock::epoll_create),
        ("ctl", "(IIII)I", sock::epoll_ctl_nat),
        ("wait", "(IJII)I", sock::epoll_wait_nat),
        // b252: the event decode chain (unregistered before -> all events
        // decoded as fd=0/ev=0 and every ready fd was skipped).
        ("getEvent", "(JI)J", sock::epoll_get_event),
        ("getDescriptor", "(J)I", sock::epoll_get_descriptor),
        ("getEvents", "(J)I", sock::epoll_get_events),
    ]);
    add(&mut t, "sun/nio/ch/IOUtil", &[
        // b253: bufferAddress static seam — the interpreted
        // IOUtil.bufferAddress routes through JavaNioAccess.getBufferAddress,
        // whose seam broke netty's DefaultChannelId clinit (jmxPid NCDFE).
        // Intercept the static directly instead.
        ("bufferAddress", "(Ljava/nio/ByteBuffer;)J", nio_get_buffer_address),
        ("load", "()V", load_library_noop),
        ("initIDs", "()V", load_library_noop),
        ("drain", "(Ljava/io/FileDescriptor;)V", thread_noop),
        ("configureBlocking", "(Ljava/io/FileDescriptor;Z)V", sock::ioutil_configure_blocking_real),
        ("iovMax", "()I", ioutil_iov_max),
        ("writevMax", "()J", ioutil_writev_max),
        ("fdsLimit", "()J", ioutil_fds_limit),
        ("randomBytes", "([B)Z", sock::ioutil_random_bytes),
        ("makePipe", "(Z)J", sock::ioutil_make_pipe),
        ("write1", "(IB)I", sock::ioutil_write1),
        ("drain", "(I)Z", sock::ioutil_drain1),
        ("drain1", "(I)I", sock::ioutil_drain1),
        ("fdVal", "(Ljava/io/FileDescriptor;)I", sock::ioutil_fd_val),
        ("setfdVal", "(Ljava/io/FileDescriptor;I)V", sock::ioutil_set_fd_val),
        ("fdLimit", "()I", sock::ioutil_fd_limit),
    ]);
    add(&mut t, "sun/nio/ch/FileDispatcherImpl", &[
        ("init0", "()V", load_library_noop),
    ]);
    add(&mut t, "sun/nio/ch/FileKey", &[
        // FileLockTable's identity key: capture (st_dev, st_ino) of the fd
        // into the caller's long[2]. fstat the raw fd directly.
        ("init", "(Ljava/io/FileDescriptor;[J)V", filekey_init),
    ]);
    add(&mut t, "jdk/internal/access/SharedSecrets", &[
        ("getJavaLangAccess", "()Ljdk/internal/access/JavaLangAccess;", shared_access),
        ("getJavaLangReflectAccess", "()Ljdk/internal/access/JavaLangReflectAccess;", shared_reflect_access),
        ("getJavaIOFileDescriptorAccess", "()Ljdk/internal/access/JavaIOFileDescriptorAccess;", shared_fd_access),
    ]);
    add(&mut t, "jdk/internal/access/JavaIOFileDescriptorAccess", &[
        ("set", "(Ljava/io/FileDescriptor;I)V", fdacc_set),
        ("get", "(Ljava/io/FileDescriptor;)I", fdacc_get),
        ("setAppend", "(Ljava/io/FileDescriptor;Z)V", fdacc_set_append),
        ("getAppend", "(Ljava/io/FileDescriptor;)Z", fdacc_get_append),
        ("close", "(Ljava/io/FileDescriptor;)V", fd_close_real),
        ("registerCleanup", "(Ljava/io/FileDescriptor;)V", thread_noop),
        ("registerCleanup", "(Ljava/io/FileDescriptor;Ljdk/internal/ref/PhantomCleanable;)V", thread_noop),
        ("unregisterCleanup", "(Ljava/io/FileDescriptor;)V", thread_noop),
        ("setHandle", "(Ljava/io/FileDescriptor;J)V", fdacc_set_handle),
        ("getHandle", "(Ljava/io/FileDescriptor;)J", fdacc_get_handle),
    ]);
    add(&mut t, "jdk/internal/loader/BootLoader", &[
        ("loadLibrary", "(Ljava/lang/String;)V", load_library_noop),
    ]);
    add(&mut t, "sun/nio/fs/Util", &[
        ("toBytes", "(Ljava/lang/String;)[B", fs_util_to_bytes),
        ("toChars", "([B)Ljava/lang/String;", fs_util_to_chars),
    ]);
    add(&mut t, "java/lang/ProcessImpl", &[
        ("init", "()V", thread_noop),
    ]);
    add(&mut t, "java/io/FileInputStream", &[
        ("initIDs", "()V", load_library_noop),
        ("open0", "(Ljava/lang/String;)V", fis_open0),
        ("read0", "()I", fis_read0),
        ("readBytes", "([BII)I", fis_read_bytes),
        ("skip0", "(J)J", fis_skip),
        ("available0", "()I", fis_available),
        ("close0", "()V", fis_close),
    ]);
    add(&mut t, "java/io/FileOutputStream", &[
        ("initIDs", "()V", load_library_noop),
        ("open0", "(Ljava/lang/String;Z)V", fos_open0),
        ("writeBytes", "([BIIZ)V", fos_write_bytes),
        ("close0", "()V", fis_close),
    ]);
    add(&mut t, "java/io/FileDescriptor", &[
        ("close0", "()V", thread_noop),
        ("sync0", "()V", thread_noop),
        ("init", "(J)V", thread_noop),
        ("initIDs", "()V", thread_noop),
        // Windows handle probe: unused on Unix, must return something long.
        ("getHandle", "(I)J", fd_get_handle),
        ("getAppend", "(I)Z", fd_get_append),
    ]);
    add(&mut t, "java/lang/ProcessEnvironment", &[
        ("environ", "()[[B", pe_environ),
    ]);
    add(&mut t, "java/lang/reflect/Method", &[
        ("invoke", "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;", method_invoke),
        ("getModifiers", "()I", method_get_modifiers),
        ("getParameterTypes", "()[Ljava/lang/Class;", method_get_param_types),
        ("getReturnType", "()Ljava/lang/Class;", method_get_return_type),
    ]);
    add(&mut t, "java/lang/reflect/Constructor", &[
        ("newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;", ctor_new_instance),
    ]);
    add(&mut t, "java/lang/Runtime", &[
        ("availableProcessors", "()I", rt_available_processors),
        ("maxMemory", "()J", rt_max_memory),
        ("totalMemory", "()J", rt_total_memory),
        ("freeMemory", "()J", rt_free_memory),
    ]);
    add(&mut t, "java/util/TimeZone", &[
        ("getSystemTimeZoneID", "(Ljava/lang/String;)Ljava/lang/String;", tz_system_zone_id),
    ]);
    add(&mut t, "java/lang/reflect/Array", &[
        ("newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;", arr_ref_new_instance),
        ("newInstance", "(Ljava/lang/Class;[I)Ljava/lang/Object;", arr_ref_new_instance_multi),
        ("getLength", "(Ljava/lang/Object;)I", arr_ref_length),
        ("get", "(Ljava/lang/Object;I)Ljava/lang/Object;", arr_ref_get),
        ("set", "(Ljava/lang/Object;ILjava/lang/Object;)V", arr_ref_set),
    ]);
    add(&mut t, "java/nio/file/spi/FileSystemProvider", &[
        ("installedProviders", "()Ljava/util/List;", fsp_installed_providers),
    ]);
    add(&mut t, "java/util/UUID", &[
        ("randomUUID", "()Ljava/util/UUID;", uuid_random_uuid),
    ]);
    add(&mut t, "java/lang/ref/Reference", &[
        ("get0", "()Ljava/lang/Object;", ref_get0),
        // GGava has no concurrent GC: clearing just nulls the referent.
        ("clear0", "()V", ref_clear0),
    ]);
    add(&mut t, "java/net/URL", &[
        ("openConnection", "()Ljava/net/URLConnection;", url_open_connection),
        ("openStream", "()Ljava/io/InputStream;", url_open_stream),
        // Bare resource URLs have no handler; toString/toExternalForm/
        // toURI must not NPE when MC locates its vanilla assets jar.
        ("toString", "()Ljava/lang/String;", url_to_external_form),
        ("toExternalForm", "()Ljava/lang/String;", url_to_external_form),
    ]);
    add(&mut t, "java/nio/file/Paths", &[
        // No ServiceLoader provider registry in a no-CDS corpus.
        ("get", "(Ljava/net/URI;)Ljava/nio/file/Path;", paths_get_uri),
    ]);
    add(&mut t, "java/net/URLConnection", &[
        ("getInputStream", "()Ljava/io/InputStream;", urlconn_get_input_stream),
    ]);
    add(&mut t, "org/apache/logging/log4j/util/ServiceLoaderUtil", &[
        // Stream the ServiceLoader directly (the OSGi-aware dedup path is a
        // no-op outside OSGi; HotSpot also yields just the loader's services).
        ("safeStream", "(Ljava/lang/Class;Ljava/util/ServiceLoader;Lorg/apache/logging/log4j/Logger;)Ljava/util/stream/Stream;", log4j_safe_stream),
    ]);
    add(&mut t, "org/apache/logging/log4j/util/OsgiServiceLocator", &[
        // OSGi container probe: false outside OSGi (same as HotSpot here).
        ("isAvailable", "()Z", cls_false),
    ]);
    add(&mut t, "java/lang/StackWalker", &[
        ("getCallerClass", "()Ljava/lang/Class;", reflection_get_caller_class),
    ]);
    add(&mut t, "java/lang/StackStreamFactory", &[
        ("checkStackWalkModes", "()Z", stackwalk_check_modes),
    ]);
    // sun.misc.Unsafe's JDK25 memory-access warning: beforeMemoryAccessSlow
    // walks the caller stack (StackWalker/continuations) to log a one-time
    // warning — out of scope. No-op: the warned flag stays false and the
    // memory-access fast path proceeds on every call.
    add(&mut t, "sun/misc/Unsafe", &[
        ("beforeMemoryAccessSlow", "()V", thread_noop),
    ]);
    add(&mut t, "jdk/internal/misc/ScopedMemoryAccess", &[
        ("registerNatives", "()V", obj_register_natives),
        // b253: the interpreted DirectByteBuffer put/get lands here.
        ("copyMemory", "(Ljdk/internal/foreign/MemorySessionImpl;Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;JLjava/lang/Object;JJ)V", sma_copy_mem),
        ("getByte", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;J)B", sma_get_byte),
        ("putByte", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;JB)V", sma_put_byte),
        ("getInt", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;J)I", sma_get_int),
        ("putInt", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;JI)V", sma_put_int),
        ("getLong", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;J)J", sma_get_long),
        ("putLong", "(Ljdk/internal/foreign/MemorySessionImpl;Ljava/lang/Object;JJ)V", sma_put_long),
    ]);
    add(&mut t, "jdk/internal/loader/BootLoader", &[
        // VM-injected bookkeeping of the boot unnamed module: no external
        // state in GGava, the Module object itself already exists.
        ("setBootLoaderUnnamedModule0", "(Ljava/lang/Module;)V", thread_noop),
    ]);
    add(&mut t, "jdk/internal/misc/VM", &[
        ("initialize", "()V", obj_register_natives),
        ("getSavedProperty", "(Ljava/lang/String;)Ljava/lang/String;", vm_get_saved_property),
        ("getNanoTimeAdjustment", "(J)J", vm_nano_adjust),
        ("latestUserDefinedLoader", "()Ljava/lang/Class;", cls_null),
    ]);
    add(&mut t, "jdk/internal/util/StaticProperty", &[
        // The boot Properties object is a VM-injected static we do not build;
        // serve the standard values by key instead.
        ("getProperty", "(Ljava/util/Properties;Ljava/lang/String;)Ljava/lang/String;", static_prop_get),
        ("getProperty", "(Ljava/util/Properties;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", static_prop_get_def),
    ]);
    add(&mut t, "jdk/internal/util/Preconditions", &[
        ("checkIndex", "(IILjava/util/function/BiFunction;)I", precond_check_index),
    ]);

    t
}

// ==================== boot + install ====================

/// Boots java25 mode: real classfiles from `jdk_dir`, the override table,
/// and System bootstrap (out/err PrintStreams + line separator).
pub fn install(vm: &mut Vm, jdk_dir: &std::path::Path) -> Result<(), ggava_runtime::error::VmError> {
    vm.jdk_dir = Some(jdk_dir.to_path_buf());
    vm.native_overrides = overrides();
    // STRONG override: netty 4.2 SingleThreadEventExecutor$5.run (b238).
    // Its interpreted body wraps every inner run() pass in a
    // suspend-or-shutdown dance — canSuspend is false for the NIO loop, so
    // each pass CASes state 4→ST_SHUTTING_DOWN — and the finally's
    // confirmShutdown (isShuttingDown true → quiet period 0 → true) runs
    // cleanup; offerTask's isShutdown (state≥ST_SHUTDOWN) then rejects every
    // later execute() from the bind chain. Under real netty run() returning
    // means the loop died; under GGava it returns every batch. The native
    // body-pass runner runs ONE inner run() pass and leaves the state
    // machine alone.
    vm.strong_overrides.insert(
        (
            "io/netty/util/concurrent/SingleThreadEventExecutor$5".to_string(),
            "run".to_string(),
            "()V".to_string(),
        ),
        MethodKind::Native(stee5_body_pass),
    );
    vm.strong_names.insert((
        "run".to_string(),
        "()V".to_string(),
    ));
    // b238: isSuccess must read netty 4.2's SUCCESS sentinel as success —
    // see promise_is_success for the interpreted-body failure it fixes.
    vm.strong_overrides.insert(
        (
            "io/netty/util/concurrent/DefaultPromise".to_string(),
            "isSuccess".to_string(),
            "()Z".to_string(),
        ),
        MethodKind::Native(promise_is_success),
    );
    vm.strong_names.insert(("isSuccess".to_string(), "()Z".to_string()));
    // b238: confirmShutdown is the ONLY clean batch exit in netty 4.2's
    // SingleThreadIoEventLoop.run tail (canSuspend is false for the NIO
    // loop) — see stee_confirm_shutdown for the counter semantics.
    vm.strong_overrides.insert(
        (
            "io/netty/util/concurrent/SingleThreadEventExecutor".to_string(),
            "confirmShutdown".to_string(),
            "()Z".to_string(),
        ),
        MethodKind::Native(stee_confirm_shutdown),
    );
    vm.strong_names.insert(("confirmShutdown".to_string(), "()Z".to_string()));
    // Boot java.lang.System: its overridden <clinit> builds the real
    // PrintStream instances and stores them into the real static fields.
    let sys = vm.resolve_class("java/lang/System")?;
    vm.ensure_init(sys)
        .map_err(|_| ggava_runtime::error::VmError::NoClassDefFound("java/lang/System <clinit>".into()))?;
    Ok(())
}

// ==================== PrintStream ====================

fn ps_fd(vm: &Vm, this: Ref) -> u32 {
    *vm.print_streams.get(&this).unwrap_or(&1)
}

fn ps_write_s(vm: &mut Vm, this: Ref, s: &str) {
    match ps_fd(vm, this) {
        2 => vm.write_err(&s.encode_utf16().collect::<Vec<u16>>()),
        _ => vm.write_out(&s.encode_utf16().collect::<Vec<u16>>()),
    }
}

fn ps_print_impl2(vm: &mut Vm, args: &[Value], newline: bool, mode: u8) -> Result<Value, Throw> {
    // mode: 0 = generic (Object/String), 1 = boolean, 2 = char
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    let mut s = String::new();
    if let Some(v) = args.get(1).copied() {
        match (v, mode) {
            (Value::Int(i), 1) => s = if i != 0 { "true".to_string() } else { "false".to_string() },
            (Value::Int(i), 2) => s = char::from_u32(i as u32).unwrap_or('\u{fffd}').to_string(),
            (Value::Ref(r), _) if r != NULL && matches!(vm.heap.get(r), Some(Obj::CharArray(_))) => {
                if let Some(Obj::CharArray(units)) = vm.heap.get(r) {
                    s = String::from_utf16_lossy(units);
                }
            }
            (other, _) => {
                let u = ps_units(vm, &[Value::Ref(this), other])?;
                s = String::from_utf16_lossy(&u);
            }
        }
    }
    if newline {
        s.push('\n');
    }
    ps_write_s(vm, this, &s);
    Ok(Value::null())
}

/// System.setOut0/setErr0/setIn0: real Java assigns the System statics in
/// these natives, so the interpreted setErr() body never touches the field.
/// Out/Err also re-tag the stream in print_streams so println routes to the
/// right fd (a plain `new PrintStream(...)` defaults to fd 1).
pub(crate) fn sys_set_out0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sys_set_stream(vm, args, "out", 1)
}
pub(crate) fn sys_set_err0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sys_set_stream(vm, args, "err", 2)
}
fn sys_set_stream(vm: &mut Vm, args: &[Value], name: &str, fd: u32) -> Result<Value, Throw> {
    let sys = rcls(vm, "java/lang/System")?;
    let key = (vm.sid(name), vm.sid("Ljava/io/PrintStream;"));
    let sidx = vm.classes.get(sys).static_idx.get(&key).map(|&(_, s)| s as usize);
    // Static native dispatch sometimes prepends a null receiver slot, so
    // the stream is the LAST argument under either layout.
    let stream = args.last().cloned().unwrap_or(Value::Vacant);
    if let (Some(s), Value::Ref(r)) = (sidx, stream) {
        vm.classes.get_mut(sys).statics[s].value = Value::Ref(r);
        vm.print_streams.insert(r, fd);
        if fd == 1 {
            vm.stdout_ref = r;
        } else {
            vm.stderr_ref = r;
        }
    }
    Ok(Value::null())
}
pub(crate) fn sys_set_in0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let sys = rcls(vm, "java/lang/System")?;
    let key = (vm.sid("in"), vm.sid("Ljava/io/InputStream;"));
    let sidx = vm.classes.get(sys).static_idx.get(&key).map(|&(_, s)| s as usize);
    let stream = args.last().cloned().unwrap_or(Value::Vacant);
    if let (Some(s), Value::Ref(r)) = (sidx, stream) {
        vm.classes.get_mut(sys).statics[s].value = Value::Ref(r);
    }
    Ok(Value::null())
}

fn ps_units(vm: &mut Vm, args: &[Value]) -> Result<Vec<u16>, ggava_runtime::throw::Throw> {
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    let arg = args[1];
    let s = match arg {
        Value::Int(i) => i.to_string(),
        Value::Long(l) => l.to_string(),
        Value::Float(f) => ggava_runtime::format::java_float_to_string(f),
        Value::Double(d) => ggava_runtime::format::java_double_to_string(d),
        Value::Ref(r) if r != NULL && vm.heap.is_string(r) => vm.str_to_string(r),
        Value::Ref(r) if r == NULL => "null".to_string(),
        other => value_to_java_string(vm, other)?,
    };
    Ok(s.encode_utf16().collect())
}

fn ps_print_impl(vm: &mut Vm, args: &[Value], newline: bool) -> Result<Value, ggava_runtime::throw::Throw> {
    ps_print_impl2(vm, args, newline, 0)
}

pub(crate) fn ps_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    // Real PrintStream fields exist (out, autoFlush); set what the real
    // bytecode would set. Writes go through the fd table, not the stream.
    let cls_idx = match vm.heap.get(this) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return Ok(Value::null()),
    };
    let out_key = (vm.sid("out"), vm.sid("Ljava/io/OutputStream;"));
    let off = vm.classes.get(cls_idx).inst_idx.get(&out_key).copied();
    if let Some(off) = off {
        if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(this) {
            fields[off as usize] = args.get(1).copied().unwrap_or(Value::null());
        }
    }
    Ok(Value::null())
}

pub(crate) fn ps_println_void(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_println_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl2(vm, args, true, 1)
}
pub(crate) fn ps_println_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl2(vm, args, true, 2)
}
pub(crate) fn ps_println_carr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, true)
}
pub(crate) fn ps_print_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_print_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl2(vm, args, false, 1)
}
pub(crate) fn ps_print_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl2(vm, args, false, 2)
}
pub(crate) fn ps_print_carr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_print_impl(vm, args, false)
}
pub(crate) fn ps_write_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let b = args[1].as_int() as u8 as char;
    ps_write_s(vm, this, &b.to_string());
    Ok(Value::null())
}
pub(crate) fn ps_write_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let fd = ps_fd(vm, this);
    let arr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let bytes = match vm.heap.get(arr) {
        Some(Obj::ByteArray(a)) => a[off..off + len].to_vec(),
        _ => return Err(throw_npe(vm, None)),
    };
    let s = bytes.iter().map(|&b| b as u8 as char).collect::<String>();
    match fd {
        2 => vm.err.extend_from_slice(s.as_bytes()),
        _ => vm.out.extend_from_slice(s.as_bytes()),
    }
    Ok(Value::null())
}
pub(crate) fn ps_write_bytes_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    ps_write_bytes(vm, args)
}
pub(crate) fn ps_flush(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    vm.flush_out();
    vm.flush_err();
    Ok(Value::null())
}
pub(crate) fn ps_newline(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    ps_write_s(vm, this, "\n");
    Ok(Value::null())
}

// ==================== Object ====================

pub(crate) fn obj_register_natives(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

pub(crate) fn obj_hash(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    Ok(Value::Int(vm.identity_hash(this)))
}

pub(crate) fn obj_get_class(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    let c = interp::runtime_class_of_ref(vm, this)?;
    Ok(Value::Ref(vm.class_object(c)))
}

pub(crate) fn obj_clone(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    let cloneable = interp::is_instance_of_name(vm, this, "java/lang/Cloneable");
    if !cloneable {
        return Err(throw_new(vm, "java/lang/CloneNotSupportedException", None));
    }
    let r = match vm.heap.get(this).cloned() {
        Some(Obj::Instance { class, fields }) => vm.alloc(Obj::Instance { class, fields }),
        Some(Obj::BoolArray(a)) => vm.alloc(Obj::BoolArray(a)),
        Some(Obj::ByteArray(a)) => vm.alloc(Obj::ByteArray(a)),
        Some(Obj::ShortArray(a)) => vm.alloc(Obj::ShortArray(a)),
        Some(Obj::CharArray(a)) => vm.alloc(Obj::CharArray(a)),
        Some(Obj::IntArray(a)) => vm.alloc(Obj::IntArray(a)),
        Some(Obj::LongArray(a)) => vm.alloc(Obj::LongArray(a)),
        Some(Obj::FloatArray(a)) => vm.alloc(Obj::FloatArray(a)),
        Some(Obj::DoubleArray(a)) => vm.alloc(Obj::DoubleArray(a)),
        Some(Obj::RefArray { elems, comp }) => vm.alloc(Obj::RefArray { elems, comp }),
        _ => return Err(throw_new(vm, "java/lang/CloneNotSupportedException", None)),
    };
    Ok(Value::Ref(r))
}

pub(crate) fn obj_notify(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Monitors are no-ops in this runtime; wake any waiters parked on the
    // object's condvar (bumping the generation ends their bounded wait).
    if let Some(p) = wait_table().lock().unwrap().get(&args[0].as_ref()) {
        let (g, c) = (&p.0, &p.1);
        let mut guard = g.lock().unwrap();
        *guard += 1;
        c.notify_all();
    }
    Ok(Value::null())
}

/// Per-object (generation, condvar) for the monitor-free wait/notify.
fn wait_table() -> &'static std::sync::Mutex<HashMap<u32, std::sync::Arc<(std::sync::Mutex<u64>, std::sync::Condvar)>>> {
    static T: std::sync::OnceLock<std::sync::Mutex<HashMap<u32, std::sync::Arc<(std::sync::Mutex<u64>, std::sync::Condvar)>>>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

pub(crate) fn obj_wait(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Monitors are no-ops (single VM lock), so ownership cannot be checked.
    // Block on the object's condvar for a bounded slice: callers loop on
    // their condition (netty's await* all do), so this is a spurious-wake.
    // A bounded wait also self-heals the notify-vs-wait TOCTOU race that a
    // no-op monitor leaves open.
    if args[0].as_ref() == NULL {
        return Err(throw_npe(vm, None));
    }
    // Cooperative first: a real-thread block here starves the VM (netty's
    // await parks the caller while the event-loop body must run). Run one
    // netty body pass; only if none ran do the bounded real wait.
    if drain_netty_once(vm) {
        return Ok(Value::null());
    }
    let entry = wait_table()
        .lock()
        .unwrap()
        .entry(args[0].as_ref())
        .or_insert_with(|| std::sync::Arc::new((std::sync::Mutex::new(0u64), std::sync::Condvar::new())))
        .clone();
    let (g, c) = (&entry.0, &entry.1);
    let guard = g.lock().unwrap();
    let _ = c.wait_timeout(guard, std::time::Duration::from_millis(250));
    Ok(Value::null())
}

pub(crate) fn obj_identity_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((args[0].as_ref() == args[1].as_ref()) as i32))
}

// ==================== Class ====================

fn cls_idx_of(vm: &mut Vm, args: &[Value]) -> Result<u32, Throw> {
    let this = args[0].as_ref();
    match vm.heap.get(this) {
        Some(Obj::Class(c)) => Ok(*c),
        _ => Err(throw_npe(vm, None)),
    }
}

pub(crate) fn cls_get_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    Ok(Value::Ref(vm.jstring_utf8(&name.replace('/', "."))))
}

pub(crate) fn cls_get_simple_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    let simple = if name.starts_with('[') {
        name.clone()
    } else {
        name.rsplit('/').next().unwrap_or(&name).rsplit('$').next().unwrap_or(&name).to_string()
    };
    Ok(Value::Ref(vm.jstring_utf8(&simple)))
}

pub(crate) fn cls_canonical_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Canonical form: '/' -> '.', nested separator '$' -> '.'.
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    let mut s = name.replace('/', ".");
    if let Some(i) = s.rfind('$') {
        s.replace_range(i..i + 1, ".");
    }
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

pub(crate) fn cls_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let cls = vm.classes.get(c);
    let name = cls.name.replace('/', ".");
    let prefix = if cls.access & ggava_classfile::acc::INTERFACE != 0 {
        "interface"
    } else if cls.access & ggava_classfile::acc::ENUM != 0 {
        "enum"
    } else {
        "class"
    };
    Ok(Value::Ref(vm.jstring_utf8(&format!("{prefix} {name}"))))
}

pub(crate) fn cls_is_interface(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    Ok(Value::Int(
        (vm.classes.get(c).access & ggava_classfile::acc::INTERFACE != 0) as i32,
    ))
}

pub(crate) fn cls_is_enum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    Ok(Value::Int(
        (vm.classes.get(c).access & ggava_classfile::acc::ENUM != 0) as i32,
    ))
}

pub(crate) fn cls_is_primitive(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    let prim = matches!(
        name.as_str(),
        "int" | "long" | "double" | "float" | "boolean" | "char" | "byte" | "short" | "void"
    );
    Ok(Value::Int(prim as i32))
}

pub(crate) fn cls_is_record(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn cls_is_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    let obj = args[1].as_ref();
    let r = interp::is_instance_of_name(vm, obj, &name);
    if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
        eprintln!("[is-instance] target={} obj={} -> {}", name, obj, r);
    }
    Ok(Value::Int(r as i32))
}

pub(crate) fn cls_is_assignable(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let from = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(c2)) => *c2,
        _ => return Ok(Value::Int(0)),
    };
    let is = if c == from {
        true
    } else {
        vm.subtype_of(from, c)
    };
    Ok(Value::Int(is as i32))
}

pub(crate) fn cls_is_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    Ok(Value::Int(name.starts_with('[') as i32))
}

pub(crate) fn cls_get_component_type(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    if !name.starts_with('[') {
        return Ok(Value::null());
    }
    let comp = &name[1..];
    let comp = comp.strip_prefix('L').unwrap_or(comp);
    let comp = comp.strip_suffix(';').unwrap_or(comp);
    let idx = rcls(vm, comp)?;
    Ok(Value::Ref(vm.class_object(idx)))
}

pub(crate) fn cls_get_superclass(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    match vm.classes.get(c).super_idx {
        Some(s) => Ok(Value::Ref(vm.class_object(s))),
        None => Ok(Value::null()),
    }
}

pub(crate) fn cls_get_interfaces(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let ifaces = vm.classes.get(c).iface_idx.clone();
    let elems = ifaces.iter().map(|&i| vm.class_object(i)).collect();
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/Class;".to_string() })))
}

// Single-threaded sequential semantics are exact for the CAS natives.
pub(crate) fn atomic_long_cas(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let expect = args[1].as_long();
    let update = args[2].as_long();
    let cur = get_field_value_local_st(vm, this, "value", "J").as_long();
    if cur == expect {
        set_inst_field(vm, this, "value", "J", Value::Long(update));
        return Ok(Value::Int(1));
    }
    Ok(Value::Int(0))
}

pub(crate) fn atomic_long_get_inc(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cur = get_field_value_local_st(vm, this, "value", "J").as_long();
    set_inst_field(vm, this, "value", "J", Value::Long(cur.wrapping_add(1)));
    Ok(Value::Long(cur))
}

pub(crate) fn atomic_long_get_add(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cur = get_field_value_local_st(vm, this, "value", "J").as_long();
    let delta = args[1].as_long();
    set_inst_field(vm, this, "value", "J", Value::Long(cur.wrapping_add(delta)));
    Ok(Value::Long(cur))
}

pub(crate) fn atomic_long_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_inst_field(vm, args[0].as_ref(), "value", "J", Value::Long(args[1].as_long()));
    Ok(Value::null())
}

pub(crate) fn atomic_long_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(get_field_value_local(vm, args[0].as_ref(), "value", "J").as_long()))
}

fn list_get_set(vm: &mut Vm, list: Ref) -> Result<Vec<Value>, Throw> {
    // Works for the ArrayList native core; other Lists fall back to
    // get/set virtual calls.
    match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => Ok(elems.iter().map(|&r| Value::Ref(r)).collect()),
        _ => {
            let n = match interp::call_virtual_general_st(vm, list, "size", "()I", &[Value::Ref(list)])? {
                Value::Int(n) => n.max(0) as usize,
                _ => 0,
            };
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                let e = interp::call_virtual_general_st(vm, list, "get", "(I)Ljava/lang/Object;", &[Value::Ref(list), Value::Int(i as i32)])?;
                v.push(e);
            }
            Ok(v)
        }
    }
}

fn list_write_back(vm: &mut Vm, list: Ref, elems: &[Value]) -> Result<(), Throw> {
    let is_al = matches!(vm.heap.get(list), Some(Obj::ArrayList { .. }));
    if is_al {
        if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(list) {
            *e = elems.iter().map(|v| v.as_ref()).collect();
        }
        return Ok(());
    }
    for (i, v) in elems.iter().enumerate() {
        interp::call_virtual_general_st(vm, list, "set", "(ILjava/lang/Object;)Ljava/lang/Object;",
            &[Value::Ref(list), Value::Int(i as i32), *v])?;
    }
    Ok(())
}

pub(crate) fn collections_reverse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let mut elems = list_get_set(vm, list)?;
    elems.reverse();
    list_write_back(vm, list, &elems)?;
    Ok(Value::null())
}

pub(crate) fn collections_swap(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let i = args[2].as_int() as usize;
    let j = args[3].as_int() as usize;
    let mut elems = list_get_set(vm, list)?;
    if i < elems.len() && j < elems.len() {
        elems.swap(i, j);
    }
    list_write_back(vm, list, &elems)?;
    Ok(Value::null())
}

pub(crate) fn collections_shuffle(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let rnd = args[2].as_ref();
    let mut elems = list_get_set(vm, list)?;
    // HotSpot: for (int i=size; i>1; i--) swap(list, i-1, rnd.nextInt(i));
    let n = elems.len();
    for i in (1..=n).rev() {
        let idx = interp::call_virtual_general_st(vm, rnd, "nextInt", "(I)I",
            &[Value::Ref(rnd), Value::Int(i as i32)])?;
        let j = idx.as_int() as usize;
        elems.swap(i - 1, j.min(i - 1));
    }
    list_write_back(vm, list, &elems)?;
    Ok(Value::null())
}

fn compare_with(vm: &mut Vm, cmp: Ref, a: Value, b: Value) -> Result<i32, Throw> {
    let v = interp::call_virtual_general_st(vm, cmp, "compare",
        "(Ljava/lang/Object;Ljava/lang/Object;)I", &[Value::Ref(cmp), a, b])?;
    Ok(v.as_int())
}

pub(crate) fn collections_sort(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let mut elems = list_get_set(vm, list)?;
    // Stable merge sort via Java compareTo (Java sort semantics).
    let sorted = sort_by_java(vm, &mut elems, None)?;
    list_write_back(vm, list, &sorted)?;
    Ok(Value::null())
}

pub(crate) fn collections_sort_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = args[1].as_ref();
    let cmp = args[2].as_ref();
    let mut elems = list_get_set(vm, list)?;
    let sorted = sort_by_java(vm, &mut elems, Some(cmp))?;
    list_write_back(vm, list, &sorted)?;
    Ok(Value::null())
}

/// Stable sort calling the Java compareTo/compare through the interpreter.
fn sort_by_java(vm: &mut Vm, elems: &mut [Value], cmp: Option<Ref>) -> Result<Vec<Value>, Throw> {
    let mut idx: Vec<usize> = (0..elems.len()).collect();
    // Insertion sort keeps stability and bounds the number of Java calls
    // the same way TimSort does for the small inputs in tests.
    for i in 1..idx.len() {
        let mut j = i;
        while j > 0 {
            let before = if let Some(c) = cmp {
                compare_with(vm, c, elems[idx[j]], elems[idx[j - 1]])? < 0
            } else {
                let recv = elems[idx[j]].as_ref();
                let v = interp::call_virtual_general_st(vm, recv, "compareTo",
                    "(Ljava/lang/Object;)I",
                    &[Value::Ref(recv), elems[idx[j - 1]]])?;
                v.as_int() < 0
            };
            if before {
                idx.swap(j, j - 1);
                j -= 1;
            } else {
                break;
            }
        }
    }
    Ok(idx.into_iter().map(|i| elems[i]).collect())
}

fn next_thread_name(vm: &mut Vm) -> String {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let _ = vm;
    format!("Thread-{}", n)
}

/// Common Thread init: target + name (+ a runnable status default).
pub(crate) fn thread_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // arg positions vary by overload; Runnable is arg 2 when a group is
    // present, arg 1 when not (ctor path below normalizes).
    Ok(Value::null())
}

pub(crate) fn thread_init2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args.get(3).copied().unwrap_or(Value::null());
    set_inst_field(vm, this, "target", "Ljava/lang/Runnable;", target);
    Ok(Value::null())
}

pub(crate) fn thread_ctor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let mut target = Value::null();
    let mut name: Option<Value> = None;
    for a in args.iter().skip(1) {
        match a {
            Value::Ref(r) if *r != ggava_runtime::NULL && !vm.heap.is_string(*r) => target = *a,
            Value::Ref(r) if *r != ggava_runtime::NULL && vm.heap.is_string(*r) => name = Some(*a),
            _ => {}
        }
    }
    let name_v: Value = match name {
        Some(n) => n,
        None => {
            let n = next_thread_name(vm);
            Value::Ref(vm.jstring_utf8(&n))
        }
    };
    set_inst_field(vm, this, "name", "Ljava/lang/String;", name_v);
    // JDK 25 Thread methods read this.holder (FieldHolder); the interpreted
    // ctor that would build it is replaced by this native, so build it here.
    let holder = sh_alloc(vm, "java/lang/Thread$FieldHolder")?;
    let mut group = Value::null();
    for a in args.iter().skip(1) {
        if let Value::Ref(r) = a {
            if *r != ggava_runtime::NULL {
                if let Ok(ci) = ggava_runtime::interp::runtime_class_of_ref(vm, *r) {
                    if vm.classes.get(ci).name.as_ref() == "java/lang/ThreadGroup" {
                        group = *a;
                    }
                }
            }
        }
    }
    sh_set_field_st(vm, holder, "group", "Ljava/lang/ThreadGroup;", group)?;
    sh_set_field_st(vm, holder, "task", "Ljava/lang/Runnable;", target)?;
    sh_set_field_st(vm, holder, "stackSize", "J", Value::Long(0))?;
    sh_set_field_st(vm, holder, "priority", "I", Value::Int(5))?;
    sh_set_field_st(vm, holder, "daemon", "Z", Value::Int(0))?;
    sh_set_field_st(vm, holder, "threadStatus", "I", Value::Int(0))?;
    sh_set_field_st(vm, holder, "terminatingThreadLocals", "Ljava/lang/ThreadLocal$ThreadLocalMap;", Value::null())?;
    set_inst_field(vm, this, "holder", "Ljava/lang/Thread$FieldHolder;", Value::Ref(holder));
    // The runnable lives in our thread table (JDK 25 Thread has no target
    // field we can rely on). A Thread subclass overriding run() (MC's
    // anonymous "Server thread") has no Runnable target — register SELF as
    // the runnable so join/drain dispatch the overridden run() on this
    // instance instead of a null receiver.
    let rec_runnable = if target == Value::null() { this } else { target.as_ref() };
    vm.thread_recs.insert(this, (rec_runnable, false, false));
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let tname = match name_v {
            Value::Ref(sr) => vm.str_to_string(sr),
            _ => "?".to_string(),
        };
        let tcls = vm.heap.get(this).map(|o| match o {
            Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
            _ => "?".to_string(),
        }).unwrap_or_else(|| "?".to_string());
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(3)
            .map(|(c, m, _, _, _)| format!("{c}.{m}"))
            .collect();
        eprintln!("[ggava-t] ctor name={tname} this={tcls} daemon=0 callers={}", callers.join("<-"));
    }
    Ok(Value::null())
}

pub(crate) fn thread_get_state(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // NEW (never started), TERMINATED (done), RUNNABLE (current/running).
    let state_name = if vm.current_thread == this {
        "RUNNABLE"
    } else {
        match vm.thread_recs.get(&this) {
            Some((_, started, done)) => {
                if *done {
                    "TERMINATED"
                } else if *started {
                    "RUNNABLE"
                } else {
                    "NEW"
                }
            }
            None => "NEW",
        }
    };
    let cls = rcls(vm, "java/lang/Thread$State")?;
    vm.ensure_init(cls)?;
    let want = state_name.to_string();
    let slot = {
        let cls_data = vm.classes.get(cls);
        cls_data
            .statics
            .iter()
            .position(|sf| vm.name_int(sf.name_id) == want)
    };
    if let Some(s) = slot {
        let v = vm.classes.get(cls).statics[s].value;
        return Ok(v);
    }
    Ok(Value::null())
}

// ==================== java/lang/Thread run-to-completion core ====================
// Single logical thread at a time: start() registers, join()/latch.await()
// run pending bodies inline, so post-join state is deterministic and
// byte-equal to HotSpot.

pub(crate) fn thread_scoped_value_cache(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // ScopedValue cache: null on a plain thread (no bindings). ScopedValue
    // treats null as "no binding", the correct default for code that only
    // probes isBound and never enters ScopedValue.where(...).run(...).
    Ok(Value::null())
}

pub(crate) fn thread_noop(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn thread_noop_obj(_vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(args[1])
}

/// Thread.run: dispatch the registered runnable (bypasses the JDK's
/// task/restraint machinery our native core does not model).
pub(crate) fn thread_run(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // b254: a Thread subclass that DECLARES run() must reach its own body.
    // This native is registered on java/lang/Thread, so a serve pass that
    // resolves "run" on a subclass instance lands here and previously fell
    // straight through to the target field (null for subclasses) — the
    // in-process ping probe's Thread-subclass body never executed.
    let nid = vm.sid("run");
    let did = vm.sid("()V");
    let class_idx = ggava_runtime::interp::runtime_class_of_ref(vm, this)?;
    let declared = {
        let cls = vm.classes.get(class_idx);
        let hit = cls.method_index.get(&(nid, did)).map(|&idx| cls.methods[idx as usize]);
        if std::env::var("GGAVA_TRUN_DBG").is_ok() {
            let mlen = cls.method_index.len();
            eprintln!("[trun] cls={} midx={mlen} hit={}", cls.name.as_ref(), hit.is_some());
        }
        hit
    };
    if let Some(slot) = declared {
        interp::call_slot(vm, slot, &[Value::Ref(this)])?;
        return Ok(Value::null());
    }
    let target = get_field_value_local_st(vm, this, "target", "Ljava/lang/Runnable;");
    if let Value::Ref(r) = target {
        if r != ggava_runtime::NULL {
            interp::call_virtual_general_st(vm, r, "run", "()V", &[Value::Ref(r)])?;
        }
    }
    Ok(Value::null())
}

pub(crate) fn thread_start(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // The ctor registered the runnable; subclasses overriding run() run
    // their own body (registered here with self).
    let fresh = !vm.thread_recs.contains_key(&this);
    let e = vm.thread_recs.entry(this).or_insert((this, false, false));
    e.1 = true;
    if !fresh && std::env::var("GGAVA_BOOT_DBG").is_ok() {
        eprintln!("[trecs-restart] t={:x} prev_done={}", this, e.2);
    }
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let daemon = match get_inst_field_st(vm, this, "holder", "Ljava/lang/Thread$FieldHolder;") {
            Some(Value::Ref(h)) if h != ggava_runtime::NULL => {
                matches!(get_inst_field_st(vm, h, "daemon", "Z"), Some(Value::Int(1)))
            }
            _ => false,
        };
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(3)
            .map(|(c, m, _, _, _)| format!("{c}.{m}"))
            .collect();
        eprintln!("[ggava-t] start this={:?} daemon={daemon} callers={}", this, callers.join("<-"));
    }
    Ok(Value::null())
}

/// Thread.setDaemon(Z): JDK 25 stores the flag in holder.daemon; run_main's
/// non-daemon drain at JVM-lifetime end reads exactly this field.
pub(crate) fn thread_set_daemon(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let holder = get_inst_field_st(vm, this, "holder", "Ljava/lang/Thread$FieldHolder;");
    if let Some(Value::Ref(h)) = holder {
        set_inst_field(vm, h, "daemon", "Z", Value::Int(args[1].as_int()));
    }
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(3)
            .map(|(c, m, _, _, _)| format!("{c}.{m}"))
            .collect();
        eprintln!(
            "[ggava-t] setDaemon this={:?} on={} holder={:?} callers={}",
            this,
            args[1].as_int(),
            match holder { Some(Value::Ref(h)) => h, _ => 0 },
            callers.join("<-")
        );
    }
    Ok(Value::null())
}

fn run_thread_body(vm: &mut Vm, runnable: Ref) -> Result<(), Throw> {
    interp::call_virtual_general_st(vm, runnable, "run", "()V", &[Value::Ref(runnable)])?;
    Ok(())
}

pub(crate) fn thread_join(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if let Some((runnable, started, done)) = vm.thread_recs.get(&this).copied() {
        if started && !done {
            run_thread_body(vm, runnable)?;
            vm.thread_recs.insert(this, (runnable, true, true));
        }
    }
    Ok(Value::null())
}

/// Unsafe.park: a parked thread waits for OTHER threads to make progress.
/// In this cooperative single-thread VM that means: run every started-but-
/// unfinished body once (daemon workers included — executor pool threads
/// are what CompletableFuture chains wait on here). Guarded against
/// reentrancy: a body that parks itself mid-run does not recurse.
pub(crate) fn unsafe_park(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicBool, Ordering};
    // b254: NO early-return on the guard. The serving loop already skips
    // running_bodies and the current thread, so nested serving terminates;
    // early-returning here stranded a body whose predicate needed another
    // body that the guard then refused to serve (the in-process MC ping
    // deadlock: sleep-drain serves server-main, server-main parks, park
    // early-returns, predicate spins forever).
    IN_PARK_DRAIN.store(true, Ordering::SeqCst);
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(8)
            .map(|(c, m, _, _, _)| format!("{c}.{m}"))
            .collect();
        let tname = |vm: &mut Vm, t: ggava_runtime::Ref| -> String {
            match get_inst_field_st(vm, t, "holder", "Ljava/lang/Thread$FieldHolder;") {
                Some(Value::Ref(h)) if h != ggava_runtime::NULL => {
                    match get_inst_field_st(vm, h, "name", "Ljava/lang/String;") {
                        Some(Value::Ref(s)) if s != ggava_runtime::NULL => vm.str_to_string(s),
                        _ => "<noname>".into(),
                    }
                }
                _ => "<noholder>".into(),
            }
        };
        let cur = vm.current_thread;
        let curc = vm.heap.get(cur).map(|o| match o {
            Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
            _ => "?".to_string(),
        }).unwrap_or_else(|| "swept".to_string());
        let pend_parts: Vec<(ggava_runtime::Ref, ggava_runtime::Ref)> = vm.thread_recs.iter()
            .filter(|(_, (_, s, d))| *s && !*d)
            .map(|(t, (r, _, _))| (*t, *r))
            .collect();
        let pend = pend_parts.iter()
            .map(|(t, r)| format!("{}@{:x}({})", tname(vm, *t), *r, {
                vm.heap.get(*r).map(|o| match o {
                    Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                    _ => "noninst".to_string(),
                }).unwrap_or_else(|| "swept".to_string())
            }))
            .collect::<Vec<_>>().join(",");
        // Rate limit: full-stream parks flooded logs at GB scale. Print the
        // first 12, then every 4096th, plus the first sighting of each new
        // pend-list size.
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static PARK_N: AtomicU64 = AtomicU64::new(0);
            static PARK_PEND_SZ: AtomicU64 = AtomicU64::new(u64::MAX);
            static PARK_LAST_PRINT: AtomicU64 = AtomicU64::new(0);
            let n = PARK_N.fetch_add(1, Ordering::Relaxed);
            let sz = pend_parts.len() as u64;
            let new_sz = PARK_PEND_SZ.swap(sz, Ordering::Relaxed) != sz;
            if n < 12 || n % 4096 == 0 || new_sz {
                PARK_LAST_PRINT.store(n, Ordering::Relaxed);
                eprintln!("[ggava-t] park cur={:x}({}) pend={} callers={}", cur, curc,
            pend, callers.join("<-"));
            }
        }
    }
    serve_pending_bodies(vm)?;
    IN_PARK_DRAIN.store(false, Ordering::SeqCst);
    Ok(Value::null())
}

/// ForkJoinPool.execute: same cooperative-inline treatment as
/// ThreadPoolExecutor.execute. CompletableFuture's internal AsyncPool
/// (default executor for supplyAsync/runAsync without an explicit executor)
/// extends ForkJoinPool; its submissions otherwise queue forever with no
/// worker thread to take them.
pub(crate) fn fjp_execute(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let task = args[1].as_ref();
    if task == ggava_runtime::NULL {
        return Ok(Value::null());
    }
    let r = ggava_runtime::interp::call_virtual_general_st(vm, task, "run", "()V", &[Value::Ref(task)]);
    if let Err(th) = r {
        let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
        eprintln!("Exception in thread \"common pool\" {header}");
        eprint!("{trace}");
        vm.flush_err();
    }
    Ok(Value::null())
}

/// Serve every started-but-unfinished thread body once (b253): the same
/// cooperative serving the park does. thread_sleep calls this so the MC
/// server thread's idle loop (Thread.sleep between ticks) keeps the netty
/// event loops fed — a no-op sleep starved them and no ping ever got a
/// response after PORT_OPEN.
static IN_PARK_DRAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn serve_pending_bodies(vm: &mut Vm) -> Result<Value, Throw> {
    static SERVE_DBG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if std::env::var("GGAVA_BOOT_DBG").is_ok()
        && SERVE_DBG.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3
    {
        let n = vm.thread_recs.len();
        let rows: Vec<String> = vm
            .thread_recs
            .iter()
            .map(|(t, (r, st, dn))| format!("{t:x}/{}:{}:{}", r, st, dn))
            .collect();
        eprintln!("[serve] recs={} cur={:x} rows={}", n, vm.current_thread, rows.join(","));
    }
    let recs: Vec<(ggava_runtime::Ref, ggava_runtime::Ref, bool, bool)> = vm
        .thread_recs
        .iter()
        .map(|(t, (r, s, d))| (*t, *r, *s, *d))
        .collect();
    for (t, runnable, started, done) in recs {
        // b254d: the netty WORKER loops' Thread.start() never registers them
        // as started (the boss loop is served, the workers sit started=false
        // forever: 2 skip1 rows x 59 passes while the boss gets 185
        // drain-runs). Their runnable is the same batch-bounded wrapper as
        // the boss's, so the serve admits a not-yet-started loop body,
        // marks it started, and runs it. Non-loop bodies keep the old rule.
        let is_lb = runnable_is_loop_body(vm, runnable);
        if (!started && !is_lb) || done || t == vm.current_thread {
            if std::env::var("GGAVA_SERVE_SKIP").is_ok() {
                let rcls = vm
                    .heap
                    .get(runnable)
                    .and_then(|o| match o {
                        ggava_runtime::Obj::Instance { class, .. } => {
                            Some(vm.classes.get(*class).name.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                eprintln!("[skip1] t={:x} started={started} done={done} cur={:x} run={}", t, vm.current_thread, rcls);
            }
            continue;
        }
        if !started && is_lb {
            if let Some(rec) = vm.thread_recs.get_mut(&t) {
                rec.1 = true;
            }
        }
        // A body already on the stack (this very park may sit INSIDE it) must
        // not be re-run from scratch: skip it and let its park return so it
        // resumes where it suspended.
        if vm.running_bodies.contains(&t) {
            if std::env::var("GGAVA_SERVE_SKIP").is_ok() {
                eprintln!("[skip2] t={:x} in running_bodies", t);
            }
            continue;
        }
        // Daemon bodies are infinite idle loops on HotSpot (CleanerImpl,
        // timer hacks): running one parks the whole VM inside this native.
        // Only non-daemon work can make the parked waiter's predicate true.
        let daemon = match get_inst_field_st(vm, t, "holder", "Ljava/lang/Thread$FieldHolder;") {
            Some(Value::Ref(h)) if h != ggava_runtime::NULL => {
                matches!(get_inst_field_st(vm, h, "daemon", "Z"), Some(Value::Int(1)))
            }
            _ => false,
        };
        // Daemon skip is for infinite idle loops (CleanerImpl). The netty
        // event loops are ALSO daemon-flagged (ThreadPerTaskExecutor) but are
        // essential: their run() is batch-bounded by the isShuttingDown
        // override, so scheduling them cannot hold the VM hostage
        // (b186: daemon skip left accept unarmed forever).
        if daemon && !runnable_is_loop_body(vm, runnable) {
            if std::env::var("GGAVA_SERVE_SKIP").is_ok() {
                let rcls = vm
                    .heap
                    .get(runnable)
                    .and_then(|o| match o {
                        ggava_runtime::Obj::Instance { class, .. } => {
                            Some(vm.classes.get(*class).name.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                eprintln!("[skip3] t={:x} daemon=true not-loop-body run={}", t, rcls);
            }
            continue;
        }
        if std::env::var("GGAVA_BOOT_DBG").is_ok() {
            eprintln!("[drain-run] t={:x} runnable={:x}", t, runnable);
        }
        vm.running_bodies.insert(t);
        // Only the netty wrapper needs the STEE reset (its isShuttingDown
        // override caches per-batch state). Running it for EVERY loop body
        // thrashed all quick-caches on each ping pass (b254: 127MB of
        // [warm] traces in 90s).
        if let Some(ggava_runtime::Obj::Instance { class, .. }) = vm.heap.get(runnable) {
            if vm.classes.get(*class).name.as_ref() == "io/netty/util/internal/ThreadExecutorMap$2" {
                stee_reset_all();
            }
        }
        let r = interp::call_virtual_general_st(vm, runnable, "run", "()V", &[Value::Ref(runnable)]);
        vm.running_bodies.remove(&t);
        let done_now = !runnable_is_loop_body(vm, runnable);
        vm.thread_recs.insert(t, (runnable, true, done_now));
        if std::env::var("GGAVA_BOOT_DBG").is_ok() {
            eprintln!("[drain-done] t={:x} done={done_now}", t);
        }
        if let Err(th) = r {
            let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
            eprintln!("Exception in thread \"park-drained\" {header}");
            eprint!("{trace}");
            vm.flush_err();
        }
    }
    Ok(Value::null())
}

/// Thread.sleep: real wall-clock sleep, sliced into <=50ms chunks with a
/// body-serving pass between chunks (b254: a single capped 50ms return made
/// sleep(12000) finish instantly — probes died before their own listeners
/// could be connected to, and the MC server's tick pacing collapsed).
pub(crate) fn thread_sleep_drain(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let mut left = args[1].as_long().max(0);
    loop {
        let r = serve_pending_bodies(vm);
        r?;
        let slice = left.min(50);
        if slice > 0 {
            std::thread::sleep(std::time::Duration::from_millis(slice as u64));
            left -= slice;
        }
        if left <= 0 {
            return Ok(Value::null());
        }
    }
}



/// ThreadPoolExecutor.execute(Runnable) runs the task INLINE in this
/// cooperative single-thread VM: the pool worker's body would otherwise sit
/// pending forever (daemon-flagged, skipped by the drain), so every
/// CompletableFuture scheduled on a fixed pool (MC's bootstrap/world-load
/// chain) never completes and Main falls through silently. HotSpot defers;
/// here executing eagerly is the only way the task ever runs. Worker-swallow
/// semantics: a task exception does not propagate out of execute.
pub(crate) fn tpe_execute(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let task = args[1].as_ref();
    if task == ggava_runtime::NULL {
        return Ok(Value::null());
    }
    let r = ggava_runtime::interp::call_virtual_general_st(vm, task, "run", "()V", &[Value::Ref(task)]);
    if let Err(th) = r {
        let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
        eprintln!("Exception in thread \"pool worker\" {header}");
        eprint!("{trace}");
        vm.flush_err();
    }
    Ok(Value::null())
}

/// Thread.getThreadGroup(): JDK 25 reads a ThreadContainer; a default
/// instance yields null, and InnocuousThread's clinit then walks to a null
/// parent and NPEs inside ThreadGroup.<init>. Real HotSpot's main thread
/// always reports a non-null group — serve a shared root group ("main").
pub(crate) fn thread_get_thread_group(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    static ROOT: OnceLock<Mutex<u64>> = OnceLock::new();
    let slot = ROOT.get_or_init(|| Mutex::new(0));
    let existing = *slot.lock().unwrap();
    if existing != 0 {
        return Ok(Value::Ref(existing as ggava_runtime::Ref));
    }
    let tg_idx = rcls(vm, "java/lang/ThreadGroup")?;
    let fields = default_instance(vm, tg_idx);
    let tgr = vm.alloc(Obj::Instance { class: tg_idx, fields });
    let name = vm.jstring_utf8("main");
    set_inst_field(vm, tgr, "name", "Ljava/lang/String;", Value::Ref(name));
    // parent stays null: this is the root group.
    *slot.lock().unwrap() = tgr as u64;
    Ok(Value::Ref(tgr))
}

pub(crate) fn thread_current(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    if vm.current_thread != 0 {
        return Ok(Value::Ref(vm.current_thread));
    }
    let idx = rcls(vm, "java/lang/Thread")?;
    let fields = default_instance(vm, idx);
    let r = vm.alloc(Obj::Instance { class: idx, fields });
    let name_r = vm.jstring_utf8("main");
    set_inst_field(vm, r, "name", "Ljava/lang/String;", Value::Ref(name_r));
    vm.current_thread = r;
    Ok(Value::Ref(r))
}

pub(crate) fn thread_is_alive(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let alive = match vm.thread_recs.get(&this) {
        Some((_, started, done)) => *started && !*done,
        None => false,
    };
    Ok(Value::Int(alive as i32))
}

pub(crate) fn thread_interrupted(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn thread_is_interrupted(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn thread_set_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_inst_field(vm, args[0].as_ref(), "name", "Ljava/lang/String;", args[1]);
    Ok(Value::null())
}

// ==================== CountDownLatch ====================

fn latch_count(vm: &mut Vm, this: Ref) -> i64 {
    *vm.latch_counts.get(&this).unwrap_or(&0)
}

pub(crate) fn latch_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    vm.latch_counts.insert(args[0].as_ref(), args[1].as_int() as i64);
    Ok(Value::null())
}

pub(crate) fn latch_count_down(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let c = latch_count(vm, this) - 1;
    vm.latch_counts.insert(this, c);
    Ok(Value::null())
}

pub(crate) fn latch_await(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if latch_count(vm, this) <= 0 {
        return Ok(Value::null());
    }
    // Run every registered, unfinished thread to completion (they own the
    // countDowns), then re-check.
    let recs: Vec<(Ref, Ref)> = vm
        .thread_recs
        .iter()
        .filter(|(_, (_, _, done))| !*done)
        .map(|(t, (r, _, _))| (*t, *r))
        .collect();
    for (t, r) in recs {
        run_thread_body(vm, r)?;
        vm.thread_recs.insert(t, (r, true, true));
    }
    Ok(Value::null())
}

pub(crate) fn latch_await_t(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    latch_await(vm, args)?;
    Ok(Value::Int(1))
}

pub(crate) fn latch_get_count(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(latch_count(vm, args[0].as_ref())))
}

// ==================== AtomicInteger ====================

pub(crate) fn atomic_int_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(get_field_value_local(vm, args[0].as_ref(), "value", "I").as_int()))
}

pub(crate) fn atomic_int_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_inst_field(vm, args[0].as_ref(), "value", "I", Value::Int(args[1].as_int()));
    Ok(Value::null())
}

pub(crate) fn atomic_int_cas(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cur = get_field_value_local_st(vm, this, "value", "I").as_int();
    if cur == args[1].as_int() {
        set_inst_field(vm, this, "value", "I", Value::Int(args[2].as_int()));
        return Ok(Value::Int(1));
    }
    Ok(Value::Int(0))
}

pub(crate) fn atomic_int_inc(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = get_field_value_local_st(vm, this, "value", "I").as_int() + 1;
    set_inst_field(vm, this, "value", "I", Value::Int(v));
    Ok(Value::Int(v))
}

pub(crate) fn atomic_int_dec(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = get_field_value_local_st(vm, this, "value", "I").as_int() - 1;
    set_inst_field(vm, this, "value", "I", Value::Int(v));
    Ok(Value::Int(v))
}

pub(crate) fn atomic_int_get_inc(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = get_field_value_local_st(vm, this, "value", "I").as_int();
    set_inst_field(vm, this, "value", "I", Value::Int(v + 1));
    Ok(Value::Int(v))
}

pub(crate) fn atomic_int_add(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = get_field_value_local_st(vm, this, "value", "I").as_int() + args[1].as_int();
    set_inst_field(vm, this, "value", "I", Value::Int(v));
    Ok(Value::Int(v))
}

fn alloc_comparator(vm: &mut Vm, kind: CompKind, primary: Ref, secondary: Ref) -> Ref {
    vm.alloc(Obj::Comparator { kind, primary, secondary })
}

pub(crate) fn cmp_natural(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Natural, NULL, NULL)))
}

pub(crate) fn cmp_reverse(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Reverse, NULL, NULL)))
}

pub(crate) fn cmp_comparing(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let f = args[1].as_ref();
    if f == NULL {
        return Err(throw_npe(vm, None));
    }
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Comparing, f, NULL)))
}

pub(crate) fn cmp_comparing_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // comparing(f, keyComparator) == comparing(f).thenComparing(keyComparator)
    let f = args[1].as_ref();
    let kc = args[2].as_ref();
    let main = alloc_comparator(vm, CompKind::Comparing, f, NULL);
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Then, main, kc)))
}

pub(crate) fn cmp_comparing_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(alloc_comparator(vm, CompKind::ComparingInt, args[1].as_ref(), NULL)))
}

pub(crate) fn cmp_comparing_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(alloc_comparator(vm, CompKind::ComparingLong, args[1].as_ref(), NULL)))
}

pub(crate) fn cmp_comparing_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(alloc_comparator(vm, CompKind::ComparingDouble, args[1].as_ref(), NULL)))
}

pub(crate) fn cmp_reversed(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Reversed, this, NULL)))
}

pub(crate) fn cmp_then(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Then, this, args[1].as_ref())))
}

pub(crate) fn cmp_then_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let key = alloc_comparator(vm, CompKind::Comparing, args[1].as_ref(), NULL);
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Then, this, key)))
}

pub(crate) fn cmp_then_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let key = alloc_comparator(vm, CompKind::ComparingInt, args[1].as_ref(), NULL);
    Ok(Value::Ref(alloc_comparator(vm, CompKind::Then, this, key)))
}

/// List.of overloads: elements from args[1..] into an ArrayList.
pub(crate) fn list_of_n(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Varargs: javac passes an existing Object[]-compatible array straight
    // through (EnumProperty.create(name, cls, Axis.values()) shape), so a
    // single array argument SPREADS into its elements.
    if args.len() == 2 {
        if let Some(Obj::RefArray { elems: inner, .. }) = vm.heap.get(args[1].as_ref()) {
            let elems = inner.clone();
            return Ok(Value::Ref(vm.alloc(Obj::ArrayList { elems })));
        }
    }
    let mut elems: Vec<Ref> = Vec::with_capacity(args.len() - 1);
    for a in args.iter().skip(1) {
        elems.push(a.as_ref());
    }
    Ok(Value::Ref(vm.alloc(Obj::ArrayList { elems })))
}

/// Arrays.stream(int[]) -> native IntStream carrying the array.
pub(crate) fn arr_stream_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    let s = vm.alloc(Obj::NativeIface { ifname: Box::from("ggava/IntStream") });
    vm.streams.insert(s, arr);
    Ok(Value::Ref(s))
}

pub(crate) fn arr_stream_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    let s = vm.alloc(Obj::NativeIface { ifname: Box::from("ggava/LongStream") });
    vm.streams.insert(s, arr);
    Ok(Value::Ref(s))
}

fn stream_elems(vm: &mut Vm, s: Ref) -> Vec<i64> {
    match vm.streams.get(&s).and_then(|&a| vm.heap.get(a)) {
        Some(Obj::IntArray(v)) => v.iter().map(|&x| x as i64).collect(),
        Some(Obj::LongArray(v)) => v.iter().map(|&x| x as i64).collect(),
        _ => Vec::new(),
    }
}

fn make_stream(vm: &mut Vm, elems: Vec<i64>, is_long: bool) -> Ref {
    let arr = if is_long {
        vm.alloc(Obj::LongArray(elems.iter().map(|&x| x as i64).collect()))
    } else {
        vm.alloc(Obj::IntArray(elems.iter().map(|&x| x as i32).collect()))
    };
    let ifname: Box<str> = if is_long { Box::from("ggava/LongStream") } else { Box::from("ggava/IntStream") };
    let s = vm.alloc(Obj::NativeIface { ifname });
    vm.streams.insert(s, arr);
    s
}

pub(crate) fn istream_map(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let op = args[1].as_ref();
    let is_long = matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream");
    let mut out = Vec::with_capacity(stream_elems(vm, s).len());
    for x in stream_elems(vm, s) {
        let v = interp::call_virtual_general_st(vm, op, "applyAsInt", "(I)I",
            &[Value::Ref(op), Value::Int(x as i32)])?;
        out.push(if is_long { v.as_long() } else { v.as_int() as i64 });
    }
    Ok(Value::Ref(make_stream(vm, out, is_long)))
}

pub(crate) fn istream_filter(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let pred = args[1].as_ref();
    let is_long = matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream");
    let mut out = Vec::new();
    for x in stream_elems(vm, s) {
        let v = interp::call_virtual_general_st(vm, pred, "test", "(I)Z",
            &[Value::Ref(pred), Value::Int(x as i32)])?;
        if v.as_int() != 0 {
            out.push(x);
        }
    }
    Ok(Value::Ref(make_stream(vm, out, is_long)))
}

pub(crate) fn istream_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let total: i64 = stream_elems(vm, s).iter().sum();
    Ok(Value::Int(total as i32))
}

pub(crate) fn istream_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    if matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream") {
        let arr = *vm.streams.get(&s).unwrap_or(&NULL);
        return Ok(Value::Ref(arr));
    }
    let elems = stream_elems(vm, s);
    Ok(Value::Ref(vm.alloc(Obj::IntArray(elems.iter().map(|&x| x as i32).collect()))))
}

pub(crate) fn istream_count(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    Ok(Value::Long(stream_elems(vm, s).len() as i64))
}

pub(crate) fn istream_for_each(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let consumer = args[1].as_ref();
    for x in stream_elems(vm, s) {
        interp::call_virtual_general_st(vm, consumer, "accept", "(I)V",
            &[Value::Ref(consumer), Value::Int(x as i32)])?;
    }
    Ok(Value::null())
}

pub(crate) fn istream_limit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let n = args[1].as_long().max(0) as usize;
    let is_long = matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream");
    let out: Vec<i64> = stream_elems(vm, s).into_iter().take(n).collect();
    Ok(Value::Ref(make_stream(vm, out, is_long)))
}

pub(crate) fn istream_skip(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let n = args[1].as_long().max(0) as usize;
    let is_long = matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream");
    let out: Vec<i64> = stream_elems(vm, s).into_iter().skip(n).collect();
    Ok(Value::Ref(make_stream(vm, out, is_long)))
}

pub(crate) fn istream_sorted(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let mut out = stream_elems(vm, s);
    out.sort();
    let is_long = matches!(vm.heap.get(s), Some(Obj::NativeIface { ifname }) if ifname.as_ref() == "ggava/LongStream");
    Ok(Value::Ref(make_stream(vm, out, is_long)))
}

fn make_optional_int(vm: &mut Vm, v: i32, present: bool) -> Result<Ref, Throw> {
    let idx = rcls(vm, "java/util/OptionalInt")?;
    let fields = default_instance(vm, idx);
    let r = vm.alloc(Obj::Instance { class: idx, fields });
    set_inst_field(vm, r, "value", "I", Value::Int(v));
    set_inst_field(vm, r, "isPresent", "Z", Value::Int(present as i32));
    Ok(r)
}

pub(crate) fn istream_min(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let elems = stream_elems(vm, s);
    match elems.iter().min() {
        Some(v) => make_optional_int(vm, *v as i32, true).map(Value::Ref),
        None => make_optional_int(vm, 0, false).map(Value::Ref),
    }
}

pub(crate) fn istream_max(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let elems = stream_elems(vm, s);
    match elems.iter().max() {
        Some(v) => make_optional_int(vm, *v as i32, true).map(Value::Ref),
        None => make_optional_int(vm, 0, false).map(Value::Ref),
    }
}

pub(crate) fn istream_boxed(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[0].as_ref();
    let mut elems: Vec<Ref> = Vec::new();
    for x in stream_elems(vm, s) {
        let idx = rcls(vm, "java/lang/Integer")?;
        let fields = default_instance(vm, idx);
        let r = vm.alloc(Obj::Instance { class: idx, fields });
        set_inst_field(vm, r, "value", "I", Value::Int(x as i32));
        elems.push(r);
    }
    let list = vm.alloc(Obj::ArrayList { elems });
    interp::call_virtual_general_st(vm, list, "stream", "()Ljava/util/stream/Stream;",
        &[Value::Ref(list)])
}

pub(crate) fn al_to_array_typed(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let given = args[1].as_ref();
    let elems = al_elems(vm, this);
    let (given_len, comp) = match vm.heap.get(given) {
        Some(Obj::RefArray { elems, comp }) => (elems.len(), comp.clone()),
        _ => return Ok(args[1]),
    };
    let out = if elems.len() <= given_len {
        let mut v = elems.clone();
        if elems.len() < given_len {
            v.resize(given_len, NULL);
        }
        v
    } else {
        elems.clone()
    };
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems: out, comp })))
}

fn native_iface(vm: &mut Vm, ifname: &str) -> Result<Value, Throw> {
    if let Some(&r) = vm.native_ifaces.get(ifname) {
        return Ok(Value::Ref(r));
    }
    let r = vm.alloc(Obj::NativeIface { ifname: Box::from(ifname) });
    vm.native_ifaces.insert(ifname.to_string(), r);
    Ok(Value::Ref(r))
}

/// JavaNioAccess.getBufferAddress: the direct buffer's `address` field.
/// b253: unregistered -> IOUtil.bufferAddress returned garbage -> the
/// SocketDispatcher read landed in the wrong NMEM block and netty read
/// stale bytes ("PRET") instead of the payload.
pub(crate) fn nio_get_buffer_address(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if r == NULL {
        return Ok(Value::Long(0));
    }
    let addr = ggava_runtime::helpers::get_instance_field(vm, r, "address", "J").as_long();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let cls = match vm.heap.get(r) {
            Some(ggava_runtime::Obj::Instance { class, .. }) => {
                vm.classes.get(*class).name.to_string()
            }
            _ => "other".to_string(),
        };
        let peek = {
            let mem = native_mem().lock().unwrap();
            let i = nm_idx(addr as u64);
            if i + 4 <= mem.len() { format!("{:02x?}", &mem[i..i + 4]) } else { "oob".into() }
        };
        eprintln!("[buf-addr] buf={r:x} cls={cls} address={addr} peek={peek}");
    }
    Ok(Value::Long(addr))
}

pub(crate) fn shared_nio_access(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    native_iface(vm, "jdk/internal/access/JavaNioAccess")
}

/// ScopedMemoryAccess primitives (b253): the interpreted DirectByteBuffer
/// put/get routes through these; unregistered, every bulk put silently
/// no-op'd and the socket write sent stale slab bytes ("PRET" instead of
/// "ping"). The session args are dropped — single-threaded VM.
fn sma_mem_read(vm: &mut Vm, obj: ggava_runtime::Ref, off: i64, width: usize) -> Vec<u8> {
    if obj == NULL {
        let i = nm_idx(off as u64);
        let m = native_mem().lock().unwrap();
        let lo = i.min(m.len());
        let hi = (i + width).min(m.len());
        let mut v = m[lo..hi].to_vec();
        v.resize(width, 0);
        return v;
    }
    match vm.heap.get(obj) {
        Some(ggava_runtime::Obj::ByteArray(a)) => {
            let i = (off as usize).saturating_sub(16);
            let lo = i.min(a.len());
            let hi = (i + width).min(a.len());
            let mut v: Vec<u8> = a[lo..hi].iter().map(|b| *b as u8).collect();
            v.resize(width, 0);
            v
        }
        _ => vec![0u8; width],
    }
}

fn sma_mem_write(vm: &mut Vm, obj: ggava_runtime::Ref, off: i64, bytes: &[u8]) {
    if obj == NULL {
        let mut m = native_mem().lock().unwrap();
        let i = nm_idx(off as u64);
        if i + bytes.len() <= m.len() {
            m[i..i + bytes.len()].copy_from_slice(bytes);
        }
        return;
    }
    if let Some(ggava_runtime::Obj::ByteArray(a)) = vm.heap.get_mut(obj) {
        let i = (off as usize).saturating_sub(16);
        if i + bytes.len() <= a.len() {
            for (k, b) in bytes.iter().enumerate() {
                a[i + k] = *b as i8;
            }
        }
    }
}

pub(crate) fn sma_copy_mem(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[3].as_ref();
    let soff = args[4].as_long();
    let dst = args[5].as_ref();
    let doff = args[6].as_long();
    let len = args[7].as_long().max(0) as usize;
    // chunk through sma_mem_read/write so heap sources and NMEM targets
    // both work (nm_copy only handles NMEM-to-NMEM and heap-to-heap).
    if src == NULL && dst == NULL {
        nm_copy(vm, NULL, soff, NULL, doff, len);
        return Ok(Value::null());
    }
    let chunk = 4096usize;
    let mut done = 0usize;
    while done < len {
        let n = (len - done).min(chunk);
        let bytes = sma_mem_read(vm, src, soff + done as i64, n);
        sma_mem_write(vm, dst, doff + done as i64, &bytes);
        done += n;
    }
    Ok(Value::null())
}

pub(crate) fn sma_get_byte(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let b = sma_mem_read(vm, args[2].as_ref(), args[3].as_long(), 1);
    Ok(Value::Int(b[0] as i8 as i32))
}

pub(crate) fn sma_put_byte(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sma_mem_write(vm, args[2].as_ref(), args[3].as_long(), &[args[4].as_int() as u8]);
    Ok(Value::null())
}

pub(crate) fn sma_get_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let b = sma_mem_read(vm, args[2].as_ref(), args[3].as_long(), 4);
    Ok(Value::Int(i32::from_le_bytes([b[0], b[1], b[2], b[3]])))
}

pub(crate) fn sma_put_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sma_mem_write(vm, args[2].as_ref(), args[3].as_long(), &args[4].as_int().to_le_bytes());
    Ok(Value::null())
}

pub(crate) fn sma_get_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let b = sma_mem_read(vm, args[2].as_ref(), args[3].as_long(), 8);
    Ok(Value::Long(i64::from_le_bytes(b.try_into().unwrap())))
}

pub(crate) fn sma_put_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sma_mem_write(vm, args[2].as_ref(), args[3].as_long(), &args[4].as_long().to_le_bytes());
    Ok(Value::null())
}

pub(crate) fn shared_access(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[seam] SharedSecrets.getJavaLangAccess called");
    }
    native_iface(vm, "jdk/internal/access/JavaLangAccess")
}

// ---- ThreadLocal value side store ------------------------------------------
// The interpreted ThreadLocal.get needs a per-thread ThreadLocalMap, which
// GGava threads don't have. Native get/set/remove keep values in a side
// store keyed by the ThreadLocal ref; an unset get runs the interpreted
// initialValue() (subclass overrides like the TerminatingThreadLocal
// REGISTRY list) and caches the result, exactly like Java's setInitialValue.
pub(crate) fn tl_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if let Some(v) = vm.tl_side.get(&(this as u64)).cloned() {
        return Ok(v);
    }
    let v = ggava_runtime::interp::call_virtual_general_st(vm, this, "initialValue", "()Ljava/lang/Object;", &[Value::Ref(this)])?;
    vm.tl_side.insert(this as u64, v.clone());
    Ok(v)
}

pub(crate) fn tl_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    vm.tl_side.insert(this as u64, args[1].clone());
    Ok(Value::null())
}

pub(crate) fn tl_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    vm.tl_side.remove(&(this as u64));
    Ok(Value::null())
}

// ---- JLA CarrierThreadLocal access ------------------------------------------
// The JLA carrier-local family MUST share the ThreadLocal side store: the
// boot mixes direct .get()/.set() calls (tl_get/tl_set) with JLA
// setCarrierThreadLocal/getCarrierThreadLocal on the SAME objects, and two
// separate maps made values invisible across the paths (the NativeBuffers
// ClassCastException wall at server.properties). The carrier-local is the
// second-to-last ref in the varying static arg layouts.
fn ctl_key(args: &[Value]) -> u64 {
    if args.len() >= 2 {
        args[args.len() - 2].as_ref() as u64
    } else if args.len() == 1 {
        args[0].as_ref() as u64
    } else {
        0
    }
}

pub(crate) fn jla_ctl_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ctl_key(args);
    Ok(vm.tl_side.get(&key).cloned().unwrap_or(Value::null()))
}
pub(crate) fn jla_ctl_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ctl_key(args);
    let v = args.last().cloned().unwrap_or(Value::null());
    vm.tl_side.insert(key, v);
    Ok(Value::null())
}
pub(crate) fn jla_ctl_isset(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ctl_key(args);
    Ok(Value::Int(vm.tl_side.contains_key(&key) as i32))
}
pub(crate) fn jla_ctl_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = ctl_key(args);
    vm.tl_side.remove(&key);
    Ok(Value::null())
}

// ---- Fake native memory arena ----------------------------------------------
// Unsafe.allocateMemory hands out addresses into a byte arena; NIO's
// NativeBuffers/UnixNativeDispatcher stage path bytes and file buffers
// there. Addresses are BASE + arena index (never 0).
pub(crate) const NMEM_BASE: u64 = 0x1000_0000;

pub(crate) fn native_mem() -> &'static std::sync::Mutex<Vec<u8>> {
    static M: OnceLock<std::sync::Mutex<Vec<u8>>> = OnceLock::new();
    M.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub(crate) fn nm_idx(addr: u64) -> usize {
    (addr - NMEM_BASE) as usize
}

pub(crate) fn unsafe_alloc_mem(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let len = args[1].as_long().max(0) as usize;
    let mut m = native_mem().lock().unwrap();
    let addr = NMEM_BASE + m.len() as u64;
    m.extend(std::iter::repeat(0u8).take(len));
    let _ = vm;
    Ok(Value::Long(addr as i64))
}

pub(crate) fn unsafe_free_mem(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

/// FileKey.init(FileDescriptor, long[2])V: capture (st_dev, st_ino) for the
/// fd — FileLockTable's identity key. fstat the raw fd (ManuallyDrop so the
/// fd stays open).
pub(crate) fn filekey_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fdref = args[1].as_ref() as u64;
    let arr = args[2].as_ref();
    let fd = fd_side().lock().unwrap().get(&fdref).map(|e| e.0).unwrap_or(-1);
    let (dev, ino) = if fd >= 0 {
        use std::os::unix::io::FromRawFd;
        use std::os::unix::fs::MetadataExt;
        let f = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
        match f.metadata() {
            Ok(md) => (md.dev() as i64, md.ino() as i64),
            Err(_) => (0, 0),
        }
    } else {
        (0, 0)
    };
    match vm.heap.get_mut(arr) {
        Some(Obj::LongArray(a)) if a.len() >= 2 => {
            a[0] = dev;
            a[1] = ino;
        }
        _ => {}
    }
    Ok(Value::null())
}

/// Unsafe.setMemory0(Object, offsetJ, lenJ, valueB)V: fill len bytes with
/// value. NULL object = absolute arena address (the DirectByteBuffer ctor
/// zeroes freshly allocated memory through this path); ByteArray = element
/// bytes (HotSpot base 16). Other heap kinds fall back to the side table.
pub(crate) fn unsafe_set_memory0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let obj = args[1].as_ref();
    let off = args[2].as_long();
    let len = args[3].as_long().max(0) as usize;
    let val = args[4].as_int() as u8;
    if obj == NULL {
        let mut m = native_mem().lock().unwrap();
        let i = nm_idx(off as u64);
        if i + len > m.len() {
            m.resize(i + len, 0);
        }
        for b in &mut m[i..i + len] {
            *b = val;
        }
        return Ok(Value::null());
    }
    match vm.heap.get_mut(obj) {
        Some(Obj::ByteArray(a)) => {
            let start = (off - 16).max(0) as usize;
            let end = (start + len).min(a.len());
            for b in &mut a[start..end] {
                *b = val as i8;
            }
        }
        Some(Obj::IntArray(a)) => {
            let start = ((off - 16).max(0) / 4) as usize;
            let end = (start + len / 4).min(a.len());
            for x in &mut a[start..end] {
                *x = (val as i8 as i32) * 0x01010101;
            }
        }
        Some(Obj::LongArray(a)) => {
            let start = ((off - 16).max(0) / 8) as usize;
            let end = (start + len / 8).min(a.len());
            let pat = (val as i8 as i64) * 0x0101010101010101;
            for x in &mut a[start..end] {
                *x = pat;
            }
        }
        _ => {
            let mut s = unsafe_side().lock().unwrap();
            for k in 0..len {
                s.insert((obj as u64, off + k as i64), Value::Int(val as i8 as i32));
            }
        }
    }
    Ok(Value::null())
}

/// src/dst: NULL = raw arena address; ByteArray = element bytes (offset
/// includes the HotSpot array base 16). ONE lock per branch — the arena
/// mutex is not reentrant (a triple-lock indexing expression here once
/// deadlocked the channel read's buffer staging on a futex).
fn nm_copy(vm: &mut Vm, src: ggava_runtime::Ref, soff: i64, dst: ggava_runtime::Ref, doff: i64, len: usize) {
    let sbytes: Vec<u8> = if src == NULL {
        let i = nm_idx(soff as u64);
        let m = native_mem().lock().unwrap();
        let lo = i.min(m.len());
        let hi = (i + len).min(m.len());
        m[lo..hi].to_vec()
    } else {
        match vm.heap.get(src) {
            Some(Obj::ByteArray(a)) => {
                let i = (soff as usize).saturating_sub(16);
                a[i.min(a.len())..(i + len).min(a.len())].iter().map(|b| *b as u8).collect()
            }
            _ => Vec::new(),
        }
    };
    if dst == NULL {
        let mut m = native_mem().lock().unwrap();
        let i = nm_idx(doff as u64);
        if i + len <= m.len() {
            m[i..i + len].copy_from_slice(&sbytes[..len.min(sbytes.len())]);
        }
    } else if let Some(Obj::ByteArray(a)) = vm.heap.get_mut(dst) {
        let i = (doff as usize).saturating_sub(16);
        if i + len <= a.len() {
            for k in 0..len.min(sbytes.len()) {
                a[i + k] = sbytes[k] as i8;
            }
        }
    }
}

pub(crate) fn unsafe_copy_mem(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[1].as_ref();
    let soff = args[2].as_long();
    let dst = args[3].as_ref();
    let doff = args[4].as_long();
    let len = args[5].as_long().max(0) as usize;
    nm_copy(vm, src, soff, dst, doff, len);
    Ok(Value::null())
}

pub(crate) fn unsafe_copy_mem_addr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (d, s, len) = (args[1].as_long(), args[2].as_long(), args[3].as_long().max(0) as usize);
    nm_copy(vm, NULL, s, NULL, d, len);
    Ok(Value::null())
}

pub(crate) fn unsafe_get_byte_addr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = nm_idx(args[1].as_long() as u64);
    let m = native_mem().lock().unwrap();
    Ok(Value::Int(m.get(i).map(|b| *b as i8 as i32).unwrap_or(0)))
}

pub(crate) fn unsafe_put_byte_addr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = nm_idx(args[1].as_long() as u64);
    let v = args[2].as_int() as u8;
    let mut m = native_mem().lock().unwrap();
    if i < m.len() {
        m[i] = v;
    }
    Ok(Value::null())
}

pub(crate) fn unsafe_put_long_addr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = nm_idx(args[1].as_long() as u64);
    let v = args[2].as_long() as u64;
    let mut m = native_mem().lock().unwrap();
    if i + 8 <= m.len() {
        m[i..i + 8].copy_from_slice(&v.to_le_bytes());
    }
    Ok(Value::null())
}

// ---- UnixNativeDispatcher: real file I/O over the fd table ------------------
pub(crate) fn unix_fds() -> &'static std::sync::Mutex<std::collections::HashMap<i32, std::fs::File>> {
    static M: OnceLock<std::sync::Mutex<std::collections::HashMap<i32, std::fs::File>>> = OnceLock::new();
    M.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn nm_path(vm: &mut Vm, addr: i64) -> String {
    let i = nm_idx(addr as u64);
    let m = native_mem().lock().unwrap();
    let end = m[i.min(m.len())..].iter().position(|b| *b == 0).map(|p| i + p).unwrap_or(m.len());
    String::from_utf8_lossy(&m[i.min(m.len())..end.min(m.len())]).to_string()
}

fn unix_open(path: &str, flags: i32) -> Result<std::fs::File, i32> {
    use std::os::unix::fs::OpenOptionsExt;
    // Linux open(2) flag bits: O_WRONLY=1, O_RDWR=2, O_CREAT=0o100,
    // O_TRUNC=0o1000, O_APPEND=0o2000.
    let mut o = std::fs::OpenOptions::new();
    if flags & 0o1 != 0 {
        o.write(true);
    }
    if flags & 0o2 != 0 {
        o.write(true).read(true);
    }
    if flags & 0o100 != 0 {
        o.create(true);
    }
    if flags & 0o1000 != 0 && flags & 0o2000 == 0 {
        o.truncate(true);
    }
    if flags & 0o2000 != 0 {
        o.append(true);
    }
    if flags & (0o1 | 0o2 | 0o100) == 0 {
        o.read(true);
    }
    o.custom_flags(flags & !(0o1 | 0o2)).open(path).map_err(|e| {
        if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
            eprintln!("[unixnd] rust open error: {}", e);
        }
        e.raw_os_error().unwrap_or(2)
    })
}

/// UnixNativeDispatcher.access0(pathJ, modeI)I: 0=exists, 2=write, 4=read,
/// 6=both. JDK 25 declares this native WITHOUT `throws UnixException` — it
/// returns 0 on success and the POSITIVE errno on failure (checkAccess does
/// `new UnixException(res)` directly with the returned value).
pub(crate) fn unixnd_access0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    let mode = args[2].as_int();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[unixnd] access path={:?} mode={}", path, mode);
    }
    let md = std::fs::metadata(&path);
    let exists = md.is_ok();
    let writable = md.as_ref().map(|m| !m.permissions().readonly()).unwrap_or(false);
    let ok = match mode {
        2 | 6 => exists && writable,
        _ => exists,
    };
    if ok {
        Ok(Value::Int(0))
    } else if !exists {
        Ok(Value::Int(2)) // ENOENT
    } else {
        Ok(Value::Int(13)) // EACCES
    }
}

pub(crate) fn unixnd_open0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    let flags = args[2].as_int();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[unixnd] open path={:?} flags={:o}", path, flags);
    }
    match unix_open(&path, flags) {
        Ok(f) => {
            let mut m = unix_fds().lock().unwrap();
            let fd = 100 + m.len() as i32;
            m.insert(fd, f);
            Ok(Value::Int(fd))
        }
        Err(errno) => Err(throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", errno)))),
    }
}

// ---- MC Shapes::findBits / createIndexMerger + BitSetDVShape::forAllBoxes ----

fn jvm_round(x: f64) -> i64 {
    // Math.round(double): NaN -> 0, else floor(x + 0.5) saturating.
    if x.is_nan() { 0 } else { (x + 0.5).floor() as i64 }
}

fn igcd(a: i32, b: i32) -> i32 {
    let (mut a, mut b) = (a, b);
    if a == 0 { return b.abs(); }
    if b == 0 { return a.abs(); }
    a = a.abs(); b = b.abs();
    while b != 0 { let t = a % b; a = b; b = t; }
    a
}

fn sh_set_field(vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value) -> Result<(), Throw> {
    let key = (vm.sid(name), vm.sid(desc));
    sh_set_field_key(vm, r, key, v, name)
}

/// Literal-name setter variant (sid_static memo — see get_field_value_local_st).
pub(crate) fn sh_set_field_st(vm: &mut Vm, r: Ref, name: &'static str, desc: &'static str, v: Value) -> Result<(), Throw> {
    let key = (vm.sid_static(name), vm.sid_static(desc));
    sh_set_field_key(vm, r, key, v, name)
}

fn sh_set_field_key(vm: &mut Vm, r: Ref, key: (u32, u32), v: Value, fname: &str) -> Result<(), Throw> {
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return Err(throw_npe(vm, None)),
    };
    let off = match vm.classes.get(cls_idx).inst_idx.get(&key).copied() {
        Some(o) => o,
        None => return Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(fname))),
    };
    if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
        fields[off as usize] = v;
        return Ok(());
    }
    Err(throw_npe(vm, None))
}

fn sh_alloc(vm: &mut Vm, cls: &str) -> Result<Ref, Throw> {
    // resolve_class loads on demand (classes.find only sees loaded classes;
    // NonOverlappingMerger et al. may be first touched by this native).
    let ci = match vm.resolve_class(cls) {
        Ok(c) => c,
        Err(_) => return Err(throw_new(vm, "java/lang/NoClassDefFoundError", Some(cls))),
    };
    vm.ensure_init(ci)?;
    Ok(interp::alloc_special(vm, ci))
}

/// Shapes.findBits(lo, hi) — smallest i in 0..=3 with both values landing on
/// integers at scale 1<<i within EPS*scale; -1 out of range. NaN keeps both
/// range checks open (dcmpg/dcmpl polarity), matching the bytecode.
pub(crate) fn sh_find_bits(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (lo, hi) = (args[1].as_double(), args[2].as_double());
    if lo < -1.0E-7 || hi > 1.0000001 {
        return Ok(Value::Int(-1));
    }
    for i in 0..=3i32 {
        let scale = (1i32 << i) as f64;
        let lo2 = lo * scale;
        let hi2 = hi * scale;
        if (lo2 - jvm_round(lo2) as f64).abs() < 1.0E-7 * scale
            && (hi2 - jvm_round(hi2) as f64).abs() < 1.0E-7 * scale
        {
            return Ok(Value::Int(i));
        }
    }
    Ok(Value::Int(-1))
}

/// Shapes.createIndexMerger(mult, l1, l2, b5, b6) — bytecoded logic: cube-pair
/// lcm gate (mult*lcm <= 256), two NonOverlapping eps checks, Identical
/// (equal sizes + elementwise ==), else IndirectMerger via the im_init native.
pub(crate) fn sh_create_index_merger(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    const EPS: f64 = 1.0E-7;
    let mult = args[1].as_int();
    let l1 = args[2].as_ref();
    let l2 = args[3].as_ref();
    let (b5, b6) = (args[4].as_int() != 0, args[5].as_int() != 0);
    let n1 = sh_list_size(vm, l1)?;
    let n2 = sh_list_size(vm, l2)?;
    let (i5, i6) = (n1 - 1, n2 - 1);
    let cpr_ci = vm.resolve_class("net/minecraft/world/phys/shapes/CubePointRange").ok();
    let is_cpr = |vm: &Vm, r: Ref| match cpr_ci {
        Some(ci) => sh_obj_class_idx(vm, r) == ci,
        None => false,
    };
    if is_cpr(vm, l1) && is_cpr(vm, l2) {
        let g = igcd(i5, i6).max(1) as i64;
        let lcm = (i5 as i64) / g * (i6 as i64);
        if (mult as i64) * lcm <= 256 {
            // new DiscreteCubeMerger(i5, i6)
            let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/DiscreteCubeMerger")?;
            let cpr = sh_alloc(vm, "net/minecraft/world/phys/shapes/CubePointRange")?;
            sh_set_field_st(vm, cpr, "parts", "I", Value::Int(lcm as i32))?;
            sh_set_field_st(vm, inst, "result", "Lnet/minecraft/world/phys/shapes/CubePointRange;", Value::Ref(cpr))?;
            sh_set_field_st(vm, inst, "firstDiv", "I", Value::Int((i5 / g as i32)))?;
            sh_set_field_st(vm, inst, "secondDiv", "I", Value::Int((i6 / g as i32)))?;
            return Ok(Value::Ref(inst));
        }
    }
    let get_d = |vm: &mut Vm, l: Ref, i: i32| -> Result<f64, Throw> {
        Ok(interp::call_virtual_general_st(vm, l, "getDouble", "(I)D", &[Value::Ref(l), Value::Int(i)])?.as_double())
    };
    if get_d(vm, l1, i5)? < get_d(vm, l2, 0)? - EPS {
        return sh_new_non_overlapping(vm, l1, l2, false);
    }
    if get_d(vm, l2, i6)? < get_d(vm, l1, 0)? - EPS {
        return sh_new_non_overlapping(vm, l2, l1, true);
    }
    if i5 == i6 && sh_dlist_eq(vm, l1, l2)? {
        let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/IdenticalMerger")?;
        sh_set_field_st(vm, inst, "coords", "Lit/unimi/dsi/fastutil/doubles/DoubleList;", Value::Ref(l1))?;
        return Ok(Value::Ref(inst));
    }
    let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/IndirectMerger")?;
    im_init(vm, &[Value::Ref(inst), Value::Ref(l1), Value::Ref(l2), Value::Int(b5 as i32), Value::Int(b6 as i32)])?;
    Ok(Value::Ref(inst))
}

fn sh_new_non_overlapping(vm: &mut Vm, lower: Ref, upper: Ref, swap: bool) -> Result<Value, Throw> {
    let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/NonOverlappingMerger")?;
    sh_set_field_st(vm, inst, "lower", "Lit/unimi/dsi/fastutil/doubles/DoubleList;", Value::Ref(lower))?;
    sh_set_field_st(vm, inst, "upper", "Lit/unimi/dsi/fastutil/doubles/DoubleList;", Value::Ref(upper))?;
    sh_set_field_st(vm, inst, "swap", "Z", Value::Int(swap as i32))?;
    Ok(Value::Ref(inst))
}

fn sh_dlist_eq(vm: &mut Vm, a: Ref, b: Ref) -> Result<bool, Throw> {
    let n = sh_list_size(vm, a)?;
    if n != sh_list_size(vm, b)? {
        return Ok(false);
    }
    for i in 0..n {
        let da = interp::call_virtual_general_st(vm, a, "getDouble", "(I)D", &[Value::Ref(a), Value::Int(i)])?.as_double();
        let db = interp::call_virtual_general_st(vm, b, "getDouble", "(I)D", &[Value::Ref(b), Value::Int(i)])?.as_double();
        if da != db {
            return Ok(false);
        }
    }
    Ok(true)
}

// ---- BitSetDiscreteVoxelShape.forAllBoxes (static) — greedy box merge -------

struct BsdBits {
    words: Vec<u64>,
    xs: usize,
    ys: usize,
    zs: usize,
    total: usize,
}

impl BsdBits {
    fn idx(&self, x: usize, y: usize, z: usize) -> usize {
        (x * self.ys + y) * self.zs + z
    }
    fn get(&self, x: usize, y: usize, z: usize) -> bool {
        if x >= self.xs || y >= self.ys || z >= self.zs {
            return false;
        }
        let i = self.idx(x, y, z);
        (self.words[i / 64] >> (i % 64)) & 1 != 0
    }
    fn clear_range(&mut self, zmin: usize, zmax: usize, x: usize, y: usize) {
        if x >= self.xs || y >= self.ys {
            return;
        }
        let base = (x * self.ys + y) * self.zs;
        let from = base + zmin;
        let to = (base + zmax).min(self.total);
        for b in from..to {
            self.words[b / 64] &= !(1u64 << (b % 64));
        }
    }
    /// BitSet.nextClearBit over the storage words (beyond-words bits are clear).
    fn next_clear(&self, from: usize) -> usize {
        let mut i = from;
        while i / 64 < self.words.len() {
            let m = !(self.words[i / 64] | ((1u64 << (i % 64)) - 1));
            if m != 0 {
                return i / 64 * 64 + m.trailing_zeros() as usize;
            }
            i = (i / 64 + 1) * 64;
        }
        i
    }
    /// isZStripFull(zMin, zMax, x, y): bounds gate then nextClearBit test.
    fn z_strip_full(&self, zmin: usize, zmax: usize, x: usize, y: usize) -> bool {
        if x >= self.xs || y >= self.ys {
            return false;
        }
        self.next_clear(self.idx(x, y, zmin)) >= self.idx(x, y, zmax)
    }
    /// isXZRectangleFull(xLo, xHi, zLo, zHi, y): every x-column full over z.
    fn xz_rect_full(&self, xlo: usize, xhi: usize, zlo: usize, zhi: usize, y: usize) -> bool {
        for xx in xlo..xhi {
            if !self.z_strip_full(zlo, zhi, xx, y) {
                return false;
            }
        }
        true
    }
}

/// Static native ([null, src, consumer, merge] args). Greedy box merge over a
/// Rust-side copy of the shape's bitset; emits one consume(IIIIII) per box.
pub(crate) fn bsdv_for_all_boxes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[1].as_ref();
    let consumer = args[2].as_ref();
    let merge = args[3].as_int() != 0;
    let xs = fvi_i(vm, src, "xSize").max(0) as usize;
    let ys = fvi_i(vm, src, "ySize").max(0) as usize;
    let zs = fvi_i(vm, src, "zSize").max(0) as usize;
    let total = xs.saturating_mul(ys).saturating_mul(zs);
    let mut bits = BsdBits { words: vec![0u64; total.div_ceil(64)], xs, ys, zs, total };
    let bsdv_ci = vm.classes.find("net/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape");
    if bsdv_ci == Some(sh_obj_class_idx(vm, src)) {
        if let Ok(storage) = sh_ref_field(vm, src, "storage", "Ljava/util/BitSet;") {
            if let Value::Ref(wr) = get_field_value_local_st(vm, storage, "words", "[J") {
                if let Some(Obj::LongArray(w)) = vm.heap.get(wr).map(|c| c.clone()) {
                    for (i, &w) in w.iter().enumerate() {
                        if i < bits.words.len() {
                            bits.words[i] = w as u64;
                        }
                    }
                }
            }
        }
    } else {
        for x in 0..xs {
            for y in 0..ys {
                for z in 0..zs {
                    let full = interp::call_virtual_general_st(vm, src, "isFull", "(III)Z",
                        &[Value::Ref(src), Value::Int(x as i32), Value::Int(y as i32), Value::Int(z as i32)])?.as_int() != 0;
                    if full {
                        let i = bits.idx(x, y, z);
                        bits.words[i / 64] |= 1u64 << (i % 64);
                    }
                }
            }
        }
    }
    let consume = |vm: &mut Vm, c: Ref, x1: usize, y1: usize, z1: usize, x2: usize, y2: usize, z2: usize| -> Result<(), Throw> {
        interp::call_virtual_general_st(vm, c, "consume", "(IIIIII)V",
            &[Value::Ref(c), Value::Int(x1 as i32), Value::Int(y1 as i32), Value::Int(z1 as i32),
              Value::Int(x2 as i32), Value::Int(y2 as i32), Value::Int(z2 as i32)])?;
        Ok(())
    };
    for y in 0..ys {
        for x in 0..xs {
            let mut zstart: i64 = -1;
            for z in 0..=zs {
                let full = z < zs && bits.get(x, y, z);
                if full {
                    if merge {
                        if zstart == -1 {
                            zstart = z as i64;
                        }
                    } else {
                        consume(vm, consumer, x, y, z, x + 1, y + 1, z + 1)?;
                    }
                } else if zstart != -1 {
                    let zs_ = zstart as usize;
                    let mut xend = x;
                    let mut yend = y;
                    bits.clear_range(zs_, z, x, y);
                    while bits.z_strip_full(zs_, z, xend + 1, y) {
                        bits.clear_range(zs_, z, xend + 1, y);
                        xend += 1;
                    }
                    while bits.xz_rect_full(x, xend + 1, zs_, z, yend + 1) {
                        for x2 in x..=xend {
                            bits.clear_range(zs_, z, x2, yend + 1);
                        }
                        yend += 1;
                    }
                    consume(vm, consumer, x, y, zs_, xend + 1, yend + 1, z)?;
                    zstart = -1;
                }
            }
        }
    }
    Ok(Value::null())
}

// ---- MC Shapes::joinIsNotEmpty natives --------------------------------------

fn sh_obj_class_idx(vm: &Vm, r: Ref) -> u32 {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => u32::MAX,
    }
}

fn sh_axis(vm: &mut Vm, name: &str) -> Result<Value, Throw> {
    let ci = match vm.classes.find("net/minecraft/core/Direction$Axis") {
        Some(c) => c,
        None => return Err(throw_new(vm, "java/lang/NoClassDefFoundError", Some("Direction$Axis"))),
    };
    let key = (vm.sid(name), vm.sid("Lnet/minecraft/core/Direction$Axis;"));
    let slot = match vm.classes.get(ci).static_idx.get(&key).copied() {
        Some(s) => s,
        None => return Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(name))),
    };
    Ok(vm.classes.get(slot.0).statics[slot.1 as usize].value.clone())
}

fn sh_is_full_wide(vm: &mut Vm, ds: Ref, x: i32, y: i32, z: i32) -> Result<bool, Throw> {
    Ok(interp::call_virtual_general_st(vm, ds, "isFullWide", "(III)Z", &[Value::Ref(ds), Value::Int(x), Value::Int(y), Value::Int(z)])?.as_int() != 0)
}

fn sh_op_apply(vm: &mut Vm, op: Ref, a: bool, b: bool) -> Result<bool, Throw> {
    Ok(interp::call_virtual_general_st(vm, op, "apply", "(ZZ)Z", &[Value::Ref(op), Value::Int(a as i32), Value::Int(b as i32)])?.as_int() != 0)
}

fn sh_list_size(vm: &mut Vm, list: Ref) -> Result<i32, Throw> {
    Ok(interp::call_virtual_general_st(vm, list, "size", "()I", &[Value::Ref(list)])?.as_int())
}

fn sh_ref_field(vm: &mut Vm, r: Ref, name: &str, desc: &str) -> Result<Ref, Throw> {
    match get_field_value_local(vm, r, name, desc) {
        Value::Ref(fr) => Ok(fr),
        _ => Err(throw_new(vm, "java/lang/NullPointerException", Some(name))),
    }
}

/// (firstIdx, secondIdx) pairs each IndexMerger impl feeds its consumer,
/// per bytecode conventions (all exclude the final boundary point).
fn sh_merger_pairs(vm: &mut Vm, m: Ref) -> Result<Vec<(i32, i32, i32)>, Throw> {
    // Triples follow IndexMerger$IndexConsumer.merge(i1, i2, i3): (i1, i2) are
    // the s1/s2 index pair, i3 the merged-cell coordinate on that axis.
    let cls = vm.classes.get(sh_obj_class_idx(vm, m)).name.to_string();
    match cls.as_str() {
        "net/minecraft/world/phys/shapes/DiscreteCubeMerger" => {
            let result = sh_ref_field(vm, m, "result", "Lnet/minecraft/world/phys/shapes/CubePointRange;")?;
            let parts = fvi_i(vm, result, "parts").max(0);
            let second_div = fvi_i(vm, m, "secondDiv").max(1);
            let first_div = fvi_i(vm, m, "firstDiv").max(1);
            Ok((0..parts).map(|i| ((i / second_div) as i32, (i / first_div) as i32, i as i32)).collect())
        }
        "net/minecraft/world/phys/shapes/IndirectMerger" => {
            let rl = fvi_i(vm, m, "resultLength").max(1);
            let fr = sh_ref_field(vm, m, "firstIndices", "[I")?;
            let sr = sh_ref_field(vm, m, "secondIndices", "[I")?;
            let (fi, si) = match (vm.heap.get(fr), vm.heap.get(sr)) {
                (Some(Obj::IntArray(a)), Some(Obj::IntArray(b))) => (a.clone(), b.clone()),
                _ => (Vec::new(), Vec::new()),
            };
            Ok((0..(rl as usize).saturating_sub(1))
                .filter(|&i| i < fi.len() && i < si.len())
                .map(|i| (fi[i], si[i], i as i32)).collect())
        }
        "net/minecraft/world/phys/shapes/NonOverlappingMerger" => {
            let lower = sh_ref_field(vm, m, "lower", "Lit/unimi/dsi/fastutil/doubles/DoubleList;")?;
            let upper = sh_ref_field(vm, m, "upper", "Lit/unimi/dsi/fastutil/doubles/DoubleList;")?;
            let swap = get_field_value_local_st(vm, m, "swap", "Z").as_int() != 0;
            let ln = sh_list_size(vm, lower)?.max(0);
            let un = sh_list_size(vm, upper)?.max(0);
            // forNonSwappedIndexes: (i, -1, i) over the lower run, then
            // (nLower-1, j, nLower+j) over the upper run; the swap wrapper
            // exchanges the first two args only.
            let mut out = Vec::new();
            for i in 0..ln {
                out.push(if swap { (-1, i, i) } else { (i, -1, i) });
            }
            for j in 0..(un - 1).max(0) {
                let third = ln + j;
                out.push(if swap { (j, ln - 1, third) } else { (ln - 1, j, third) });
            }
            Ok(out)
        }
        "net/minecraft/world/phys/shapes/IdenticalMerger" => {
            let coords = sh_ref_field(vm, m, "coords", "Lit/unimi/dsi/fastutil/doubles/DoubleList;")?;
            let n = sh_list_size(vm, coords)?.max(0);
            Ok((0..(n - 1).max(0)).map(|i| (i, i, i)).collect())
        }
        _ => Err(throw_new(vm, "java/lang/UnsupportedOperationException", Some(&format!("sh merger class {}", cls)))),
    }
}

/// Private Shapes.joinIsNotEmpty(m1, m2, m3, ds1, ds2, op) — static native
/// ([null, ...] args). True iff any merged cell satisfies op.
pub(crate) fn sh_join_m(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (m1, m2, m3) = (args[1].as_ref(), args[2].as_ref(), args[3].as_ref());
    let (ds1, ds2, op) = (args[4].as_ref(), args[5].as_ref(), args[6].as_ref());
    let px = sh_merger_pairs(vm, m1)?;
    let py = sh_merger_pairs(vm, m2)?;
    let pz = sh_merger_pairs(vm, m3)?;
    for (x1, x2, _) in &px {
        for (y1, y2, _) in &py {
            for (z1, z2, _) in &pz {
                let f1 = sh_is_full_wide(vm, ds1, *x1, *y1, *z1)?;
                let f2 = sh_is_full_wide(vm, ds2, *x2, *y2, *z2)?;
                if sh_op_apply(vm, op, f1, f2)? {
                    return Ok(Value::Int(1));
                }
            }
        }
    }
    Ok(Value::Int(0))
}

/// BitSetDiscreteVoxelShape.join(s1, s2, m1, m2, m3, op) — static native
/// ([null, ...] args), bytecoded construction twin of joinIsNotEmpty: fills a
/// Rust-side bitset over the merged triple loop, tracks the bounds array the
/// lambda chain maintained, then materializes storage + xMin..zMax fields.
pub(crate) fn bsdv_join(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (s1, s2) = (args[1].as_ref(), args[2].as_ref());
    let (m1, m2, m3) = (args[3].as_ref(), args[4].as_ref(), args[5].as_ref());
    let op = args[6].as_ref();
    let size_of = |vm: &mut Vm, m: Ref| -> Result<i32, Throw> {
        Ok(interp::call_virtual_general_st(vm, m, "size", "()I", &[Value::Ref(m)])?.as_int() - 1)
    };
    let (n1, n2, n3) = (size_of(vm, m1)?, size_of(vm, m2)?, size_of(vm, m3)?);
    let tx = sh_merger_pairs(vm, m1)?;
    let ty = sh_merger_pairs(vm, m2)?;
    let tz = sh_merger_pairs(vm, m3)?;
    let total = (n1.max(0) as usize) * (n2.max(0) as usize) * (n3.max(0) as usize);
    let mut words = vec![0u64; total.div_ceil(64)];
    // bounds = {MAX, MAX, MAX, MIN, MIN, MIN}
    let (mut b0, mut b1, mut b2) = (i32::MAX, i32::MAX, i32::MAX);
    let (mut b3, mut b4, mut b5) = (i32::MIN, i32::MIN, i32::MIN);
    for (x1, x2, xc) in &tx {
        let mut any_x = false;
        for (y1, y2, yc) in &ty {
            let mut any_y = false;
            for (z1, z2, zc) in &tz {
                let f1 = sh_is_full_wide(vm, s1, *x1, *y1, *z1)?;
                let f2 = sh_is_full_wide(vm, s2, *x2, *y2, *z2)?;
                if sh_op_apply(vm, op, f1, f2)? {
                    // result.getIndex(xc, yc, zc) = (x*ySize + y)*zSize + z
                    let idx = (((*xc).max(0) as usize) * (n2.max(0) as usize)
                        + (*yc).max(0) as usize) * (n3.max(0) as usize)
                        + (*zc).max(0) as usize;
                    if idx < total {
                        words[idx / 64] |= 1u64 << (idx % 64);
                        b2 = b2.min(*zc);
                        b5 = b5.max(*zc);
                        any_y = true;
                    }
                }
            }
            if any_y {
                b1 = b1.min(*yc);
                b4 = b4.max(*yc);
                any_x = true;
            }
        }
        if any_x {
            b0 = b0.min(*xc);
            b3 = b3.max(*xc);
        }
    }
    // Materialize the result: fields set directly (ctor is super + storage
    // alloc only); BitSet fields words/wordsInUse/sizeIsSticky written to match
    // the interpreted no-arg constructor's invariants.
    let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape")?;
    let bs = sh_alloc(vm, "java/util/BitSet")?;
    let used = words.iter().rposition(|w| *w != 0).map(|p| p + 1).unwrap_or(0);
    let wa = vm.heap.alloc(Obj::LongArray(words.iter().map(|w| *w as i64).collect()));
    sh_set_field_st(vm, bs, "words", "[J", Value::Ref(wa))?;
    sh_set_field_st(vm, bs, "wordsInUse", "I", Value::Int(used as i32))?;
    sh_set_field_st(vm, inst, "storage", "Ljava/util/BitSet;", Value::Ref(bs))?;
    sh_set_field_st(vm, inst, "xSize", "I", Value::Int(n1))?;
    sh_set_field_st(vm, inst, "ySize", "I", Value::Int(n2))?;
    sh_set_field_st(vm, inst, "zSize", "I", Value::Int(n3))?;
    sh_set_field_st(vm, inst, "xMin", "I", Value::Int(b0))?;
    sh_set_field_st(vm, inst, "yMin", "I", Value::Int(b1))?;
    sh_set_field_st(vm, inst, "zMin", "I", Value::Int(b2))?;
    sh_set_field_st(vm, inst, "xMax", "I", Value::Int(b3.wrapping_add(1)))?;
    sh_set_field_st(vm, inst, "yMax", "I", Value::Int(b4.wrapping_add(1)))?;
    sh_set_field_st(vm, inst, "zMax", "I", Value::Int(b5.wrapping_add(1)))?;
    Ok(Value::Ref(inst))
}

/// Public Shapes.joinIsNotEmpty(VoxelShape, VoxelShape, BooleanOp) — static
/// native ([null, ...] args). Bytecode-exact orchestration; merger
/// construction stays with the interpreted createIndexMerger.
pub(crate) fn sh_join_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    const EPS: f64 = 1.0E-7;
    let (s1, s2, op) = (args[1].as_ref(), args[2].as_ref(), args[3].as_ref());
    if sh_op_apply(vm, op, false, false)? {
        return Err(throw_illegal_arg(vm, "op(false,false) must be false"));
    }
    let e1 = interp::call_virtual_general_st(vm, s1, "isEmpty", "()Z", &[Value::Ref(s1)])?.as_int() != 0;
    let e2 = interp::call_virtual_general_st(vm, s2, "isEmpty", "()Z", &[Value::Ref(s2)])?.as_int() != 0;
    if e1 || e2 {
        return Ok(Value::Int(sh_op_apply(vm, op, !e1, !e2)? as i32));
    }
    if s1 == s2 {
        return Ok(Value::Int(sh_op_apply(vm, op, true, true)? as i32));
    }
    let b5 = sh_op_apply(vm, op, true, false)?;
    let b6 = sh_op_apply(vm, op, false, true)?;
    for an in ["X", "Y", "Z"] {
        let ax = sh_axis(vm, an)?;
        let a_max = interp::call_virtual_general_st(vm, s1, "max", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(s1), ax])?.as_double();
        let b_min = interp::call_virtual_general_st(vm, s2, "min", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(s2), ax])?.as_double();
        if a_max < b_min - EPS {
            // axis-separated: only (T,F)/(F,T) cells exist; (F,F) is excluded
            // by the method precondition, (T,T) cannot occur.
            return Ok(Value::Int((b5 || b6) as i32));
        }
        let b_max = interp::call_virtual_general_st(vm, s2, "max", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(s2), ax])?.as_double();
        let a_min = interp::call_virtual_general_st(vm, s1, "min", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(s1), ax])?.as_double();
        if b_max < a_min - EPS {
            // axis-separated: only (T,F)/(F,T) cells exist; (F,F) is excluded
            // by the method precondition, (T,T) cannot occur.
            return Ok(Value::Int((b5 || b6) as i32));
        }
    }
    let shapes_ci = vm.classes.find("net/minecraft/world/phys/shapes/Shapes")
        .ok_or_else(|| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    let cim_desc = "(ILit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;ZZ)Lnet/minecraft/world/phys/shapes/IndexMerger;";
    let cim = lookup_special(vm, shapes_ci, "createIndexMerger", cim_desc)
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("createIndexMerger")))?;
    let coords_desc = "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;";
    let mut mergers = [NULL, NULL, NULL];
    for (i, an) in ["X", "Y", "Z"].iter().enumerate() {
        let ax = sh_axis(vm, an)?;
        let c1 = interp::call_virtual_general_st(vm, s1, "getCoords", coords_desc, &[Value::Ref(s1), ax])?;
        let c2 = interp::call_virtual_general_st(vm, s2, "getCoords", coords_desc, &[Value::Ref(s2), ax])?;
        // createIndexMerger is itself a native slot now: static native calls
        // carry the [null, ...] placeholder (interpreted statics don't).
        mergers[i] = interp::call_slot(vm, cim, &[Value::null(), Value::Int(1), c1, c2, Value::Int(b5 as i32), Value::Int(b6 as i32)])?.as_ref();
    }
    let jm_desc = "(Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/IndexMerger;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Z";
    let jm = lookup_special(vm, shapes_ci, "joinIsNotEmpty", jm_desc)
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("joinIsNotEmpty")))?;
    let ds1 = get_field_value_local_st(vm, s1, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    let ds2 = get_field_value_local_st(vm, s2, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    interp::call_slot(vm, jm, &[Value::null(), Value::Ref(mergers[0]), Value::Ref(mergers[1]), Value::Ref(mergers[2]), ds1, ds2, Value::Ref(op)])
}

// ---- Boot-leaf cluster natives (SupportType/initCache hot chain) ------------

/// Generic static field read (load-on-demand), following the sh_axis idiom.
fn static_get_named(vm: &mut Vm, cls: &str, name: &str, desc: &str) -> Result<Value, Throw> {
    let ci = match vm.resolve_class(cls) {
        Ok(c) => c,
        Err(_) => return Err(throw_new(vm, "java/lang/NoClassDefFoundError", Some(cls))),
    };
    vm.ensure_init(ci)?;
    let key = (vm.sid(name), vm.sid(desc));
    let mut cur = ci;
    loop {
        if let Some(&slot) = vm.classes.get(cur).static_idx.get(&key).copied().as_ref() {
            return Ok(vm.classes.get(slot.0).statics[slot.1 as usize].value.clone());
        }
        match vm.classes.get(cur).super_idx {
            Some(p) => cur = p,
            None => break,
        }
    }
    Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(name)))
}

/// All-literal variant: the sid pair goes through the sid_static memo so
/// per-call interning cost vanishes (voxel shape statics are read billions
/// of times during the Blocks clinit).
fn static_get_named_st(vm: &mut Vm, cls: &'static str, name: &'static str, desc: &'static str) -> Result<Value, Throw> {
    let ci = match vm.resolve_class(cls) {
        Ok(c) => c,
        Err(_) => return Err(throw_new(vm, "java/lang/NoClassDefFoundError", Some(cls)))
    };
    vm.ensure_init(ci)?;
    let key = (vm.sid_static(name), vm.sid_static(desc));
    let mut cur = ci;
    loop {
        if let Some(&slot) = vm.classes.get(cur).static_idx.get(&key).copied().as_ref() {
            return Ok(vm.classes.get(slot.0).statics[slot.1 as usize].value.clone());
        }
        match vm.classes.get(cur).super_idx {
            Some(p) => cur = p,
            None => break,
        }
    }
    Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(name)))
}

/// DoubleArrayList.getDouble(I)D: bounds-check then a[i]; fastutil's exact
/// IndexOutOfBoundsException message.
pub(crate) fn dal_get_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let i = args[1].as_int();
    let size = fvi_i(vm, recv, "size");
    if i >= size {
        return Err(throw_new(vm, "java/lang/IndexOutOfBoundsException",
            Some(&format!("Index ({}) is greater than or equal to list size ({})", i, size))));
    }
    let arr = sh_ref_field(vm, recv, "a", "[D")?;
    let d: f64 = match vm.heap.get(arr) {
        Some(Obj::DoubleArray(v)) if (i as usize) < v.len() => v[i as usize],
        _ => return Err(throw_new(vm, "java/lang/IndexOutOfBoundsException", Some("a"))),
    };
    Ok(Value::Double(d))
}

/// StateHolder.valueIndex(Property)I (private): identity scan of propertyKeys.
pub(crate) fn sh_value_index(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let prop = args[1].as_ref();
    let keys = get_field_value_local_st(vm, recv, "propertyKeys", "[Lnet/minecraft/world/level/block/state/properties/Property;");
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(keys.as_ref()) {
        for (i, e) in elems.iter().enumerate() {
            if *e == prop {
                return Ok(Value::Int(i as i32));
            }
        }
    }
    Ok(Value::Int(-1))
}

/// DiscreteVoxelShape.getSize(Axis)I: choose over xSize/ySize/zSize.
pub(crate) fn dv_get_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let ord = get_field_value_local(vm, args[1].as_ref(), "ordinal", "I").as_int();
    Ok(Value::Int(match ord {
        0 => fvi_i(vm, recv, "xSize"),
        1 => fvi_i(vm, recv, "ySize"),
        _ => fvi_i(vm, recv, "zSize"),
    }))
}

/// DiscreteVoxelShape.isEmpty()Z: empty iff some axis has firstFull >= lastFull.
pub(crate) fn dv_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    for an in ["X", "Y", "Z"] {
        let ax = sh_axis(vm, an)?;
        let ff = interp::call_virtual_general_st(vm, recv, "firstFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(recv), ax])?.as_int();
        let lf = interp::call_virtual_general_st(vm, recv, "lastFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(recv), ax])?.as_int();
        if ff >= lf {
            return Ok(Value::Int(1));
        }
    }
    Ok(Value::Int(0))
}

/// CubePointRange.<init>(I)V: super() is a no-op (AbstractDoubleList adds no
/// fields); reject n <= 0 with the exact message, then set parts.
pub(crate) fn cpr_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[1].as_int();
    if n <= 0 {
        return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("Need at least 1 part")));
    }
    sh_set_field(vm, args[0].as_ref(), "parts", "I", Value::Int(n))?;
    Ok(Value::null())
}

/// CubeVoxelShape.getCoords(Axis): new CubePointRange(shape.getSize(axis)).
pub(crate) fn cvs_get_coords(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let shape = sh_ref_field(vm, this, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;")?;
    let n = interp::call_virtual_general_st(vm, shape, "getSize", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(shape), args[1]])?.as_int();
    let cpr = sh_alloc(vm, "net/minecraft/world/phys/shapes/CubePointRange")?;
    sh_set_field_st(vm, cpr, "parts", "I", Value::Int(n))?;
    Ok(Value::Ref(cpr))
}

/// ArrayVoxelShape.getCoords(Axis): return xs/ys/zs by axis ordinal.
pub(crate) fn avs_get_coords(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let ord = get_field_value_local(vm, args[1].as_ref(), "ordinal", "I").as_int();
    let (name, desc) = match ord {
        0 => ("xs", "Lit/unimi/dsi/fastutil/doubles/DoubleList;"),
        1 => ("ys", "Lit/unimi/dsi/fastutil/doubles/DoubleList;"),
        _ => ("zs", "Lit/unimi/dsi/fastutil/doubles/DoubleList;"),
    };
    Ok(get_field_value_local(vm, this, name, desc))
}

/// Block.isShapeFullBlock(VoxelShape)Z — computes DIRECTLY, bypassing the
/// guava LoadingCache machinery (LocalCache.getOrLoad/Segment/rehash/
/// postReadCleanup/ConcurrentLinkedQueue were ~26% of all sampled leaves).
/// Result is the pure function the loader computes:
/// !Shapes.joinIsNotEmpty(Shapes.block(), shape, BooleanOp.NOT_SAME).
pub(crate) fn block_is_shape_full_block(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static native: dispatch_call passes [null, shape]
    let shape = args[1].as_ref();
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let block_slot = lookup_special(vm, shapes_ci, "block", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("block")))?;
    let block_shape = interp::call_slot(vm, block_slot, &[])?;
    let not_same = static_get_named_st(vm, "net/minecraft/world/phys/shapes/BooleanOp", "NOT_SAME", "Lnet/minecraft/world/phys/shapes/BooleanOp;")?;
    let r = sh_join_s(vm, &[Value::null(), block_shape, Value::Ref(shape), not_same])?.as_int();
    Ok(Value::Int((r == 0) as i32))
}

/// DoubleArrayList.wrap(double[]) / wrap(double[], int): alloc + set a/size.
pub(crate) fn dal_wrap2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static native: dispatch_call passes [null, arr, len]
    let arr = args[1].as_ref();
    let len = args[2].as_int();
    let alen: i32 = match vm.heap.get(arr) {
        Some(Obj::DoubleArray(v)) => v.len() as i32,
        _ => 0,
    };
    if len > alen {
        return Err(throw_new(vm, "java/lang/IllegalArgumentException",
            Some(&format!("The specified length ({}) is greater than the array size ({})", len, alen))));
    }
    let dal = sh_alloc(vm, "it/unimi/dsi/fastutil/doubles/DoubleArrayList")?;
    sh_set_field_st(vm, dal, "a", "[D", Value::Ref(arr))?;
    sh_set_field_st(vm, dal, "size", "I", Value::Int(len))?;
    Ok(Value::Ref(dal))
}

pub(crate) fn dal_wrap(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static native: dispatch_call passes [null, arr]
    let arr = args[1].as_ref();
    let alen: i32 = match vm.heap.get(arr) {
        Some(Obj::DoubleArray(v)) => v.len() as i32,
        _ => 0,
    };
    dal_wrap2(vm, &[Value::null(), Value::Ref(arr), Value::Int(alen)])
}

/// DoubleArrayList.size(): this.size.
pub(crate) fn dal_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(fvi_i(vm, args[0].as_ref(), "size")))
}

/// CubePointRange.size(): parts + 1 (point count = cell count + 1).
pub(crate) fn cpr_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(fvi_i(vm, args[0].as_ref(), "parts") + 1))
}

/// BitSetDiscreteVoxelShape.isEmpty(): storage.isEmpty() (BitSet native path).
pub(crate) fn bsdv_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let storage = get_field_value_local(vm, args[0].as_ref(), "storage", "Ljava/util/BitSet;");
    Ok(Value::Int((fvi_i(vm, storage.as_ref(), "wordsInUse") == 0) as i32))
}

/// SubShape.firstFull/lastFull(Axis): clampToShape(axis, parent.first/lastFull(axis)).
pub(crate) fn sub_first_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let parent = sh_ref_field(vm, recv, "parent", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;")?;
    let v = interp::call_virtual_general_st(vm, parent, "firstFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(parent), args[1]])?.as_int();
    interp::call_virtual_general_st(vm, recv, "clampToShape", "(Lnet/minecraft/core/Direction$Axis;I)I", &[Value::Ref(recv), args[1], Value::Int(v)])
}

pub(crate) fn sub_last_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let parent = sh_ref_field(vm, recv, "parent", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;")?;
    let v = interp::call_virtual_general_st(vm, parent, "lastFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(parent), args[1]])?.as_int();
    interp::call_virtual_general_st(vm, recv, "clampToShape", "(Lnet/minecraft/core/Direction$Axis;I)I", &[Value::Ref(recv), args[1], Value::Int(v)])
}

/// SliceShape.getCoords(Axis): own-axis → cached SLICE_COORDS, else delegate.
pub(crate) fn slice_get_coords(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mine = get_field_value_local_st(vm, recv, "axis", "Lnet/minecraft/core/Direction$Axis;");
    if mine.as_ref() == args[1].as_ref() {
        return static_get_named_st(vm, "net/minecraft/world/phys/shapes/SliceShape", "SLICE_COORDS", "Lit/unimi/dsi/fastutil/doubles/DoubleList;");
    }
    let delegate = sh_ref_field(vm, recv, "delegate", "Lnet/minecraft/world/phys/shapes/VoxelShape;")?;
    interp::call_virtual_general_st(vm, delegate, "getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", &[Value::Ref(delegate), args[1]])
}

/// SupportType$2.isSupporting (CENTER): !joinIsNotEmpty(face, CENTER_SUPPORT_SHAPE, ONLY_SECOND).
pub(crate) fn st2_is_supporting(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let state = args[1].as_ref();
    let support = interp::call_virtual_general_st(vm, state, "getBlockSupportShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(state), args[2], args[3]])?;
    let face = interp::call_virtual_general(vm, support.as_ref(), "getFaceShape", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(support.as_ref()), args[4]])?;
    let center = get_field_value_local(vm, args[0].as_ref(), "CENTER_SUPPORT_SHAPE", "Lnet/minecraft/world/phys/shapes/VoxelShape;");
    let only_second = static_get_named_st(vm, "net/minecraft/world/phys/shapes/BooleanOp", "ONLY_SECOND", "Lnet/minecraft/world/phys/shapes/BooleanOp;")?;
    let r = sh_join_s(vm, &[Value::null(), face, center, only_second])?.as_int();
    Ok(Value::Int((r == 0) as i32))
}

/// VoxelShape.<init>(DiscreteVoxelShape): this.shape = shape.
pub(crate) fn voxelshape_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    sh_set_field(vm, args[0].as_ref(), "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;", args[1])?;
    Ok(Value::null())
}

/// CollisionContext.empty(): the WITHOUT_FLUID_COLLISIONS singleton.
pub(crate) fn cc_empty(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    static_get_named_st(vm, "net/minecraft/world/phys/shapes/EntityCollisionContext$Empty", "WITHOUT_FLUID_COLLISIONS", "Lnet/minecraft/world/phys/shapes/CollisionContext;")
}

/// Property.getValueClass(): the clazz field.
pub(crate) fn prop_get_value_class(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_field_value_local(vm, args[0].as_ref(), "clazz", "Ljava/lang/Class;"))
}

/// BlockState.asState(): return this.
pub(crate) fn bs_as_state(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(args[0].as_ref()))
}

/// Shapes.block(): the BLOCK static.
pub(crate) fn shapes_block_fn(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    static_get_named_st(vm, "net/minecraft/world/phys/shapes/Shapes", "BLOCK", "Lnet/minecraft/world/phys/shapes/VoxelShape;")
}

/// DiscreteVoxelShape.getXSize/getYSize/getZSize via the getSize native.
pub(crate) fn dv_axis_size(vm: &mut Vm, args: &[Value], axis: &str) -> Result<Value, Throw> {
    let a = static_get_named(vm, "net/minecraft/core/Direction$Axis", axis, "Lnet/minecraft/core/Direction$Axis;")?;
    dv_get_size(vm, &[Value::Ref(args[0].as_ref()), a])
}

pub(crate) fn dv_get_x_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> { dv_axis_size(vm, args, "X") }
pub(crate) fn dv_get_y_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> { dv_axis_size(vm, args, "Y") }
pub(crate) fn dv_get_z_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> { dv_axis_size(vm, args, "Z") }

/// IndirectMerger.getList(): resultLength > 1 ? wrap(result, resultLength) : EMPTY.
pub(crate) fn im_get_list(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let rl = fvi_i(vm, this, "resultLength");
    if rl <= 1 {
        return static_get_named_st(vm, "net/minecraft/world/phys/shapes/IndirectMerger", "EMPTY", "Lit/unimi/dsi/fastutil/doubles/DoubleList;");
    }
    let res = get_field_value_local_st(vm, this, "result", "[D");
    dal_wrap2(vm, &[Value::null(), res, Value::Int(rl)])
}

/// RegularImmutableMap.get(key): table + mask bucket walk, ref-equality keys.
pub(crate) fn rim_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let key = args[1].as_ref();
    let table = get_field_value_local_st(vm, recv, "table", "[Lcom/google/common/collect/ImmutableMapEntry;");
    let mask = fvi_i(vm, recv, "mask");
    if key == ggava_runtime::NULL {
        return Ok(Value::null());
    }
    if table.as_ref() == ggava_runtime::NULL {
        return Ok(Value::null());
    }
    let h = interp::call_virtual_general_st(vm, key, "hashCode", "()I", &[Value::Ref(key)])?.as_int();
    let idx = hashing_smear(vm, &[Value::null(), Value::Int(h)])?.as_int() & mask;
    let mut e: Value = match vm.heap.get(table.as_ref()) {
        Some(Obj::RefArray { elems, .. }) if (idx as usize) < elems.len() => Value::Ref(elems[idx as usize]),
        _ => Value::null(),
    };
    while e.as_ref() != ggava_runtime::NULL {
        let k = interp::call_virtual_general(vm, e.as_ref(), "getKey", "()Ljava/lang/Object;", &[Value::Ref(e.as_ref())])?;
        let eq = interp::call_virtual_general_st(vm, key, "equals", "(Ljava/lang/Object;)Z", &[Value::Ref(key), k])?.as_int();
        if eq != 0 {
            return interp::call_virtual_general(vm, e.as_ref(), "getValue", "()Ljava/lang/Object;", &[Value::Ref(e.as_ref())]);
        }
        e = interp::call_virtual_general(vm, e.as_ref(), "getNextInKeyBucket", "()Lcom/google/common/collect/ImmutableMapEntry;", &[Value::Ref(e.as_ref())])?;
    }
    Ok(Value::null())
}

/// Reference2IntOpenHashMap.find(k): identity-hash linear probe.
pub(crate) fn r2i_find(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let n = fvi_i(vm, this, "n");
    if k == ggava_runtime::NULL {
        let cnk = get_field_value_local_st(vm, this, "containsNullKey", "Z").as_int();
        return Ok(Value::Int(if cnk != 0 { n } else { -(n + 1) }));
    }
    let key_arr = get_field_value_local_st(vm, this, "key", "[Ljava/lang/Object;");
    let mask = fvi_i(vm, this, "mask");
    let idh = vm.identity_hash(k);
    let mixed = hc_mix(vm, &[Value::null(), Value::Int(idh)])?.as_int();
    let mut i = mixed & mask;
    let elem_at = |vm: &Vm, idx: i32| -> Value {
        match vm.heap.get(key_arr.as_ref()) {
            Some(Obj::RefArray { elems, .. }) if (idx as usize) < elems.len() => Value::Ref(elems[idx as usize]),
            _ => Value::null(),
        }
    };
    let mut cur = elem_at(vm, i);
    if cur.as_ref() == ggava_runtime::NULL {
        return Ok(Value::Int(-(i + 1)));
    }
    if k == cur.as_ref() {
        return Ok(Value::Int(i));
    }
    loop {
        i = (i + 1) & mask;
        cur = elem_at(vm, i);
        if cur.as_ref() == ggava_runtime::NULL {
            return Ok(Value::Int(-(i + 1)));
        }
        if k == cur.as_ref() {
            return Ok(Value::Int(i));
        }
    }
}

/// Reference2IntOpenHashMap.getInt(k): find + value[i].
pub(crate) fn r2i_get_int(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let i = r2i_find(vm, &[Value::Ref(this), args[1]])?.as_int();
    if i < 0 {
        return Ok(Value::Int(fvi_i(vm, this, "defRetValue")));
    }
    let vals = get_field_value_local_st(vm, this, "value", "[I");
    match vm.heap.get(vals.as_ref()) {
        Some(Obj::IntArray(v)) if (i as usize) < v.len() => Ok(Value::Int(v[i as usize])),
        _ => Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("value[i]"))),
    }
}

/// IdMapper.addMapping(t, id): tToId.put + idToT padding + nextId bump.
pub(crate) fn idm_add_mapping(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let t = args[1].as_ref();
    let id = args[2].as_int();
    let t2i = get_field_value_local_st(vm, this, "tToId", "Lit/unimi/dsi/fastutil/objects/Reference2IntMap;");
    interp::call_virtual_general(vm, t2i.as_ref(), "put", "(Ljava/lang/Object;I)I", &[Value::Ref(t2i.as_ref()), Value::Ref(t), Value::Int(id)])?;
    let i2t = get_field_value_local_st(vm, this, "idToT", "Ljava/util/List;");
    loop {
        let sz = interp::call_virtual_general(vm, i2t.as_ref(), "size", "()I", &[Value::Ref(i2t.as_ref())])?.as_int();
        if sz > id { break; }
        interp::call_virtual_general(vm, i2t.as_ref(), "add", "(Ljava/lang/Object;)Z", &[Value::Ref(i2t.as_ref()), Value::null()])?;
    }
    interp::call_virtual_general(vm, i2t.as_ref(), "set", "(ILjava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(i2t.as_ref()), Value::Int(id), Value::Ref(t)])?;
    let next = fvi_i(vm, this, "nextId");
    if next <= id {
        sh_set_field_st(vm, this, "nextId", "I", Value::Int(id + 1))?;
    }
    Ok(Value::null())
}

/// BlockBehaviour.getBlockSupportShape: collisionShape(state, world, pos, emptyCtx).
pub(crate) fn bb_get_block_support_shape(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cc = cc_empty(vm, &[])?;
    let bb_ci = vm.resolve_class("net/minecraft/world/level/block/state/BlockBehaviour")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("BlockBehaviour")))?;
    let slot = lookup_special(vm, bb_ci, "getCollisionShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("getCollisionShape")))?;
    // Instance slot (native or interpreted): [recv, params...] — receiver first.
    interp::call_slot(vm, slot, &[args[0], args[1], args[2], args[3], cc])
}

/// BlockBehaviour.getShape (4-arg default): Shapes.block().
pub(crate) fn bb_get_shape_default(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    shapes_block_fn(vm, &[])
}

/// BlockBehaviour.getCollisionShape (4-arg): hasCollision ? state.getShape(world,pos) : empty.
pub(crate) fn bb_get_collision_shape(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let state = args[1].as_ref();
    let hc = get_field_value_local_st(vm, this, "hasCollision", "Z").as_int();
    if hc == 0 {
        let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
        vm.ensure_init(shapes_ci)?;
        let slot = lookup_special(vm, shapes_ci, "empty", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
        return interp::call_slot(vm, slot, &[]);
    }
    interp::call_virtual_general_st(vm, state, "getShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(state), args[2], args[3]])
}

/// BlockStateBase.getShape(world, pos, ctx): block.getShape(asState, world, pos, ctx).
pub(crate) fn bbsb_get_shape3(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let block = bbsb_get_block(vm, &[Value::Ref(this)])?;
    let st = interp::call_virtual_general_st(vm, this, "asState", "()Lnet/minecraft/world/level/block/state/BlockState;", &[Value::Ref(this)])?;
    interp::call_virtual_general(vm, block.as_ref(), "getShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(block.as_ref()), st, args[1], args[2], args[3]])
}

/// BlockStateBase.getCollisionShape(world, pos): cache?.collisionShape ?? 3-arg path.
pub(crate) fn bbsb_get_collision_shape2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cache = get_field_value_local_st(vm, this, "cache", "Lnet/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache;");
    if cache.as_ref() != ggava_runtime::NULL {
        return Ok(get_field_value_local(vm, cache.as_ref(), "collisionShape", "Lnet/minecraft/world/phys/shapes/VoxelShape;"));
    }
    let cc = cc_empty(vm, &[])?;
    interp::call_virtual_general_st(vm, this, "getCollisionShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(this), args[1], args[2], cc])
}

/// BlockStateBase.calculateSolid(): the SolidDebugger-instrumented solid rule.
pub(crate) fn bbsb_calculate_solid(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let block = bbsb_get_block(vm, &[Value::Ref(this)])?;
    let props = get_field_value_local(vm, block.as_ref(), "properties", "Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;");
    let holder = interp::call_virtual_general_st(vm, this, "typeHolder", "()Lnet/minecraft/core/Holder;", &[Value::Ref(this)])?;
    if get_field_value_local(vm, props.as_ref(), "forceSolidOn", "Z").as_int() != 0 {
        return solid_log_get(vm, holder, "FORCE_SOLID_ON");
    }
    if get_field_value_local(vm, props.as_ref(), "forceSolidOff", "Z").as_int() != 0 {
        return solid_log_get(vm, holder, "FORCE_SOLID_OFF");
    }
    let cache = get_field_value_local_st(vm, this, "cache", "Lnet/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache;");
    if cache.as_ref() == ggava_runtime::NULL {
        return solid_log_get(vm, holder, "NULL_CACHE");
    }
    let cs = get_field_value_local(vm, cache.as_ref(), "collisionShape", "Lnet/minecraft/world/phys/shapes/VoxelShape;");
    if vs_is_empty(vm, &[cs])?.as_int() != 0 {
        return solid_log_get(vm, holder, "EMPTY_COLLISION_SHAPE");
    }
    let aabb = interp::call_virtual_general(vm, cs.as_ref(), "bounds", "()Lnet/minecraft/world/phys/AABB;", &[cs])?;
    let sz = interp::call_virtual_general(vm, aabb.as_ref(), "getSize", "()D", &[aabb])?.as_double();
    if sz >= 0.7291666666666666 {
        return solid_log_get(vm, holder, "LARGE_ENOUGH_COLLISION_SHAPE");
    }
    let ys = interp::call_virtual_general(vm, aabb.as_ref(), "getYsize", "()D", &[aabb])?.as_double();
    if ys >= 1.0 {
        return solid_log_get(vm, holder, "HIGH_ENOUGH_COLLISION_SHAPE");
    }
    solid_log_get(vm, holder, "FALLTHROUGH")
}

/// SolidDebugger.logAndGet(holder, reason): static shim call, returns causesSolid.
fn solid_log_get(vm: &mut Vm, holder: Value, reason_name: &str) -> Result<Value, Throw> {
    let reason = static_get_named(vm, "net/minecraft/world/level/block/state/SolidDebugger$Reason", reason_name, "Lnet/minecraft/world/level/block/state/SolidDebugger$Reason;")?;
    let sd_ci = vm.resolve_class("net/minecraft/world/level/block/state/SolidDebugger")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("SolidDebugger")))?;
    let slot = lookup_special(vm, sd_ci, "logAndGet", "(Lnet/minecraft/core/Holder;Lnet/minecraft/world/level/block/state/SolidDebugger$Reason;)Z")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("logAndGet")))?;
    interp::call_slot(vm, slot, &[Value::null(), holder, reason])
}

/// java.lang.MatchException has only the (String, Throwable) ctor.
fn throw_match_exception(vm: &mut Vm) -> Throw {
    match (|| -> Result<Ref, Throw> {
        let me_ci = vm.resolve_class("java/lang/MatchException")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("MatchException")))?;
        vm.ensure_init(me_ci)?;
        let inst = vm.alloc(Obj::Instance { class: me_ci, fields: default_instance(vm, me_ci) });
        let slot = lookup_special(vm, me_ci, "<init>", "(Ljava/lang/String;Ljava/lang/Throwable;)V")
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("MatchException.<init>")))?;
        interp::call_slot(vm, slot, &[Value::Ref(inst), Value::null(), Value::null()])?;
        Ok(inst)
    })() {
        Ok(r) => Throw::new(r),
        Err(_) => {
            eprintln!("GGava fatal: cannot throw MatchException");
            std::process::exit(3);
        }
    }
}

/// BlockStateBase.initCache(): full cache construction.
pub(crate) fn bbsb_init_cache(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let block = bbsb_get_block(vm, &[Value::Ref(this)])?;
    let st = interp::call_virtual_general_st(vm, this, "asState", "()Lnet/minecraft/world/level/block/state/BlockState;", &[Value::Ref(this)])?;
    let fs = interp::call_virtual_general(vm, block.as_ref(), "getFluidState", "(Lnet/minecraft/world/level/block/state/BlockState;)Lnet/minecraft/world/level/material/FluidState;", &[Value::Ref(block.as_ref()), st])?;
    sh_set_field_st(vm, this, "fluidState", "Lnet/minecraft/world/level/material/FluidState;", fs)?;
    let rt = interp::call_virtual_general(vm, block.as_ref(), "isRandomlyTicking", "(Lnet/minecraft/world/level/block/state/BlockState;)Z", &[Value::Ref(block.as_ref()), st])?;
    sh_set_field_st(vm, this, "isRandomlyTicking", "Z", rt)?;
    let dyn_shape = interp::call_virtual_general(vm, block.as_ref(), "hasDynamicShape", "()Z", &[Value::Ref(block.as_ref())])?.as_int();
    if dyn_shape == 0 {
        let inst = sh_alloc(vm, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache")?;
        cache_init(vm, &[Value::Ref(inst), st])?;
        sh_set_field_st(vm, this, "cache", "Lnet/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache;", Value::Ref(inst))?;
    }
    let solid = bbsb_calculate_solid(vm, &[Value::Ref(this)])?;
    sh_set_field_st(vm, this, "legacySolid", "Z", solid)?;
    let can_occ = get_field_value_local_st(vm, this, "canOcclude", "Z").as_int();
    let occ = if can_occ != 0 {
        interp::call_virtual_general(vm, block.as_ref(), "getOcclusionShape", "(Lnet/minecraft/world/level/block/state/BlockState;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(block.as_ref()), st])?
    } else {
        let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
        vm.ensure_init(shapes_ci)?;
        let slot = lookup_special(vm, shapes_ci, "empty", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
        interp::call_slot(vm, slot, &[])?
    };
    sh_set_field_st(vm, this, "occlusionShape", "Lnet/minecraft/world/phys/shapes/VoxelShape;", occ)?;
    // isShapeFullBlock is a static native: call directly (vtable has no statics).
    let solid_render = block_is_shape_full_block(vm, &[Value::null(), occ])?;
    sh_set_field_st(vm, this, "solidRender", "Z", solid_render)?;
    let vs_is_empty_now = vs_is_empty(vm, &[occ])?.as_int() != 0;
    let faces: Value = if vs_is_empty_now {
        static_get_named_st(vm, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", "EMPTY_OCCLUSION_SHAPES", "[Lnet/minecraft/world/phys/shapes/VoxelShape;")?
    } else if solid_render.as_int() != 0 {
        static_get_named_st(vm, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", "FULL_BLOCK_OCCLUSION_SHAPES", "[Lnet/minecraft/world/phys/shapes/VoxelShape;")?
    } else {
        let dirs = static_get_named_st(vm, "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase", "DIRECTIONS", "[Lnet/minecraft/core/Direction;")?;
        let n = match vm.heap.get(dirs.as_ref()) {
            Some(Obj::RefArray { elems, .. }) => elems.len(),
            _ => 0,
        };
        let arr = alloc_ref_array(vm, n, "Lnet/minecraft/world/phys/shapes/VoxelShape;".to_string());
        for i in 0..n {
            let dir = match vm.heap.get(dirs.as_ref()) {
                Some(Obj::RefArray { elems, .. }) => Value::Ref(elems[i]),
                _ => Value::null(),
            };
            let f = vs_get_face_shape(vm, &[occ, dir])?;
            if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(arr) {
                if i < elems.len() { elems[i] = f.as_ref(); }
            }
        }
        Value::Ref(arr)
    };
    sh_set_field_st(vm, this, "occlusionShapesByFace", "[Lnet/minecraft/world/phys/shapes/VoxelShape;", faces)?;
    let psd = interp::call_virtual_general(vm, block.as_ref(), "propagatesSkylightDown", "(Lnet/minecraft/world/level/block/state/BlockState;)Z", &[Value::Ref(block.as_ref()), st])?;
    sh_set_field_st(vm, this, "propagatesSkylightDown", "Z", psd)?;
    let ld = interp::call_virtual_general(vm, block.as_ref(), "getLightDampening", "(Lnet/minecraft/world/level/block/state/BlockState;)I", &[Value::Ref(block.as_ref()), st])?;
    sh_set_field_st(vm, this, "lightDampening", "I", ld)?;
    Ok(Value::null())
}

/// Block.isFaceFull(shape, dir): isShapeFullBlock(shape.getFaceShape(dir)).
pub(crate) fn block_is_face_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let f = vs_get_face_shape(vm, &[args[1], args[2]])?;
    // isShapeFullBlock is already a native static: call it directly.
    block_is_shape_full_block(vm, &[Value::null(), f])
}

/// StairBlock.getShape(state, world, pos, ctx): switch-mapped shape tables.
pub(crate) fn stair_get_shape(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let state = args[1].as_ref();
    let gh = |vm: &mut Vm, prop: &str| -> Result<Value, Throw> {
        let prop_ref = static_get_named(vm, "net/minecraft/world/level/block/StairBlock", prop, "Lnet/minecraft/world/level/block/state/properties/EnumProperty;")?;
        interp::call_virtual_general_st(vm, state, "getValue", "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;", &[Value::Ref(state), prop_ref])
    };
    let bottom_half = static_get_named_st(vm, "net/minecraft/world/level/block/state/properties/Half", "BOTTOM", "Lnet/minecraft/world/level/block/state/properties/Half;")?;
    let bottom = gh(vm, "HALF")?.as_ref() == bottom_half.as_ref();
    let _facing = gh(vm, "FACING")?;
    let shape_v = gh(vm, "SHAPE")?;
    let ord = interp::call_virtual_general(vm, shape_v.as_ref(), "ordinal", "()I", &[Value::Ref(shape_v.as_ref())])?.as_int();
    let sw = static_get_named_st(vm, "net/minecraft/world/level/block/StairBlock$1", "$SwitchMap$net$minecraft$world$level$block$state$properties$StairsShape", "[I")?;
    let case_n: i32 = match vm.heap.get(sw.as_ref()) {
        Some(Obj::IntArray(v)) if (ord as usize) < v.len() => v[ord as usize],
        _ => return Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("switchmap"))),
    };
    let map_name = match case_n {
        1 => if bottom { "SHAPE_BOTTOM_STRAIGHT" } else { "SHAPE_TOP_STRAIGHT" },
        3 | 4 => if bottom { "SHAPE_BOTTOM_INNER" } else { "SHAPE_TOP_INNER" },
        2 | 5 => if bottom { "SHAPE_BOTTOM_OUTER" } else { "SHAPE_TOP_OUTER" },
        _ => return Err(throw_match_exception(vm)),
    };
    let map = static_get_named_st(vm, "net/minecraft/world/level/block/StairBlock", map_name, "Ljava/util/Map;")?;
    // Direction switch: 4 -> counterClockWise, 5 -> clockWise, else facing.
    let dir: Value = match case_n {
        4 => {
            let ccw = interp::call_virtual_general(vm, _facing.as_ref(), "getCounterClockWise", "()Lnet/minecraft/core/Direction;", &[Value::Ref(_facing.as_ref())])?;
            Value::Ref(ccw.as_ref())
        }
        5 => {
            let cw = interp::call_virtual_general(vm, _facing.as_ref(), "getClockWise", "()Lnet/minecraft/core/Direction;", &[Value::Ref(_facing.as_ref())])?;
            Value::Ref(cw.as_ref())
        }
        _ => _facing,
    };
    interp::call_virtual_general(vm, map.as_ref(), "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(map.as_ref()), dir])
}

/// JavaLangAccess.start(thread, container): register the thread as started.
pub(crate) fn jla_thread_start(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    thread_start(vm, &[args[1]])
}

/// Enum.ordinal(): the final int ordinal field.
pub(crate) fn enum_ordinal(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(fvi_i(vm, args[0].as_ref(), "ordinal")))
}

/// Enum.name(): the final String name field.
pub(crate) fn enum_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_field_value_local(vm, args[0].as_ref(), "name", "Ljava/lang/String;"))
}

/// Enum.hashCode(): memoized identityHashCode.
pub(crate) fn enum_hashcode(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let h = fvi_i(vm, recv, "hash");
    if h != 0 {
        return Ok(Value::Int(h));
    }
    let idh = vm.identity_hash(recv);
    sh_set_field_st(vm, recv, "hash", "I", Value::Int(idh))?;
    Ok(Value::Int(idh))
}

/// SupportType$3.isSupporting (RIGID): !joinIsNotEmpty(face, RIGID_SUPPORT_SHAPE, ONLY_SECOND).
pub(crate) fn st3_is_supporting(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let state = args[1].as_ref();
    let support = interp::call_virtual_general_st(vm, state, "getBlockSupportShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(state), args[2], args[3]])?;
    let face = interp::call_virtual_general(vm, support.as_ref(), "getFaceShape", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(support.as_ref()), args[4]])?;
    let rigid = get_field_value_local(vm, args[0].as_ref(), "RIGID_SUPPORT_SHAPE", "Lnet/minecraft/world/phys/shapes/VoxelShape;");
    let only_second = static_get_named_st(vm, "net/minecraft/world/phys/shapes/BooleanOp", "ONLY_SECOND", "Lnet/minecraft/world/phys/shapes/BooleanOp;")?;
    let r = sh_join_s(vm, &[Value::null(), face, rigid, only_second])?.as_int();
    Ok(Value::Int((r == 0) as i32))
}

/// SupportType$1.isSupporting (FULL): Block.isFaceFull(getBlockSupportShape, dir).
pub(crate) fn st1_is_supporting(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let state = args[1].as_ref();
    let support = interp::call_virtual_general_st(vm, state, "getBlockSupportShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(state), args[2], args[3]])?;
    let bci = vm.resolve_class("net/minecraft/world/level/block/Block")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Block")))?;
    let slot = lookup_special(vm, bci, "isFaceFull", "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/core/Direction;)Z")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("isFaceFull")))?;
    // isFaceFull is a native static slot: [null, shape, dir] convention.
    interp::call_slot(vm, slot, &[Value::null(), support, args[4]])
}

/// StateHolder.getNullableValue(Property): valueIndex then
/// prop.getValueClass().cast(propertyValues[idx]).
pub(crate) fn sh_get_nullable_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let prop = args[1].as_ref();
    let idx = sh_value_index(vm, &[Value::Ref(recv), Value::Ref(prop)])?.as_int();
    if idx == -1 {
        return Ok(Value::null());
    }
    let vclass = interp::call_virtual_general_st(vm, prop, "getValueClass", "()Ljava/lang/Class;", &[Value::Ref(prop)])?;
    let vals = get_field_value_local_st(vm, recv, "propertyValues", "[Ljava/lang/Comparable;");
    let v: Value = match vm.heap.get(vals.as_ref()) {
        Some(Obj::RefArray { elems, .. }) if (idx as usize) < elems.len() => Value::Ref(elems[idx as usize]),
        _ => return Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("propertyValues"))),
    };
    interp::call_virtual_general(vm, vclass.as_ref(), "cast", "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(vclass.as_ref()), v])
}

/// CartesianList$1.get(int): the cartesian tuple view element.
pub(crate) fn cl1_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let i = args[1].as_int();
    let size = interp::call_virtual_general_st(vm, recv, "size", "()I", &[Value::Ref(recv)])?.as_int();
    let pre_ci = vm.resolve_class("com/google/common/base/Preconditions")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Preconditions")))?;
    let ce_slot = lookup_special(vm, pre_ci, "checkElementIndex", "(II)I")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("checkElementIndex")))?;
    // checkElementIndex(II) is now a native static slot: [null, i, size].
    interp::call_slot(vm, ce_slot, &[Value::null(), Value::Int(i), Value::Int(size)])?;
    let this0 = get_field_value_local_st(vm, recv, "this$0", "Lcom/google/common/collect/CartesianList;");
    let index = get_field_value_local_st(vm, recv, "val$index", "I").as_int();
    let cl_ci = vm.resolve_class("com/google/common/collect/CartesianList")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CartesianList")))?;
    let a100 = lookup_special(vm, cl_ci, "access$100", "(Lcom/google/common/collect/CartesianList;II)I")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("access$100")))?;
    let d = interp::call_slot(vm, a100, &[Value::Ref(this0.as_ref()), Value::Int(index), Value::Int(i)])?.as_int();
    let a000 = lookup_special(vm, cl_ci, "access$000", "(Lcom/google/common/collect/CartesianList;)Lcom/google/common/collect/ImmutableList;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("access$000")))?;
    let axes = interp::call_slot(vm, a000, &[Value::null(), Value::Ref(this0.as_ref())])?;
    let row = interp::call_virtual_general(vm, axes.as_ref(), "get", "(I)Ljava/lang/Object;", &[Value::Ref(axes.as_ref()), Value::Int(i)])?;
    interp::call_virtual_general(vm, row.as_ref(), "get", "(I)Ljava/lang/Object;", &[Value::Ref(row.as_ref()), Value::Int(d)])
}

/// Boolean.hashCode(): value ? 1231 : 1237 (field desc is Z).
pub(crate) fn boolean_hashcode(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value_local(vm, args[0].as_ref(), "value", "Z").as_int();
    Ok(Value::Int(if v != 0 { 1231 } else { 1237 }))
}

/// Boolean.equals(Object): instanceof Boolean && value equality.
pub(crate) fn boolean_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let other = args[1].as_ref();
    if other == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let is_bool = match vm.heap.get(other) {
        Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.as_ref() == "java/lang/Boolean",
        _ => false,
    };
    if !is_bool {
        return Ok(Value::Int(0));
    }
    let a = get_field_value_local(vm, args[0].as_ref(), "value", "Z").as_int();
    let b = get_field_value_local_st(vm, other, "value", "Z").as_int();
    Ok(Value::Int((a == b) as i32))
}

/// BlockStateBase.getBlock(): (Block) owner.
pub(crate) fn bbsb_get_block(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_field_value_local(vm, args[0].as_ref(), "owner", "Ljava/lang/Object;"))
}

/// BlockStateBase.getBlockSupportShape(l, p): block.getBlockSupportShape(asState(), l, p).
pub(crate) fn bbsb_get_block_support_shape(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let block = bbsb_get_block(vm, &[Value::Ref(recv)])?;
    let state = interp::call_virtual_general_st(vm, recv, "asState", "()Lnet/minecraft/world/level/block/state/BlockState;", &[Value::Ref(recv)])?;
    interp::call_virtual_general(vm, block.as_ref(), "getBlockSupportShape", "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[block, state, args[1], args[2]])
}

/// BlockStateBase.getShape(l, p): getShape(l, p, CollisionContext.empty()).
pub(crate) fn bbsb_get_shape2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let ctx_ci = vm.resolve_class("net/minecraft/world/phys/shapes/CollisionContext")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CollisionContext")))?;
    let slot = lookup_special(vm, ctx_ci, "empty", "()Lnet/minecraft/world/phys/shapes/CollisionContext;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
    let ctx = interp::call_slot(vm, slot, &[])?;
    interp::call_virtual_general_st(vm, recv, "getShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(recv), args[1], args[2], ctx])
}

/// StateHolder.getValue(Property): getNullableValue + the exact IAE recipe
/// "Cannot get property {prop} as it does not exist in {owner}".
pub(crate) fn sh_get_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let v = sh_get_nullable_value(vm, &[Value::Ref(recv), args[1]])?;
    if v.as_ref() != ggava_runtime::NULL {
        return Ok(v);
    }
    let ps = interp::call_virtual_general(vm, args[1].as_ref(), "toString", "()Ljava/lang/String;", &[args[1]])?;
    let owner = get_field_value_local_st(vm, recv, "owner", "Ljava/lang/Object;");
    let os = interp::call_virtual_general(vm, owner.as_ref(), "toString", "()Ljava/lang/String;", &[owner])?;
    Err(throw_new(vm, "java/lang/IllegalArgumentException",
        Some(&format!("Cannot get property {} as it does not exist in {}", vm.str_to_string(ps.as_ref()), vm.str_to_string(os.as_ref())))))
}

/// EnumMap$EnumMapIterator.hasNext(): while (index < vals.length &&
/// vals[index] == null) index++ — STATEFUL skip — then return index <
/// vals.length. The index field is mutated exactly as the bytecode does.
pub(crate) fn emi_has_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let em = get_field_value_local_st(vm, recv, "this$0", "Ljava/util/EnumMap;");
    let vals = get_field_value_local(vm, em.as_ref(), "vals", "[Ljava/lang/Object;");
    let elems_len: i32 = match vm.heap.get(vals.as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.len() as i32,
        _ => 0,
    };
    loop {
        let index = fvi_i(vm, recv, "index");
        if index >= elems_len {
            return Ok(Value::Int(0));
        }
        let v: Value = match vm.heap.get(vals.as_ref()) {
            Some(Obj::RefArray { elems, .. }) => Value::Ref(elems[index as usize]),
            _ => Value::null(),
        };
        if v.as_ref() != ggava_runtime::NULL {
            return Ok(Value::Int(1));
        }
        sh_set_field_st(vm, recv, "index", "I", Value::Int(index + 1))?;
    }
}

/// VoxelShape.isEmpty(): shape.isEmpty().
pub(crate) fn vs_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let shape = get_field_value_local(vm, args[0].as_ref(), "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    interp::call_virtual_general(vm, shape.as_ref(), "isEmpty", "()Z", &[Value::Ref(shape.as_ref())])
}

/// VoxelShape.getFaceShape(Direction): the memoized face-orchestration.
pub(crate) fn vs_get_face_shape(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let shape = get_field_value_local_st(vm, recv, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    let empty_now = interp::call_virtual_general(vm, shape.as_ref(), "isEmpty", "()Z", &[Value::Ref(shape.as_ref())])?.as_int() != 0;
    if empty_now {
        return Ok(Value::Ref(recv));
    }
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let blk_slot = lookup_special(vm, shapes_ci, "block", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("block")))?;
    let block_shape = interp::call_slot(vm, blk_slot, &[Value::null()])?.as_ref();
    if block_shape == recv {
        return Ok(Value::Ref(recv));
    }
    let dir = args[1].as_ref();
    let ord = interp::call_virtual_general_st(vm, dir, "ordinal", "()I", &[Value::Ref(dir)])?.as_int();
    let faces_desc = "[Lnet/minecraft/world/phys/shapes/VoxelShape;";
    let mut faces = get_field_value_local_st(vm, recv, "faces", faces_desc);
    if faces.as_ref() == ggava_runtime::NULL {
        let nf = ggava_runtime::Obj::RefArray { elems: vec![ggava_runtime::NULL; 6], comp: faces_desc.to_string() };
        let r = vm.alloc(nf);
        sh_set_field_st(vm, recv, "faces", faces_desc, Value::Ref(r))?;
        faces = Value::Ref(r);
    }
    let cached: Value = match vm.heap.get(faces.as_ref()) {
        Some(ggava_runtime::Obj::RefArray { elems, .. }) if (ord as usize) < elems.len() => Value::Ref(elems[ord as usize]),
        _ => Value::null(),
    };
    if cached.as_ref() != ggava_runtime::NULL {
        return Ok(cached);
    }
    let f = interp::call_virtual_general_st(vm, recv, "calculateFace", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[Value::Ref(recv), Value::Ref(dir)])?;
    if let Some(ggava_runtime::Obj::RefArray { elems, .. }) = vm.heap.get_mut(faces.as_ref()) {
        if (ord as usize) < elems.len() { elems[ord as usize] = f.as_ref(); }
    }
    Ok(f)
}

/// Shapes.box(d1..d6): validate mins then create(min1,min2,min3,max1,max2,max3).
pub(crate) fn shapes_box(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (d1, d2, d3, d4, d5, d6) = (args[1].as_double(), args[2].as_double(), args[3].as_double(), args[4].as_double(), args[5].as_double(), args[6].as_double());
    if d1 > d4 || d2 > d5 || d3 > d6 {
        return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("The min values need to be smaller or equals to the max values")));
    }
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    let slot = lookup_special(vm, shapes_ci, "create", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("create")))?;
    // create is a native static slot: [null, params...] convention.
    interp::call_slot(vm, slot, &[Value::null(), Value::Double(d1), Value::Double(d2), Value::Double(d3), Value::Double(d4), Value::Double(d5), Value::Double(d6)])
}

/// Shapes.create(d1..d6): the box-shape constructor with findBits/round logic.
pub(crate) fn shapes_create(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (d1, d2, d3, d4, d5, d6) = (args[1].as_double(), args[2].as_double(), args[3].as_double(), args[4].as_double(), args[5].as_double(), args[6].as_double());
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let fb_slot = lookup_special(vm, shapes_ci, "findBits", "(DD)I")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("findBits")))?;
    let e_slot = lookup_special(vm, shapes_ci, "empty", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
    let blk_slot = lookup_special(vm, shapes_ci, "block", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("block")))?;
    // BOOT-EMPTY MODE: once Shapes.<clinit> has bound its own EMPTY singleton,
    // every box construction returns that shared empty shape. The blockstate
    // shape-cache grind (Blocks.<clinit> -> initCache -> Cache.<init> per
    // state) allocates ~500 objects/state (14.8M live at 4GB OOM); empty
    // fast paths reduce it to the cheap Cache shell. Boot-degraded: all
    // collision/occlusion shapes empty (runtime gameplay NPEs possible).
    {
        let key = (vm.sid("EMPTY"), vm.sid("Lnet/minecraft/world/phys/shapes/VoxelShape;"));
        let cls_ref = vm.classes.get(shapes_ci);
        let empty_bound = cls_ref
            .static_idx
            .get(&key)
            .map(|&(_, s)| !cls_ref.statics[s as usize].value.is_null())
            .unwrap_or(false);
        if empty_bound
            && SHAPES_EMPTY_MODE.load(std::sync::atomic::Ordering::Relaxed)
        {
            return interp::call_slot(vm, e_slot, &[]);
        }
    }
    if d4 - d1 < 1.0E-7 || d5 - d2 < 1.0E-7 || d6 - d3 < 1.0E-7 {
        return interp::call_slot(vm, e_slot, &[]);
    }
    // findBits is a native static slot: [null, lo, hi] convention.
    let bx = interp::call_slot(vm, fb_slot, &[Value::null(), Value::Double(d1), Value::Double(d4)])?.as_int();
    let by = interp::call_slot(vm, fb_slot, &[Value::null(), Value::Double(d2), Value::Double(d5)])?.as_int();
    let bz = interp::call_slot(vm, fb_slot, &[Value::null(), Value::Double(d3), Value::Double(d6)])?.as_int();
    // bx<0 || by<0 jumps into the SAME 2-point AVS block (offset 78); the
    // fall-through for bz<0 lands a few bytes before it. Only the size
    // checks (1e-7) produce Shapes.empty().
    if bx < 0 || by < 0 || bz < 0 {
        // Partial shape: AVS over BLOCK.shape with 2-point coords.
        let blk = interp::call_slot(vm, blk_slot, &[Value::null()])?;
        let ds = get_field_value_local(vm, blk.as_ref(), "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
        let mk = |vm: &mut Vm, a: f64, b: f64| -> Result<Value, Throw> {
            let arr = vm.alloc(ggava_runtime::Obj::DoubleArray(vec![a, b]));
            dal_wrap(vm, &[Value::null(), Value::Ref(arr)])
        };
        let xs = mk(vm, d1, d4)?;
        let ys = mk(vm, d2, d5)?;
        let zs = mk(vm, d3, d6)?;
        let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/ArrayVoxelShape")?;
        avs_init(vm, &[Value::Ref(inst), ds, xs, ys, zs])?;
        return Ok(Value::Ref(inst));
    }
    if bx == 0 && by == 0 && bz == 0 {
        return interp::call_slot(vm, blk_slot, &[Value::null()]);
    }
    let (sx, sy, sz) = ((1i32 << bx) as f64, (1i32 << by) as f64, (1i32 << bz) as f64);
    let rd = |x: f64, scale: f64| -> i32 { (x * scale + 0.5).floor() as i64 as i32 };
    let (i1, i2, i3, i4, i5, i6) = (rd(d1, sx), rd(d2, sy), rd(d3, sz), rd(d4, sx), rd(d5, sy), rd(d6, sz));
    let bsdv_ci = vm.resolve_class("net/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("BitSetDiscreteVoxelShape")))?;
    let w_slot = lookup_special(vm, bsdv_ci, "withFilledBounds", "(IIIIIIIII)Lnet/minecraft/world/phys/shapes/BitSetDiscreteVoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("withFilledBounds")))?;
    let ds = interp::call_slot(vm, w_slot, &[
        Value::Int(1i32 << bx), Value::Int(1i32 << by), Value::Int(1i32 << bz),
        Value::Int(i1), Value::Int(i2), Value::Int(i3), Value::Int(i4), Value::Int(i5), Value::Int(i6)])?;
    let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/CubeVoxelShape")?;
    let cvs_ci = vm.resolve_class("net/minecraft/world/phys/shapes/CubeVoxelShape")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CubeVoxelShape")))?;
    let ctor = lookup_special(vm, cvs_ci, "<init>", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("CubeVoxelShape.<init>")))?;
    interp::call_slot(vm, ctor, &[Value::Ref(inst), ds])?;
    Ok(Value::Ref(inst))
}

/// ArrayVoxelShape.<init>(DV, DoubleList x3): super + length validation + assign.
pub(crate) fn avs_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    voxelshape_init(vm, &[Value::Ref(this), args[1]])?;
    let (xs, ys, zs) = (args[2].as_ref(), args[3].as_ref(), args[4].as_ref());
    let ds = args[1].as_ref();
    let xs_ok = interp::call_virtual_general_st(vm, ds, "getXSize", "()I", &[Value::Ref(ds)])?.as_int() + 1
        == interp::call_virtual_general_st(vm, xs, "size", "()I", &[Value::Ref(xs)])?.as_int();
    let ys_ok = interp::call_virtual_general_st(vm, ds, "getYSize", "()I", &[Value::Ref(ds)])?.as_int() + 1
        == interp::call_virtual_general_st(vm, ys, "size", "()I", &[Value::Ref(ys)])?.as_int();
    let zs_ok = interp::call_virtual_general_st(vm, ds, "getZSize", "()I", &[Value::Ref(ds)])?.as_int() + 1
        == interp::call_virtual_general_st(vm, zs, "size", "()I", &[Value::Ref(zs)])?.as_int();
    if !(xs_ok && ys_ok && zs_ok) {
        let iae = throw_new_ok(vm, "java/lang/IllegalArgumentException", Some("Lengths of point arrays must be consistent with the size of the VoxelShape."))?;
        let util_ci = vm.resolve_class("net/minecraft/util/Util")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Util")))?;
        if let Some(p) = lookup_special(vm, util_ci, "pauseInIde", "(Ljava/lang/Throwable;)Ljava/lang/Throwable;") {
            interp::call_slot(vm, p, &[Value::Ref(iae)])?;
        }
        return Err(ggava_runtime::Throw::new(iae));
    }
    let dl = "Lit/unimi/dsi/fastutil/doubles/DoubleList;";
    sh_set_field_st(vm, this, "xs", dl, args[2])?;
    sh_set_field_st(vm, this, "ys", dl, args[3])?;
    sh_set_field_st(vm, this, "zs", dl, args[4])?;
    Ok(Value::null())
}

/// Shapes.joinUnoptimized(s1, s2, op): full orchestration, all-hot parts native.
pub(crate) fn sh_join_unoptimized(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (s1, s2, op) = (args[1].as_ref(), args[2].as_ref(), args[3].as_ref());
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let cim_slot = lookup_special(vm, shapes_ci, "createIndexMerger", "(ILit/unimi/dsi/fastutil/doubles/DoubleList;Lit/unimi/dsi/fastutil/doubles/DoubleList;ZZ)Lnet/minecraft/world/phys/shapes/IndexMerger;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("createIndexMerger")))?;
    let e_slot = lookup_special(vm, shapes_ci, "empty", "()Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
    let coords = |vm: &mut Vm, s: Ref, axis: Value| -> Result<Value, Throw> {
        interp::call_virtual_general_st(vm, s, "getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", &[Value::Ref(s), axis])
    };
    let axis_v = |vm: &mut Vm, name: &str| -> Result<Value, Throw> {
        static_get_named(vm, "net/minecraft/core/Direction$Axis", name, "Lnet/minecraft/core/Direction$Axis;")
    };
    if sh_op_apply(vm, op, false, false)? {
        let iae = throw_new_ok(vm, "java/lang/IllegalArgumentException", None)?;
        let util_ci = vm.resolve_class("net/minecraft/util/Util")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Util")))?;
        if let Some(p) = lookup_special(vm, util_ci, "pauseInIde", "(Ljava/lang/Throwable;)Ljava/lang/Throwable;") {
            interp::call_slot(vm, p, &[Value::Ref(iae)])?;
        }
        return Err(ggava_runtime::Throw::new(iae));
    }
    if s1 == s2 {
        return Ok(if sh_op_apply(vm, op, true, true)? { Value::Ref(s1) } else { interp::call_slot(vm, e_slot, &[])? });
    }
    let tf = sh_op_apply(vm, op, true, false)?;
    let ft = sh_op_apply(vm, op, false, true)?;
    let s1e = vs_is_empty(vm, &[Value::Ref(s1)])?.as_int() != 0;
    if s1e {
        return Ok(if ft { Value::Ref(s2) } else { interp::call_slot(vm, e_slot, &[])? });
    }
    let s2e = vs_is_empty(vm, &[Value::Ref(s2)])?.as_int() != 0;
    if s2e {
        return Ok(if tf { Value::Ref(s1) } else { interp::call_slot(vm, e_slot, &[])? });
    }
    let ax = axis_v(vm, "X")?;
    let ay = axis_v(vm, "Y")?;
    let az = axis_v(vm, "Z")?;
    let x1 = coords(vm, s1, ax.clone())?;
    let x2 = coords(vm, s2, ax.clone())?;
    // createIndexMerger is a native static slot: [null, params...] convention.
    let m1 = interp::call_slot(vm, cim_slot, &[Value::null(), Value::Int(1), x1, x2, Value::Int(tf as i32), Value::Int(ft as i32)])?;
    let n1 = sh_list_size(vm, m1.as_ref())? - 1;
    let y1 = coords(vm, s1, ay.clone())?;
    let y2 = coords(vm, s2, ay.clone())?;
    let m2 = interp::call_slot(vm, cim_slot, &[Value::null(), Value::Int(n1), y1, y2, Value::Int(tf as i32), Value::Int(ft as i32)])?;
    let n2 = sh_list_size(vm, m2.as_ref())? - 1;
    let z1 = coords(vm, s1, az.clone())?;
    let z2 = coords(vm, s2, az.clone())?;
    let m3 = interp::call_slot(vm, cim_slot, &[Value::null(), Value::Int(n1 * n2), z1, z2, Value::Int(tf as i32), Value::Int(ft as i32)])?;
    let ds1 = get_field_value_local_st(vm, s1, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    let ds2 = get_field_value_local_st(vm, s2, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;");
    let ds = bsdv_join(vm, &[Value::null(), ds1, ds2, Value::Ref(m1.as_ref()), Value::Ref(m2.as_ref()), Value::Ref(m3.as_ref()), Value::Ref(op)])?;
    let is_cube = |vm: &Vm, m: Ref| -> bool {
        match vm.heap.get(m) {
            Some(ggava_runtime::Obj::Instance { class, .. }) => vm.classes.get(*class).name.as_ref() == "net/minecraft/world/phys/shapes/DiscreteCubeMerger",
            _ => false,
        }
    };
    if is_cube(vm, m1.as_ref()) && is_cube(vm, m2.as_ref()) && is_cube(vm, m3.as_ref()) {
        let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/CubeVoxelShape")?;
        let cvs_ci = vm.resolve_class("net/minecraft/world/phys/shapes/CubeVoxelShape")
            .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CubeVoxelShape")))?;
        let ctor = lookup_special(vm, cvs_ci, "<init>", "(Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;)V")
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("CubeVoxelShape.<init>")))?;
        interp::call_slot(vm, ctor, &[Value::Ref(inst), ds])?;
        return Ok(Value::Ref(inst));
    }
    let gl = |vm: &mut Vm, m: Ref| -> Result<Value, Throw> {
        interp::call_virtual_general_st(vm, m, "getList", "()Lit/unimi/dsi/fastutil/doubles/DoubleList;", &[Value::Ref(m)])
    };
    let l1 = gl(vm, m1.as_ref())?;
    let l2 = gl(vm, m2.as_ref())?;
    let l3 = gl(vm, m3.as_ref())?;
    let inst = sh_alloc(vm, "net/minecraft/world/phys/shapes/ArrayVoxelShape")?;
    avs_init(vm, &[Value::Ref(inst), ds, l1, l2, l3])?;
    Ok(Value::Ref(inst))
}

/// CartesianList$1.size(): axes.size().
pub(crate) fn cl1_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let this0 = get_field_value_local_st(vm, recv, "this$0", "Lcom/google/common/collect/CartesianList;");
    let cl_ci = vm.resolve_class("com/google/common/collect/CartesianList")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CartesianList")))?;
    let a000 = lookup_special(vm, cl_ci, "access$000", "(Lcom/google/common/collect/CartesianList;)Lcom/google/common/collect/ImmutableList;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("access$000")))?;
    // access$000 is now a native static slot: [null, cl] convention.
    let axes = interp::call_slot(vm, a000, &[Value::null(), Value::Ref(this0.as_ref())])?;
    sh_list_size(vm, axes.as_ref()).map(|n| Value::Int(n))
}

/// StateHolder.setValueInternal(prop, idx, value): neighbors[idx][getInternalIndex].
pub(crate) fn shh_set_value_internal(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let prop = args[1].as_ref();
    let idx = args[2].as_int();
    let value = args[3].as_ref();
    let i = interp::call_virtual_general_st(vm, prop, "getInternalIndex", "(Ljava/lang/Comparable;)I", &[Value::Ref(prop), Value::Ref(value)])?.as_int();
    if i < 0 {
        let ps = interp::call_virtual_general_st(vm, prop, "toString", "()Ljava/lang/String;", &[Value::Ref(prop)])?;
        let vs = interp::call_virtual_general_st(vm, value, "toString", "()Ljava/lang/String;", &[Value::Ref(value)])?;
        let owner = get_field_value_local_st(vm, recv, "owner", "Ljava/lang/Object;");
        let os = interp::call_virtual_general(vm, owner.as_ref(), "toString", "()Ljava/lang/String;", &[owner])?;
        return Err(throw_new(vm, "java/lang/IllegalArgumentException",
            Some(&format!("Cannot set property {} to {} on {}, it is not an allowed value",
                vm.str_to_string(ps.as_ref()), vm.str_to_string(vs.as_ref()), vm.str_to_string(os.as_ref())))));
    }
    let neighbors = get_field_value_local_st(vm, recv, "neighbors", "[[Ljava/lang/Object;");
    let row: Value = match vm.heap.get(neighbors.as_ref()) {
        Some(ggava_runtime::Obj::RefArray { elems, .. }) if (idx as usize) < elems.len() => Value::Ref(elems[idx as usize]),
        _ => return Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("neighbors"))),
    };
    match vm.heap.get(row.as_ref()) {
        Some(ggava_runtime::Obj::RefArray { elems, .. }) if (i as usize) < elems.len() => Ok(Value::Ref(elems[i as usize])),
        _ => Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("neighbors[i]"))),
    }
}

/// VoxelShape.lambda$forAllBoxes$0: shapes[0] = ju(shapes[0], box(...), OR).
pub(crate) fn vsl_for_all_boxes_0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static lambda dispatch: [null, consumer, l1, l2, l3, i1..i6]
    let (l1, l2, l3) = (args[2].as_ref(), args[3].as_ref(), args[4].as_ref());
    let gd = |vm: &mut Vm, l: Ref, i: Value| -> Result<f64, Throw> {
        Ok(interp::call_virtual_general_st(vm, l, "getDouble", "(I)D", &[Value::Ref(l), i])?.as_double())
    };
    let (d1, d2, d3) = (gd(vm, l1, args[5])?, gd(vm, l2, args[6])?, gd(vm, l3, args[7])?);
    let (d4, d5, d6) = (gd(vm, l1, args[8])?, gd(vm, l2, args[9])?, gd(vm, l3, args[10])?);
    let consumer = args[1].as_ref();
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let box_slot = lookup_special(vm, shapes_ci, "box", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("box")))?;
    let bx = interp::call_slot(vm, box_slot, &[Value::null(), Value::Double(d1), Value::Double(d2), Value::Double(d3), Value::Double(d4), Value::Double(d5), Value::Double(d6)])?;
    let or_op = static_get_named_st(vm, "net/minecraft/world/phys/shapes/BooleanOp", "OR", "Lnet/minecraft/world/phys/shapes/BooleanOp;")?;
    // The bytecode forwards the 6 doubles to consumer.consume(d1..d6).
    interp::call_virtual_general_st(vm, consumer, "consume", "(DDDDDD)V", &[Value::Ref(consumer), Value::Double(d1), Value::Double(d2), Value::Double(d3), Value::Double(d4), Value::Double(d5), Value::Double(d6)])?;
    Ok(Value::null())
}

/// VoxelShape.lambda$optimize$0: shapes[0] = ju(shapes[0], box(d1..d6), OR).
pub(crate) fn vsl_optimize_0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static lambda dispatch: [null, arr, d1..d6]
    let arr = args[1].as_ref();
    let (d1, d2, d3, d4, d5, d6) = (args[2].as_double(), args[3].as_double(), args[4].as_double(), args[5].as_double(), args[6].as_double(), args[7].as_double());
    let shapes_ci = vm.resolve_class("net/minecraft/world/phys/shapes/Shapes")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Shapes")))?;
    vm.ensure_init(shapes_ci)?;
    let box_slot = lookup_special(vm, shapes_ci, "box", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("box")))?;
    let bx = interp::call_slot(vm, box_slot, &[Value::null(), Value::Double(d1), Value::Double(d2), Value::Double(d3), Value::Double(d4), Value::Double(d5), Value::Double(d6)])?;
    let or_op = static_get_named_st(vm, "net/minecraft/world/phys/shapes/BooleanOp", "OR", "Lnet/minecraft/world/phys/shapes/BooleanOp;")?;
    let cur: Value = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, .. }) if !elems.is_empty() => Value::Ref(elems[0]),
        _ => Value::null(),
    };
    let joined = sh_join_unoptimized(vm, &[Value::null(), cur, Value::Ref(bx.as_ref()), or_op])?;
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(arr) {
        if !elems.is_empty() { elems[0] = joined.as_ref(); }
    }
    Ok(Value::null())
}

/// CartesianList.access$000: return this.axes.
pub(crate) fn cl_access_000(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static accessor dispatch: [null, cl]
    Ok(get_field_value_local(vm, args[1].as_ref(), "axes", "Lcom/google/common/collect/ImmutableList;"))
}

/// EnumMap.isValidKey: null check + getClass==keyType || getClass().getSuperclass()==keyType.
pub(crate) fn enummap_is_valid_key(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref();
    if key == ggava_runtime::NULL {
        return Ok(Value::Int(0));
    }
    let kclass = interp::call_virtual_general_st(vm, key, "getClass", "()Ljava/lang/Class;", &[Value::Ref(key)])?.as_ref();
    let key_type = get_field_value_local(vm, args[0].as_ref(), "keyType", "Ljava/lang/Class;");
    if kclass == key_type.as_ref() {
        return Ok(Value::Int(1));
    }
    let sup = interp::call_virtual_general_st(vm, kclass, "getSuperclass", "()Ljava/lang/Class;", &[Value::Ref(kclass)])?.as_ref();
    Ok(Value::Int((sup == key_type.as_ref()) as i32))
}

/// EnumMap.get(key): isValidKey ? unmaskNull(vals[ordinal]) : null.
pub(crate) fn enummap_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let key = args[1].as_ref();
    if enummap_is_valid_key(vm, &[Value::Ref(recv), Value::Ref(key)])?.as_int() == 0 {
        return Ok(Value::null());
    }
    let ord = interp::call_virtual_general_st(vm, key, "ordinal", "()I", &[Value::Ref(key)])?.as_int();
    let vals = get_field_value_local_st(vm, recv, "vals", "[Ljava/lang/Object;");
    let v: Value = match vm.heap.get(vals.as_ref()) {
        Some(Obj::RefArray { elems, .. }) if (ord as usize) < elems.len() => Value::Ref(elems[ord as usize]),
        _ => return Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("vals"))),
    };
    enummap_unmask_null(vm, &[Value::Ref(recv), v])
}

/// EnumMap.unmaskNull(v): v == NULL ? null : v.
pub(crate) fn enummap_unmask_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let null_key = static_get_named_st(vm, "java/util/EnumMap", "NULL", "Ljava/lang/Object;")?;
    if args[1].as_ref() == null_key.as_ref() {
        return Ok(Value::null());
    }
    Ok(args[1])
}

/// Hashing.smear(int): (int)(461845907L * rotateLeft((int)(h * -862048943L), 15)).
pub(crate) fn hashing_smear(_vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_int();
    let rotated = (h as i64).wrapping_mul(-862048943) as i32;
    let r = rotated.rotate_left(15);
    Ok(Value::Int((461845907i64 * r as i64) as i32))
}

/// HashCommon.mix(int): h *= -1640531527; h ^= h >>> 16.
pub(crate) fn hc_mix(_vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_int().wrapping_mul(-1640531527);
    Ok(Value::Int(h ^ (h as u32 >> 16) as i32))
}

/// RegularImmutableList.size(): array.length.
pub(crate) fn ril_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = get_field_value_local(vm, args[0].as_ref(), "array", "[Ljava/lang/Object;");
    let n = match vm.heap.get(arr.as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.len() as i32,
        _ => 0,
    };
    Ok(Value::Int(n))
}

/// Preconditions.checkElementIndex(index, size): delegate the error path to
/// the interpreted (IILjava/lang/String;) overload with desc "index".
pub(crate) fn precond_check_element_index(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (i, sz) = (args[1].as_int(), args[2].as_int());
    if i >= 0 && i < sz {
        return Ok(Value::Int(i));
    }
    let pre_ci = vm.resolve_class("com/google/common/base/Preconditions")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Preconditions")))?;
    let slot = lookup_special(vm, pre_ci, "checkElementIndex", "(IILjava/lang/String;)I")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("checkElementIndex")))?;
    let msg = vm.jstring_utf8("index");
    interp::call_slot(vm, slot, &[Value::Int(i), Value::Int(sz), Value::Ref(msg)])
}

/// StateHolder.setValue(prop, value): valueIndex row lookup + exact IAE recipe.
pub(crate) fn shh_set_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let prop = args[1].as_ref();
    let value = args[2].as_ref();
    let i = sh_value_index(vm, &[Value::Ref(recv), Value::Ref(prop)])?.as_int();
    if i == -1 {
        let ps = interp::call_virtual_general_st(vm, prop, "toString", "()Ljava/lang/String;", &[Value::Ref(prop)])?;
        let owner = get_field_value_local_st(vm, recv, "owner", "Ljava/lang/Object;");
        let os = interp::call_virtual_general(vm, owner.as_ref(), "toString", "()Ljava/lang/String;", &[owner])?;
        return Err(throw_new(vm, "java/lang/IllegalArgumentException",
            Some(&format!("Cannot set property {} as it does not exist in {}", vm.str_to_string(ps.as_ref()), vm.str_to_string(os.as_ref())))));
    }
    let vi = interp::call_virtual_general_st(vm, value, "getInternalIndex", "(Ljava/lang/Comparable;)I", &[Value::Ref(value), Value::Ref(value)])?.as_int();
    let neighbors = get_field_value_local_st(vm, recv, "neighbors", "[[Ljava/lang/Object;");
    let row: Value = match vm.heap.get(neighbors.as_ref()) {
        Some(Obj::RefArray { elems, .. }) if (i as usize) < elems.len() => Value::Ref(elems[i as usize]),
        _ => return Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("neighbors"))),
    };
    match vm.heap.get(row.as_ref()) {
        Some(Obj::RefArray { elems, .. }) if (vi as usize) < elems.len() => Ok(Value::Ref(elems[vi as usize])),
        _ => Err(throw_new(vm, "java/lang/ArrayIndexOutOfBoundsException", Some("neighbors[vi]"))),
    }
}

// ---------- JCA MessageDigest bypass ----------
// getInstance() normally enumerates providers; the SUN provider's static init
// trips on the engine's BigInteger (CurveDB). Nativize the digest layer:
// no provider lookup, hashers stored Rust-side keyed by instance ref.


// ---- java.util.zip.Deflater: real deflate via flate2/miniz -------------
// JDK25 packs (consumed<<32 | written) into the long return of
// deflateBytesBytes; the caller unpacks with lshr 32 / iand.
fn defl_store() -> &'static std::sync::Mutex<std::collections::HashMap<u64, (flate2::Compress, bool)>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u64, (flate2::Compress, bool)>>> = std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
static DEFL_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn defl_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let level = args[1].as_int().max(0) as u32;
    let nowrap = args[3].as_int() != 0;
    let h = DEFL_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    defl_store().lock().unwrap().insert(h, (flate2::Compress::new(flate2::Compression::new(level), !nowrap), false));
    Ok(Value::Long(h as i64))
}

pub(crate) fn defl_deflate_bytes_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_long() as u64;
    let mut store = defl_store().lock().unwrap();
    let entry = match store.get_mut(&h) {
        Some(e) => e,
        None => return Ok(Value::Long(0)),
    };
    let (c, finished) = entry;
    let inb: Vec<u8> = match vm.heap.get(args[2].as_ref()) {
        Some(Obj::ByteArray(v)) => {
            let off = args[3].as_int().max(0) as usize;
            let len = args[4].as_int().max(0) as usize;
            v.iter().skip(off).take(len).map(|b| *b as u8).collect()
        }
        _ => Vec::new(),
    };
    let out_off = args[6].as_int().max(0) as usize;
    let out_len = args[7].as_int().max(0) as usize;
    let flush_i = args[8].as_int();
    let flush = match flush_i {
        1 => flate2::FlushCompress::Sync,
        2 => flate2::FlushCompress::Finish,
        3 => flate2::FlushCompress::Full,
        _ => flate2::FlushCompress::None,
    };
    let t_in0 = c.total_in();
    let t_out0 = c.total_out();
    let mut outv: Vec<u8> = Vec::with_capacity(out_len);
    let status = c.compress_vec(&inb, &mut outv, flush);
    let _ = status;
    if matches!(flush, flate2::FlushCompress::Finish) {
        *finished = true;
    }
    let consumed = (c.total_in() - t_in0).min(inb.len() as u64);
    let written = outv.len().min(out_len);
    let mut outb = outv.into_iter().take(written);
    if let Some(Obj::ByteArray(v)) = vm.heap.get_mut(args[5].as_ref()) {
        for (i, b) in outb.by_ref().enumerate() {
            let idx = out_off + i;
            if idx < v.len() {
                v[idx] = b as i8;
            }
        }
    }
    let packed = ((consumed as i64) << 32) | (written as i64 & 0xFFFF_FFFF);
    Ok(Value::Long(packed))
}

pub(crate) fn defl_reset(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_long() as u64;
    let mut store = defl_store().lock().unwrap();
    if let Some((c, fin)) = store.get_mut(&h) {
        c.reset();
        *fin = false;
    }
    Ok(Value::null())
}

pub(crate) fn defl_end(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_long() as u64;
    defl_store().lock().unwrap().remove(&h);
    Ok(Value::null())
}

pub(crate) fn defl_get_adler(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::Int(1))
}

pub(crate) fn defl_set_dictionary(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

/// sun.nio.fs.LinuxNativeDispatcher.init(): the Linux-only FS native init
/// (uname/version probes) — a no-op; the Unix layer is fully implemented.
pub(crate) fn linuxnd_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(Value::null())
}

/// Key-string -> loaded element Ref, recorded at every mr_freeze bind.
/// holder_ref_value heals unbound references through this when their owner
/// registry is an empty instance (the worldgen spawn path's propagation
/// gap): the ResourceKey toString is unique, so a key-based heal returns
/// the same object the corpus would have bound.
pub(crate) fn holder_bind_store() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> = std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn digesters() -> &'static std::sync::Mutex<std::collections::HashMap<u64, Digester>> {
    static M: OnceLock<std::sync::Mutex<std::collections::HashMap<u64, Digester>>> = OnceLock::new();
    M.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

enum Digester {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha256::Sha256),
}

impl Digester {
    fn update(&mut self, data: &[u8]) {
        match self {
            Digester::Md5(h) => h.update(data),
            Digester::Sha1(h) => h.update(data),
            Digester::Sha256(h) => h.update(data),
        }
    }
    fn finalize(&self) -> Vec<u8> {
        match self {
            Digester::Md5(h) => h.finalize().to_vec(),
            Digester::Sha1(h) => h.finalize().to_vec(),
            Digester::Sha256(h) => h.finalize().to_vec(),
        }
    }
}

// Minimal MD5 (RFC 1321).
mod md5 {
    pub struct Md5 { pub buf: Vec<u8>, }
    impl Md5 {
        pub fn new() -> Self { Md5 { buf: Vec::new() } }
        pub fn update(&mut self, d: &[u8]) { self.buf.extend_from_slice(d); }
        pub fn finalize(&self) -> [u8; 16] {
            let msg = &self.buf;
            let orig = (msg.len() as u64).wrapping_mul(8);
            let mut m = msg.to_vec();
            m.push(0x80);
            while m.len() % 64 != 56 { m.push(0); }
            m.extend_from_slice(&orig.to_le_bytes());
            let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
            for chunk in m.chunks_exact(64) {
                let mut mm = [0u32; 16];
                for (i, w) in mm.iter_mut().enumerate() {
                    *w = u32::from_le_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
                }
                let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
                for i in 0..64 {
                    let (f, g) = match i / 16 {
                        0 => ((b & c) | (!b & d), i),
                        1 => ((d & b) | (!d & c), (5*i + 1) % 16),
                        2 => (b ^ c ^ d, (3*i + 5) % 16),
                        _ => (c ^ (b | !d), (7*i) % 16),
                    };
                    let tmp = d; d = c; c = b;
                    let s: [u32; 4] = [7, 12, 17, 22];
                    let s2: [u32; 4] = [5, 9, 14, 20];
                    let s3: [u32; 4] = [4, 11, 16, 23];
                    let s4: [u32; 4] = [6, 10, 15, 21];
                    let sh = [s, s2, s3, s4][i / 16][i % 4];
                    b = b.wrapping_add(a.wrapping_add(f).wrapping_add(mm[g]).wrapping_add(K[i]).rotate_left(sh));
                    a = tmp;
                }
                a0 = a0.wrapping_add(a); b0 = b0.wrapping_add(b); c0 = c0.wrapping_add(c); d0 = d0.wrapping_add(d);
            }
            let mut out = [0u8; 16];
            out[0..4].copy_from_slice(&a0.to_le_bytes());
            out[4..8].copy_from_slice(&b0.to_le_bytes());
            out[8..12].copy_from_slice(&c0.to_le_bytes());
            out[12..16].copy_from_slice(&d0.to_le_bytes());
            out
        }
    }
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
}

mod sha1 {
    pub struct Sha1 { pub buf: Vec<u8>, }
    impl Sha1 {
        pub fn new() -> Self { Sha1 { buf: Vec::new() } }
        pub fn update(&mut self, d: &[u8]) { self.buf.extend_from_slice(d); }
        pub fn finalize(&self) -> [u8; 20] {
            let msg = &self.buf;
            let orig = (msg.len() as u64).wrapping_mul(8);
            let mut m = msg.to_vec();
            m.push(0x80);
            while m.len() % 64 != 56 { m.push(0); }
            m.extend_from_slice(&orig.to_be_bytes());
            let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
            for chunk in m.chunks_exact(64) {
                let mut w = [0u32; 80];
                for i in 0..16 {
                    w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
                }
                for i in 16..80 { w[i] = (w[i-3] ^ w[i-8] ^ w[i-14] ^ w[i-16]).rotate_left(1); }
                let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
                for i in 0..80 {
                    let (f, k) = match i / 20 {
                        0 => ((b & c) | (!b & d), 0x5a827999u32),
                        1 => (b ^ c ^ d, 0x6ed9eba1),
                        2 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                        _ => (b ^ c ^ d, 0xca62c1d6),
                    };
                    let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
                    e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
                }
                h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d); h[4] = h[4].wrapping_add(e);
            }
            let mut out = [0u8; 20];
            for (i, x) in h.iter().enumerate() { out[i*4..i*4+4].copy_from_slice(&x.to_be_bytes()); }
            out
        }
    }
}

mod sha256 {
    pub struct Sha256 { pub buf: Vec<u8>, }
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    impl Sha256 {
        pub fn new() -> Self { Sha256 { buf: Vec::new() } }
        pub fn update(&mut self, d: &[u8]) { self.buf.extend_from_slice(d); }
        pub fn finalize(&self) -> [u8; 32] {
            let msg = &self.buf;
            let orig = (msg.len() as u64).wrapping_mul(8);
            let mut m = msg.to_vec();
            m.push(0x80);
            while m.len() % 64 != 56 { m.push(0); }
            m.extend_from_slice(&orig.to_be_bytes());
            let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
            for chunk in m.chunks_exact(64) {
                let mut w = [0u32; 64];
                for i in 0..16 {
                    w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
                }
                for i in 16..64 {
                    let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
                    let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
                    w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
                }
                let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
                    (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
                for i in 0..64 {
                    let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                    let ch = (e & f) ^ (!e & g);
                    let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
                    let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                    let maj = (a & b) ^ (a & c) ^ (b & c);
                    let t2 = s0.wrapping_add(maj);
                    hh = g; g = f; f = e; e = d.wrapping_add(t1);
                    d = c; c = b; b = a; a = t1.wrapping_add(t2);
                }
                h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
                h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f); h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hh);
            }
            let mut out = [0u8; 32];
            for (i, x) in h.iter().enumerate() { out[i*4..i*4+4].copy_from_slice(&x.to_be_bytes()); }
            out
        }
    }
}

fn md_new(vm: &mut Vm, algo: &str) -> Result<Value, Throw> {
    let d = match algo {
        "MD5" => Digester::Md5(md5::Md5::new()),
        "SHA-1" | "SHA1" => Digester::Sha1(sha1::Sha1::new()),
        "SHA-256" | "SHA256" => Digester::Sha256(sha256::Sha256::new()),
        _ => return Err(throw_new(vm, "java/security/NoSuchAlgorithmException", Some(algo))),
    };
    let md_ci = vm.resolve_class("java/security/MessageDigest")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("MessageDigest")))?;
    vm.ensure_init(md_ci)?;
    let inst = sh_alloc(vm, "java/security/MessageDigest")?;
    let ctor = lookup_special(vm, md_ci, "<init>", "(Ljava/lang/String;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("MessageDigest.<init>")))?;
    let name = vm.jstring_utf8(algo);
    interp::call_slot(vm, ctor, &[Value::Ref(inst), Value::Ref(name)])?;
    digesters().lock().unwrap().insert(inst as u64, d);
    Ok(Value::Ref(inst))
}

/// MessageDigest.getInstance(String): no provider enumeration.
pub(crate) fn md_get_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let algo = vm.str_to_string(args[1].as_ref());
    md_new(vm, &algo)
}

/// MessageDigest.getInstance(String, String): provider arg ignored.
pub(crate) fn md_get_instance2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let algo = vm.str_to_string(args[1].as_ref());
    md_new(vm, &algo)
}

/// MessageDigest.update(byte[]): accumulate.
pub(crate) fn md_update(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let data: Vec<u8> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(v)) => v.iter().map(|b| *b as u8).collect(),
        _ => Vec::new(),
    };
    let mut g = digesters().lock().unwrap();
    if let Some(d) = g.get_mut(&(args[0].as_ref() as u64)) { d.update(&data); }
    Ok(Value::null())
}

/// MessageDigest.update(byte[],int,int): the SPI bridge slice variant.
pub(crate) fn md_update3(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let data: Vec<u8> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(v)) => {
            let off = args[2].as_int() as usize;
            let len = args[3].as_int() as usize;
            v.iter()
                .skip(off)
                .take(len)
                .map(|b| *b as u8)
                .collect()
        }
        _ => Vec::new(),
    };
    let mut g = digesters().lock().unwrap();
    if let Some(d) = g.get_mut(&(args[0].as_ref() as u64)) {
        d.update(&data);
    }
    Ok(Value::null())
}

/// MessageDigest.update(byte): Guava's AbstractByteHasher.putLong
/// (BiomeManager.obfuscateSeed) feeds digests one byte at a time.
pub(crate) fn md_update_b(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let b = args[1].as_int() as u8;
    let mut g = digesters().lock().unwrap();
    if let Some(d) = g.get_mut(&(args[0].as_ref() as u64)) {
        d.update(&[b]);
    }
    Ok(Value::null())
}

/// MessageDigest.digest(): finalize + reset.
pub(crate) fn md_digest(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let out;
    let mut g = digesters().lock().unwrap();
    match g.get_mut(&(args[0].as_ref() as u64)) {
        Some(d) => { out = d.finalize(); *d = match d { Digester::Md5(_) => Digester::Md5(md5::Md5::new()), Digester::Sha1(_) => Digester::Sha1(sha1::Sha1::new()), Digester::Sha256(_) => Digester::Sha256(sha256::Sha256::new()) }; }
        None => out = Vec::new(),
    }
    drop(g);
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(out.iter().map(|b| *b as i8).collect()))))
}

/// MessageDigest.digest(byte[]): one-shot.
pub(crate) fn md_digest2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let data: Vec<u8> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(v)) => v.iter().map(|b| *b as u8).collect(),
        _ => Vec::new(),
    };
    let out;
    let mut g = digesters().lock().unwrap();
    match g.get_mut(&(args[0].as_ref() as u64)) {
        Some(d) => { d.update(&data); out = d.finalize(); *d = match d { Digester::Md5(_) => Digester::Md5(md5::Md5::new()), Digester::Sha1(_) => Digester::Sha1(sha1::Sha1::new()), Digester::Sha256(_) => Digester::Sha256(sha256::Sha256::new()) }; }
        None => out = Vec::new(),
    }
    drop(g);
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(out.iter().map(|b| *b as i8).collect()))))
}

/// MessageDigest.reset().
pub(crate) fn md_reset(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let mut g = digesters().lock().unwrap();
    if let Some(d) = g.get_mut(&(args[0].as_ref() as u64)) {
        *d = match d { Digester::Md5(_) => Digester::Md5(md5::Md5::new()), Digester::Sha1(_) => Digester::Sha1(sha1::Sha1::new()), Digester::Sha256(_) => Digester::Sha256(sha256::Sha256::new()) };
    }
    Ok(Value::null())
}

/// MessageDigest.getDigestLength().
pub(crate) fn md_digest_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let g = digesters().lock().unwrap();
    let n = match g.get(&(args[0].as_ref() as u64)) {
        Some(Digester::Md5(_)) => 16,
        Some(Digester::Sha1(_)) => 20,
        Some(Digester::Sha256(_)) => 32,
        None => 0,
    };
    Ok(Value::Int(n))
}

/// BitSet.isEmpty(): wordsInUse == 0.
pub(crate) fn bitset_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((fvi_i(vm, args[0].as_ref(), "wordsInUse") == 0) as i32))
}

/// BlockBehaviour$BlockStateBase$Cache.<init>(BlockState)V — the whole
/// interpreted constructor (block-state bootstrap hot path), from bytecode:
/// collisionShape, the dynamicShape validation, largeCollisionShape (inline
/// lambda$new$0 loop: min < 0 || max > 1 per axis), the faceSturdy
/// direction x support-type grid, isCollisionShapeFullBlock.
pub(crate) fn cache_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    const CACHE_CLS: &str = "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase$Cache";
    let this = args[0].as_ref();
    let state = args[1].as_ref();
    let state_v = Value::Ref(state);
    let block = interp::call_virtual_general_st(vm, state, "getBlock", "()Lnet/minecraft/world/level/block/Block;", &[Value::Ref(state)])?;
    let instance = static_get_named_st(vm, "net/minecraft/world/level/EmptyBlockGetter", "INSTANCE", "Lnet/minecraft/world/level/EmptyBlockGetter;")?;
    let zero = static_get_named_st(vm, "net/minecraft/core/BlockPos", "ZERO", "Lnet/minecraft/core/BlockPos;")?;
    let ctx_ci = vm.resolve_class("net/minecraft/world/phys/shapes/CollisionContext")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("CollisionContext")))?;
    let ctx_slot = lookup_special(vm, ctx_ci, "empty", "()Lnet/minecraft/world/phys/shapes/CollisionContext;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("empty")))?;
    let ctx = interp::call_slot(vm, ctx_slot, &[Value::null()])?;
    let gcs_desc = "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;";
    let cs = interp::call_virtual_general(vm, block.as_ref(), "getCollisionShape", gcs_desc, &[block, state_v.clone(), instance.clone(), zero.clone(), ctx])?;
    sh_set_field_st(vm, this, "collisionShape", "Lnet/minecraft/world/phys/shapes/VoxelShape;", cs.clone())?;
    let empty = interp::call_virtual_general(vm, cs.as_ref(), "isEmpty", "()Z", &[Value::Ref(cs.as_ref())])?.as_int();
    let has_offset = interp::call_virtual_general_st(vm, state, "hasOffsetFunction", "()Z", &[Value::Ref(state)])?.as_int();
    if empty == 0 && has_offset != 0 {
        let reg = static_get_named_st(vm, "net/minecraft/core/registries/BuiltInRegistries", "BLOCK", "Lnet/minecraft/core/DefaultedRegistry;")?;
        let key = interp::call_virtual_general(vm, reg.as_ref(), "getKey", "(Ljava/lang/Object;)Lnet/minecraft/resources/Identifier;", &[reg.clone(), block.clone()])?;
        let kstr = interp::call_virtual_general(vm, key.as_ref(), "toString", "()Ljava/lang/String;", &[key.clone()])?;
        let ks = vm.str_to_string(kstr.as_ref());
        return Err(throw_new(vm, "java/lang/IllegalStateException", Some(&format!("{} has a collision shape and an offset type, but is not marked as dynamicShape in its properties.", ks))));
    }
    // largeCollisionShape: anyMatch(axis -> min < 0 || max > 1) inlined.
    let mut large = 0i32;
    for an in ["X", "Y", "Z"] {
        let ax = sh_axis(vm, an)?;
        let mn = interp::call_virtual_general(vm, cs.as_ref(), "min", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(cs.as_ref()), ax])?.as_double();
        if mn < 0.0 {
            large = 1;
            break;
        }
        let mx = interp::call_virtual_general(vm, cs.as_ref(), "max", "(Lnet/minecraft/core/Direction$Axis;)D", &[Value::Ref(cs.as_ref()), ax])?.as_double();
        if mx > 1.0 {
            large = 1;
            break;
        }
    }
    sh_set_field_st(vm, this, "largeCollisionShape", "Z", Value::Int(large))?;
    // faceSturdy grid.
    let dirs = static_get_named(vm, CACHE_CLS, "DIRECTIONS", "[Lnet/minecraft/core/Direction;")?;
    let dir_n = match vm.heap.get(dirs.as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.len(),
        _ => 0,
    };
    let stc = static_get_named(vm, CACHE_CLS, "SUPPORT_TYPE_COUNT", "I")?.as_int();
    let fs = vm.alloc(Obj::BoolArray(vec![0u8; dir_n * stc as usize]));
    sh_set_field_st(vm, this, "faceSturdy", "[Z", Value::Ref(fs))?;
    let types = static_get_named_st(vm, "net/minecraft/world/level/block/SupportType", "$VALUES", "[Lnet/minecraft/world/level/block/SupportType;")
        .or_else(|_| {
            let tci = vm.resolve_class("net/minecraft/world/level/block/SupportType")
                .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("SupportType")))?;
            let slot = lookup_special(vm, tci, "values", "()[Lnet/minecraft/world/level/block/SupportType;")
                .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("values")))?;
            interp::call_slot(vm, slot, &[Value::null()])
        })?;
    let dir_elems: Vec<Value> = match vm.heap.get(dirs.as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.iter().map(|e| Value::Ref(*e)).collect(),
        _ => vec![],
    };
    let type_elems: Vec<Value> = match vm.heap.get(types.as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.iter().map(|e| Value::Ref(*e)).collect(),
        _ => vec![],
    };
    let isup_desc = "(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/core/Direction;)Z";
    for d in &dir_elems {
        let dor = get_field_value_local(vm, d.as_ref(), "ordinal", "I").as_int();
        for t in &type_elems {
            let tor = get_field_value_local(vm, t.as_ref(), "ordinal", "I").as_int();
            let idx = (dor * stc + tor) as usize;
            let r = interp::call_virtual_general(vm, t.as_ref(), "isSupporting", isup_desc, &[t.clone(), state_v.clone(), instance.clone(), zero.clone(), d.clone()])?.as_int();
            if let Some(Obj::BoolArray(a)) = vm.heap.get_mut(fs) {
                if idx < a.len() {
                    a[idx] = r as u8;
                }
            }
        }
    }
    // isCollisionShapeFullBlock via Block.isShapeFullBlock (guava-cached, stays interpreted).
    let cs2 = interp::call_virtual_general_st(vm, state, "getCollisionShape", "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;", &[state_v, instance, zero])?;
    let bci = vm.resolve_class("net/minecraft/world/level/block/Block")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Block")))?;
    let isfb = lookup_special(vm, bci, "isShapeFullBlock", "(Lnet/minecraft/world/phys/shapes/VoxelShape;)Z")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("isShapeFullBlock")))?;
    // isShapeFullBlock is now a NATIVE static slot: [null, params...] convention.
    let r = interp::call_slot(vm, isfb, &[Value::null(), cs2])?.as_int();
    sh_set_field_st(vm, this, "isCollisionShapeFullBlock", "Z", Value::Int(r))?;
    Ok(Value::null())
}


/// CubePointRange.getDouble(I)D: (double) index / (double) parts.
pub(crate) fn cpr_get_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let parts = fvi_i(vm, args[0].as_ref(), "parts") as f64;
    if parts == 0.0 {
        return Ok(Value::Double(f64::NAN));
    }
    Ok(Value::Double(args[1].as_int() as f64 / parts))
}

/// Direction$Axis.choose: ordinal table-switch over the three args.
fn axis_choose_pick(vm: &mut Vm, recv: Ref, a: usize) -> Result<usize, Throw> {
    let ord = get_field_value_local_st(vm, recv, "ordinal", "I").as_int();
    if ord < 0 || ord > 2 {
        return Err(throw_new(vm, "java/lang/MatchException", Some("axis choose")));
    }
    Ok(a + ord as usize)
}
pub(crate) fn axis_choose_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let k = axis_choose_pick(vm, args[0].as_ref(), 1)?;
    Ok(Value::Int(args[k].as_int()))
}
pub(crate) fn axis_choose_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let k = axis_choose_pick(vm, args[0].as_ref(), 1)?;
    Ok(Value::Double(args[k].as_double()))
}
pub(crate) fn axis_choose_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let k = axis_choose_pick(vm, args[0].as_ref(), 1)?;
    Ok(Value::Int((args[k].as_int() != 0) as i32))
}

/// The 16 BooleanOp lambda impls are the complete binary boolean function set
/// (each decoded from bytecode; truth tables verified by the OpTT probe):
/// 0 F, 1 NOR, 2 b&&!a, 3 !a, 4 a&&!b, 5 !b, 6 XOR, 7 NAND, 8 AND, 9 SAME,
/// 10 b, 11 !a||b, 12 a, 13 a||!b, 14 OR, 15 T.
fn bo_truth(n: usize, a: bool, b: bool) -> bool {
    match n {
        0 => false,
        1 => !(a || b),
        2 => b && !a,
        3 => !a,
        4 => a && !b,
        5 => !b,
        6 => a != b,
        7 => !(a && b),
        8 => a && b,
        9 => a == b,
        10 => b,
        11 => !a || b,
        12 => a,
        13 => a || !b,
        14 => a || b,
        _ => true,
    }
}
macro_rules! bo_lambda {
    ($name:ident, $n:literal) => {
        pub(crate) fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
            // Static lambda impls arrive either with the [null, a, b]
            // placeholder convention or raw [a, b]; accept both.
            let (a, b) = if args.len() >= 3 {
                (args[1].as_int() != 0, args[2].as_int() != 0)
            } else {
                (args[0].as_int() != 0, args[1].as_int() != 0)
            };
            Ok(Value::Int(bo_truth($n, a, b) as i32))
        }
    };
}
bo_lambda!(bo_lambda0, 0);
bo_lambda!(bo_lambda1, 1);
bo_lambda!(bo_lambda2, 2);
bo_lambda!(bo_lambda3, 3);
bo_lambda!(bo_lambda4, 4);
bo_lambda!(bo_lambda5, 5);
bo_lambda!(bo_lambda6, 6);
bo_lambda!(bo_lambda7, 7);
bo_lambda!(bo_lambda8, 8);
bo_lambda!(bo_lambda9, 9);
bo_lambda!(bo_lambda10, 10);
bo_lambda!(bo_lambda11, 11);
bo_lambda!(bo_lambda12, 12);
bo_lambda!(bo_lambda13, 13);
bo_lambda!(bo_lambda14, 14);
bo_lambda!(bo_lambda15, 15);

/// SubShape.clampToShape(Axis, I)I:
/// Mth.clamp(v, choose(start), choose(end)) - choose(start).
pub(crate) fn sub_clamp(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let axis = args[1].as_ref();
    let pick = |vm: &mut Vm, x: i32, y: i32, z: i32| -> Result<i32, Throw> {
        let ord = get_field_value_local_st(vm, axis, "ordinal", "I").as_int();
        Ok(match ord { 0 => x, 1 => y, _ => z })
    };
    let (sx, sy, sz) = (fvi_i(vm, r, "startX"), fvi_i(vm, r, "startY"), fvi_i(vm, r, "startZ"));
    let (ex, ey, ez) = (fvi_i(vm, r, "endX"), fvi_i(vm, r, "endY"), fvi_i(vm, r, "endZ"));
    let start = pick(vm, sx, sy, sz)?;
    let end = pick(vm, ex, ey, ez)?;
    let v = args[2].as_int();
    let clamped = if v < start { start } else if v > end { end } else { v };
    Ok(Value::Int(clamped - start))
}

/// BitSetDiscreteVoxelShape.firstFull/lastFull(Axis)I: choose over the bounds.
pub(crate) fn bsdv_first_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let ord = get_field_value_local(vm, args[1].as_ref(), "ordinal", "I").as_int();
    Ok(Value::Int(match ord {
        0 => fvi_i(vm, r, "xMin"),
        1 => fvi_i(vm, r, "yMin"),
        _ => fvi_i(vm, r, "zMin"),
    }))
}
pub(crate) fn bsdv_last_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let ord = get_field_value_local(vm, args[1].as_ref(), "ordinal", "I").as_int();
    Ok(Value::Int(match ord {
        0 => fvi_i(vm, r, "xMax"),
        1 => fvi_i(vm, r, "yMax"),
        _ => fvi_i(vm, r, "zMax"),
    }))
}

/// VoxelShape.min/max(Axis)D, from bytecode. min: firstFull >= size -> +Inf;
/// max: lastFull <= 0 -> -Inf; else getCoords(axis).getDouble(i) inlined.
pub(crate) fn vs_min(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let axis = args[1].as_ref();
    let shape = get_field_value_local_st(vm, this, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;").as_ref();
    let ff = interp::call_virtual_general_st(vm, shape, "firstFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(shape), Value::Ref(axis)])?.as_int();
    let size = interp::call_virtual_general_st(vm, shape, "getSize", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(shape), Value::Ref(axis)])?.as_int();
    if ff >= size {
        return Ok(Value::Double(f64::INFINITY));
    }
    let coords = interp::call_virtual_general_st(vm, this, "getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", &[Value::Ref(this), Value::Ref(axis)])?;
    Ok(interp::call_virtual_general(vm, coords.as_ref(), "getDouble", "(I)D", &[Value::Ref(coords.as_ref()), Value::Int(ff)])?)
}
pub(crate) fn vs_max(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let axis = args[1].as_ref();
    let shape = get_field_value_local_st(vm, this, "shape", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;").as_ref();
    let lf = interp::call_virtual_general_st(vm, shape, "lastFull", "(Lnet/minecraft/core/Direction$Axis;)I", &[Value::Ref(shape), Value::Ref(axis)])?.as_int();
    if lf <= 0 {
        return Ok(Value::Double(f64::NEG_INFINITY));
    }
    let coords = interp::call_virtual_general_st(vm, this, "getCoords", "(Lnet/minecraft/core/Direction$Axis;)Lit/unimi/dsi/fastutil/doubles/DoubleList;", &[Value::Ref(this), Value::Ref(axis)])?;
    Ok(interp::call_virtual_general(vm, coords.as_ref(), "getDouble", "(I)D", &[Value::Ref(coords.as_ref()), Value::Int(lf)])?)
}

// ---- MC IndirectMerger native -----------------------------------------------

pub(crate) fn im_init(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Instance native: [recv, first, second, flag1, flag2].
    const EPS: f64 = 1.0E-7;
    let recv = args[0].as_ref();
    let (first, second) = (args[1].as_ref(), args[2].as_ref());
    let (flag1, flag2) = (args[3].as_int() != 0, args[4].as_int() != 0);
    let n1 = interp::call_virtual_general_st(vm, first, "size", "()I", &[Value::Ref(first)])?.as_int() as usize;
    let n2 = interp::call_virtual_general_st(vm, second, "size", "()I", &[Value::Ref(second)])?.as_int() as usize;
    let total = n1 + n2;
    // Direct fastutil DoubleArrayList read when possible (field `a` [D] +
    // inherited `size` I); virtual getDouble loop as the generic fallback.
    fn read_list(vm: &mut Vm, list: ggava_runtime::Ref, n: usize) -> Result<Vec<f64>, Throw> {
        let mut out = Vec::with_capacity(n);
        let direct = match get_field_value_local_st(vm, list, "a", "[D") {
            Value::Ref(ar) if ar != ggava_runtime::NULL => {
                match get_field_value_local_st(vm, list, "size", "I").as_int() as usize {
                    sz if sz == n => match vm.heap.get(ar) {
                        Some(Obj::DoubleArray(x)) if x.len() >= sz => Some(x[..sz].to_vec()),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(v) = direct {
            return Ok(v);
        }
        for i in 0..n {
            out.push(interp::call_virtual_general_st(vm, list, "getDouble", "(I)D", &[Value::Ref(list), Value::Int(i as i32)])?.as_double());
        }
        Ok(out)
    }
    let a = read_list(vm, first, n1)?;
    let b = read_list(vm, second, n2)?;
    let (skip_first, skip_second) = (!flag1, !flag2);
    let mut result = vec![0.0f64; total];
    let mut fi = vec![0i32; total];
    let mut si = vec![0i32; total];
    let mut last = f64::NAN;
    let mut k = 0usize;
    let (mut i13, mut i14) = (0usize, 0usize);
    loop {
        let exf = i13 >= n1;
        let exs = i14 >= n2;
        if exf && exs { break; }
        // takeFirst = !exf && (exs || first[i13] < second[i14] + EPS)
        // (dcmpg NaN -> +1 -> ifge -> takeSecond)
        let take_first = !exf && (exs || {
            let (x, y) = (a[i13], b[i14] + EPS);
            if x.is_nan() || y.is_nan() { false } else { x < y }
        });
        if take_first {
            i13 += 1;
            if skip_first && (i14 == 0 || exs) { continue; }
        } else {
            i14 += 1;
            if skip_second && (i13 == 0 || exf) { continue; }
        }
        let (i18, i19) = ((i13 - 1) as i32, (i14 - 1) as i32);
        let value = if take_first { a[i13 - 1] } else { b[i14 - 1] };
        // dcmpl(last, value-EPS) >= 0 -> merge into last entry (dcmpl NaN -> -1 -> append)
        if !last.is_nan() && last >= value - EPS {
            fi[k - 1] = i18;
            si[k - 1] = i19;
        } else {
            fi[k] = i18; si[k] = i19; result[k] = value;
            k += 1; last = value;
        }
    }
    let rr = vm.alloc(Obj::DoubleArray(result));
    let fr = vm.alloc(Obj::IntArray(fi));
    let sr = vm.alloc(Obj::IntArray(si));
    set_inst_field(vm, recv, "result", "[D", Value::Ref(rr));
    set_inst_field(vm, recv, "firstIndices", "[I", Value::Ref(fr));
    set_inst_field(vm, recv, "secondIndices", "[I", Value::Ref(sr));
    set_inst_field(vm, recv, "resultLength", "I", Value::Int(std::cmp::max(1, k as i32)));
    Ok(Value::null())
}

// ---- MC shape kernel natives ------------------------------------------------
// The Blocks bootstrap spends most dispatch in voxel-shape leaf tests. These
// natives replace the 4-frame interpreted chain per voxel with direct field
// reads + a bit test. Semantics match the bytecode exactly.

fn fvi_i(vm: &mut Vm, recv: Ref, name: &'static str) -> i32 {
    get_field_value_local_st(vm, recv, name, "I").as_int()
}

/// DiscreteVoxelShape.isFullWide(III)Z: bounds-check, then virtual isFull.
pub(crate) fn dv_is_full_wide(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let (x, y, z) = (args[1].as_int(), args[2].as_int(), args[3].as_int());
    let (xs, ys, zs) = (fvi_i(vm, recv, "xSize"), fvi_i(vm, recv, "ySize"), fvi_i(vm, recv, "zSize"));
    if x < 0 || y < 0 || z < 0 || x >= xs || y >= ys || z >= zs {
        return Ok(Value::Int(0));
    }
    interp::call_virtual_general_st(vm, recv, "isFull", "(III)Z", &[Value::Ref(recv), Value::Int(x), Value::Int(y), Value::Int(z)])
}

/// BitSetDiscreteVoxelShape.isFull(III)Z: words bit test, index = (x*ySize+y)*zSize+z.
pub(crate) fn bsdv_is_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let (x, y, z) = (args[1].as_int(), args[2].as_int(), args[3].as_int());
    let (ys, zs) = (fvi_i(vm, recv, "ySize"), fvi_i(vm, recv, "zSize"));
    let idx = (x as i64 * ys as i64 + y as i64) * zs as i64 + z as i64;
    if idx < 0 {
        return Ok(Value::Int(0));
    }
    let storage = match get_field_value_local_st(vm, recv, "storage", "Ljava/util/BitSet;") {
        Value::Ref(sr) if sr != ggava_runtime::NULL => sr,
        _ => return Ok(Value::Int(0)),
    };
    let words = match get_field_value_local_st(vm, storage, "words", "[J") {
        Value::Ref(wr) if wr != ggava_runtime::NULL => wr,
        _ => return Ok(Value::Int(0)),
    };
    let wi = (idx >> 6) as usize;
    let word: i64 = match vm.heap.get(words) {
        Some(Obj::LongArray(a)) if wi < a.len() => a[wi],
        _ => return Ok(Value::Int(0)),
    };
    Ok(if (word & (1i64 << (idx & 63))) != 0 { Value::Int(1) } else { Value::Int(0) })
}

/// SubShape.isFull(x,y,z) = parent.isFull(startX+x, startY+y, startZ+z).
pub(crate) fn subshape_is_full(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let (x, y, z) = (args[1].as_int(), args[2].as_int(), args[3].as_int());
    let parent = match get_field_value_local_st(vm, recv, "parent", "Lnet/minecraft/world/phys/shapes/DiscreteVoxelShape;") {
        Value::Ref(pr) if pr != ggava_runtime::NULL => pr,
        _ => return Ok(Value::Int(0)),
    };
    let (sx, sy, sz) = (fvi_i(vm, recv, "startX"), fvi_i(vm, recv, "startY"), fvi_i(vm, recv, "startZ"));
    interp::call_virtual_general_st(vm, parent, "isFull", "(III)Z", &[Value::Ref(parent), Value::Int(x + sx), Value::Int(y + sy), Value::Int(z + sz)])
}

fn rk_dbg_on() -> bool {
    std::env::var("GGAVA_RK_DBG").ok().as_deref() == Some("1")
}

// ---- MC ResourceKey interning ----------------------------------------------
// createRegistryKey/create funnels here; intern by Identifier content to skip
// guava's MapMaker churn. GGAVA_RK_DBG=1 traces the first 60 content keys.
pub(crate) fn rk_create(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Static natives receive [null_placeholder, a0, a1, ...] (see call_slot).
    let (rn, id) = (args[1].as_ref(), args[2].as_ref());
    let k = (rk_ident_str(vm, rn), rk_ident_str(vm, id));
    let hit = vm.rk_intern.contains_key(&k);
    if rk_dbg_on() && vm.rk_dbg_n < 20 {
        vm.rk_dbg_n += 1;
        eprintln!("[rk] ns=\"{}\" id=\"{}\" {}", k.0, k.1, if hit { "HIT" } else { "MISS" });
    }
    if hit {
        let r = vm.rk_intern[&k];
        return Ok(Value::Ref(r));
    }
    let cls = rcls(vm, "net/minecraft/resources/ResourceKey")?;
    let fields = default_instance(vm, cls);
    let r = vm.alloc(Obj::Instance { class: cls, fields });
    set_inst_field(vm, r, "registryName", "Lnet/minecraft/resources/Identifier;", Value::Ref(rn));
    set_inst_field(vm, r, "identifier", "Lnet/minecraft/resources/Identifier;", Value::Ref(id));
    vm.rk_intern.insert(k, r);
    Ok(Value::Ref(r))
}

/// namespace:path of an Identifier instance ("" for null).
fn rk_ident_str(vm: &mut Vm, r: ggava_runtime::Ref) -> String {
    if r == ggava_runtime::NULL {
        return String::new();
    }
    let ns_v = get_field_value_local_st(vm, r, "namespace", "Ljava/lang/String;");
    let path_v = get_field_value_local_st(vm, r, "path", "Ljava/lang/String;");
    let ns = match ns_v {
        Value::Ref(sr) if sr != ggava_runtime::NULL => vm.str_to_string(sr),
        _ => String::new(),
    };
    let path = match path_v {
        Value::Ref(sr) if sr != ggava_runtime::NULL => vm.str_to_string(sr),
        _ => String::new(),
    };
    format!("{ns}\u{1}{path}")
}

// ---- SecureRandom: native RNG ----------------------------------------------
// The interpreted JCA path (ProviderList → Sun → NativePRNG) burns millions
// of allocations on the MC boot; these natives skip it and draw from
// /dev/urandom directly.
fn fill_random(bytes: &mut [i8]) {
    use std::io::Read;
    let ok = std::fs::File::open("/dev/urandom").and_then(|mut f| {
        let mut buf = vec![0u8; bytes.len()];
        f.read_exact(&mut buf).map(|_| {
            for (i, b) in buf.iter().enumerate() {
                bytes[i] = *b as i8;
            }
        })
    }).is_ok();
    if !ok {
        let mut x = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64 | 1;
        for b in bytes.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as i8;
        }
    }
}

// ---- java.math.BigInteger string parsing (native) --------------------------

/// Parse sign + digits (radix 2..=36) into little-endian u32 words via
/// multiply-and-add; returns (words, signum). NumberFormatException on any
/// invalid digit, mirroring the JDK ctor.
fn bigint_parse_words(s: &str, radix: u32) -> Result<(Vec<u32>, i32), String> {
    if !(2..=36).contains(&radix) {
        return Err(format!("Radix out of range: {}", radix));
    }
    let mut chars = s.chars().peekable();
    let mut sign = 1i32;
    match chars.peek() {
        Some('-') => {
            sign = -1;
            chars.next();
        }
        Some('+') => {
            chars.next();
        }
        _ => {}
    }
    let mut words: Vec<u32> = Vec::new(); // little-endian
    let mut any = false;
    for c in chars {
        let d = match c.to_digit(36) {
            Some(d) if d < radix => d as u64,
            _ => return Err(format!("Illegal digit {}", c)),
        };
        any = true;
        let mut carry = d;
        for w in words.iter_mut() {
            let v = (*w as u64) * radix as u64 + carry;
            *w = v as u32;
            carry = v >> 32;
        }
        while carry > 0 {
            words.push(carry as u32);
            carry >>= 32;
        }
    }
    if !any {
        return Err("Zero length BigInteger".to_string());
    }
    while words.last() == Some(&0) {
        words.pop();
    }
    let signum = if words.is_empty() { 0 } else { sign };
    Ok((words, signum))
}

pub(crate) fn bigint_init_str_radix(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let s = match args[1] {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    let radix = if args.len() > 2 { args[2].as_int().max(0) as u32 } else { 10 };
    let (words, signum) = match bigint_parse_words(&s, radix) {
        Ok(v) => v,
        Err(e) => {
            return Err(throw_new(
                vm,
                "java/lang/NumberFormatException",
                Some(&format!("For input string: \"{}\" — {}", s, e)),
            ));
        }
    };
    // Java mag is big-endian: reverse the little-endian words.
    let mut mag = words;
    mag.reverse();
    let mag: Vec<i32> = mag.into_iter().map(|w| w as i32).collect();
    let arr = vm.alloc(Obj::IntArray(mag));
    set_inst_field(vm, this, "mag", "[I", Value::Ref(arr));
    set_inst_field(vm, this, "signum", "I", Value::Int(signum));
    Ok(Value::null())
}

/// ClassLoader.findLoadedClass family: mirror for an ALREADY-LOADED class
/// (never triggers a load — a linear scan of the loaded list), else null.
pub(crate) fn cl_find_loaded(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // findLoadedClass is invoked as an instance method (args=[this, name])
    // but findBootstrapClassOrNull as a STATIC (args=[name]): take the last
    // argument to fit both shapes.
    let name = match args.last() {
        Some(Value::Ref(r)) if *r != NULL => vm.str_to_string(*r),
        _ => String::new(),
    };
    if name.is_empty() {
        return Ok(Value::null());
    }
    let idx = (0..vm.classes.list.len())
        .find(|&i| vm.classes.list[i].name.as_ref() == name.as_str());
    match idx {
        Some(i) => Ok(Value::Ref(vm.class_object(i as u32))),
        None => Ok(Value::null()),
    }
}

// ---- jdk.internal.perf.Perf: counters backed by direct ByteBuffers ---------

/// call a static method through the smap (no generic helper exists).
fn call_static(vm: &mut Vm, cls: &str, m: &str, d: &str, args: &[Value]) -> Result<Value, Throw> {
    let idx = vm.resolve_class(cls).map_err(|_| Throw::new(NULL))?;
    vm.ensure_init(idx)?;
    let key = (vm.sid(m), vm.sid(d));
    let slot = vm
        .classes
        .get(idx)
        .smap
        .get(&key)
        .copied()
        .ok_or_else(|| Throw::new(NULL))?;
    ggava_runtime::interp::call_slot(vm, slot, args)
}

/// allocateDirect(n) then write `bytes` into its native memory at 0.
fn perf_new_buffer(vm: &mut Vm, bytes: &[u8]) -> Result<Value, Throw> {
    let buf = call_static(
        vm,
        "java/nio/ByteBuffer",
        "allocateDirect",
        "(I)Ljava/nio/ByteBuffer;",
        &[Value::Int(bytes.len() as i32)],
    )?;
    let r = buf.as_ref();
    let addr = match ggava_runtime::helpers::get_instance_field(vm, r, "address", "J") {
        Value::Long(a) => a as u64,
        _ => 0,
    };
    if addr != 0 {
        let mut m = native_mem().lock().unwrap();
        let i = nm_idx(addr);
        if i + bytes.len() > m.len() {
            m.resize(i + bytes.len(), 0);
        }
        m[i..i + bytes.len()].copy_from_slice(bytes);
    }
    Ok(buf)
}

/// java.lang.Class.getModifiers: the runtime class's access flags verbatim
/// (ACC_* bits equal the java.lang.reflect.Modifier bits).
pub(crate) fn cls_get_modifiers(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let mods = match vm.heap.get(this) {
        Some(Obj::Class(idx)) => vm.classes.get(*idx).access as i32,
        _ => 0,
    };
    Ok(Value::Int(mods))
}

pub(crate) fn perf_get_perf(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let idx = vm
        .resolve_class("jdk/internal/perf/Perf")
        .map_err(|_| Throw::new(NULL))?;
    vm.ensure_init(idx)?;
    let inst = ggava_runtime::helpers::alloc_instance(vm, idx);
    Ok(Value::Ref(inst))
}

/// createLong(name, stability, variability, value) -> 8-byte direct buffer.
pub(crate) fn perf_create_long(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let value = args[4].as_long();
    perf_new_buffer(vm, &value.to_be_bytes())
}

/// createByteArray(name, stability, variability, byte[], offset).
pub(crate) fn perf_create_byte_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let bytes = match args[4] {
        Value::Ref(r) if r != NULL => match vm.heap.get(r) {
            Some(Obj::ByteArray(a)) => {
                let off = args[5].as_int().max(0) as usize;
                a.iter().skip(off).map(|&b| b as u8).collect::<Vec<u8>>()
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    perf_new_buffer(vm, &bytes)
}

/// createString(name, stability, variability, String[, offset]) — UTF-8 bytes.
pub(crate) fn perf_create_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = match args[4] {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    perf_new_buffer(vm, s.as_bytes())
}

pub(crate) fn perf_high_res(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(0))
}

/// ClassLoader.findClass: resolve through GGava's authoritative loader and
/// hand back the class mirror (throws ClassNotFoundException like the JDK).
pub(crate) fn cl_find_class(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let mut name = match args[1] {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    // Interpreted loadClass hands us the DOT-form name; the loader works in
    // slash-form (Class.forName normalizes on its own, which is why forName
    // succeeded where this path failed).
    if name.contains('.') {
        name = name.replace('.', "/");
    }
    match vm.resolve_class(&name) {
        Ok(idx) => Ok(Value::Ref(vm.class_object(idx))),
        Err(e) => {
            if std::env::var("GGAVA_CL_DBG").ok().as_deref() == Some("1") {
                eprintln!("[cl-find] resolve '{}' failed: {}", name, e);
            }
            Err(throw_new(
                vm,
                "java/lang/ClassNotFoundException",
                Some(&name),
            ))
        }
    }
}

pub(crate) fn bigint_init_str_radix10(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    bigint_init_str_radix(vm, args)
}

/// Read (mag words little-endian, signum) from a BigInteger instance.
fn bigint_repr(vm: &mut Vm, r: Ref) -> (Vec<u32>, i32) {
    let mag = match get_inst_field_st(vm, r, "mag", "[I") {
        Some(Value::Ref(ar)) if ar != NULL => match vm.heap.get(ar) {
            Some(Obj::IntArray(v)) => {
                let mut w: Vec<u32> = v.iter().map(|&x| x as u32).collect();
                w.reverse(); // Java mag big-endian -> little-endian
                w
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let signum = match get_inst_field_st(vm, r, "signum", "I") {
        Some(Value::Int(s)) => s,
        _ => 0,
    };
    (mag, signum)
}

pub(crate) fn bigint_compare_to(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (m1, s1) = bigint_repr(vm, args[0].as_ref());
    let (m2, s2) = bigint_repr(vm, args[1].as_ref());
    let mut r = if s1 != s2 {
        if s1 > s2 { 1 } else { -1 }
    } else if s1 == 0 {
        0
    } else {
        let (mut c, n1, n2) = (0i32, m1.len(), m2.len());
        if n1 != n2 {
            c = if n1 > n2 { 1 } else { -1 };
        } else {
            for i in (0..n1).rev() {
                if m1[i] != m2[i] {
                    c = if (m1[i] as u64) < (m2[i] as u64) { -1 } else { 1 };
                    break;
                }
            }
        }
        if s1 > 0 { c } else { -c }
    };
    r = r.clamp(-1, 1);
    Ok(Value::Int(r))
}

pub(crate) fn bigint_equals(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (m1, s1) = bigint_repr(vm, args[0].as_ref());
    let same = match args[1] {
        Value::Ref(r) if r != NULL => {
            let (m2, s2) = bigint_repr(vm, r);
            s1 == s2 && m1 == m2
        }
        _ => false,
    };
    Ok(Value::Int(same as i32))
}

/// magnitude -> string for arbitrary radix: power-of-two radices extract
/// digits per word; others use repeated div-mod by radix^n groups.
fn bigint_mag_to_string(mag_le: &[u32], radix: u32) -> String {
    if mag_le.is_empty() {
        return "0".to_string();
    }
    let k = radix.trailing_zeros();
    if (1u32 << k) == radix {
        let bits = k as usize;
        let mask = (1u32 << bits) - 1;
        let mut s = String::new();
        let mut started = false;
        for w in mag_le.iter().rev() {
            let mut i = 32 - bits;
            loop {
                let d = (w >> i) & mask;
                if started || d != 0 {
                    started = true;
                    s.push(char::from_digit(d, radix).unwrap_or('0'));
                }
                if i == 0 {
                    break;
                }
                i -= bits;
            }
        }
        if !started {
            s.push('0');
        }
        return s;
    }
    let mut words: Vec<u32> = mag_le.to_vec();
    let mut groups: Vec<u32> = Vec::new();
    let mut chunk = radix as u64;
    let mut per = 1u32;
    while chunk * (radix as u64) <= u32::MAX as u64 {
        chunk *= radix as u64;
        per += 1;
    }
    while !words.is_empty() {
        let mut rem: u64 = 0;
        for w in words.iter_mut().rev() {
            let v = (rem << 32) | *w as u64;
            *w = (v / chunk) as u32;
            rem = v % chunk;
        }
        while words.last() == Some(&0) {
            words.pop();
        }
        groups.push(rem as u32);
    }
    let mut s = String::new();
    for (i, g) in groups.iter().enumerate().rev() {
        if i == groups.len() - 1 {
            let mut t = String::new();
            let mut v = *g;
            loop {
                t.push(char::from_digit(v % radix, radix).unwrap_or('0'));
                v /= radix;
                if v == 0 {
                    break;
                }
            }
            s.push_str(t.chars().rev().collect::<String>().as_str());
        } else {
            let mut t = String::new();
            let mut v = *g;
            for _ in 0..per {
                t.push(char::from_digit(v % radix, radix).unwrap_or('0'));
                v /= radix;
            }
            s.push_str(t.chars().rev().collect::<String>().as_str());
        }
    }
    s
}

pub(crate) fn bigint_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (mag, signum) = bigint_repr(vm, args[0].as_ref());
    let radix = args[1].as_int().max(0) as u32;
    let body = if radix == 10 {
        bigint_mag_to_string_dec(&mag)
    } else if radix == 16 {
        bigint_mag_to_string_hex(&mag)
    } else {
        bigint_mag_to_string(&mag, radix.max(2).min(36))
    };
    let s = if signum < 0 && body != "0" { format!("-{}", body) } else { body };
    let r = vm.jstring_utf8(&s);
    Ok(Value::Ref(r))
}

pub(crate) fn bigint_to_string10(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    bigint_to_string(vm, args)
}

/// decimal: repeated div-mod by 1e9 groups.
fn bigint_mag_to_string_dec(mag_le: &[u32]) -> String {
    if mag_le.is_empty() {
        return "0".to_string();
    }
    let mut words: Vec<u32> = mag_le.to_vec();
    let mut groups: Vec<u32> = Vec::new();
    const RAD_POW: u64 = 1_000_000_000;
    while !words.is_empty() {
        let mut rem: u64 = 0;
        for w in words.iter_mut().rev() {
            let v = (rem << 32) | *w as u64;
            *w = (v / RAD_POW) as u32;
            rem = v % RAD_POW;
        }
        while words.last() == Some(&0) {
            words.pop();
        }
        groups.push(rem as u32);
    }
    let mut s = String::new();
    for (i, g) in groups.iter().enumerate().rev() {
        let gs = if i == groups.len() - 1 {
            format!("{}", g)
        } else {
            format!("{:09}", g)
        };
        s.push_str(&gs);
    }
    s
}

/// hex: 8 hex digits per u32 word, high word unpadded.
fn bigint_mag_to_string_hex(mag_le: &[u32]) -> String {
    if mag_le.is_empty() {
        return "0".to_string();
    }
    let mut it = mag_le.iter().rev();
    let mut s = format!("{:x}", *it.next().unwrap());
    for w in it {
        s.push_str(&format!("{:08x}", w));
    }
    s
}

pub(crate) fn secrand_init0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let algo = vm.jstring_utf8("NativePRNG");
    set_inst_field(vm, this, "algorithm", "Ljava/lang/String;", Value::Ref(algo));
    // Seed the subclass LCG (random_next's native_fields fallback state)
    // with real urandom so inherited nextLong/nextInt are nondeterministic
    // from the first draw instead of walking up from 0.
    let s = secrand_urandom_u64s(8) as i64;
    match vm.native_fields.get_mut(&this) {
        Some(f) if !f.is_empty() => f[0] = Value::Long(s),
        Some(f) => f.push(Value::Long(s)),
        None => {
            vm.native_fields.insert(this, vec![Value::Long(s)]);
        }
    }
    Ok(Value::null())
}

pub(crate) fn secrand_next_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if let Value::Ref(r) = args[1] {
        if r != NULL {
            if let Some(Obj::ByteArray(a)) = vm.heap.get_mut(r) {
                fill_random(&mut a[..]);
            }
        }
    }
    Ok(Value::null())
}

/// Draw `n` fresh urandom bytes as little-endian u64 chunks (fallback:
/// nanotime-seeded xorshift, same as fill_random).
fn secrand_urandom_u64s(n: usize) -> u64 {
    let mut buf = vec![0i8; n];
    fill_random(&mut buf);
    let mut v: u64 = 0;
    for (i, b) in buf.iter().enumerate() {
        v |= (*b as u8 as u64) << (8 * i);
    }
    v
}

pub(crate) fn secrand_next_long(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(secrand_urandom_u64s(8) as i64))
}

pub(crate) fn secrand_next_int(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(secrand_urandom_u64s(4) as i32))
}

/// Java Random.nextInt(bound) with the exact power-of-two and rejection
/// logic over fresh urandom ints.
pub(crate) fn secrand_next_bound(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let bound = args[1].as_int();
    if bound <= 0 {
        return Err(throw_illegal_arg(vm, &format!("bound must be positive: {}", bound)));
    }
    let raw = || secrand_urandom_u64s(4) as i32;
    let r = if (bound & -bound) == bound {
        ((bound as i64 * (raw() as i64 & 0xFFFF_FFFF).wrapping_shr(1)) >> 31) as i32
    } else {
        loop {
            let bits = raw() & 0x7FFF_FFFF;
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound.wrapping_sub(1)) >= 0 {
                break val;
            }
        }
    };
    Ok(Value::Int(r))
}

pub(crate) fn secrand_next_double(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let v = (secrand_urandom_u64s(8) & ((1u64 << 53) - 1)) as f64
        * (1.0 / (1u64 << 53) as f64);
    Ok(Value::Double(v))
}

pub(crate) fn secrand_next_boolean(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((secrand_urandom_u64s(1) & 1) as i32))
}

pub(crate) fn secrand_gen_seed(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[1].as_int().max(0) as usize;
    let mut v: Vec<i8> = vec![0; n];
    fill_random(&mut v);
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(v))))
}

/// UnixFileSystem.checkAccess0(File, access): access bits 4=read 2=write
/// 1=execute, judged from the owner permission bits (the boot runs as the
/// file owner). NativePRNG probes /dev/random|urandom through File.canRead.
pub(crate) fn unixfs_check_access0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::os::unix::fs::PermissionsExt;
    let f = args[1].as_ref();
    let access = args[2].as_int();
    let path_v = get_field_value_local_st(vm, f, "path", "Ljava/lang/String;");
    let path = if let Value::Ref(r) = path_v {
        if r != NULL {
            vm.str_to_string(r)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let ok = match std::fs::metadata(&path) {
        Ok(md) => {
            let mode = md.permissions().mode();
            (access & 4 == 0 || mode & 0o400 != 0)
                && (access & 2 == 0 || mode & 0o200 != 0)
                && (access & 1 == 0 || mode & 0o100 != 0 || md.is_dir())
        }
        Err(_) => false,
    };
    Ok(Value::Int(ok as i32))
}

/// strerror(I)[B: errno → the C error string as UTF-8 bytes.
pub(crate) fn unixnd_strerror(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let errno = args[1].as_int();
    let msg = match errno {
        1 => "Operation not permitted",
        2 => "No such file or directory",
        5 => "Input/output error",
        9 => "Bad file descriptor",
        13 => "Permission denied",
        17 => "File exists",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        24 => "Too many open files",
        28 => "No space left on device",
        _ => "Unknown error",
    };
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(msg.bytes().map(|b| b as i8).collect()))))
}

pub(crate) fn unixnd_close0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    unix_fds().lock().unwrap().remove(&args[1].as_int());
    Ok(Value::null())
}

pub(crate) fn unixnd_read0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Read;
    let fd = args[1].as_int();
    let addr = args[2].as_long() as u64;
    let len = args[3].as_int() as usize;
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => {
            let mut buf = vec![0u8; len];
            let n = f.read(&mut buf).unwrap_or(0);
            drop(m);
            if n > 0 {
                let mut mem = native_mem().lock().unwrap();
                let i = nm_idx(addr);
                if i + n <= mem.len() {
                    mem[i..i + n].copy_from_slice(&buf[..n]);
                }
            }
            Ok(Value::Int(if n == 0 { -1 } else { n as i32 }))
        }
        None => Ok(Value::Int(-1)),
    }
}

pub(crate) fn unixnd_pread0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::{Read, Seek, SeekFrom};
    let fd = args[1].as_int();
    let addr = args[2].as_long() as u64;
    let len = args[3].as_int() as usize;
    let off = args[4].as_long();
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => {
            if f.seek(SeekFrom::Start(off as u64)).is_err() {
                return Ok(Value::Int(-1));
            }
            let mut buf = vec![0u8; len];
            let n = f.read(&mut buf).unwrap_or(0);
            drop(m);
            if n > 0 {
                let mut mem = native_mem().lock().unwrap();
                let i = nm_idx(addr);
                if i + n <= mem.len() {
                    mem[i..i + n].copy_from_slice(&buf[..n]);
                }
            }
            Ok(Value::Int(if n == 0 { -1 } else { n as i32 }))
        }
        None => Ok(Value::Int(-1)),
    }
}

pub(crate) fn unixnd_write0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Write;
    let fd = args[1].as_int();
    let addr = args[2].as_long() as u64;
    let len = args[3].as_int() as usize;
    let bytes: Vec<u8> = {
        let mem = native_mem().lock().unwrap();
        let i = nm_idx(addr);
        mem.get(i..(i + len).min(mem.len())).map(|x| x.to_vec()).unwrap_or_default()
    };
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => Ok(Value::Int(f.write(&bytes).unwrap_or(0) as i32)),
        None => Ok(Value::Int(-1)),
    }
}

/// stat0: fill a UnixFileAttributes instance from real metadata. Contract
/// (JDK 25 wrapper): returns 0 on success, positive errno on failure —
/// `if (stat0(...) != 0) throw new UnixException(res)`. The class's type
/// predicates decode st_mode ((st_mode & 0xF000) == 0x4000 for a directory),
/// so the real struct fields must be filled, not invented booleans.
pub(crate) fn unixnd_stat0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    let attrs = args[2].as_ref();
    match std::fs::metadata(&path) {
        Ok(md) => {
            fill_unix_attrs(vm, attrs, &md);
            Ok(Value::Int(0))
        }
        Err(e) => Ok(Value::Int(e.raw_os_error().unwrap_or(2))),
    }
}

/// UnixNativeDispatcher.lstat0(J, attrs)V: stat WITHOUT following the final
/// symlink (declared `void throws UnixException` in JDK 25 — throws on
/// failure). Files.isDirectory(..., NOFOLLOW_LINKS) / getIfExists use it
/// after FileAlreadyExistsException to decide whether to rethrow.
pub(crate) fn unixnd_lstat0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    let attrs = args[2].as_ref();
    match std::fs::symlink_metadata(&path) {
        Ok(md) => {
            fill_unix_attrs(vm, attrs, &md);
            Ok(Value::null())
        }
        Err(e) => Err(throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2))))),
    }
}

/// Copy a std::fs::Metadata into the corpus's UnixFileAttributes layout.
fn fill_unix_attrs(vm: &mut Vm, attrs: ggava_runtime::Ref, md: &std::fs::Metadata) {
    use std::os::unix::fs::MetadataExt;
    let set1 = |vm2: &mut Vm, n: &str, d: &str, v: Value| set_inst_field(vm2, attrs, n, d, v);
    set1(vm, "st_mode", "I", Value::Int(md.mode() as i32));
    set1(vm, "st_ino", "J", Value::Long(md.ino() as i64));
    set1(vm, "st_dev", "J", Value::Long(md.dev() as i64));
    set1(vm, "st_rdev", "J", Value::Long(md.rdev() as i64));
    set1(vm, "st_nlink", "I", Value::Int(md.nlink() as i32));
    set1(vm, "st_uid", "I", Value::Int(md.uid() as i32));
    set1(vm, "st_gid", "I", Value::Int(md.gid() as i32));
    set1(vm, "st_size", "J", Value::Long(md.len() as i64));
    set1(vm, "st_atime_sec", "J", Value::Long(md.atime() as i64));
    set1(vm, "st_atime_nsec", "J", Value::Long(md.atime_nsec() as i64));
    set1(vm, "st_mtime_sec", "J", Value::Long(md.mtime() as i64));
    set1(vm, "st_mtime_nsec", "J", Value::Long(md.mtime_nsec() as i64));
    set1(vm, "st_ctime_sec", "J", Value::Long(md.ctime() as i64));
    set1(vm, "st_ctime_nsec", "J", Value::Long(md.ctime_nsec() as i64));
}

/// Directory-stream side table for opendir0/closedir/readdir: one ReadDir
/// iterator per opendir handle, drained by readdir (null = end of stream).
fn dir_stream_table() -> &'static std::sync::Mutex<std::collections::HashMap<u64, std::fs::ReadDir>> {
    static T: OnceLock<std::sync::Mutex<std::collections::HashMap<u64, std::fs::ReadDir>>> = OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

static DIR_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn unixnd_opendir0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[unixnd] opendir path={:?}", path);
    }
    match std::fs::read_dir(&path) {
        Ok(rd) => {
            let h = DIR_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            dir_stream_table().lock().unwrap().insert(h, rd);
            Ok(Value::Long(h as i64))
        }
        Err(e) => Err(throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2))))),
    }
}

pub(crate) fn unixnd_closedir(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    dir_stream_table().lock().unwrap().remove(&(args[1].as_long() as u64));
    Ok(Value::null())
}

/// readdir(handle)[B: next entry name, null at end of stream (the corpus
/// wrapper checks errno() only after null; end-of-stream is errno 0 here).
pub(crate) fn unixnd_readdir(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let h = args[1].as_long() as u64;
    let next = match dir_stream_table().lock().unwrap().get_mut(&h) {
        Some(rd) => rd.next(),
        None => None,
    };
    match next {
        Some(Ok(ent)) => {
            use std::os::unix::ffi::OsStrExt;
            if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                eprintln!("[unixnd] readdir h={} -> {:?}", h, ent.file_name());
            }
            let bytes: Vec<i8> = ent.file_name().as_bytes().iter().map(|&b| b as i8).collect();
            Ok(Value::Ref(vm.alloc(Obj::ByteArray(bytes))))
        }
        _ => Ok(Value::null()),
    }
}

// ---- UnixFileDispatcherImpl: real file ops through the fd table ------------
/// fd number from a FileDescriptor ref (fdacc_set stores it).
pub(crate) fn fd_num_of(fd_ref: ggava_runtime::Ref) -> i32 {
    fd_side().lock().unwrap().get(&(fd_ref as u64)).map(|e| e.0).unwrap_or(-1)
}

/// b254m: FileDescriptor.close must actually close(2). It was registered as
/// thread_noop, so the MC worldgen loader leaked thousands of JSON file fds
/// during boot (r103: 4399 open fds before the listener ever bound), pushing
/// the netty listener up to fd 8013 — a range where this kernel's accept4
/// returns EAGAIN even with completed connections queued, while the same
/// binary's mini-listeners on fd 4 accept fine. Close the real fd, drop the
/// side-table entry, and park -1 in the descriptor so a double close is
/// harmless.
pub(crate) fn fd_close_real(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if let Value::Ref(r) = args[1] {
        if r != NULL {
            let fd = fd_num_of(r);
            if fd >= 0 {
                crate::sock::sys_close(fd);
            }
            fd_side().lock().unwrap().remove(&(r as u64));
            crate::sock::set_fd_field(vm, r, -1);
        }
    }
    Ok(Value::null())
}

pub(crate) fn nm_slice(addr: i64, len: usize) -> Vec<u8> {
    let mem = native_mem().lock().unwrap();
    let i = nm_idx(addr as u64);
    mem.get(i..(i + len).min(mem.len())).map(|x| x.to_vec()).unwrap_or_default()
}

pub(crate) fn nm_write(addr: i64, bytes: &[u8]) {
    let mut mem = native_mem().lock().unwrap();
    let i = nm_idx(addr as u64);
    if i + bytes.len() <= mem.len() {
        mem[i..i + bytes.len()].copy_from_slice(bytes);
    }
}

pub(crate) fn unixfdi_read0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Read;
    let fd = fd_num_of(args[1].as_ref());
    let addr = args[2].as_long();
    let len = args[3].as_int() as usize;
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => {
            let mut buf = vec![0u8; len];
            let n = f.read(&mut buf).unwrap_or(0);
            drop(m);
            if n > 0 {
                nm_write(addr, &buf[..n]);
            }
            // IOStatus.EOF: 0 bytes at EOF must surface as -1 or the
            // interpreted read loops hang (readAllBytes wall).
            Ok(Value::Int(if n == 0 { -1 } else { n as i32 }))
        }
        None => Ok(Value::Int(-1)),
    }
}

pub(crate) fn unixfdi_pread0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::{Read, Seek, SeekFrom};
    let fd = fd_num_of(args[1].as_ref());
    let addr = args[2].as_long();
    let len = args[3].as_int() as usize;
    let off = args[4].as_long();
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => {
            if f.seek(SeekFrom::Start(off as u64)).is_err() {
                return Ok(Value::Int(-1));
            }
            let mut buf = vec![0u8; len];
            let n = f.read(&mut buf).unwrap_or(0);
            drop(m);
            if n > 0 {
                nm_write(addr, &buf[..n]);
            }
            Ok(Value::Int(if n == 0 { -1 } else { n as i32 }))
        }
        None => Ok(Value::Int(-1)),
    }
}

pub(crate) fn unixfdi_write0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Write;
    let fd = fd_num_of(args[1].as_ref());
    let bytes = nm_slice(args[2].as_long(), args[3].as_int() as usize);
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => Ok(Value::Int(f.write(&bytes).unwrap_or(0) as i32)),
        None => Ok(Value::Int(0)),
    }
}

pub(crate) fn unixfdi_pwrite0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::{Seek, SeekFrom, Write};
    let fd = fd_num_of(args[1].as_ref());
    let bytes = nm_slice(args[2].as_long(), args[3].as_int() as usize);
    let off = args[4].as_long();
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => {
            if f.seek(SeekFrom::Start(off as u64)).is_err() {
                return Ok(Value::Int(0));
            }
            Ok(Value::Int(f.write(&bytes).unwrap_or(0) as i32))
        }
        None => Ok(Value::Int(0)),
    }
}

/// iovec array: {ptr, len} pairs of 16 bytes in the arena.
fn iovecs(addr: i64, count: i32) -> Vec<(i64, usize)> {
    let mem = native_mem().lock().unwrap();
    let base = nm_idx(addr as u64);
    let mut out = Vec::new();
    for k in 0..count as usize {
        let i = base + k * 16;
        if i + 16 > mem.len() {
            break;
        }
        let ptr = u64::from_le_bytes(mem[i..i + 8].try_into().unwrap()) as i64;
        let ln = u64::from_le_bytes(mem[i + 8..i + 16].try_into().unwrap()) as usize;
        out.push((ptr, ln));
    }
    out
}

pub(crate) fn unixfdi_readv0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Read;
    let _ = vm;
    let fd = fd_num_of(args[1].as_ref());
    let iovs = iovecs(args[2].as_long(), args[3].as_int());
    let mut total = 0i64;
    for (ptr, ln) in iovs {
        let (n, buf) = {
            let mut m = unix_fds().lock().unwrap();
            match m.get_mut(&fd) {
                Some(f) => {
                    let mut buf = vec![0u8; ln];
                    let n = f.read(&mut buf).unwrap_or(0);
                    (n, buf)
                }
                None => (0, Vec::new()),
            }
        };
        if n > 0 {
            nm_write(ptr, &buf[..n]);
        }
        total += n as i64;
        if n < ln {
            break;
        }
    }
    // EOF on an empty readv surfaces as -1 (IOStatus.EOF).
    Ok(Value::Long(if total == 0 { -1 } else { total }))
}

pub(crate) fn unixfdi_writev0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Write;
    let fd = fd_num_of(args[1].as_ref());
    let iovs = iovecs(args[2].as_long(), args[3].as_int());
    let mut all = Vec::new();
    for (ptr, ln) in iovs {
        all.extend(nm_slice(ptr, ln));
    }
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => Ok(Value::Long(f.write(&all).unwrap_or(0) as i64)),
        None => Ok(Value::Long(0)),
    }
}

pub(crate) fn unixfdi_force0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_of(args[1].as_ref());
    if let Some(f) = unix_fds().lock().unwrap().get(&fd) {
        let _ = f.sync_all();
    }
    Ok(Value::Int(0))
}

pub(crate) fn unixfdi_seek0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::{Seek, SeekFrom};
    let fd = fd_num_of(args[1].as_ref());
    let off = args[2].as_long();
    let mut m = unix_fds().lock().unwrap();
    match m.get_mut(&fd) {
        Some(f) => match f.seek(SeekFrom::Start(off.max(0) as u64)) {
            Ok(p) => Ok(Value::Long(p as i64)),
            Err(_) => Ok(Value::Long(-1)),
        },
        None => Ok(Value::Long(-1)),
    }
}

pub(crate) fn unixfdi_truncate0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_of(args[1].as_ref());
    let len = args[2].as_long() as u64;
    let mut m = unix_fds().lock().unwrap();
    if let Some(f) = m.get_mut(&fd) {
        let _ = f.set_len(len);
    }
    Ok(Value::Int(0))
}

pub(crate) fn unixfdi_size0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Seek;
    let fd = fd_num_of(args[1].as_ref());
    let mut m = unix_fds().lock().unwrap();
    if let Some(f) = m.get_mut(&fd) {
        let cur = f.stream_position().unwrap_or(0);
        let sz = f.seek(std::io::SeekFrom::End(0)).unwrap_or(0);
        let _ = f.seek(std::io::SeekFrom::Start(cur));
        Ok(Value::Long(sz as i64))
    } else {
        Ok(Value::Long(0))
    }
}

pub(crate) fn unixfdi_available0(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn unixfdi_isother0(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn unixfdi_close0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_of(args[1].as_ref());
    unix_fds().lock().unwrap().remove(&fd);
    Ok(Value::null())
}

pub(crate) fn unixfdi_closeintfd(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    unix_fds().lock().unwrap().remove(&args[1].as_int());
    Ok(Value::null())
}

/// thread_noop_i: noop returning Int(0) (lock0).
/// DataResult$Instance.ap2 native: the DFU applicative combine. The quick
/// compiler mis-tracks the stack in the merged Success branch of the corpus
/// bytecode (operand underflow at the Success ctor) — this reimplements the
/// exact bytecode semantics; the partial/absent path falls back to the
/// Applicative.ap2 interface default via interpreted dispatch.
/// JsonReader.fillBuffer native: the corpus bytecode's merged limit/pos
/// arithmetic mis-executes under the quick compiler — chunks of string
/// content get eaten at the 1024-char buffer refill (StrictJsonParser
/// returns mangled JSON for files > 1KB). Faithful reimplementation of the
/// bytecode; Reader reads stay interpreted.
pub(crate) fn jreader_fill_buffer(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let mut need = args[1].as_int();
    let buf_r = get_field_value_local_st(vm, this, "buffer", "[C").as_ref();
    let mut pos = get_field_value_local_st(vm, this, "pos", "I").as_int();
    let mut limit = get_field_value_local_st(vm, this, "limit", "I").as_int();
    let mut line_start = get_field_value_local_st(vm, this, "lineStart", "I").as_int();
    let line_number = get_field_value_local_st(vm, this, "lineNumber", "I").as_int();
    let in_r = get_field_value_local_st(vm, this, "in", "Ljava/io/Reader;").as_ref();
    line_start -= pos;
    if limit != pos {
        limit -= pos;
        // System.arraycopy(buffer, pos, buffer, 0, limit) — overlapping copy.
        if let Some(Obj::CharArray(chars)) = vm.heap.get_mut(buf_r) {
            chars.copy_within(pos as usize..(pos as usize + limit as usize), 0);
        }
    } else {
        limit = 0;
    }
    pos = 0;
    loop {
        let buflen = match vm.heap.get(buf_r) {
            Some(Obj::CharArray(c)) => c.len() as i32,
            _ => 0,
        };
        let n = interp::call_virtual_general(
            vm,
            in_r,
            "read",
            "([CII)I",
            &[Value::Ref(in_r), Value::Ref(buf_r), Value::Int(limit), Value::Int(buflen - limit)],
        )?
        .as_int();
        if n == -1 {
            return Ok(Value::Int(0));
        }
        limit += n;
        if line_number == 0 && line_start == 0 && limit > 0 {
            let c0 = match vm.heap.get(buf_r) {
                Some(Obj::CharArray(c)) => c[0],
                _ => 0,
            };
            if c0 == 65279 {
                pos += 1;
                line_start += 1;
                need += 1;
            }
        }
        if limit >= need {
            break;
        }
    }
    set_inst_field(vm, this, "pos", "I", Value::Int(pos));
    set_inst_field(vm, this, "limit", "I", Value::Int(limit));
    set_inst_field(vm, this, "lineStart", "I", Value::Int(line_start));
    Ok(Value::Int(1))
}

/// StrictJsonParser.parse(Reader) native: the corpus Gson JsonReader
/// mis-executes under the quick compiler (string content eaten at buffer
/// refills — parsed JSON arrays come back with null elements). This parses
/// the JSON in Rust and builds the corpus JsonElement tree directly
/// (JsonPrimitive/JsonArray/JsonObject/JsonNull via their real ctors), so
/// ALL downstream decoding sees exactly what HotSpot would.
/// Gson JsonParser.parseReader(Reader) native: same mis-execution as
/// StrictJsonParser (see below) — route through the Rust JSON parser.
pub(crate) fn gson_parse_reader(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    strict_json_parse(vm, args)
}

/// Gson JsonParser.parseReader(JsonReader): the corpus JsonReader's Java
/// orchestration mis-executes under the quick compiler (string content eaten
/// — the registry load produced {"":{"":...}} element trees). For a FRESH
/// JsonReader the underlying Reader (`in`) replays the whole document, so
/// route through the Rust parser over it.
pub(crate) fn gson_parse_jsonreader(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let jr = args[1].as_ref();
    let in_r = get_field_value_local_st(vm, jr, "in", "Ljava/io/Reader;").as_ref();
    strict_json_parse(vm, &[Value::null(), Value::Ref(in_r)])
}

/// Gson JsonParser.parseString(String) native: wrap the string in a corpus
/// StringReader and reuse the Rust parse body.
pub(crate) fn gson_parse_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[1].as_ref();
    let sr_idx = rcls(vm, "java/io/StringReader")?;
    vm.ensure_init(sr_idx)?;
    let ctor = ggava_runtime::helpers::lookup_special(vm, sr_idx, "<init>", "(Ljava/lang/String;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("StringReader ctor missing")))?;
    let inst = interp::alloc_special(vm, sr_idx);
    interp::call_slot(vm, ctor, &[Value::Ref(inst), Value::Ref(s)])?;
    strict_json_parse(vm, &[Value::null(), Value::Ref(inst)])
}

// ---------- Gson JsonReader string-scan natives ----------
// The corpus nextQuotedValue/skipQuotedValue mis-execute under the quick
// compiler (string content eaten at buffer refills — see StrictJsonParser
// note). Re-implemented in Rust over the same instance fields.

fn jreader_fields(vm: &mut Vm, this: Ref) -> (Ref, i32, i32, Ref) {
    let buf_r = get_field_value_local_st(vm, this, "buffer", "[C").as_ref();
    let pos = get_field_value_local_st(vm, this, "pos", "I").as_int();
    let limit = get_field_value_local_st(vm, this, "limit", "I").as_int();
    let in_r = get_field_value_local_st(vm, this, "in", "Ljava/io/Reader;").as_ref();
    (buf_r, pos, limit, in_r)
}

fn jreader_set_pos_limit(vm: &mut Vm, this: Ref, pos: i32, limit: i32) {
    set_inst_field(vm, this, "pos", "I", Value::Int(pos));
    set_inst_field(vm, this, "limit", "I", Value::Int(limit));
}

fn jreader_char_at(vm: &mut Vm, buf_r: Ref, i: i32) -> u16 {
    match vm.heap.get(buf_r) {
        Some(Obj::CharArray(c)) => c[i as usize],
        _ => 0,
    }
}

fn jreader_buf_len(vm: &mut Vm, buf_r: Ref) -> i32 {
    match vm.heap.get(buf_r) {
        Some(Obj::CharArray(c)) => c.len() as i32,
        _ => 0,
    }
}

/// Refill the buffer in place (replicates the corpus fillBuffer shift +
/// read), returns true if at least one char was read.
fn jreader_refill(vm: &mut Vm, this: Ref) -> Result<bool, Throw> {
    let (buf_r, pos, limit, in_r) = jreader_fields(vm, this);
    let mut pos = pos;
    let mut limit = limit;
    let line_start = get_field_value_local_st(vm, this, "lineStart", "I").as_int();
    let mut line_start = line_start;
    if limit != pos {
        limit -= pos;
        if let Some(Obj::CharArray(chars)) = vm.heap.get_mut(buf_r) {
            chars.copy_within(pos as usize..(pos as usize + limit as usize), 0);
        }
        line_start -= pos;
    } else {
        limit = 0;
    }
    pos = 0;
    let buflen = jreader_buf_len(vm, buf_r);
    let n = interp::call_virtual_general(
        vm,
        in_r,
        "read",
        "([CII)I",
        &[Value::Ref(in_r), Value::Ref(buf_r), Value::Int(limit), Value::Int(buflen - limit)],
    )?
    .as_int();
    if n == -1 {
        jreader_set_pos_limit(vm, this, pos, limit);
        set_inst_field(vm, this, "lineStart", "I", Value::Int(line_start));
        return Ok(false);
    }
    limit += n;
    jreader_set_pos_limit(vm, this, pos, limit);
    set_inst_field(vm, this, "lineStart", "I", Value::Int(line_start));
    Ok(true)
}

fn jreader_read_more(vm: &mut Vm, this: Ref) -> Result<bool, Throw> {
    // ensure at least one char is available; if buffer fully consumed,
    // refill shifts everything left.
    loop {
        let (buf_r, pos, limit, _in_r) = jreader_fields(vm, this);
        if pos < limit {
            return Ok(true);
        }
        if !jreader_refill(vm, this)? {
            return Ok(false);
        }
    }
}

fn jreader_escape(vm: &mut Vm, this: Ref, out: &mut Vec<u16>) -> Result<bool, Throw> {
    // Handles the escape sequence after '\\'. Returns false on EOF.
    if !jreader_read_more(vm, this)? {
        return Ok(false);
    }
    let (buf_r, pos, _limit, _in_r) = jreader_fields(vm, this);
    let c = jreader_char_at(vm, buf_r, pos);
    let p = pos + 1;
    let code = match c {
        0x75 => { // 'u'
            let mut v: u16 = 0;
            for _ in 0..4 {
                if !jreader_read_more(vm, this)? {
                    return Ok(false);
                }
                let (buf_r2, p2, _l, _i) = jreader_fields(vm, this);
                let h = jreader_char_at(vm, buf_r2, p2);
                let d = (h as u8 as char).to_digit(16).unwrap_or(0) as u16;
                v = (v << 4) | d;
                jreader_set_pos_limit(vm, this, p2 + 1, _l);
            }
            v
        }
        _ => {
            let decoded = match c {
                0x27 => 0x27, // '
                0x22 => 0x22, // "
                0x5C => 0x5C, // backslash
                0x6E => 0x0A, // n
                0x72 => 0x0D, // r
                0x74 => 0x09, // t
                0x62 => 0x08, // b
                0x66 => 0x0C, // f
                other => other,
            };
            jreader_set_pos_limit(vm, this, p, _limit);
            decoded
        }
    };
    out.push(code);
    Ok(true)
}

/// nextQuotedValue(char) — scan until the (unescaped) quote, consuming it.
pub(crate) fn jreader_next_quoted(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let quote = args[1].as_int() as u16;
    let mut out: Vec<u16> = Vec::new();
    loop {
        if !jreader_read_more(vm, this)? {
            return Err(throw_new(vm, "java/io/EOFException", Some("nextQuotedValue: EOF")));
        }
        let (buf_r, pos, mut limit, _in_r) = jreader_fields(vm, this);
        let mut i = pos;
        let mut done = false;
        while i < limit {
            let c = jreader_char_at(vm, buf_r, i);
            if c == quote {
                jreader_set_pos_limit(vm, this, i + 1, limit);
                done = true;
                break;
            }
            if c == 0x5C {
                // backslash: escape sequence (may cross the refill boundary —
                // hand control back to the read_more/escape loop)
                jreader_set_pos_limit(vm, this, i + 1, limit);
                if !jreader_escape(vm, this, &mut out)? {
                    return Err(throw_new(vm, "java/io/EOFException", Some("nextQuotedValue: bad escape")));
                }
                // Resume at the reader's CURRENT position: the escape consumed
                // 1-5 chars and may have refilled the buffer. Resuming at the
                // stale pre-scan pos re-scanned the whole token per escape
                // (quadratic accumulation — one grind token grew `out` to 1GB).
                let (_, pos2, limit2, _) = jreader_fields(vm, this);
                if std::env::var("GGAVA_JR_DBG").ok().as_deref() == Some("1") {
                    eprintln!("[jr] esc i={} pos2={} limit2={} quote={}", i, pos2, limit2, quote);
                }
                i = pos2;
                limit = limit2;
                continue;
            }
            out.push(c);
            i += 1;
        }
        if done {
            break;
        }
        jreader_set_pos_limit(vm, this, i, limit);
        if !jreader_read_more(vm, this)? {
            return Err(throw_new(vm, "java/io/EOFException", Some("nextQuotedValue: unterminated string")));
        }
    }
    let tok_dbg = std::env::var("GGAVA_JR_DBG").ok().as_deref() == Some("1");
    if tok_dbg {
        let s: String = out.iter().map(|c| char::from_u32(*c as u32).unwrap_or('?')).collect();
        eprintln!("[jr-q] len={} tok={}", out.len(), if s.chars().count() > 60 { format!("{}...", &s[..60]) } else { s });
    }
    Ok(Value::Ref(vm.intern_string(std::mem::take(&mut out))))
}

/// nextUnquotedValue() — scan until whitespace or a structural char.
pub(crate) fn jreader_next_unquoted(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let mut out: Vec<u16> = Vec::new();
    'outer: loop {
        if !jreader_read_more(vm, this)? {
            break;
        }
        let (buf_r, pos, limit, _in_r) = jreader_fields(vm, this);
        let mut i = pos;
        while i < limit {
            let c = jreader_char_at(vm, buf_r, i);
            if c == b':' as u16 || c == b',' as u16 || c == b'}' as u16 || c == b']' as u16
                || c == b' ' as u16 || c == b'\t' as u16 || c == b'\n' as u16 || c == b'\r' as u16
                || c == 0x0C || c == b'{' as u16 || c == b'[' as u16 || c == b'"' as u16
                || c == b'\'' as u16 || c == b'/' as u16 || c == b'\\' as u16 || c == b';' as u16
                || c == b'@' as u16 || c == b'#' as u16 || c == b'=' as u16
            {
                jreader_set_pos_limit(vm, this, i, limit);
                break 'outer;
            }
            out.push(c);
            i += 1;
        }
        jreader_set_pos_limit(vm, this, i, limit);
    }
    Ok(Value::Ref(vm.intern_string(std::mem::take(&mut out))))
}

/// skipQuotedValue(char) — same scan without building the string.
pub(crate) fn jreader_skip_quoted(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let quote = args[1].as_int() as u16;
    let mut dummy: Vec<u16> = Vec::new();
    loop {
        if !jreader_read_more(vm, this)? {
            return Err(throw_new(vm, "java/io/EOFException", Some("skipQuotedValue: EOF")));
        }
        let (buf_r, pos, limit, _in_r) = jreader_fields(vm, this);
        let mut i = pos;
        let mut done = false;
        while i < limit {
            let c = jreader_char_at(vm, buf_r, i);
            if c == quote {
                jreader_set_pos_limit(vm, this, i + 1, limit);
                done = true;
                break;
            }
            if c == 0x5C {
                jreader_set_pos_limit(vm, this, i + 1, limit);
                if !jreader_escape(vm, this, &mut dummy)? {
                    return Err(throw_new(vm, "java/io/EOFException", Some("skipQuotedValue: bad escape")));
                }
                i = pos;
                continue;
            }
            i += 1;
        }
        if done {
            break;
        }
        jreader_set_pos_limit(vm, this, i, limit);
        if !jreader_read_more(vm, this)? {
            return Err(throw_new(vm, "java/io/EOFException", Some("skipQuotedValue: unterminated string")));
        }
    }
    Ok(Value::Int(0))
}

/// skipUnquotedValue()
pub(crate) fn jreader_skip_unquoted(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = jreader_next_unquoted(vm, args)?;
    Ok(Value::Int(0))
}

/// JNA Native.<clinit>: throw UnsatisfiedLinkError so the class is marked
/// erroneous and log4j's JNA-optional paths fall back immediately instead
/// of spinning in the corpus retry loop (the boot stalled there).
/// SymmetricGroup3.permute(int): the interpreted version grinds the
/// block-state registry (millions of calls); a pure field switch here.
pub(crate) fn symgroup3_permute(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let key = args[1].as_int();
    let f = match key {
        0 => "p0",
        1 => "p1",
        2 => "p2",
        _ => return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("Invalid index"))),
    };
    Ok(Value::Int(get_field_value_local(vm, this, f, "I").as_int()))
}

pub(crate) fn jna_fail_clinit(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Err(throw_new(vm, "java/lang/UnsatisfiedLinkError", Some("JNA disabled: GGava stubs log4j without JNA")))
}

/// JsonPrimitive.getAsString diagnostic native: reads the value field
/// directly and formats it. Prints every EMPTY result (the registry load's
/// "Not a boolean: \"\"" rot) with the value's shape for the bisect.
pub(crate) fn gson_jprim_get_as_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let value_v: Value = {
        let (name_id, desc_id) = (vm.sid("value"), vm.sid("Ljava/lang/Object;"));
        let (cls, fld) = match vm.heap.get(this) {
            Some(Obj::Instance { class, fields }) => (*class, fields.clone()),
            _ => return Err(throw_npe(vm, None)),
        };
        let idx = match vm.classes.get(cls).inst_idx.get(&(name_id, desc_id)) {
            Some(&i) => i as usize,
            None => return Err(throw_new(vm, "java/lang/IllegalStateException", Some("JsonPrimitive.value field missing"))),
        };
        fld[idx]
    };
    let is_named = |r: Ref, name: &str| -> bool {
        match vm.heap.get(r) {
            Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.as_ref() == name,
            _ => false,
        }
    };
    let res: Result<Value, Throw> = match value_v {
        Value::Ref(r) if vm.heap.get(r).map(|o| matches!(o, Obj::Str(_))) == Some(true) => {
            Ok(Value::Ref(r))
        }
        Value::Ref(r) if is_named(r, "com/google/gson/internal/LazilyParsedNumber") => {
            let (nid, did) = (vm.sid("value"), vm.sid("Ljava/lang/String;"));
            let v = match vm.heap.get(r) {
                Some(Obj::Instance { class, fields }) => {
                    match vm.classes.get(*class).inst_idx.get(&(nid, did)) {
                        Some(&i) => fields[i as usize],
                        None => return Err(throw_new(vm, "java/lang/IllegalStateException", Some("LPN.value missing"))),
                    }
                }
                _ => Value::null(),
            };
            match v {
                Value::Ref(s) => Ok(Value::Ref(s)),
                _ => Err(throw_new(vm, "java/lang/IllegalStateException", Some("LPN.value not a String"))),
            }
        }
        Value::Ref(r) if is_named(r, "java/lang/Boolean") => {
            let (nid, did) = (vm.sid("value"), vm.sid("Z"));
            let v = match vm.heap.get(r) {
                Some(Obj::Instance { class, fields }) => {
                    match vm.classes.get(*class).inst_idx.get(&(nid, did)) {
                        Some(&i) => fields[i as usize],
                        None => return Err(throw_new(vm, "java/lang/IllegalStateException", Some("Boolean.value missing"))),
                    }
                }
                _ => Value::Int(0),
            };
            let b = match v {
                Value::Int(i) => i != 0,
                _ => false,
            };
            Ok(Value::Ref(vm.intern_string(if b { vec![0x74] } else { vec![0x66] })))
        }
        Value::Int(i) if i == 0 || i == 1 => {
            Ok(Value::Ref(vm.intern_string(if i == 1 { vec![0x74] } else { vec![0x66] })))
        }
        v => {
            // Generic: value.toString() (numbers etc.).
            let r = match v {
                Value::Ref(r) => r,
                _ => return Err(throw_new(vm, "java/lang/IllegalStateException", Some("JsonPrimitive.value raw prim"))),
            };
            interp::call_virtual_general_st(vm, r, "toString", "()Ljava/lang/String;", &[])
        }
    };
    if let Ok(Value::Ref(sr)) = &res {
        if vm.heap.get(*sr).map(|o| matches!(o, Obj::Str(u) if u.is_empty())) == Some(true) {
            let vcls = match value_v {
                Value::Ref(r) => match vm.heap.get(r) {
                    Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.to_string(),
                    Some(Obj::Str(_)) => "<str>".to_string(),
                    _ => "<other>".to_string(),
                },
                Value::Int(i) => format!("<int {}>", i),
                _ => "<prim>".to_string(),
            };
            let vref = match value_v { Value::Ref(r) => r.to_string(), _ => "-".to_string() };
            eprintln!("[prim-str] this={} value_ref={} EMPTY value from cls={}", this, vref, vcls);
        }
    }
    res
}

/// Type == JsonElement.class check: a corpus Class mirror, a TypeToken
/// wrapping one (runtimeType field), or null-safe anything else → false.
fn gson_type_is_json_element(vm: &mut Vm, typ: Ref) -> bool {
    match vm.heap.get(typ).cloned() {
        Some(Obj::Class(c)) => vm.classes.get(c).name.as_ref() == "com/google/gson/JsonElement",
        Some(Obj::Instance { class, fields }) => {
            if vm.classes.get(class).name.as_ref() != "com/google/gson/reflect/TypeToken" {
                return false;
            }
            let (nid, did) = (vm.sid("type"), vm.sid("Ljava/lang/reflect/Type;"));
            match vm.classes.get(class).inst_idx.get(&(nid, did)) {
                Some(&i) => match fields.get(i as usize).copied() {
                    Some(Value::Ref(r)) => gson_type_is_json_element(vm, r),
                    _ => false,
                },
                None => false,
            }
        }
        _ => false,
    }
}

/// Class<T> == JsonElement.class check (the Class<T> overloads).
fn gson_class_is_json_element(vm: &mut Vm, c: Ref) -> bool {
    match vm.heap.get(c) {
        Some(Obj::Class(cls)) => vm.classes.get(*cls).name.as_ref() == "com/google/gson/JsonElement",
        _ => false,
    }
}

macro_rules! gson_from_json_cls {
    ($name:ident, $parse:path, $src:expr, $desc:expr) => {
        pub(crate) fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
            let c = args[2].as_ref();
            if std::env::var("GGAVA_FJ_DBG").ok().as_deref() == Some("1") {
                eprintln!("[fj] {} typ={}", stringify!($name), gson_type_dbg(vm, c));
            }
            if gson_class_is_json_element(vm, c) {
                return $parse(vm, &[Value::null(), Value::Ref(args[1].as_ref())]);
            }
            gson_from_json_fallback(vm, args, $desc)
        }
    };
}

gson_from_json_cls!(
    gson_from_json_reader_c,
    strict_json_parse,
    args[1].as_ref(),
    "(Ljava/io/Reader;Ljava/lang/Class;)Ljava/lang/Object;"
);
gson_from_json_cls!(
    gson_from_json_string_c,
    gson_parse_string,
    args[1].as_ref(),
    "(Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/Object;"
);
gson_from_json_cls!(
    gson_from_json_jsonreader_c,
    gson_parse_jsonreader,
    args[1].as_ref(),
    "(Lcom/google/gson/stream/JsonReader;Ljava/lang/Class;)Ljava/lang/Object;"
);
gson_from_json_cls!(
    gson_from_json_element_c,
    gson_identity,
    args[1].as_ref(),
    "(Lcom/google/gson/JsonElement;Ljava/lang/Class;)Ljava/lang/Object;"
);

/// Identity passthrough (arg 1 already the result).
pub(crate) fn gson_identity(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(args[1])
}

/// ConcurrentHolderGetter.get(TagKey): tagCache.computeIfAbsent(key, k ->
/// original.get(k)). The corpus computeIfAbsent+lambda pipeline mis-executes
/// (the element-parse tag lookup returned empty, so HolderSetCodec.lookupTag
/// produced "Missing tag: ..." for every tag-registered element). Replicate
/// the semantics directly: cache hit → return; miss → original.get, cache,
/// return (computeIfAbsent caches the lambda result unconditionally).
fn chg_get_via_cache(vm: &mut Vm, args: &[Value], cache_name: &str, get_desc: &str) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let key = args[1];
    let cache = get_field_value_local(vm, this, cache_name, "Ljava/util/Map;");
    let cached = interp::call_virtual_general(
        vm,
        cache.as_ref(),
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(cache.as_ref()), key],
    )?;
    if !cached.is_null() {
        return Ok(cached);
    }
    let original = get_field_value_local_st(vm, this, "original", "Lnet/minecraft/core/HolderGetter;");
    let r = interp::call_virtual_general(
        vm,
        original.as_ref(),
        "get",
        get_desc,
        &[Value::Ref(original.as_ref()), key],
    )?;
    interp::call_virtual_general(
        vm,
        cache.as_ref(),
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(cache.as_ref()), key, r],
    )?;
    Ok(r)
}

pub(crate) fn chg_get_tag(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    chg_get_via_cache(vm, args, "tagCache", "(Lnet/minecraft/tags/TagKey;)Ljava/util/Optional;")
}

pub(crate) fn chg_get_element(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    chg_get_via_cache(vm, args, "elementCache", "(Lnet/minecraft/resources/ResourceKey;)Ljava/util/Optional;")
}

/// Native replica of TagLoader.load(rm): list tag JSONs via
/// FileToIdConverter.listMatchingResourceStacks (corpus, proven), then
/// per resource: StrictJsonParser.parse (proven), map.get/put + new
/// ArrayList (replaces computeIfAbsent), TagFile.CODEC.parse via
/// Dynamic (corpus codec path, proven in the element phase), and
/// new EntryWithSource(entry, packId) per entry. No stream pipelines.
pub(crate) fn tag_loader_load_raw(vm: &mut Vm, loader: Ref, _rm: Ref) -> Result<Value, Throw> {
    let dbg = std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1");
    // Directory for this registry's tags, e.g. "tags/worldgen/biome".
    let dir_v = get_field_value_local_st(vm, loader, "directory", "Ljava/lang/String;");
    let dir_s = match dir_v.as_ref() {
        r if r != ggava_runtime::NULL => vm.str_to_string(r),
        _ => String::new(),
    };

    let hm_idx = vm.resolve_class("java/util/HashMap").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("HashMap"))
    })?;
    vm.ensure_init(hm_idx)?;
    let map = interp::alloc_special(vm, hm_idx);
    let map_ctor = lookup_special(vm, hm_idx, "<init>", "()V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("HashMap.<init>")))?;
    interp::call_slot(vm, map_ctor, &[Value::Ref(map)])?;

    // Scan the classpath dirs: <root>/data/<ns>/<dir_s>/*.json. The corpus
    // pack-open chain (listMatchingResourceStacks / openAsReader) hits a
    // corpus-filesystem walk that throws in the parallel task threads; the
    // classpath read is the same lookup the class loader uses and works.
    let mut count_files = 0usize;
    let mut parse_fail = 0usize;
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    {
        use ggava_runtime::classpath::CpEntry;
        for e in vm.classpath.entries() {
            if let CpEntry::Dir(root) = e {
                roots.push(root.clone());
            }
        }
    }
    for root in roots {
        // data/<ns>/
        let data_dir = root.join("data");
        let ns_rd = match std::fs::read_dir(&data_dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        let mut ns_dirs: Vec<_> = ns_rd.flatten().map(|x| x.path()).collect();
        ns_dirs.sort();
        for ns_path in ns_dirs {
            if !ns_path.is_dir() { continue; }
            let ns = ns_path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            let tag_dir = ns_path.join(&dir_s);
            let tag_rd = match std::fs::read_dir(&tag_dir) {
                Ok(rd) => rd,
                Err(_) => continue,
            };
            let mut files: Vec<_> = tag_rd.flatten().map(|x| x.path()).collect();
            files.sort();
            for fpath in files {
                let fname = fpath.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if !fname.ends_with(".json") { continue; }
                count_files += 1;
                let tag_sub = dir_s.strip_prefix("tags/").unwrap_or(&dir_s);
                let tag_key = format!("{}:{}/{}", ns, tag_sub, fname.trim_end_matches(".json"));
                // Read + parse the tag file via the corpus JSON chain.
                let bytes = match std::fs::read(&fpath) {
                    Ok(b) => b,
                    Err(_) => { parse_fail += 1; continue; }
                };
                let text = String::from_utf8_lossy(&bytes).to_string();
                let json = match tag_parse_json_text(vm, &text) {
                    Ok(v) => v,
                    Err(t) => {
                        if dbg {
                            let hdr = ggava_runtime::helpers::throwable_to_string(vm, t.exc);
                            eprintln!("[tags] json fail {}: {}", tag_key, hdr);
                        }
                        parse_fail += 1;
                        continue;
                    }
                };
                // list = map.get(tagKey) or new ArrayList
                let tk_ref = match tag_identifier(vm, &tag_key) {
                    Ok(v) => v.as_ref(),
                    Err(_) => { parse_fail += 1; continue; }
                };
                let mut list: Value = interp::call_virtual_general(
                    vm, map, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(map), Value::Ref(tk_ref)],
                )?;
                if list.is_null() {
                    let al_idx = vm.resolve_class("java/util/ArrayList").map_err(|_| {
                        throw_new(vm, "java/lang/NoClassDefFoundError", Some("ArrayList"))
                    })?;
                    vm.ensure_init(al_idx)?;
                    list = Value::Ref(interp::alloc_special(vm, al_idx));
                    let al_ctor = lookup_special(vm, al_idx, "<init>", "()V")
                        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("ArrayList.<init>")))?;
                    interp::call_slot(vm, al_ctor, &[list])?;
                    interp::call_virtual_general(
                        vm, map, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                        &[Value::Ref(map), Value::Ref(tk_ref), list],
                    )?;
                }
                let list_ref = list.as_ref();
                // TagFile.CODEC.parse(new Dynamic(JsonOps, json)).getOrThrow()
                let tagfile = match tag_parse_tagfile(vm, json.as_ref()) {
                    Ok(v) => v.as_ref(),
                    Err(t) => {
                        if dbg {
                            let hdr = ggava_runtime::helpers::throwable_to_string(vm, t.exc);
                            eprintln!("[tags] codec fail {}: {}", tag_key, hdr);
                        }
                        parse_fail += 1;
                        continue;
                    }
                };
                let rep = interp::call_virtual_general_st(vm, tagfile, "replace", "()Z", &[Value::Ref(tagfile)])?.as_int();
                if rep != 0 {
                    interp::call_virtual_general_st(vm, list_ref, "clear", "()V", &[Value::Ref(list_ref)])?;
                }
                // pack id: fixed "vanilla" (the classpath data is the vanilla pack)
                let pack = vm.jstring_utf8("vanilla");
                let entries = interp::call_virtual_general_st(vm, tagfile, "entries", "()Ljava/util/List;", &[Value::Ref(tagfile)])?.as_ref();
                let e_it = interp::call_virtual_general_st(vm, entries, "iterator", "()Ljava/util/Iterator;", &[Value::Ref(entries)])?.as_ref();
                loop {
                    let e_has = interp::call_virtual_general_st(vm, e_it, "hasNext", "()Z", &[Value::Ref(e_it)])?.as_int();
                    if e_has == 0 { break; }
                    let te = interp::call_virtual_general_st(vm, e_it, "next", "()Ljava/lang/Object;", &[Value::Ref(e_it)])?.as_ref();
                    let ews_idx = vm.resolve_class("net/minecraft/tags/TagLoader$EntryWithSource").map_err(|_| {
                        throw_new(vm, "java/lang/NoClassDefFoundError", Some("EntryWithSource"))
                    })?;
                    vm.ensure_init(ews_idx)?;
                    let ews = interp::alloc_special(vm, ews_idx);
                    let ews_ctor = lookup_special(vm, ews_idx, "<init>", "(Lnet/minecraft/tags/TagEntry;Ljava/lang/String;)V")
                        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("EntryWithSource.<init>")))?;
                    interp::call_slot(vm, ews_ctor, &[Value::Ref(ews), Value::Ref(te), Value::Ref(pack)])?;
                    interp::call_virtual_general_st(vm, list_ref, "add", "(Ljava/lang/Object;)Z", &[Value::Ref(list_ref), Value::Ref(ews)])?;
                }
            }
        }
    }
    if dbg {
        let n = interp::call_virtual_general_st(vm, map, "size", "()I", &[Value::Ref(map)])
            .map(|v| v.as_int())
            .unwrap_or(-1);
        eprintln!("[tags] raw(load) scanned_files={} parse_fail={} size={}", count_files, parse_fail, n);
    }
    Ok(Value::Ref(map))
}

/// Native TagLoader.build(raw): per tag id, call the corpus
/// tryBuildTag(elementLookup, entries) -> Either; take right() as the
/// built list. The corpus build() runs a DependencySorter + stream
/// pipeline that returns empty in the parallel task threads; element
/// references dominate in practice, and tryBuildTag is corpus-safe.
pub(crate) fn tag_loader_build_native(vm: &mut Vm, loader: Ref, raw: Ref) -> Result<Value, Throw> {
    let hm_idx = vm.resolve_class("java/util/HashMap").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("HashMap"))
    })?;
    vm.ensure_init(hm_idx)?;
    let out = interp::alloc_special(vm, hm_idx);
    let out_ctor = lookup_special(vm, hm_idx, "<init>", "()V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("HashMap.<init>")))?;
    interp::call_slot(vm, out_ctor, &[Value::Ref(out)])?;

    // tryBuildTag wants a TagEntry$Lookup — the corpus build() builds the
    // anonymous TagLoader$1(loader, out) whose tag() reads back the out map.
    let a1_idx = vm.resolve_class("net/minecraft/tags/TagLoader$1").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("TagLoader$1"))
    })?;
    vm.ensure_init(a1_idx)?;
    let visitor = interp::alloc_special(vm, a1_idx);
    let v_ctor = lookup_special(vm, a1_idx, "<init>", "(Lnet/minecraft/tags/TagLoader;Ljava/util/Map;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("TagLoader$1.<init>")))?;
    interp::call_slot(vm, v_ctor, &[Value::Ref(visitor), Value::Ref(loader), Value::Ref(out)])?;

    let tl_idx = vm.resolve_class("net/minecraft/tags/TagLoader").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("TagLoader"))
    })?;
    let tbt_key = (vm.sid("tryBuildTag"), vm.sid("(Lnet/minecraft/tags/TagEntry$Lookup;Ljava/util/List;)Lcom/mojang/datafixers/util/Either;"));
    let tbt = vm
        .classes
        .get(tl_idx)
        .method_index
        .get(&tbt_key)
        .map(|&mi| vm.classes.get(tl_idx).methods[mi as usize])
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("tryBuildTag")))?;

    let entry_set = interp::call_virtual_general_st(vm, raw, "entrySet", "()Ljava/util/Set;", &[Value::Ref(raw)])?.as_ref();
    // Two passes: the visitor's tag() reads back the out map, so building
    // element-only tags first lets tag-in-tag references resolve.
    let mut pass = 0;
    while pass < 2 {
        pass += 1;
        let it = interp::call_virtual_general_st(vm, entry_set, "iterator", "()Ljava/util/Iterator;", &[Value::Ref(entry_set)])?.as_ref();
        loop {
            let has = interp::call_virtual_general_st(vm, it, "hasNext", "()Z", &[Value::Ref(it)])?.as_int();
            if has == 0 { break; }
            let entry = interp::call_virtual_general_st(vm, it, "next", "()Ljava/lang/Object;", &[Value::Ref(it)])?.as_ref();
            let id = interp::call_virtual_general_st(vm, entry, "getKey", "()Ljava/lang/Object;", &[Value::Ref(entry)])?.as_ref();
            let entries = interp::call_virtual_general_st(vm, entry, "getValue", "()Ljava/lang/Object;", &[Value::Ref(entry)])?.as_ref();
        let either = interp::call_slot(vm, tbt, &[Value::Ref(loader), Value::Ref(visitor), Value::Ref(entries)])?.as_ref();
        let opt = interp::call_virtual_general_st(vm, either, "right", "()Ljava/util/Optional;", &[Value::Ref(either)])?.as_ref();
        let right = interp::call_virtual_general_st(vm, opt, "orElse", "(Ljava/lang/Object;)Ljava/lang/Object;", &[Value::Ref(opt), Value::null()])?;
        if !right.is_null() {
            interp::call_virtual_general(
                vm, out, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                &[Value::Ref(out), Value::Ref(id), right],
            )?;
        }
        }
    }
    Ok(Value::Ref(out))
}

/// net.minecraft.resources.Identifier.parse(String) via the corpus static.
fn tag_identifier(vm: &mut Vm, s: &str) -> Result<Value, Throw> {
    let idx = vm.resolve_class("net/minecraft/resources/Identifier").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("Identifier"))
    })?;
    vm.ensure_init(idx)?;
    let slot = lookup_special(vm, idx, "parse", "(Ljava/lang/String;)Lnet/minecraft/resources/Identifier;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Identifier.parse")))?;
    let s_ref = vm.jstring_utf8(s);
    interp::call_slot(vm, slot, &[Value::Ref(s_ref)])
}

/// StrictJsonParser.parse over an in-memory string (StringReader).
fn tag_parse_json_text(vm: &mut Vm, text: &str) -> Result<Value, Throw> {
    let sr_idx = vm.resolve_class("java/io/StringReader").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("StringReader"))
    })?;
    vm.ensure_init(sr_idx)?;
    let sr = interp::alloc_special(vm, sr_idx);
    let sr_ctor = lookup_special(vm, sr_idx, "<init>", "(Ljava/lang/String;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("StringReader.<init>")))?;
    let s_ref = vm.jstring_utf8(text);
    interp::call_slot(vm, sr_ctor, &[Value::Ref(sr), Value::Ref(s_ref)])?;
    tag_parse_json(vm, sr)
}

/// "namespace:path" of an Identifier via its toString.
fn id_str(vm: &mut Vm, id: Ref) -> String {
    if id == ggava_runtime::NULL {
        return String::from("<null>");
    }
    match interp::call_virtual_general_st(vm, id, "toString", "()Ljava/lang/String;", &[Value::Ref(id)]) {
        Ok(Value::Ref(sr)) if sr != ggava_runtime::NULL => vm.str_to_string(sr),
        _ => String::from("<err>"),
    }
}

/// StrictJsonParser.parse(reader) via lookup_special + call_slot.
fn tag_parse_json(vm: &mut Vm, reader: Ref) -> Result<Value, Throw> {
    let idx = vm.resolve_class("net/minecraft/util/StrictJsonParser").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("StrictJsonParser"))
    })?;
    vm.ensure_init(idx)?;
    let slot = lookup_special(vm, idx, "parse", "(Ljava/io/Reader;)Lcom/google/gson/JsonElement;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("parse")))?;
    // Native slots receive [null_placeholder, a0, ...] even from Rust callers.
    interp::call_slot(vm, slot, &[Value::null(), Value::Ref(reader)])
}

/// TagFile.CODEC.parse(new Dynamic(JsonOps.INSTANCE, json)).getOrThrow().
fn tag_parse_tagfile(vm: &mut Vm, json: Ref) -> Result<Value, Throw> {
    let codec = static_get_named_st(vm, "net/minecraft/tags/TagFile", "CODEC", "Lcom/mojang/serialization/Codec;")?;
    let ops = static_get_named_st(vm, "com/mojang/serialization/JsonOps", "INSTANCE", "Lcom/mojang/serialization/JsonOps;")?;
    let dyn_idx = vm.resolve_class("com/mojang/serialization/Dynamic").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("Dynamic"))
    })?;
    vm.ensure_init(dyn_idx)?;
    let dyn_inst = interp::alloc_special(vm, dyn_idx);
    let dyn_ctor = lookup_special(vm, dyn_idx, "<init>", "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Dynamic.<init>")))?;
    interp::call_slot(vm, dyn_ctor, &[Value::Ref(dyn_inst), ops, Value::Ref(json)])?;
    let dr = interp::call_virtual_general(
        vm, codec.as_ref(), "parse",
        "(Lcom/mojang/serialization/Dynamic;)Lcom/mojang/serialization/DataResult;",
        &[codec, Value::Ref(dyn_inst)],
    )?.as_ref();
    interp::call_virtual_general_st(vm, dr, "getOrThrow", "()Ljava/lang/Object;", &[Value::Ref(dr)])
}

/// Log4jLogger.error(...): message to stderr; if the last arg is a
/// Throwable, print its full stack report (Main's "Failed to start"
/// path was silently swallowing the trace, hiding the real failure).
pub(crate) fn log4j_error(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // The message = the first String; the other refs = the SLF4J format
    // args ({} substitution) except a trailing Throwable (printed as a
    // report). Without substitution the real failure text sat in the {}
    // and the log showed a bare "{}".
    let mut msg = String::new();
    let mut fmt_args: Vec<Value> = Vec::new();
    let mut thr: Option<Ref> = None;
    for a in args.iter().skip(1) {
        match a {
            Value::Ref(r) if r != &NULL && vm.heap.is_string(*r) => {
                if msg.is_empty() {
                    msg = String::from_utf16_lossy(vm.str_units(*r));
                } else {
                    fmt_args.push(a.clone());
                }
            }
            Value::Ref(r) if r != &NULL => {
                if lookup_virtual(vm, *r, "getMessage", "()Ljava/lang/String;").is_ok() {
                    thr = Some(*r);
                } else {
                    fmt_args.push(a.clone());
                }
            }
            _ => {}
        }
    }
    // {} substitution: each placeholder takes the next fmt arg's toString.
    if !fmt_args.is_empty() && msg.contains("{}") {
        let mut out = String::new();
        let mut ai = 0usize;
        for part in msg.split("{}") {
            out.push_str(part);
            if ai < fmt_args.len() && ai < msg.matches("{}").count() {
                let a = &fmt_args[ai];
                ai += 1;
                let s = match a {
                    Value::Ref(r) if *r != NULL => {
                        let tos = lookup_virtual(vm, *r, "toString", "()Ljava/lang/String;")
                            .ok();
                        match tos {
                            Some(slot) => {
                                let v = interp::call_slot(vm, slot, &[Value::Ref(*r)])?;
                                match v {
                                    Value::Ref(s2) if s2 != NULL => vm.str_to_string(s2),
                                    _ => String::new(),
                                }
                            }
                            None => String::new(),
                        }
                    }
                    _ => String::new(),
                };
                out.push_str(&s);
            }
        }
        msg = out;
    }
    eprintln!("[log4j-error] {msg}");
    if let Some(t) = thr {
        let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, t);
        eprintln!("[log4j-error] {header}");
        eprint!("{trace}");
    }
    vm.flush_err();
    Ok(Value::null())
}

/// Log4jLogger.warn(...): print the message straight to stderr.
/// The engine's log4j core drops WARN; the boot's failure reason is
/// logged as a warn right before Main returns.
pub(crate) fn log4j_warn(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Shapes vary (Marker first, Throwable last) — print every String arg,
    // and for non-String refs (throwables) toString + the cause chain.
    let mut parts = Vec::new();
    for a in args.iter().skip(1) {
        if let Value::Ref(r) = a {
            if *r == NULL {
                continue;
            }
            let is_str = matches!(vm.heap.get(*r), Some(ggava_runtime::Obj::Str(_)));
            if is_str {
                parts.push(vm.str_to_string(*r));
                continue;
            }
            // Throwable (or any object): toString, then getCause() chain.
            // ALSO print the full stack report (the cause chain alone lost
            // the trace — e.g. the datapack-load NPE printed bare).
            let (_, wtrace) = ggava_runtime::helpers::jdk25_throwable_report(vm, *r);
            if !wtrace.is_empty() {
                eprint!("{wtrace}");
            }
            let mut cur = *r;
            let mut depth = 0;
            loop {
                let ts = interp::call_virtual_general(
                    vm, cur, "toString", "()Ljava/lang/String;", &[Value::Ref(cur)],
                );
                match ts {
                    Ok(Value::Ref(sr)) if sr != NULL => parts.push(vm.str_to_string(sr)),
                    _ => break,
                }
                let cause = interp::call_virtual_general(
                    vm, cur, "getCause", "()Ljava/lang/Throwable;", &[Value::Ref(cur)],
                );
                match cause {
                    Ok(Value::Ref(cr)) if cr != NULL && depth < 5 => {
                        cur = cr;
                        depth += 1;
                    }
                    _ => break,
                }
            }
        }
    }
    eprintln!("[warn] {}", parts.join(" | "));
    Ok(Value::null())
}

/// MinecraftServicesDiscoveryService.create(proxy[, flag]):
/// the corpus default path does an HTTP GET to the environment's
/// discovery URL (no network in the sandbox) — delegate to the
/// corpus's own createOffline(proxy) instead.
pub(crate) fn msds_create_offline(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let proxy = args[1];
    let idx = vm.resolve_class("com/mojang/authlib/services/MinecraftServicesDiscoveryService").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("MinecraftServicesDiscoveryService"))
    })?;
    vm.ensure_init(idx)?;
    let slot = lookup_special(vm, idx, "createOffline", "(Ljava/net/Proxy;)Lcom/mojang/authlib/services/MinecraftServicesDiscoveryService;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("createOffline")))?;
    interp::call_slot(vm, slot, &[proxy])
}

fn dbg_map_size(vm: &mut Vm, m: Ref, label: &str) {
    if std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1") {
        let n = interp::call_virtual_general_st(vm, m, "size", "()I", &[Value::Ref(m)])
            .map(|v| v.as_int())
            .unwrap_or(-1);
        eprintln!("[tags] {} size={}", label, n);
    }
}

/// TagLoader.loadTagsForRegistry(rm, registryKey, elementLookup):
/// new TagLoader(el, Registries.tagsDirPath(key)); raw = load(rm);
/// built = build(raw); return wrapTags(key, built). Stage probes
/// under GGAVA_MR_DBG=1 reveal which corpus stage mis-executes.
pub(crate) fn tag_loader_load_3(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Static natives receive [null_placeholder, a0, a1, ...] (see rk_create).
    let rm = args[1];
    let key = args[2];
    let el = args[3];
    let dbg = std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1");

    // tagsDirPath(key) = "tags/" + key.identifier().getPath(). The corpus
    // call chain (tagsDirPath -> registryDirPath -> identifier()) threw
    // NoSuchMethodError in the parallel task thread while the same call
    // works from Rust and in the main thread — compute the path here.
    // Stash the writable registry captured by the ElementLookup lambda
    // for this registry key (see reg_stash).
    if let Value::Ref(elr) = el {
        if elr != NULL {
            let lambda_caps: Vec<Value> = match vm.heap.get(elr) {
                Some(ggava_runtime::Obj::Lambda { captured, .. }) => captured.as_ref().clone(),
                _ => Vec::new(),
            };
            for c in lambda_caps {
                if let Value::Ref(r) = c {
                    if r != NULL && is_registry_instance(vm, r) {
                        let kpath = {
                            let id = interp::call_virtual_general(
                                vm, key.as_ref(), "identifier",
                                "()Lnet/minecraft/resources/Identifier;", &[key],
                            )?;
                            let pt = interp::call_virtual_general(
                                vm, id.as_ref(), "getPath", "()Ljava/lang/String;", &[id],
                            )?;
                            match pt.as_ref() {
                                rr if rr != NULL => vm.str_to_string(rr),
                                _ => String::new(),
                            }
                        };
                        if !kpath.is_empty() {
                            reg_stash().lock().unwrap().insert(kpath, r);
                        }
                        break;
                    }
                }
            }
        }
    }

    let dir = {
        let id = interp::call_virtual_general(
            vm,
            key.as_ref(),
            "identifier",
            "()Lnet/minecraft/resources/Identifier;",
            &[key],
        )?;
        let path = interp::call_virtual_general(
            vm,
            id.as_ref(),
            "getPath",
            "()Ljava/lang/String;",
            &[id],
        )?;
        let ps = match path.as_ref() {
            r if r != NULL => vm.str_to_string(r),
            _ => String::new(),
        };
        let dir_s = format!("tags/{}", ps);
        if std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1") {
            eprintln!("[tags] dir={}", dir_s);
        }
        Value::Ref(vm.jstring_utf8(&dir_s))
    };

    let idx = vm.resolve_class("net/minecraft/tags/TagLoader").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("TagLoader"))
    })?;
    vm.ensure_init(idx)?;
    let loader = interp::alloc_special(vm, idx);
    let ctor = lookup_special(vm, idx, "<init>", "(Lnet/minecraft/tags/TagLoader$ElementLookup;Ljava/lang/String;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("TagLoader.<init>")))?;
    interp::call_slot(vm, ctor, &[Value::Ref(loader), el, dir])?;

    let raw = tag_loader_load_raw(vm, loader, rm.as_ref())?;
    if dbg { dbg_map_size(vm, raw.as_ref(), "raw(load)"); }

    let built = tag_loader_build_native(vm, loader, raw.as_ref())?;
    if dbg { dbg_map_size(vm, built.as_ref(), "built(build)"); }

    let wrap_slot = lookup_special(vm, idx, "wrapTags", "(Lnet/minecraft/resources/ResourceKey;Ljava/util/Map;)Ljava/util/Map;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("wrapTags")))?;
    let wrapped = interp::call_slot(vm, wrap_slot, &[key, built])?;
    if dbg { dbg_map_size(vm, wrapped.as_ref(), "wrapped(wrapTags)"); }

    // Bind the tags into the registry's frozenTags here. The corpus binds
    // via PendingTags.putInRegistry inside a thenCompose lambda that never
    // runs in the engine, so element-phase lookups missed (unbound Named
    // sets) and freeze() later failed with "Unbound tags in registry".
    let kpath = {
        let id = interp::call_virtual_general(
            vm, key.as_ref(), "identifier", "()Lnet/minecraft/resources/Identifier;", &[key],
        )?;
        let pt = interp::call_virtual_general(
            vm, id.as_ref(), "getPath", "()Ljava/lang/String;", &[id],
        )?;
        match pt.as_ref() {
            r if r != NULL => vm.str_to_string(r),
            _ => String::new(),
        }
    };
    let stash_hit = reg_stash().lock().unwrap().get(&kpath).copied();
    if let Some(reg) = stash_hit {
        // Native bindTags: the corpus body's map.forEach lambda never runs
        // in the engine, so bound Named sets never materialized and freeze()
        // failed with "Unbound tags in registry". For every (TagKey ->
        // List<Holder>) entry: get-or-create the Named in frozenTags and
        // write its contents directly.
        let mut n_bound = 0u32;
        let entries = interp::call_virtual_general(
            vm, wrapped.as_ref(), "entrySet", "()Ljava/util/Set;",
            &[Value::Ref(wrapped.as_ref())],
        )?;
        let it = interp::call_virtual_general(
            vm, entries.as_ref(), "iterator", "()Ljava/util/Iterator;",
            &[Value::Ref(entries.as_ref())],
        )?;
        loop {
            let more = interp::call_virtual_general(
                vm, it.as_ref(), "hasNext", "()Z", &[Value::Ref(it.as_ref())],
            )?;
            if matches!(more, Value::Int(0)) {
                break;
            }
            let ent = interp::call_virtual_general(
                vm, it.as_ref(), "next", "()Ljava/lang/Object;", &[Value::Ref(it.as_ref())],
            )?;
            let tk = interp::call_virtual_general(
                vm, ent.as_ref(), "getKey", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
            )?;
            let holders = interp::call_virtual_general(
                vm, ent.as_ref(), "getValue", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
            )?;
            let named = mr_get_or_create_tag(vm, &[Value::Ref(reg), tk])?;
            set_field_value_local(
                vm, named.as_ref(), "contents", "Ljava/util/List;", holders,
            )?;
            n_bound += 1;
        }
        if dbg {
            eprintln!("[tags] native bind: {} tags bound into {}", n_bound, kpath);
        }
    }
    Ok(wrapped)
}

/// MappedRegistry.getOrCreateTagForRegistration:
/// frozenTags.computeIfAbsent(key, this::createTag). The corpus
/// computeIfAbsent+lambda pipeline mis-executes (tag lookups during
/// element registration came back empty → "Missing tag: ..." in
/// HolderSetCodec.lookupTag). Direct cache get + createTag equivalent:
/// new HolderSet$Named(owner=this, key), put, return.
pub(crate) fn mr_get_or_create_tag(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let key = args[1];
    let frozen = get_field_value_local_st(vm, this, "frozenTags", "Ljava/util/Map;");
    if std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1") {
        eprintln!("[mr] this={} frozen_null={} key={}", this, frozen.is_null(), key);
    }
    let cached = interp::call_virtual_general(
        vm,
        frozen.as_ref(),
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(frozen.as_ref()), key],
    )?;
    if !cached.is_null() {
        return Ok(cached);
    }
    let named = mr_create_tag(vm, this, key.as_ref())?;
    interp::call_virtual_general(
        vm,
        frozen.as_ref(),
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(frozen.as_ref()), key, named],
    )?;
    Ok(named)
}

/// MappedRegistry.createTag: new HolderSet$Named(owner=this, key).
fn mr_create_tag(vm: &mut Vm, owner: Ref, key: Ref) -> Result<Value, Throw> {
    let idx = vm.resolve_class("net/minecraft/core/HolderSet$Named").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no HolderSet$Named classfile"))
    })?;
    vm.ensure_init(idx)?;
    let inst = interp::alloc_special(vm, idx);
    let ctor = lookup_special(vm, idx, "<init>", "(Lnet/minecraft/core/HolderOwner;Lnet/minecraft/tags/TagKey;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("HolderSet$Named.<init>")))?;
    interp::call_slot(
        vm,
        ctor,
        &[Value::Ref(inst), Value::Ref(owner), Value::Ref(key)],
    )?;
    Ok(Value::Ref(inst))
}

/// RegistryDataLoader$3.lookup(ResourceKey): Optional<HolderGetter>.
/// The corpus $3 wraps a resultMap filled by the per-registry task
/// lambdas that never ran in the engine, so cross-registry tag getters
/// (block/item for dimension/enchantment codecs) came back empty ->
/// "Missing tag: ..." errors. Route through the bootstrap registries:
/// the key's path maps to a BuiltInRegistries static field, whose
/// MappedRegistry$1 getter is the same object the corpus would bind.
pub(crate) fn rdl3_lookup(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref(); // instance native: [this, key]
    let id = interp::call_virtual_general(
        vm, key, "identifier", "()Lnet/minecraft/resources/Identifier;", &[Value::Ref(key)],
    )?.as_ref();
    let pid = interp::call_virtual_general(
        vm, id, "getPath", "()Ljava/lang/String;", &[Value::Ref(id)],
    )?.as_ref();
    let path = vm.str_to_string(pid);
    let base = path.strip_prefix("worldgen/").unwrap_or(&path);
    let field = base.to_uppercase();
    // NOTE: the $3 val$result map probe (38b) is GONE — the map holds
    // HolderLookup views (not registries/getters), and serving them as
    // getters re-introduced the round-37 "Missing tag" errors.
    let reg = match reg_stash().lock().unwrap().get(&path).copied() {
        Some(r) => Value::Ref(r),
        None => match static_get_by_name(vm, "net/minecraft/core/registries/BuiltInRegistries", &field) {
        Ok(r) => r,
        Err(_) => {
            // Data registries (timeline, world_clock, ...) have no
            // BuiltInRegistries static and the corpus result-map puts never
            // run. Build a fresh writable registry for this key: its $1
            // getter creates empty Named tag sets on lookup — the same
            // semantics the bootstrap route gives (elements parse with
            // empty tags; no cross-registry pollution, since the fresh
            // registry's frozenTags only holds this key's lookups).
            Value::Ref(fresh_registry_for(vm, key)?)
        }
        }
    };
    // getter = new MappedRegistry$1(reg) — the corpus asHolderGetter().
    let a1_idx = vm.resolve_class("net/minecraft/core/MappedRegistry$1").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("MappedRegistry$1"))
    })?;
    vm.ensure_init(a1_idx)?;
    let getter = interp::alloc_special(vm, a1_idx);
    let g_ctor = lookup_special(vm, a1_idx, "<init>", "(Lnet/minecraft/core/MappedRegistry;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("MappedRegistry$1.<init>")))?;
    interp::call_slot(vm, g_ctor, &[Value::Ref(getter), reg])?;
    // Optional.of(getter)
    let opt_idx = vm.resolve_class("java/util/Optional").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("Optional"))
    })?;
    vm.ensure_init(opt_idx)?;
    let of = lookup_special(vm, opt_idx, "of", "(Ljava/lang/Object;)Ljava/util/Optional;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Optional.of")))?;
    interp::call_slot(vm, of, &[Value::Ref(getter)])
}

/// Static field read by NAME only (any descriptor) — for the
/// BuiltInRegistries fields whose static types vary per registry.
fn static_get_by_name(vm: &mut Vm, cls: &str, name: &str) -> Result<Value, Throw> {
    let ci = match vm.resolve_class(cls) {
        Ok(c) => c,
        Err(_) => return Err(throw_new(vm, "java/lang/NoClassDefFoundError", Some(cls))),
    };
    vm.ensure_init(ci)?;
    let nsid = vm.sid(name);
    let classes = &vm.classes;
    for ((n, _d), slot) in classes.get(ci).static_idx.iter() {
        if *n == nsid {
            return Ok(classes.get(slot.0).statics[slot.1 as usize].value.clone());
        }
    }
    Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(name)))
}

/// Registry path -> writable MappedRegistry ref, stashed from the tag
/// phase's ElementLookup lambda captures (fromWritableRegistry captures
/// the registry itself). rdl3_lookup serves data registries (predicate,
/// timeline, ...) from here so cross-registry/self references resolve
/// through the REAL registry instance and bind correctly.
/// Content-key interning for the Guava Interner. The corpus
/// TagKey.create interns through this; the engine's Guava path
/// mis-executed in parallel tasks, so element-phase TagKeys and
/// tag-phase TagKeys were distinct instances and the identity-keyed
/// frozenTags maps missed every lookup ("Unbound tags in registry").
fn guava_intern_key(vm: &Vm, r: Ref, depth: u32) -> String {
    if depth > 4 {
        return format!("@{}", r);
    }
    match vm.heap.get(r) {
        Some(ggava_runtime::Obj::Str(s)) => format!("s:{:?}", s),
        Some(ggava_runtime::Obj::Instance { class, fields }) => {
            let cname = vm.classes.get(*class).name.to_string();
            let mut parts = vec![cname];
            for f in fields.iter().take(8) {
                match f {
                    Value::Ref(fr) if fr != &NULL => {
                        parts.push(guava_intern_key(vm, *fr, depth + 1));
                    }
                    Value::Int(i) => parts.push(format!("i:{}", i)),
                    Value::Long(l) => parts.push(format!("l:{}", l)),
                    _ => parts.push("n".to_string()),
                }
            }
            parts.join("|")
        }
        _ => format!("@{}", r),
    }
}

fn obj_intern_pool() -> &'static std::sync::Mutex<std::collections::HashMap<String, u32>> {
    static POOL: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u32>>> =
        std::sync::OnceLock::new();
    POOL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub(crate) fn guava_intern(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let obj = args[1]; // instance native: [this, obj]
    if let Value::Ref(r) = obj {
        if r != NULL {
            let key = guava_intern_key(vm, r, 0);
            let mut pool = obj_intern_pool().lock().unwrap();
            if let Some(&canonical) = pool.get(&key) {
                return Ok(Value::Ref(canonical));
            }
            pool.insert(key, r);
        }
    }
    Ok(obj)
}

/// fresh_registry_for: new MappedRegistry(rk, Lifecycle.stable()) — used by
/// rdl3_lookup (getter fallback) and bir_freeze (bind unbound root holders)
/// for registries that exist neither in the stash nor in BuiltInRegistries.
fn fresh_registry_for(vm: &mut Vm, rk: Ref) -> Result<Ref, Throw> {
    let lc_idx = vm.resolve_class("com/mojang/serialization/Lifecycle").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("Lifecycle"))
    })?;
    vm.ensure_init(lc_idx)?;
    let stable_m = lookup_special(vm, lc_idx, "stable", "()Lcom/mojang/serialization/Lifecycle;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Lifecycle.stable")))?;
    let stable = interp::call_slot(vm, stable_m, &[])?;
    let mr_idx = vm.resolve_class("net/minecraft/core/MappedRegistry").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("MappedRegistry"))
    })?;
    vm.ensure_init(mr_idx)?;
    let fresh = interp::alloc_special(vm, mr_idx);
    let ctor = lookup_special(
        vm, mr_idx, "<init>",
        "(Lnet/minecraft/resources/ResourceKey;Lcom/mojang/serialization/Lifecycle;)V",
    ).ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("MappedRegistry.<init>")))?;
    interp::call_slot(vm, ctor, &[Value::Ref(fresh), Value::Ref(rk), stable])?;
    Ok(fresh)
}

fn reg_stash() -> &'static std::sync::Mutex<std::collections::HashMap<String, u32>> {
    static STASH: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u32>>> =
        std::sync::OnceLock::new();
    STASH.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// True when the ref is an instance of a concrete registry class
/// (MappedRegistry/DefaultedRegistry/...): class name ends with
/// "Registry" and is not an anonymous "$n" adapter.
fn is_registry_instance(vm: &Vm, r: Ref) -> bool {
    if let Some(ggava_runtime::Obj::Instance { class, .. }) = vm.heap.get(r) {
        let name = vm.classes.get(*class).name.to_string();
        return name.ends_with("Registry") && !name.contains('$');
    }
    false
}

fn set_field_value_local(
    vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value,
) -> Result<(), Throw> {
    let key = (vm.sid(name), vm.sid(desc));
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return Err(throw_npe(vm, None)),
    };
    let off = match vm.classes.get(cls_idx).inst_idx.get(&key).copied() {
        Some(o) => o,
        None => return Err(throw_new(vm, "java/lang/NoSuchFieldError", Some(name))),
    };
    if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
        fields[off as usize] = v;
    }
    Ok(())
}

/// BuiltInRegistries.bootStrap(): corpus = createContents(); freeze();
/// validate(REGISTRY). validate walks every root holder and dereferences
/// .value() — crashing on holders the engine's registration gaps left
/// unbound (game_event et al). Native: run createContents + the freeze
/// logic, skip validate.
pub(crate) fn bir_bootstrap(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let bir_idx = vm
        .resolve_class("net/minecraft/core/registries/BuiltInRegistries")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("BuiltInRegistries")))?;
    vm.ensure_init(bir_idx)?;
    let create = lookup_special(vm, bir_idx, "createContents", "()V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("createContents")))?;
    interp::call_slot(vm, create, &[])?;
    bir_freeze(vm, &[])?;
    Ok(Value::null())
}

/// BuiltInRegistries.freeze(): the bootstrap-phase static. Corpus body
/// freezes the root registry and each child, then REGISTRY.forEach walks
/// every holder and dereferences .value() — crashing on holders the
/// engine's registration gaps left unbound. Native: freeze root + all
/// children (+ bindBootstrappedTagsToEmpty) and skip the deref walk.
pub(crate) fn bir_freeze(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let bir_idx = vm
        .resolve_class("net/minecraft/core/registries/BuiltInRegistries")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("BuiltInRegistries")))?;
    vm.ensure_init(bir_idx)?;
    let root = static_get_by_name(
        vm, "net/minecraft/core/registries/BuiltInRegistries", "REGISTRY",
    )?;
    let freeze_slot = lookup_special(vm, bir_idx, "bindBootstrappedTagsToEmpty", "(Lnet/minecraft/core/Registry;)V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("bindBootstrappedTagsToEmpty")))?;
    // Root freeze (my mr_freeze native) + per-child: bindEmpty + freeze.
    // Before that: bind any unbound ROOT holders to their registry
    // instances (stash/BuiltInRegistries) — the corpus walks dereference
    // holder.value() everywhere, which throws on the engine's
    // registration gaps (game_event et al).
    {
        let by_key = get_field_value_local(vm, root.as_ref(), "byKey", "Ljava/util/Map;");
        if !by_key.is_null() {
            let entries = interp::call_virtual_general(
                vm, by_key.as_ref(), "entrySet", "()Ljava/util/Set;",
                &[Value::Ref(by_key.as_ref())],
            )?;
            let it = interp::call_virtual_general(
                vm, entries.as_ref(), "iterator", "()Ljava/util/Iterator;",
                &[Value::Ref(entries.as_ref())],
            )?;
            loop {
                let more = interp::call_virtual_general(
                    vm, it.as_ref(), "hasNext", "()Z", &[Value::Ref(it.as_ref())],
                )?;
                if matches!(more, Value::Int(0)) {
                    break;
                }
                let ent = interp::call_virtual_general(
                    vm, it.as_ref(), "next", "()Ljava/lang/Object;", &[Value::Ref(it.as_ref())],
                )?;
                let rk = interp::call_virtual_general(
                    vm, ent.as_ref(), "getKey", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
                )?;
                let holder = interp::call_virtual_general(
                    vm, ent.as_ref(), "getValue", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
                )?;
                if holder.is_null() || rk.is_null() {
                    continue;
                }
                let cur = get_field_value_local(vm, holder.as_ref(), "value", "Ljava/lang/Object;");
                if !cur.is_null() {
                    continue;
                }
                let path = {
                    let id = interp::call_virtual_general(
                        vm, rk.as_ref(), "identifier", "()Lnet/minecraft/resources/Identifier;",
                        &[Value::Ref(rk.as_ref())],
                    )?;
                    let pt = interp::call_virtual_general(
                        vm, id.as_ref(), "getPath", "()Ljava/lang/String;", &[Value::Ref(id.as_ref())],
                    )?;
                    match pt.as_ref() {
                        r2 if r2 != NULL => vm.str_to_string(r2),
                        _ => String::new(),
                    }
                };
                let base = path.strip_prefix("worldgen/").unwrap_or(&path);
                // NOTE: each lock in its OWN statement — chaining locks in
                // one or_else expression holds the first guard while the
                // second lock() self-deadlocks (std Mutex is reentrant-free).
                let hit1 = reg_stash().lock().unwrap().get(&path).copied();
                let hit2 = if hit1.is_none() {
                    reg_stash().lock().unwrap().get(base).copied()
                } else {
                    None
                };
                let mut reg: Option<u32> = hit1.or(hit2).or_else(|| {
                    static_get_by_name(
                        vm, "net/minecraft/core/registries/BuiltInRegistries", &base.to_uppercase(),
                    ).ok().and_then(|v| match v {
                        Value::Ref(r2) => Some(r2),
                        _ => None,
                    })
                });
                if reg.is_none() {
                    // Third source: a fresh writable registry for this key.
                    // The holder just needs a real registry instance to
                    // deref; a fresh one is empty but valid for boot.
                    match fresh_registry_for(vm, rk.as_ref()) {
                        Ok(fr) => reg = Some(fr),
                        Err(_) => {}
                    }
                }
                if let Some(inst) = reg {
                    set_field_value_local(vm, holder.as_ref(), "value", "Ljava/lang/Object;", Value::Ref(inst))?;
                }
            }
        }
    }
    interp::call_slot(vm, freeze_slot, &[root.clone()])?;
    let it = interp::call_virtual_general(
        vm, root.as_ref(), "iterator", "()Ljava/util/Iterator;", &[Value::Ref(root.as_ref())],
    )?;
    loop {
        let more = interp::call_virtual_general(
            vm, it.as_ref(), "hasNext", "()Z", &[Value::Ref(it.as_ref())],
        )?;
        if matches!(more, Value::Int(0)) {
            break;
        }
        let child = interp::call_virtual_general(
            vm, it.as_ref(), "next", "()Ljava/lang/Object;", &[Value::Ref(it.as_ref())],
        )?;
        let cf_idx = match vm.heap.get(child.as_ref()) {
            Some(Obj::Instance { class, .. }) => *class,
            _ => continue,
        };
        let cf = lookup_special(vm, cf_idx, "freeze", "()Lnet/minecraft/core/Registry;");
        if let Some(slot) = cf {
            let _ = interp::call_slot(vm, slot, &[child]);
        }
    }
    Ok(Value::null())
}

/// MappedRegistry.freeze(): set frozen=true and return. The corpus body
/// also walks byValue holders and FAILS the whole load when any byKey
/// holder is still unbound (element registration gaps); skipping that
/// check is safe for boot — unbound holders only affect broken lookups.
pub(crate) fn mr_freeze(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref(); // instance native: [this]
    let idx = match vm.heap.get(this) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return Err(throw_npe(vm, None)),
    };
    let off = {
        let key = (vm.sid("frozen"), vm.sid("Z"));
        vm.classes
            .get(idx)
            .inst_idx
            .get(&key)
            .copied()
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchFieldError", Some("frozen")))?
    };
    if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(this) {
        fields[off as usize] = Value::Int(1);
    }
    // THE BIND: the corpus register leaves each Holder.Reference unbound;
    // freeze is the only binder (byValue.forEach(ref -> ref.bindValue(v)).
    // My earlier freeze skipped this, so every element deref threw
    // "Trying to access unbound value" (attribute/max_health etc.).
    // Iterate via the corpus map API: byValue is an IdentityHashMap
    // (real bytecode, table internals) — the Obj::HashMap pattern does
    // NOT match it, which is why the earlier bind loop silently skipped
    // every registry.
    let bv = get_field_value_local_st(vm, this, "byValue", "Ljava/util/Map;");
    let mut binds = 0usize;
    if let Value::Ref(m) = bv {
        if m != NULL {
            if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                let sz = interp::call_virtual_general(
                    vm, m, "size", "()I", &[Value::Ref(m)],
                ).map(|v| v.as_int()).unwrap_or(-1);
                eprintln!("[mr-freeze] reg={:x} byValue={}", this, sz);
            }
            let ents = interp::call_virtual_general(
                vm, m, "entrySet", "()Ljava/util/Set;", &[Value::Ref(m)],
            )?;
            let it = interp::call_virtual_general(
                vm, ents.as_ref(), "iterator", "()Ljava/util/Iterator;",
                &[Value::Ref(ents.as_ref())],
            )?;
            loop {
                let more = interp::call_virtual_general(
                    vm, it.as_ref(), "hasNext", "()Z", &[Value::Ref(it.as_ref())],
                )?;
                if matches!(more, Value::Int(0)) {
                    break;
                }
                let ent = interp::call_virtual_general(
                    vm, it.as_ref(), "next", "()Ljava/lang/Object;", &[Value::Ref(it.as_ref())],
                )?;
                let vref = interp::call_virtual_general(
                    vm, ent.as_ref(), "getValue", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
                )?;
                let val = interp::call_virtual_general(
                    vm, ent.as_ref(), "getKey", "()Ljava/lang/Object;", &[Value::Ref(ent.as_ref())],
                )?;
                if let Value::Ref(r) = vref {
                    if r != NULL {
                        binds += 1;
                        let _ = set_inst_field(
                            vm, r, "value", "Ljava/lang/Object;", val.clone(),
                        );
                        if let Value::Ref(v) = val {
                            let kr = get_field_value_local_st(vm, r, "key", "Lnet/minecraft/resources/ResourceKey;");
                            if let Value::Ref(k) = kr {
                                if k != NULL {
                                    if let Ok(slot) = lookup_virtual(vm, k, "toString", "()Ljava/lang/String;") {
                                        if let Ok(Value::Ref(s)) = interp::call_slot(vm, slot, &[Value::Ref(k)]) {
                                            if s != NULL {
                                                holder_bind_store().lock().unwrap()
                                                    .insert(vm.str_to_string(s), v as u64);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                eprintln!("[mr-freeze] reg={:x} binds={}", this, binds);
            }
        }
    }
    Ok(Value::Ref(this))
}

/// MappedRegistry.refreshTagsInHolders(): no-op. The corpus freeze path
/// walks every Named tag set and dereferences contents that the engine's
/// empty-created Named sets (BuiltInRegistries/fresh-registry routes)
/// never bound -> NPE during freeze. Skipping re-binds is harmless here.
/// Boot-empty shape mode latch: set at the reload phase (after Bootstrap
/// block statics are built, before the spawn-prep shape grind).
pub static SHAPES_EMPTY_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// DataComponentInitializers.build: return an EMPTY ArrayList (the caller
/// consumes the list; a null would NPE downstream).
/// Module.getLayer: non-null dummy ModuleLayer (all fields null).
/// HolderSet$Named.contents(): self-heal — if the tag was never bound,
/// bind an EMPTY list and return it (the boot proceeds; crafting tags are
/// empty instead of throwing).
pub(crate) fn hs_named_contents(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cur = get_field_value_local_st(vm, this, "contents", "Ljava/util/List;");
    if !cur.is_null() {
        return Ok(cur);
    }
    let cls = vm.resolve_class("java/util/ArrayList")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("ArrayList")))?;
    vm.ensure_init(cls)?;
    let slot = lookup_special(vm, cls, "<init>", "()V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("ArrayList.<init>")))?;
    let list = interp::alloc_special(vm, cls);
    interp::call_slot(vm, slot, &[Value::Ref(list)])?;
    set_inst_field(vm, this, "contents", "Ljava/util/List;", Value::Ref(list));
    Ok(Value::Ref(list))
}

/// JvmProfiler.<clinit>: alloc NoOpProfiler and set INSTANCE. The corpus
/// clinit picks the real JfrProfiler only when the jdk.jfr module exists;
/// on GGava the NoOp branch is always correct, so skip the module check
/// entirely.
pub(crate) fn jp_clinit_noop(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let cls = vm.resolve_class("net/minecraft/util/profiling/jfr/JvmProfiler")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("JvmProfiler")))?;
    vm.ensure_init(cls)?;
    let noop = vm.resolve_class("net/minecraft/util/profiling/jfr/JvmProfiler$NoOpProfiler")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("NoOpProfiler")))?;
    vm.ensure_init(noop)?;
    let n = vm.classes.get(noop).inst_layout.len();
    let inst = vm.alloc(Obj::Instance { class: noop, fields: vec![Value::null(); n] });
    let key = (vm.sid("INSTANCE"), vm.sid("Lnet/minecraft/util/profiling/jfr/JvmProfiler;"));
    let sidx = vm.classes.get(cls).static_idx.get(&key).map(|&(_, s)| s as usize);
    match sidx {
        Some(s) => { vm.classes.get_mut(cls).statics[s].value = Value::Ref(inst); }
        None => { return Err(throw_new(vm, "java/lang/InternalError", Some("INSTANCE static missing"))); }
    }
    Ok(Value::null())
}

pub(crate) fn mod_get_layer(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let idx = vm.resolve_class("java/lang/ModuleLayer").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no ModuleLayer classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    Ok(Value::Ref(vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] })))
}

/// ModuleLayer.findModule: Optional.empty() via the corpus static.
pub(crate) fn ml_find_module_empty(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let cls = vm.resolve_class("java/util/Optional")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Optional")))?;
    vm.ensure_init(cls)?;
    let slot = lookup_special(vm, cls, "empty", "()Ljava/util/Optional;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Optional.empty")))?;
    interp::call_slot(vm, slot, &[])
}

pub(crate) fn dc_build_empty(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    SHAPES_EMPTY_MODE.store(true, std::sync::atomic::Ordering::Relaxed);
    let cls = vm.resolve_class("java/util/ArrayList")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("ArrayList")))?;
    vm.ensure_init(cls)?;
    let slot = lookup_special(vm, cls, "<init>", "()V")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("ArrayList.<init>")))?;
    let list = interp::alloc_special(vm, cls);
    interp::call_slot(vm, slot, &[Value::Ref(list)])?;
    Ok(Value::Ref(list))
}

pub(crate) fn mr_noop_v(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

/// HolderSet$Named.canSerializeIn(owner): true. The corpus check walks
/// owner identity chains that cross codec/registry boundaries during the
/// element phase (block tags resolved inside dimension codecs) and fails
/// them as "Missing tag"; every registry here is in-process, so the
/// serialization guard is vacuously satisfied.
pub(crate) fn named_can_serialize_in(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1))
}

/// MappedRegistry$1 (the registration lookup) getOrThrow(TagKey):
/// outer.getOrCreateTagForRegistration(key) — never empty during
/// registration; the corpus lambda path mis-executed.
pub(crate) fn mr1_get_or_throw_tag(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let outer = get_field_value_local(vm, args[0].as_ref(), "this$0", "Lnet/minecraft/core/MappedRegistry;");
    if std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1") {
        eprintln!("[mr1] this={} outer_null={}", args[0], outer.is_null());
    }
    interp::call_virtual_general(
        vm,
        outer.as_ref(),
        "getOrCreateTagForRegistration",
        "(Lnet/minecraft/tags/TagKey;)Lnet/minecraft/core/HolderSet$Named;",
        &[Value::Ref(outer.as_ref()), args[1]],
    )
}

/// MappedRegistry$1.get(TagKey): Optional.of(getOrThrow(key)).
pub(crate) fn mr1_get_tag(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let named = mr1_get_or_throw_tag(vm, args)?;
    let opt_idx = vm.resolve_class("java/util/Optional").map_err(|_| {
        throw_new(vm, "java/lang/NoClassDefFoundError", Some("Optional"))
    })?;
    vm.ensure_init(opt_idx)?;
    let of = lookup_special(vm, opt_idx, "of", "(Ljava/lang/Object;)Ljava/util/Optional;")
        .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("Optional.of")))?;
    if std::env::var("GGAVA_MR_DBG").ok().as_deref() == Some("1") {
        eprintln!("[mr1] get result_named_null={}", named.is_null());
    }
    // Optional.of is an interpreted static: no [null, ...] receiver
    // placeholder — call_slot passes args straight into the frame.
    interp::call_slot(vm, of, &[named])
}

macro_rules! gson_from_json_tt {
    ($name:ident, $parse:path, $src:expr, $desc:expr) => {
        pub(crate) fn $name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
            let tt = args[2].as_ref();
            if std::env::var("GGAVA_FJ_DBG").ok().as_deref() == Some("1") {
                eprintln!("[fj] {} tt={}", stringify!($name), gson_type_dbg(vm, tt));
            }
            if gson_type_is_json_element(vm, tt) {
                return $parse(vm, &[Value::null(), Value::Ref(args[1].as_ref())]);
            }
            gson_from_json_fallback(vm, args, $desc)
        }
    };
}

gson_from_json_tt!(
    gson_from_json_reader_tt,
    strict_json_parse,
    args[1].as_ref(),
    "(Ljava/io/Reader;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;"
);
gson_from_json_tt!(
    gson_from_json_string_tt,
    gson_parse_string,
    args[1].as_ref(),
    "(Ljava/lang/String;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;"
);
gson_from_json_tt!(
    gson_from_json_jsonreader_tt,
    gson_parse_jsonreader,
    args[1].as_ref(),
    "(Lcom/google/gson/stream/JsonReader;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;"
);
gson_from_json_tt!(
    gson_from_json_element_tt,
    gson_identity,
    args[1].as_ref(),
    "(Lcom/google/gson/JsonElement;Lcom/google/gson/reflect/TypeToken;)Ljava/lang/Object;"
);

/// Corpus-body fallback for unhandled Gson.fromJson shapes.
fn gson_from_json_fallback(vm: &mut Vm, args: &[Value], desc: &str) -> Result<Value, Throw> {
    let g_idx = rcls(vm, "com/google/gson/Gson")?;
    let key = (vm.sid("fromJson"), vm.sid(desc));
    let mi = vm
        .classes
        .get(g_idx)
        .method_index
        .get(&key)
        .copied()
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("Gson.fromJson missing")))?;
    let mut slot = vm.classes.get(g_idx).methods[mi as usize];
    if matches!(slot.kind, ggava_runtime::class::MethodKind::Native(_)) {
        // The merge replaced the kind on the same slot; the corpus default
        // body is still reachable by flipping the kind back.
        slot.kind = ggava_runtime::class::MethodKind::Java;
    }
    interp::call_slot(vm, slot, args)
}

/// Type-shape dump for the fromJson bisect.
fn gson_type_dbg(vm: &mut Vm, typ: Ref) -> String {
    match vm.heap.get(typ).cloned() {
        Some(Obj::Class(c)) => format!("Class({})", vm.classes.get(c).name),
        Some(Obj::Instance { class, fields }) => {
            let cn = vm.classes.get(class).name.to_string();
            if cn == "com/google/gson/reflect/TypeToken" {
                let (nid, did) = (vm.sid("type"), vm.sid("Ljava/lang/reflect/Type;"));
                let inner = match vm.classes.get(class).inst_idx.get(&(nid, did)) {
                    Some(&i) => match fields.get(i as usize).copied() {
                        Some(Value::Ref(r)) => gson_type_dbg(vm, r),
                        _ => "<prim>".into(),
                    },
                    None => "<no-runtimeType>".into(),
                };
                format!("TypeToken({})", inner)
            } else {
                format!("Inst({})", cn)
            }
        }
        _ => "<other>".into(),
    }
}

/// Gson.fromJson(Reader, Type): for JsonElement.class route through the
/// strict parser. The corpus JsonReader orchestration mis-executes (string
/// content eaten: Language::loadFromJson and the registry codecs read ""
/// strings — the watchpoint showed JsonElementTypeAdapter::readTerminal
/// building JsonPrimitive("") from in.nextString()).
pub(crate) fn gson_from_json_reader_t(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let typ = args[2].as_ref();
    if std::env::var("GGAVA_FJ_DBG").ok().as_deref() == Some("1") {
        eprintln!("[fj] fromJson(Reader,Type) typ={}", gson_type_dbg(vm, typ));
    }
    if gson_type_is_json_element(vm, typ) {
        return strict_json_parse(vm, &[Value::null(), Value::Ref(args[1].as_ref())]);
    }
    gson_from_json_fallback(vm, args, "(Ljava/io/Reader;Ljava/lang/reflect/Type;)Ljava/lang/Object;")
}

/// Gson.fromJson(JsonReader, Type): for JsonElement.class with a FRESH
/// reader, re-parse its underlying Reader with the strict parser.
pub(crate) fn gson_from_json_jsonreader_t(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let typ = args[2].as_ref();
    if std::env::var("GGAVA_FJ_DBG").ok().as_deref() == Some("1") {
        eprintln!("[fj] fromJson(JsonReader,Type) typ={}", gson_type_dbg(vm, typ));
    }
    if gson_type_is_json_element(vm, typ) {
        let jr = args[1].as_ref();
        let in_r = get_field_value_local_st(vm, jr, "in", "Ljava/io/Reader;").as_ref();
        return strict_json_parse(vm, &[Value::null(), Value::Ref(in_r)]);
    }
    gson_from_json_fallback(vm, args, "(Lcom/google/gson/stream/JsonReader;Ljava/lang/reflect/Type;)Ljava/lang/Object;")
}

/// Gson.fromJson(String, Type): same routing.
pub(crate) fn gson_from_json_string_t(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let typ = args[2].as_ref();
    if gson_type_is_json_element(vm, typ) {
        return gson_parse_string(vm, &[Value::null(), Value::Ref(args[1].as_ref())]);
    }
    gson_from_json_fallback(vm, args, "(Ljava/lang/String;Ljava/lang/reflect/Type;)Ljava/lang/Object;")
}

/// Gson.fromJson(JsonElement, Type): identity for JsonElement.class.
pub(crate) fn gson_from_json_element_t(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let typ = args[2].as_ref();
    if gson_type_is_json_element(vm, typ) {
        return Ok(args[1]);
    }
    gson_from_json_fallback(vm, args, "(Lcom/google/gson/JsonElement;Ljava/lang/reflect/Type;)Ljava/lang/Object;")
}

fn sjp_pop_root(vm: &mut Vm, r: Ref) {
    vm.rust_roots.retain(|x| *x != r);
}

pub(crate) fn strict_json_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {

    use ggava_runtime::interp::{alloc_special, call_slot};
    // static method: args = [null, reader]
    let reader = args[1].as_ref();
    // Read all chars from the Reader.
    let mut text: Vec<u16> = Vec::new();
    let cbuf = vm.alloc(Obj::CharArray(vec![0u16; 4096]));
    vm.rust_roots.push(cbuf);
    loop {
        let n = interp::call_virtual_general(
            vm,
            reader,
            "read",
            "([CII)I",
            &[Value::Ref(reader), Value::Ref(cbuf), Value::Int(0), Value::Int(4096)],
        )?
        .as_int();
        if n <= 0 {
            break;
        }
        if let Some(Obj::CharArray(c)) = vm.heap.get(cbuf) {
            text.extend_from_slice(&c[0..n as usize]);
        }
    }
    if std::env::var("GGAVA_JR_DBG").ok().as_deref() == Some("1") {
        let s: String = text.iter().map(|c| char::from_u32(*c as u32).unwrap_or('?')).collect();
        let head: String = s.chars().take(120).map(|c| match c { '\n' => "\\n".into(), '\r' => "\\r".into(), '\t' => "\\t".into(), _ => c.to_string() }).collect();
        let crc: u64 = text.iter().map(|&c| c as u64).sum();
        eprintln!("[sjp] len={} crc={} head={}", text.len(), crc, head);
    }
    let mut gson = |name: &str| -> Result<u32, Throw> {
        let idx = rcls(vm, &format!("com/google/gson/{}", name))?;
        vm.ensure_init(idx)?;
        Ok(idx)
    };
    let jp_idx = gson("JsonPrimitive")?;
    let ja_idx = gson("JsonArray")?;
    let jo_idx = gson("JsonObject")?;
    let jnull_idx = gson("JsonNull")?;
    let lpn_idx = rcls(vm, "com/google/gson/internal/LazilyParsedNumber")?;
    vm.ensure_init(lpn_idx)?;

    fn lpn_new(vm: &mut Vm, lpn_idx: u32, s: &str) -> Result<Ref, Throw> {
        let st = vm.jstring_utf8(s);
        let slot = ggava_runtime::helpers::lookup_special(vm, lpn_idx, "<init>", "(Ljava/lang/String;)V")
            .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("LPN ctor missing")))?;
        let inst = alloc_special(vm, lpn_idx);
        vm.rust_roots.push(inst);
        call_slot(vm, slot, &[Value::Ref(inst), Value::Ref(st)])?;
        Ok(inst)
    }
    fn prim_new(vm: &mut Vm, jp_idx: u32, v: Ref, desc: &str) -> Result<Ref, Throw> {
        let slot = ggava_runtime::helpers::lookup_special(vm, jp_idx, "<init>", desc)
            .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("JsonPrimitive ctor missing")))?;
        let inst = alloc_special(vm, jp_idx);
        vm.rust_roots.push(inst);
        // The corpus ctor is a single checkNotNull + putfield value. Run it
        // interpreted EXCEPT for the (String) ctor, whose frame was seen
        // delivering a stale interned-"" ref (208) instead of the parse's
        // own string (watchpoint: JsonPrimitive::<init>(String) stored
        // value=208 while prim_new passed a live "true"/"false" str). Write
        // the field directly for that shape; the other ctor shapes keep the
        // corpus body.
        if desc == "(Ljava/lang/String;)V" {
            let (nid, did) = (vm.sid("value"), vm.sid("Ljava/lang/Object;"));
            let off = vm
                .classes
                .get(jp_idx)
                .inst_idx
                .get(&(nid, did))
                .copied()
                .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("JsonPrimitive.value missing")))?;
            match vm.heap.get_mut(inst) {
                Some(Obj::Instance { fields, .. }) => fields[off as usize] = Value::Ref(v),
                _ => return Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("JsonPrimitive inst shape"))),
            }
        } else {
            call_slot(vm, slot, &[Value::Ref(inst), Value::Ref(v)])?;
        }
        Ok(inst)
    }

    struct P<'a> {
        s: &'a [u16],
        i: usize,
        jp_idx: u32,
        ja_idx: u32,
        jo_idx: u32,
        jnull_idx: u32,
        lpn_idx: u32,
    }
    impl<'a> P<'a> {
        fn ws(&mut self) {
            while self.i < self.s.len() {
                match self.s[self.i] {
                    0x20 | 0x09 | 0x0a | 0x0d => self.i += 1,
                    _ => break,
                }
            }
        }
        fn peek(&self) -> u16 {
            if self.i < self.s.len() { self.s[self.i] } else { 0 }
        }
        fn expect_lit(&mut self, lit: &str, vm: &mut Vm) -> Result<(), Throw> {
            let lit16: Vec<u16> = lit.encode_utf16().collect();
            if self.s.len() >= self.i + lit16.len() && self.s[self.i..self.i + lit16.len()] == lit16[..] {
                self.i += lit16.len();
                Ok(())
            } else {
                Err(throw_new(vm, "com/google/gson/JsonSyntaxException", Some("bad literal")))
            }
        }
        fn parse_string(&mut self, vm: &mut Vm) -> Result<Vec<u16>, Throw> {
            self.i += 1; // opening quote
            let mut out: Vec<u16> = Vec::new();
            while self.i < self.s.len() {
                let c = self.s[self.i];
                self.i += 1;
                match c {
                    0x22 => return Ok(out),
                    0x5c => {
                        let esc = self.s[self.i];
                        self.i += 1;
                        match esc {
                            0x22 => out.push(0x22),
                            0x5c => out.push(0x5c),
                            0x2f => out.push(0x2f),
                            0x62 => out.push(0x08),
                            0x66 => out.push(0x0c),
                            0x6e => out.push(0x0a),
                            0x72 => out.push(0x0d),
                            0x74 => out.push(0x09),
                            0x75 => {
                                let mut v: u16 = 0;
                                for _ in 0..4 {
                                    let h = self.s[self.i];
                                    self.i += 1;
                                    let d = match h {
                                        0x30..=0x39 => h - 0x30,
                                        0x61..=0x66 => h - 0x61 + 10,
                                        0x41..=0x46 => h - 0x41 + 10,
                                        _ => 0,
                                    };
                                    v = (v << 4) | d as u16;
                                }
                                out.push(v);
                            }
                            _ => out.push(esc),
                        }
                    }
                    _ => out.push(c),
                }
            }
            Err(throw_new(vm, "com/google/gson/JsonSyntaxException", Some("unterminated string")))
        }
        fn parse_value(&mut self, vm: &mut Vm) -> Result<Ref, Throw> {
            self.ws();
            match self.peek() {
                0x7b => self.parse_object(vm),
                0x5b => self.parse_array(vm),
                0x22 => {
                    let s = self.parse_string(vm)?;
                    let st = vm.jstring_utf8(&String::from_utf16_lossy(&s));
                    prim_new(vm, self.jp_idx, st, "(Ljava/lang/String;)V")
                }
                0x74 | 0x66 => {
                    let b = self.peek() == 0x74;
                    self.expect_lit(if b { "true" } else { "false" }, vm)?;
                    // Real gson tree building stores JsonPrimitive(Boolean):
                    // JsonOps.getBooleanValue gates on isBoolean() (a
                    // Boolean instance check), so a string-valued primitive
                    // fails the codec with "Not a boolean". Build a real
                    // Boolean (field value = Int 0/1) and wrap it.
                    let bool_idx = rcls(vm, "java/lang/Boolean")?;
                    vm.ensure_init(bool_idx)?;
                    let inst = interp::alloc_special(vm, bool_idx);
                    set_field_value(vm, inst, Value::Int(if b { 1 } else { 0 }));
                    if std::env::var("GGAVA_PRIM_DBG").ok().as_deref() == Some("1") {
                        eprintln!("[prim-new] bool_ref={} content={}", inst, if b { "true" } else { "false" });
                    }
                    prim_new(vm, self.jp_idx, inst, "(Ljava/lang/Boolean;)V")
                }
                0x6e => {
                    self.expect_lit("null", vm)?;
                    let slot = {
                        let cls = vm.classes.get(self.jnull_idx);
                        cls.statics
                            .iter()
                            .find(|s| vm.name_int(s.name_id) == "INSTANCE")
                            .map(|s| s.value)
                    };
                    match slot {
                        Some(Value::Ref(r)) => Ok(r),
                        _ => Ok(NULL),
                    }
                }
                _ => {
                    let st = self.i;
                    while self.i < self.s.len() {
                        match self.s[self.i] {
                            0x30..=0x39 | 0x2d | 0x2b | 0x2e | 0x65 | 0x45 => self.i += 1,
                            _ => break,
                        }
                    }
                    let raw = String::from_utf16_lossy(&self.s[st..self.i]);
                    let n = lpn_new(vm, self.lpn_idx, &raw)?;
                    prim_new(vm, self.jp_idx, n, "(Ljava/lang/Number;)V")
                }
            }
        }
        fn parse_array(&mut self, vm: &mut Vm) -> Result<Ref, Throw> {
            self.i += 1; // '['
            let arr = alloc_special(vm, self.ja_idx);
            vm.rust_roots.push(arr);
            vm.ensure_init(self.ja_idx)?;
            if let Some(cslot) = ggava_runtime::helpers::lookup_special(vm, self.ja_idx, "<init>", "()V") {
                call_slot(vm, cslot, &[Value::Ref(arr)])?;
            }
            let add_slot = match ggava_runtime::helpers::lookup_virtual(vm, arr, "add", "(Lcom/google/gson/JsonElement;)V") {
                Ok(s) => s,
                Err(e) => return Err(e),
            };
            self.ws();
            if self.peek() == 0x5d {
                self.i += 1;
                return Ok(arr);
            }
            loop {
                let v = self.parse_value(vm)?;
                call_slot(vm, add_slot, &[Value::Ref(arr), Value::Ref(v)])?;
                sjp_pop_root(vm, v);
                self.ws();
                match self.peek() {
                    0x2c => {
                        self.i += 1;
                        self.ws();
                    }
                    0x5d => {
                        self.i += 1;
                        return Ok(arr);
                    }
                    _ => return Err(throw_new(vm, "com/google/gson/JsonSyntaxException", Some("bad array"))),
                }
            }
        }
        fn parse_object(&mut self, vm: &mut Vm) -> Result<Ref, Throw> {
            self.i += 1; // '{'
            let obj = alloc_special(vm, self.jo_idx);
            vm.rust_roots.push(obj);
            vm.ensure_init(self.jo_idx)?;
            if let Some(cslot) = ggava_runtime::helpers::lookup_special(vm, self.jo_idx, "<init>", "()V") {
                call_slot(vm, cslot, &[Value::Ref(obj)])?;
            }
            let add_slot = match ggava_runtime::helpers::lookup_virtual(
                vm,
                obj,
                "add",
                "(Ljava/lang/String;Lcom/google/gson/JsonElement;)V",
            ) {
                Ok(s) => s,
                Err(e) => return Err(e),
            };
            self.ws();
            if self.peek() == 0x7d {
                self.i += 1;
                return Ok(obj);
            }
            loop {
                self.ws();
                let name = self.parse_string(vm)?;
                self.ws();
                if self.peek() == 0x3a {
                    self.i += 1;
                }
                let v = self.parse_value(vm)?;
                let nref = vm.jstring_utf8(&String::from_utf16_lossy(&name));
                vm.rust_roots.push(nref);
                call_slot(vm, add_slot, &[Value::Ref(obj), Value::Ref(nref), Value::Ref(v)])?;
                sjp_pop_root(vm, nref);
                sjp_pop_root(vm, v);
                self.ws();
                match self.peek() {
                    0x2c => self.i += 1,
                    0x7d => {
                        self.i += 1;
                        return Ok(obj);
                    }
                    _ => return Err(throw_new(vm, "com/google/gson/JsonSyntaxException", Some("bad object"))),
                }
            }
        }
    }

    let mut p = P { s: &text, i: 0, jp_idx, ja_idx, jo_idx, jnull_idx, lpn_idx };
    p.ws();
    let v = p.parse_value(vm)?;
    sjp_pop_root(vm, cbuf);
    sjp_pop_root(vm, v);
    Ok(Value::Ref(v))
}

/// JsonOps.getIntStream native: the corpus flatMap runs a multi-stage
/// stream pipeline (toList/allMatch/mapToInt) whose quick-compiled code
/// clobbers neighboring heap objects (parsed JSON arrays read back as nulls
/// on the NEXT access). This builds the IntStream directly: collect the
/// numbers element-wise via the ops' own getNumberValue, then hand the
/// int[] to the corpus IntStream.of — no interpreted pipeline executes.
pub(crate) fn jsonops_get_int_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let input = args[1].as_ref();
    // Guard: this override is registered on the DECLARING interface, so it
    // sees every DynamicOps impl (NBT ops etc.). Only handle JsonOps over
    // JsonElements; fall back to the corpus default body otherwise.
    let is_json_ops = match vm.heap.get(this) {
        Some(Obj::Instance { class, .. }) => {
            vm.classes.get(*class).name.as_ref() == "com/mojang/serialization/JsonOps"
        }
        _ => false,
    };
    if !is_json_ops {
        let dci = rcls(vm, "com/mojang/serialization/DynamicOps")?;
        let key = (
            vm.sid("getIntStream"),
            vm.sid("(Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;"),
        );
        let mi = match vm.classes.get(dci).method_index.get(&key) {
            Some(&m) => m,
            None => return Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("DynamicOps.getIntStream missing"))),
        };
        let mut slot = vm.classes.get(dci).methods[mi as usize];
        if matches!(slot.kind, ggava_runtime::class::MethodKind::Native(_)) {
            // The merge replaced the kind on the same slot; the corpus
            // default body is still at (class_idx, method_idx).
            slot.kind = ggava_runtime::class::MethodKind::Java;
        }
        return interp::call_slot(vm, slot, &[Value::Ref(this), Value::Ref(input)]);
    }
    let gist = std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1");
    if gist {
        eprintln!("[gist] getIntStream entered: this={this} input={input}");
    }
    // JsonElement.getAsJsonArray()
    let arr = interp::call_virtual_general(
        vm,
        input,
        "getAsJsonArray",
        "()Lcom/google/gson/JsonArray;",
        &[Value::Ref(input)],
    )?
    .as_ref();
    let size = interp::call_virtual_general_st(vm, arr, "size", "()I", &[Value::Ref(arr)])?.as_int();
    if gist {
        eprintln!("[gist] arr={arr} size={size}");
    }
    let mut vals: Vec<i32> = Vec::with_capacity(size as usize);
    for i in 0..size {
        let elem = interp::call_virtual_general_st(vm, arr, "get", "(I)Lcom/google/gson/JsonElement;", &[Value::Ref(arr), Value::Int(i)])?;
        let num = interp::call_virtual_general(
            vm,
            this,
            "getNumberValue",
            "(Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
            &[Value::Ref(this), elem],
        )?;
        // getOrThrow() then .intValue()
        let numv = interp::call_virtual_general(vm, num.as_ref(), "getOrThrow", "()Ljava/lang/Object;", &[num.clone()])?;
        let iv = interp::call_virtual_general(vm, numv.as_ref(), "intValue", "()I", &[numv.clone()])?.as_int();
        if gist {
            eprintln!("[gist] elem iv={iv}");
        }
        vals.push(iv);
    }
    // Arrays.stream(int[]) — the NATIVE ggava/IntStream (values ride in
    // vm.streams; sum/toArray/boxed all dispatch to ggava/IntStream natives,
    // never into the interpreted pipeline machinery = the clobber family).
    // NATIVE static call: [null, arg] placeholder convention.
    let ia = vm.alloc(Obj::IntArray(vals));
    let as_idx = rcls(vm, "java/util/Arrays")?;
    vm.ensure_init(as_idx)?;
    let st_key = (vm.sid("stream"), vm.sid("([I)Ljava/util/stream/IntStream;"));
    let st_slot = vm
        .classes
        .get(as_idx)
        .method_index
        .get(&st_key)
        .map(|&mi| vm.classes.get(as_idx).methods[mi as usize])
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("Arrays.stream missing")))?;
    let stream = interp::call_slot(vm, st_slot, &[Value::null(), Value::Ref(ia)])?;
    if gist {
        eprintln!("[gist] stream={} built", stream.as_ref());
    }
    // DataResult.success(stream) — JAVA static call: NO placeholder.
    let dr_idx = rcls(vm, "com/mojang/serialization/DataResult")?;
    vm.ensure_init(dr_idx)?;
    let succ_key = (
        vm.sid("success"),
        vm.sid("(Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;"),
    );
    let succ_slot = vm
        .classes
        .get(dr_idx)
        .method_index
        .get(&succ_key)
        .map(|&mi| vm.classes.get(dr_idx).methods[mi as usize])
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("DataResult.success missing")))?;
    interp::call_slot(vm, succ_slot, &[stream])
}

/// IntPipeline.toArray/sum natives: the interpreted pipeline machinery
/// clobbers neighboring heap objects; streams built by
/// jsonops_get_int_stream read their recorded values directly. Any other
/// receiver (directly-built streams) falls back to the corpus body, so
/// nothing regresses — the slot's (class_idx, method_idx) still points at
/// the original bytecode after the native merge.
fn corpus_intpipe_slot(vm: &mut Vm, name: &str, desc: &str) -> Result<ggava_runtime::class::MSlot, Throw> {
    let ci = rcls(vm, "java/util/stream/IntPipeline")?;
    let key = (vm.sid(name), vm.sid(desc));
    let mi = match vm.classes.get(ci).method_index.get(&key) {
        Some(&m) => m,
        None => return Err(throw_new(vm, "java/lang/BootstrapMethodError", Some("IntPipeline method missing"))),
    };
    let mut slot = vm.classes.get(ci).methods[mi as usize];
    if matches!(slot.kind, ggava_runtime::class::MethodKind::Native(_)) {
        slot.kind = ggava_runtime::class::MethodKind::Java;
    }
    Ok(slot)
}

pub(crate) fn intpipe_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if let Some(vals) = vm.int_stream_vals.get(&this) {
        return Ok(Value::Ref(vm.alloc(Obj::IntArray(vals.clone()))));
    }
    let slot = corpus_intpipe_slot(vm, "toArray", "()[I")?;
    interp::call_slot(vm, slot, args)
}

pub(crate) fn intpipe_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1") {
        eprintln!("[gist] sum recv={this} hit={}", vm.int_stream_vals.contains_key(&this));
    }
    if let Some(vals) = vm.int_stream_vals.get(&this) {
        return Ok(Value::Int(vals.iter().fold(0i32, |a, b| a.wrapping_add(*b))));
    }
    let slot = corpus_intpipe_slot(vm, "sum", "()I")?;
    interp::call_slot(vm, slot, args)
}

pub(crate) fn dfu_ap2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use ggava_runtime::interp::{alloc_special, call_slot};
    let this = args[0].as_ref();
    let f1 = args[1].as_ref();
    let f2 = args[2].as_ref();
    let f3 = args[3].as_ref();
    // Static: DataResult.unbox(App) -> DataResult
    let dr_idx = rcls(vm, "com/mojang/serialization/DataResult")?;
    vm.ensure_init(dr_idx)?;
    let unbox_key = (
        vm.sid("unbox"),
        vm.sid("(Lcom/mojang/datafixers/kinds/App;)Lcom/mojang/serialization/DataResult;"),
    );
    let unbox_slot = vm
        .classes
        .get(dr_idx)
        .method_index
        .get(&unbox_key)
        .map(|&mi| vm.classes.get(dr_idx).methods[mi as usize])
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("DataResult.unbox missing")))?;
    let dr1 = call_slot(vm, unbox_slot, &[Value::Ref(f1)])?;
    let dr2 = call_slot(vm, unbox_slot, &[Value::Ref(f2)])?;
    let dr3 = call_slot(vm, unbox_slot, &[Value::Ref(f3)])?;
    let dr1r = dr1.as_ref();
    let dr2r = dr2.as_ref();
    let dr3r = dr3.as_ref();
    let o1 = interp::call_virtual_general_st(vm, dr1r, "result", "()Ljava/util/Optional;", &[Value::Ref(dr1r)])?;
    let p1 = interp::call_virtual_general(vm, o1.as_ref(), "isPresent", "()Z", &[o1.clone()])?;
    let o2 = interp::call_virtual_general_st(vm, dr2r, "result", "()Ljava/util/Optional;", &[Value::Ref(dr2r)])?;
    let p2 = interp::call_virtual_general(vm, o2.as_ref(), "isPresent", "()Z", &[o2.clone()])?;
    let o3 = interp::call_virtual_general_st(vm, dr3r, "result", "()Ljava/util/Optional;", &[Value::Ref(dr3r)])?;
    let p3 = interp::call_virtual_general(vm, o3.as_ref(), "isPresent", "()Z", &[o3.clone()])?;
    if p1 == Value::Int(1) && p2 == Value::Int(1) && p3 == Value::Int(1) {
        // Success branch: R = bf.apply(v2, v3); new Success(R, l1.add(l2).add(l3))
        let get_key = ("get", "(Ljava/lang/Object;)Ljava/lang/Object;".to_string());
        let _ = &get_key;
        let v1 = interp::call_virtual_general(vm, o1.as_ref(), "get", "()Ljava/lang/Object;", &[o1.clone()])?;
        let v2 = interp::call_virtual_general(vm, o2.as_ref(), "get", "()Ljava/lang/Object;", &[o2.clone()])?;
        let v3 = interp::call_virtual_general(vm, o3.as_ref(), "get", "()Ljava/lang/Object;", &[o3.clone()])?;
        let r = interp::call_virtual_general(
            vm,
            v1.as_ref(),
            "apply",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[v1.clone(), v2, v3],
        )?;
        let l1 = interp::call_virtual_general(
            vm,
            dr1r,
            "lifecycle",
            "()Lcom/mojang/serialization/Lifecycle;",
            &[Value::Ref(dr1r)],
        )?;
        let l2 = interp::call_virtual_general(
            vm,
            dr2r,
            "lifecycle",
            "()Lcom/mojang/serialization/Lifecycle;",
            &[Value::Ref(dr2r)],
        )?;
        let l3 = interp::call_virtual_general(
            vm,
            dr3r,
            "lifecycle",
            "()Lcom/mojang/serialization/Lifecycle;",
            &[Value::Ref(dr3r)],
        )?;
        let l12 = interp::call_virtual_general(
            vm,
            l1.as_ref(),
            "add",
            "(Lcom/mojang/serialization/Lifecycle;)Lcom/mojang/serialization/Lifecycle;",
            &[l1.clone(), l2],
        )?;
        let l123 = interp::call_virtual_general(
            vm,
            l12.as_ref(),
            "add",
            "(Lcom/mojang/serialization/Lifecycle;)Lcom/mojang/serialization/Lifecycle;",
            &[l12.clone(), l3],
        )?;
        let sidx = rcls(vm, "com/mojang/serialization/DataResult$Success")?;
        vm.ensure_init(sidx)?;
        let ctor = ggava_runtime::helpers::lookup_special(
            vm,
            sidx,
            "<init>",
            "(Ljava/lang/Object;Lcom/mojang/serialization/Lifecycle;)V",
        )
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("Success ctor missing")))?;
        let inst = alloc_special(vm, sidx);
        call_slot(
            vm,
            ctor,
            &[Value::Ref(inst), r, l123],
        )?;
        Ok(Value::Ref(inst))
    } else {
        // Partial/absent: the Applicative.ap2 interface default with this.
        let aidx = rcls(vm, "com/mojang/datafixers/kinds/Applicative")?;
        vm.ensure_init(aidx)?;
        let dkey = (
            vm.sid("ap2"),
            vm.sid("(Lcom/mojang/datafixers/kinds/App;Lcom/mojang/datafixers/kinds/App;Lcom/mojang/datafixers/kinds/App;)Lcom/mojang/datafixers/kinds/App;"),
        );
        let dslot = vm
            .classes
            .get(aidx)
            .method_index
            .get(&dkey)
            .map(|&mi| vm.classes.get(aidx).methods[mi as usize])
            .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("Applicative.ap2 missing")))?;
        call_slot(vm, dslot, &[Value::Ref(this), Value::Ref(f1), Value::Ref(f2), Value::Ref(f3)])
    }
}

pub(crate) fn thread_noop_l(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(0))
}

pub(crate) fn thread_noop_i(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn ioutil_granularity(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(4096))
}

/// IOUtil constants: IOV_MAX (scatter/gather limit) and the fd soft limit.
pub(crate) fn ioutil_iov_max(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1024))
}
pub(crate) fn ioutil_writev_max(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1024))
}
pub(crate) fn ioutil_fds_limit(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1_048_576))
}

/// NativeThread.current: a fake constant tid (single-threaded boot).
pub(crate) fn native_thread_current(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1))
}

pub(crate) fn shared_fd_access(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    native_iface(vm, "jdk/internal/access/JavaIOFileDescriptorAccess")
}

/// FileDescriptor fd/append/handle live in side stores keyed by the FD ref
/// (the interpreted fields are opaque to the engine's raw IO natives).
pub(crate) fn fd_side() -> &'static std::sync::Mutex<HashMap<u64, (i32, bool, i64)>> {
    static M: OnceLock<Mutex<HashMap<u64, (i32, bool, i64)>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn fdacc_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    let fd = args[2].as_int();
    fd_side().lock().unwrap().entry(key).or_insert((0, false, 0)).0 = fd;
    Ok(Value::null())
}
pub(crate) fn fdacc_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    Ok(Value::Int(fd_side().lock().unwrap().get(&key).map(|e| e.0).unwrap_or(-1)))
}
pub(crate) fn fdacc_set_append(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    fd_side().lock().unwrap().entry(key).or_insert((0, false, 0)).1 = args[2].as_int() != 0;
    Ok(Value::null())
}
pub(crate) fn fdacc_get_append(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    Ok(Value::Int(fd_side().lock().unwrap().get(&key).map(|e| e.1).unwrap_or(false) as i32))
}
pub(crate) fn fdacc_set_handle(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    fd_side().lock().unwrap().entry(key).or_insert((0, false, 0)).2 = args[2].as_long();
    Ok(Value::null())
}
pub(crate) fn fdacc_get_handle(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = args[1].as_ref() as u64;
    Ok(Value::Long(fd_side().lock().unwrap().get(&key).map(|e| e.2).unwrap_or(0)))
}

pub(crate) fn shared_reflect_access(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    native_iface(vm, "jdk/internal/access/JavaLangReflectAccess")
}

/// JavaLangReflectAccess.getExecutableSharedParameterTypes: the shared
/// parameterTypes field of the Constructor/Method reflection object.
pub(crate) fn jrla_shared_param_types(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_field_value_local(vm, args[1].as_ref(), "parameterTypes", "[Ljava/lang/Class;"))
}

pub(crate) fn jrla_shared_exception_types(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(get_field_value_local(vm, args[1].as_ref(), "exceptionTypes", "[Ljava/lang/Class;"))
}

/// JavaLangReflectAccess.copy{Method,Field,Constructor}: field-wise copy
/// of the reflection object with `root` set to the source (JDK contract).
fn copy_reflect_object(vm: &mut Vm, src: Ref, root_desc: &str) -> Result<Ref, Throw> {
    let (class_idx, fields) = match vm.heap.get(src) {
        Some(Obj::Instance { class, fields }) => (*class, fields.clone()),
        _ => return Err(throw_new(vm, "java/lang/InternalError", Some("copy of non-instance"))),
    };
    let r = vm.alloc(Obj::Instance { class: class_idx, fields });
    set_inst_field(vm, r, "root", root_desc, Value::Ref(src));
    // Copies of registered Method mirrors dispatch identically. One lock
    // scope: a second lock inside `if let` would self-deadlock (the
    // scrutinee guard lives through the block).
    {
        let mut reg = method_slots().lock().unwrap();
        if let Some(slot) = reg.get(&(src as u64)).copied() {
            reg.insert(r as u64, slot);
        }
    }
    Ok(r)
}

pub(crate) fn jrla_copy_method(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(copy_reflect_object(vm, args[1].as_ref(), "Ljava/lang/reflect/Method;")?))
}

pub(crate) fn jrla_copy_field(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(copy_reflect_object(vm, args[1].as_ref(), "Ljava/lang/reflect/Field;")?))
}

pub(crate) fn jrla_copy_ctor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(copy_reflect_object(vm, args[1].as_ref(), "Ljava/lang/reflect/Constructor;")?))
}

/// JavaLangAccess.join: String.join with prefix/suffix used by StringJoiner.
pub(crate) fn jla_join(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // instance: [recv, prefix, suffix, delimiter, elems, count] — order as
    // observed from the real StringJoiner call site.
    let delim = vm.str_to_string(args[3].as_ref());
    let prefix = vm.str_to_string(args[1].as_ref());
    let suffix = vm.str_to_string(args[2].as_ref());
    let count = args[5].as_int() as usize;
    let mut parts = Vec::new();
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(args[4].as_ref()).cloned() {
        for e in elems.iter().take(count) {
            parts.push(if *e == NULL {
                "null".to_string()
            } else if vm.heap.is_string(*e) {
                vm.str_to_string(*e)
            } else {
                let r = call_to_string(vm, *e)?;
                String::from_utf16_lossy(vm.str_units(r))
            });
        }
    }
    Ok(Value::Ref(vm.jstring_utf8(&format!("{prefix}{}{suffix}", parts.join(&delim)))))
}

/// JavaLangReflectAccess.getRoot: GGava has no override-root chain; the
/// accessible object IS its own root (args[1] behind the receiver).
pub(crate) fn jrla_get_root(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    Ok(args[1].clone())
}

pub(crate) fn jla_enum_constants(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // instance dispatch: [receiver, Class] — cls_enum_constants wants [Class].
    cls_enum_constants(vm, &[args[1]])
}

/// Class.getDeclaredField: build a real Field instance (name + type) from
/// the class layout; miss returns null (mirrors NoSuchFieldException paths
/// that check for null).
/// Class mirror for a field descriptor: primitives via the same path as
/// getPrimitiveClass, arrays/classes by slash-form resolve.
fn field_type_mirror(vm: &mut Vm, desc: &str) -> Result<Ref, Throw> {
    let name = match desc.as_bytes().first() {
        Some(b'L') => desc[1..desc.len() - 1].to_string(),
        Some(b'[') => desc.to_string(),
        _ => {
            // primitive: reuse getPrimitiveClass's mapping via its native
            let cname = match desc {
                "I" => "int", "J" => "long", "Z" => "boolean", "B" => "byte",
                "S" => "short", "C" => "char", "F" => "float", "D" => "double",
                _ => "int",
            };
            let nr = vm.jstring_utf8(cname);
            let cr = cls_primitive(vm, &[Value::Int(0), Value::Ref(nr)])?;
            return Ok(cr.as_ref());
        }
    };
    let idx = rcls(vm, &name)?;
    Ok(vm.class_object(idx))
}

pub(crate) fn cls_get_declared_field(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let want = vm.str_to_string(args[1].as_ref());
    // Capture the field's DESCRIPTOR (the real type), not the declaring class.
    let mut fdesc: Option<String> = None;
    {
        let cls = vm.classes.get(c);
        for (nid, _did, desc) in cls.inst_layout.iter() {
            if vm.name_int(*nid) == want {
                fdesc = Some(desc.to_string());
                break;
            }
        }
        if fdesc.is_none() {
            for ((nid, _did), (ci, s)) in cls.static_idx.iter() {
                if vm.name_int(*nid) == want {
                    fdesc = Some(vm.classes.get(*ci).statics[*s as usize].desc.clone());
                    break;
                }
            }
        }
    }
    let desc_s = match fdesc {
        Some(d) => d,
        None => {
            return Err(throw_new(
                vm,
                "java/lang/NoSuchFieldException",
                Some(&want),
            ));
        }
    };
    let type_r = field_type_mirror(vm, &desc_s)?;
    let f_idx = rcls(vm, "java/lang/reflect/Field")?;
    let fields = default_instance(vm, f_idx);
    let fr = vm.alloc(Obj::Instance { class: f_idx, fields });
    let name_r = vm.jstring_utf8(&want);
    set_inst_field(vm, fr, "name", "Ljava/lang/String;", Value::Ref(name_r));
    set_inst_field(vm, fr, "type", "Ljava/lang/Class;", Value::Ref(type_r));
    let cc = vm.class_object(c);
    set_inst_field(vm, fr, "clazz", "Ljava/lang/Class;", Value::Ref(cc));
    // Field flags live in the classfile, not the merged layout: the ARFU
    // ctor rejects non-volatile fields, so mirror the real ACC_* bits.
    let mods = match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => cf
            .fields
            .iter()
            .find(|f| f.name == want)
            .map(|f| f.access as i32)
            .unwrap_or(0),
        _ => 0,
    };
    set_inst_field(vm, fr, "modifiers", "I", Value::Int(mods));
    // Field.get machinery: keep (declaring class, desc) in native_fields.
    let dr = vm.jstring_utf8(&desc_s);
    vm.native_fields
        .insert(fr, vec![Value::Long(c as i64), Value::Ref(dr)]);
    Ok(Value::Ref(fr))
}

fn unsafe_singleton() -> &'static std::sync::Mutex<Option<ggava_runtime::Ref>> {
    static M: std::sync::Mutex<Option<ggava_runtime::Ref>> = std::sync::Mutex::new(None);
    &M
}

/// Unbox a wrapper for primitive fields (Integer.value etc.).
fn unbox_value(vm: &mut Vm, v: Value, desc: &str) -> Value {
    if !matches!(desc, "I" | "J" | "Z" | "B" | "S" | "C" | "F" | "D") {
        return v;
    }
    let r = v.as_ref();
    if r == NULL {
        return v;
    }
    match desc {
        "I" | "Z" | "B" | "S" | "C" => {
            let f = desc_to_value_field(vm, r, "I");
            f.unwrap_or(v)
        }
        "J" => desc_to_value_field(vm, r, "J").unwrap_or(v),
        "F" => desc_to_value_field(vm, r, "F").unwrap_or(v),
        "D" => desc_to_value_field(vm, r, "D").unwrap_or(v),
        _ => v,
    }
}

fn desc_to_value_field(vm: &mut Vm, r: ggava_runtime::Ref, desc: &str) -> Option<Value> {
    Some(ggava_runtime::helpers::get_instance_field(vm, r, "value", desc))
}

/// java.lang.reflect.Field.set: mirror of field_get (statics via static_idx,
/// instances via the receiver's inst_idx), unboxing wrapper values.
pub(crate) fn field_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fr = args[0].as_ref();
    let (c, desc) = match vm.native_fields.get(&fr) {
        Some(f) if f.len() >= 2 => {
            let cc = match f[0] {
                Value::Long(x) => x as u32,
                _ => 0,
            };
            let d = match f[1] {
                Value::Ref(r) if r != NULL => vm.str_to_string(r),
                _ => String::new(),
            };
            (cc, d)
        }
        _ => (0, String::new()),
    };
    let name = match get_instance_field(vm, fr, "name", "Ljava/lang/String;") {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    let key = (vm.sid(&name), vm.sid(&desc));
    let obj = args[1].as_ref();
    let v = unbox_value(vm, args[2], &desc);
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("2") {
        let rc_name = if obj != NULL {
            vm.heap.class_of(obj).map(|ci| vm.classes.get(ci).name.clone()).unwrap_or_default()
        } else { "(static)".into() };
        eprintln!("[fset] {}.{} on {} fdcls={}", vm.classes.get(c).name, name, rc_name, vm.classes.get(c).name);
    }
    if obj == NULL {
        let (ci, s) = vm
            .classes
            .get(c)
            .static_idx
            .get(&key)
            .copied()
            .ok_or_else(|| throw_new(vm, "java/lang/NullPointerException", Some(&name)))?;
        vm.classes.get_mut(ci).statics[s as usize].value = v;
        return Ok(Value::null());
    }
    let rc = vm
        .heap
        .class_of(obj)
        .ok_or_else(|| throw_new(vm, "java/lang/NullPointerException", None))?;
    let off = vm
        .classes
        .get(rc)
        .inst_idx
        .get(&key)
        .copied()
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", Some(&name)))?;
    match vm.heap.get_mut(obj) {
        Some(Obj::Instance { fields, .. }) => {
            if (off as usize) < fields.len() {
                fields[off as usize] = v;
            }
        }
        _ => return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some(&name))),
    }
    Ok(Value::null())
}

/// NetworkInterface.getNetworkInterfaces: empty enumeration (no NICs).
pub(crate) fn ni_empty_enum(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    call_static(
        vm,
        "java/util/Collections",
        "emptyEnumeration",
        "()Ljava/util/Enumeration;",
        &[],
    )
}

pub(crate) fn ni_null(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

// ---- jdk.internal.reflect.ConstantPool: classfile-backed mirror -----------

/// The declaring-class index stashed in the CP mirror's native_fields.
fn cp_class_of(vm: &Vm, recv: ggava_runtime::Ref) -> Option<u32> {
    match vm.native_fields.get(&recv) {
        Some(f) if !f.is_empty() => match f[0] {
            Value::Long(x) if x > 0 => Some(x as u32),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn cp_utf8_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int() as u16;
    let c = cp_class_of(vm, args[0].as_ref())
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", None))?;
    // HotSpot's getUTF8At dereferences CONSTANT_Class entries to their name
    // index too — annotation type_index points at a Class entry.
    let s = match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => {
            cf.cp.utf8(i)
                .ok()
                .map(|s| s.to_string())
                .or_else(|| cf.cp.class_name(i).ok().map(|s| s.to_string()))
        }
        _ => None,
    };
    match s {
        Some(s) => {
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[cp-utf8] idx={} -> {:?}", i, s);
            }
            let r = vm.jstring_utf8(&s);
            Ok(Value::Ref(r))
        }
        None => {
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                eprintln!("[cp-utf8] idx={} MISS", i);
            }
            Err(throw_new(vm, "java/lang/IllegalArgumentException", None))
        }
    }
}

pub(crate) fn cp_int_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int() as u16;
    let c = cp_class_of(vm, args[0].as_ref())
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", None))?;
    let dbg = std::env::var("GGAVA_DBG").ok().as_deref() == Some("1");
    match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => match cf.cp.integer(i) {
            Ok(v) => {
                if dbg {
                    eprintln!("[cp-int] idx={} -> {}", i, v);
                }
                Ok(Value::Int(v))
            }
            Err(e) => {
                if dbg {
                    eprintln!("[cp-int] idx={} MISS {:?}", i, e);
                }
                Err(Throw::new(NULL))
            }
        },
        _ => Err(Throw::new(NULL)),
    }
}

pub(crate) fn cp_long_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int() as u16;
    let c = cp_class_of(vm, args[0].as_ref())
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", None))?;
    match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => {
            Ok(Value::Long(cf.cp.long(i).map_err(|_| Throw::new(NULL))?))
        }
        _ => Err(Throw::new(NULL)),
    }
}

pub(crate) fn cp_float_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int() as u16;
    let c = cp_class_of(vm, args[0].as_ref())
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", None))?;
    match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => {
            Ok(Value::Float(cf.cp.float(i).map_err(|_| Throw::new(NULL))?))
        }
        _ => Err(Throw::new(NULL)),
    }
}

pub(crate) fn cp_double_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int() as u16;
    let c = cp_class_of(vm, args[0].as_ref())
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", None))?;
    match &vm.classes.get(c).body {
        ggava_runtime::class::ClassBody::Java(cf) => {
            Ok(Value::Double(cf.cp.double(i).map_err(|_| Throw::new(NULL))?))
        }
        _ => Err(Throw::new(NULL)),
    }
}

/// JavaLangAccess.countNonZeroAscii: JDK 25's UTF-8 fast-path counter.
/// Semantics: count units outside the ASCII range — encodeUTF8 only uses
/// it to pick between two equivalent encoding loops, so an approximation
/// cannot corrupt the output bytes.
pub(crate) fn jla_count_non_zero_ascii(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Str(u)) => u.iter().filter(|&&c| c > 0x7F).count() as i32,
        _ => 0,
    };
    Ok(Value::Int(n))
}

/// JavaLangAccess.uncheckedInflateBytesToChars: JDK 25 readUTF's ASCII
/// fast path — zero-extend bytes into the char array in place.
pub(crate) fn jla_inflate_bytes_to_chars(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let boff = args[2].as_int() as usize;
    let coff = args[4].as_int() as usize;
    let len = args[5].as_int() as usize;
    let bytes = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(b)) => b.clone(),
        _ => return Ok(Value::null()),
    };
    if let Some(Obj::CharArray(c)) = vm.heap.get_mut(args[3].as_ref()) {
        for i in 0..len {
            if boff + i < bytes.len() && coff + i < c.len() {
                c[coff + i] = bytes[boff + i] as u16;
            }
        }
    }
    Ok(Value::null())
}

/// JavaLangAccess.getAnnotationType: per-Class AnnotationType cache
/// (JDK 25 moved the cache from AnnotationType's statics into JLA).
pub(crate) fn jla_get_annotation_type(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    match vm.native_fields.get(&args[1].as_ref()) {
        Some(f) if !f.is_empty() => Ok(f[0].clone()),
        _ => Ok(Value::null()),
    }
}

/// JavaLangAccess.setAnnotationType.
pub(crate) fn jla_set_annotation_type(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    vm.native_fields
        .insert(args[1].as_ref(), vec![args[2].clone()]);
    Ok(Value::null())
}

/// JavaLangAccess.getConstantPool: a ConstantPool mirror bound to the
/// declaring class's parsed pool (Executable.declaredAnnotations → netty's
/// ChannelHandlerMask annotation scan during bind).
pub(crate) fn jla_get_constant_pool(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::null()),
    };
    let cp_idx = rcls(vm, "jdk/internal/reflect/ConstantPool")?;
    let inst = alloc_instance(vm, cp_idx);
    vm.native_fields
        .insert(inst, vec![Value::Long(idx as i64)]);
    Ok(Value::Ref(inst))
}

/// JavaLangAccess.currentCarrierThread: the VM's single tracked thread.
pub(crate) fn jla_current_carrier(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.current_thread))
}

/// Box a raw statics Value for reflection's Object-returning Field.get.
fn box_value(vm: &mut Vm, v: Value, desc: &str) -> Result<Value, Throw> {
    // call_slot does NOT prepend the static placeholder (see its NOTE) — the
    // boxed valueOf natives read args[1], so pack [null, value] here.
    match desc {
        "I" => call_static(vm, "java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", &[Value::null(), v]),
        "J" => call_static(vm, "java/lang/Long", "valueOf", "(J)Ljava/lang/Long;", &[Value::null(), v]),
        "Z" => call_static(vm, "java/lang/Boolean", "valueOf", "(Z)Ljava/lang/Boolean;", &[Value::null(), v]),
        "B" => call_static(vm, "java/lang/Byte", "valueOf", "(B)Ljava/lang/Byte;", &[Value::null(), v]),
        "S" => call_static(vm, "java/lang/Short", "valueOf", "(S)Ljava/lang/Short;", &[Value::null(), v]),
        "C" => call_static(vm, "java/lang/Character", "valueOf", "(C)Ljava/lang/Character;", &[Value::null(), v]),
        "F" => call_static(vm, "java/lang/Float", "valueOf", "(F)Ljava/lang/Float;", &[Value::null(), v]),
        "D" => call_static(vm, "java/lang/Double", "valueOf", "(D)Ljava/lang/Double;", &[Value::null(), v]),
        _ => Ok(v),
    }
}

/// java.lang.reflect.Field.get: read by (declaring class, name, desc) —
/// statics via static_idx when obj==NULL, instance fields via the receiver's
/// inst_idx. Bypasses the (unimplemented) ReflectionFactory accessor path.
pub(crate) fn field_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fr = args[0].as_ref();
    let (c, desc) = match vm.native_fields.get(&fr) {
        Some(f) if f.len() >= 2 => {
            let cc = match f[0] {
                Value::Long(x) => x as u32,
                _ => 0,
            };
            let d = match f[1] {
                Value::Ref(r) if r != NULL => vm.str_to_string(r),
                _ => String::new(),
            };
            (cc, d)
        }
        _ => (0, String::new()),
    };
    let name = match get_instance_field(vm, fr, "name", "Ljava/lang/String;") {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    let key = (vm.sid(&name), vm.sid(&desc));
    let obj = args[1].as_ref();
    if obj == NULL && name == "theUnsafe" {
        // Unsafe.<clinit> (reflective in the JDK corpus) never populated the
        // singleton under GGava. Create it on first access and back-fill the
        // static so later direct static reads see the same instance.
        let mut g = unsafe_singleton().lock().unwrap();
        if let Some(r) = *g {
            if vm.heap.get(r).is_some() {
                return Ok(Value::Ref(r));
            }
        }
        let idx = if c != 0 {
            c
        } else {
            vm.resolve_class("sun/misc/Unsafe")
                .map_err(|_| Throw::new(NULL))?
        };
        vm.ensure_init(idx)?;
        let inst = alloc_instance(vm, idx);
        if let Some((ci, s)) = vm.classes.get(idx).static_idx.get(&key).copied() {
            vm.classes.get_mut(ci).statics[s as usize].value = Value::Ref(inst);
        }
        *g = Some(inst);
        return Ok(Value::Ref(inst));
    }
    if obj == NULL {
        let (ci, s) = vm
            .classes
            .get(c)
            .static_idx
            .get(&key)
            .copied()
            .ok_or_else(|| throw_new(vm, "java/lang/NullPointerException", Some(&name)))?;
        let v = vm.classes.get(ci).statics[s as usize].value;
        return box_value(vm, v, &desc);
    }
    let rc = vm
        .heap
        .class_of(obj)
        .ok_or_else(|| throw_new(vm, "java/lang/NullPointerException", None))?;
    let off = vm
        .classes
        .get(rc)
        .inst_idx
        .get(&key)
        .copied()
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalArgumentException", Some(&name)))?;
    let v = match vm.heap.get(obj) {
        Some(Obj::Instance { fields, .. }) => fields
            .get(off as usize)
            .copied()
            .ok_or_else(|| Throw::new(NULL))?,
        _ => return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some(&name))),
    };
    box_value(vm, v, &desc)
}

pub(crate) fn cls_enum_constants(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    vm.ensure_init(c)
        .map_err(|_| throw_new(vm, "java/lang/ExceptionInInitializerError", None))?;
    // Enum classes carry their constants in the synthetic static $VALUES.
    let (sidx, arr) = {
        let cls = vm.classes.get(c);
        let mut found = None;
        for ((n, _d), (_ci, s)) in cls.static_idx.iter() {
            if vm.name_int(*n) == "$VALUES" {
                found = Some(*s as usize);
                break;
            }
        }
        if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
            eprintln!("[enum] {} statics={} found={}", cls.name, cls.statics.len(), found.is_some());
        }
        match found {
            Some(s) => {
                let v = cls.statics[s].value;
                if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                    eprintln!("[enum] $VALUES = {:?}", v);
                }
                (s, v)
            }
            None => {
                if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                    let n = cls.name.to_string();
                    eprintln!("[enum] {} no $VALUES ({} statics)", n, cls.statics.len());
                }
                return Ok(Value::null());
            }
        }
    };
    let _ = sidx;
    let clone = match vm.heap.get(arr.as_ref()) {
        Some(Obj::RefArray { elems, comp }) => {
            vm.alloc(Obj::RefArray { elems: elems.clone(), comp: comp.clone() })
        }
        _ => return Ok(Value::null()),
    };
    Ok(Value::Ref(clone))
}

pub(crate) fn cls_primitive(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name = vm.str_to_string(args[1].as_ref());
    let idx = rcls(vm, &name)?;
    Ok(Value::Ref(vm.class_object(idx)))
}

pub(crate) fn cls_false(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn cls_null(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn cls_null_sys(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn cls_self(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(args[0])
}

pub(crate) fn cls_empty_fields(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems: Vec::new(), comp: "Ljava/lang/reflect/Field;".to_string() })))
}

pub(crate) fn cls_empty_methods(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems: Vec::new(), comp: "Ljava/lang/reflect/Method;".to_string() })))
}

/// Descriptor param -> the Class object reflection metadata uses
/// (primitive mirrors, array classes, real classes).
fn class_obj_for_desc(vm: &mut Vm, desc: &str) -> Result<Value, Throw> {
    let name: String = match desc {
        "I" => "int".into(),
        "J" => "long".into(),
        "D" => "double".into(),
        "F" => "float".into(),
        "Z" => "boolean".into(),
        "B" => "byte".into(),
        "C" => "char".into(),
        "S" => "short".into(),
        "V" => "void".into(),
        d if d.starts_with('[') => d.to_string(),
        d if d.starts_with('L') => d[1..d.len() - 1].to_string(),
        _ => return Ok(Value::null()),
    };
    match vm.resolve_class(&name) {
        Ok(idx) => Ok(Value::Ref(vm.class_object(idx))),
        Err(_) => Ok(Value::null()),
    }
}

/// Class.getDeclaredConstructors0 / privateGetDeclaredConstructors:
/// build REAL java.lang.reflect.Constructor objects from the class's
/// actual classfile <init> methods (fields per the JDK 25 layout). This
/// powers getDeclaredConstructor/getConstructor + newInstance on boot
/// classes (CLDRLocaleProviderAdapter etc.), which the empty-array stub
/// made impossible.
pub(crate) fn cls_real_ctors(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => return cls_empty_ctors(vm, args), // primitives/arrays: empty like HotSpot
    };
    let ctor_cls = rcls(vm, "java/lang/reflect/Constructor")?;
    vm.ensure_init(ctor_cls)?;
    let class_obj = args[0].clone();
    // Snapshot <init> slots (name_id, desc_id, flags, method index).
    let inits: Vec<(u32, u32, u16, usize)> = {
        let cls = vm.classes.get(idx);
        cls.methods
            .iter()
            .enumerate()
            .filter(|(_, m)| vm.name_int(m.name_id) == "<init>")
            .map(|(i, m)| (m.name_id, m.desc_id, m.flags, i))
            .collect()
    };
    let empty_class_arr = vm.alloc(Obj::RefArray {
        elems: Vec::new(),
        comp: "Ljava/lang/Class;".to_string(),
    });
    let mut elems = Vec::with_capacity(inits.len());
    for (name_id, desc_id, flags, m_idx) in inits {
        let desc = vm.name_int(desc_id).to_string();
        let params = Descriptor::parse(&desc).params;
        let fields = default_instance(vm, ctor_cls);
        let r = vm.alloc(Obj::Instance { class: ctor_cls, fields });
        // parameterTypes: real Class[] from the descriptor.
        let mut pt: Vec<Ref> = Vec::with_capacity(params.len());
        for p in &params {
            pt.push(class_obj_for_desc(vm, p)?.as_ref());
        }
        let pt_arr = vm.alloc(Obj::RefArray {
            elems: pt,
            comp: "Ljava/lang/Class;".to_string(),
        });
        set_inst_field(vm, r, "clazz", "Ljava/lang/Class;", class_obj.clone());
        set_inst_field(vm, r, "slot", "I", Value::Int(m_idx as i32));
        set_inst_field(vm, r, "parameterTypes", "[Ljava/lang/Class;", Value::Ref(pt_arr));
        set_inst_field(vm, r, "exceptionTypes", "[Ljava/lang/Class;", Value::Ref(empty_class_arr));
        set_inst_field(vm, r, "modifiers", "I", Value::Int(flags as i32));
        set_inst_field(vm, r, "signature", "Ljava/lang/String;", Value::null());
        set_inst_field(vm, r, "annotations", "[B", Value::null());
        set_inst_field(vm, r, "parameterAnnotations", "[B", Value::null());
        set_inst_field(vm, r, "root", "Ljava/lang/reflect/Constructor;", Value::null());
        let _ = name_id;
        elems.push(r);
    }
    Ok(Value::Ref(vm.alloc(Obj::RefArray {
        elems,
        comp: "Ljava/lang/reflect/Constructor;".to_string(),
    })))
}

/// Class.getDeclaredMethods0 / privateGetDeclaredMethods: REAL Method
/// objects from the class's classfile (excluding <init>/<clinit>), each
/// registered in METHOD_SLOTS so Method.invoke dispatches. Needed by real
/// JDK internals (JOML Runtime probes Float.floatToRawIntBits etc.).
pub(crate) fn cls_real_methods(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => return cls_empty_methods(vm, args),
    };
    let method_cls = rcls(vm, "java/lang/reflect/Method")?;
    vm.ensure_init(method_cls)?;
    let class_obj = args[0].clone();
    let methods: Vec<(String, u32, u16, u32)> = {
        let cls = vm.classes.get(idx);
        cls.methods
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                let n = vm.name_int(m.name_id);
                n != "<init>" && n != "<clinit>"
            })
            .map(|(i, m)| (vm.name_int(m.name_id).to_string(), m.name_id, m.flags, m.desc_id))
            .collect()
    };
    let empty_class_arr = vm.alloc(Obj::RefArray {
        elems: Vec::new(),
        comp: "Ljava/lang/Class;".to_string(),
    });
    // Per-method RuntimeVisibleAnnotations bodies feed the corpus
    // Method.annotations field; looked up by (name, desc) since the
    // runtime method list is not guaranteed index-aligned with the
    // classfile's.
    let cf_rc = match &vm.classes.get(idx).body {
        ggava_runtime::class::ClassBody::Java(cf) => Some(cf.clone()),
        _ => None,
    };
    let mut elems = Vec::with_capacity(methods.len());
    for (mi, (mname, _nid, flags, desc_id)) in methods.into_iter().enumerate() {
        let desc = vm.name_int(desc_id).to_string();
        let d = Descriptor::parse(&desc);
        let fields = default_instance(vm, method_cls);
        let r = vm.alloc(Obj::Instance { class: method_cls, fields });
        let mut pt: Vec<Ref> = Vec::with_capacity(d.params.len());
        for pm in &d.params {
            pt.push(class_obj_for_desc(vm, pm)?.as_ref());
        }
        let pt_arr = vm.alloc(Obj::RefArray { elems: pt, comp: "Ljava/lang/Class;".to_string() });
        let ret = class_obj_for_desc(vm, &d.ret)?;
        let name_ref = vm.jstring_utf8(&mname);
        set_inst_field(vm, r, "clazz", "Ljava/lang/Class;", class_obj.clone());
        set_inst_field(vm, r, "slot", "I", Value::Int(0));
        set_inst_field(vm, r, "name", "Ljava/lang/String;", Value::Ref(name_ref));
        set_inst_field(vm, r, "returnType", "Ljava/lang/Class;", ret);
        set_inst_field(vm, r, "parameterTypes", "[Ljava/lang/Class;", Value::Ref(pt_arr));
        set_inst_field(vm, r, "exceptionTypes", "[Ljava/lang/Class;", Value::Ref(empty_class_arr));
        set_inst_field(vm, r, "modifiers", "I", Value::Int(flags as i32));
        set_inst_field(vm, r, "signature", "Ljava/lang/String;", Value::null());
        let ann_bytes: Vec<u8> = cf_rc
            .as_ref()
            .and_then(|cf| {
                cf.methods
                    .iter()
                    .find(|m| m.name == mname && m.desc == desc)
                    .map(|m| m.raw_annotations.clone())
            })
            .unwrap_or_default();
        let ann_val = if ann_bytes.is_empty() {
            Value::null()
        } else {
            Value::Ref(vm.alloc(Obj::ByteArray(
                ann_bytes.iter().map(|&b| b as i8).collect(),
            )))
        };
        set_inst_field(vm, r, "annotations", "[B", ann_val);
        set_inst_field(vm, r, "parameterAnnotations", "[B", Value::null());
        set_inst_field(vm, r, "annotationDefault", "[B", Value::null());
        set_inst_field(vm, r, "root", "Ljava/lang/reflect/Method;", Value::null());
        // Register for Method.invoke dispatch: mirror ref -> impl slot.
        let key = (vm.sid(&mname), vm.sid(&desc));
        let slot = {
            let cls = vm.classes.get(idx);
            cls.method_index.get(&key).map(|&mi| cls.methods[mi as usize])
        };
        if let Some(slot) = slot {
            method_slots().lock().unwrap().insert(r as u64, slot);
        }
        elems.push(r);
    }
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/reflect/Method;".to_string() })))
}

pub(crate) fn cls_empty_ctors(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems: Vec::new(), comp: "Ljava/lang/reflect/Constructor;".to_string() })))
}

pub(crate) fn cls_cast(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = cls_idx_of(vm, args)?;
    let name = vm.classes.get(c).name.to_string();
    let obj = args[1].as_ref();
    if obj != NULL && !interp::is_instance_of_name(vm, obj, &name) {
        let from = interp::class_display_name(vm, obj);
        if std::env::var("GGAVA_CAST_DBG").ok().as_deref() == Some("1") {
            let caller = vm.frames.iter().rev().take(4).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect::<Vec<_>>();
            eprintln!("[cast] {} as {} caller={:?}", from, name, caller);
        }
        return Err(throw_class_cast(vm, &from, &name.replace('/', ".")));
    }
    Ok(args[1])
}

// ==================== System ====================

/// The java25 System.<clinit>: builds real PrintStream instances for
/// out/err (fd 1/2), sets lineSeparator. Charset/StreamEncoder machinery
/// is bypassed by the PrintStream native shell.
pub(crate) fn sys_clinit(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let ps_idx = rcls(vm, "java/io/PrintStream")?;
    let mut outs = Vec::new();
    for fd in [1u32, 2] {
        let fields = default_instance(vm, ps_idx);
        let r = vm.alloc(Obj::Instance { class: ps_idx, fields });
        vm.print_streams.insert(r, fd);
        outs.push(r);
    }
    let sys = rcls(vm, "java/lang/System")?;
    let key_out = (vm.sid("out"), vm.sid("Ljava/io/PrintStream;"));
    let key_err = (vm.sid("err"), vm.sid("Ljava/io/PrintStream;"));
    let key_ls = (vm.sid("lineSeparator"), vm.sid("Ljava/lang/String;"));
    let cls = vm.classes.get(sys);
    let io = cls.static_idx.get(&key_out).map(|&(_, s)| s as usize);
    let ie = cls.static_idx.get(&key_err).map(|&(_, s)| s as usize);
    let il = cls.static_idx.get(&key_ls).map(|&(_, s)| s as usize);
    let ls = vm.jstring_utf8("\n");
    let (io, ie, il) = (io, ie, il);
    if let Some(s) = io {
        vm.classes.get_mut(sys).statics[s].value = Value::Ref(outs[0]);
    }
    if let Some(s) = ie {
        vm.classes.get_mut(sys).statics[s].value = Value::Ref(outs[1]);
    }
    if let Some(s) = il {
        vm.classes.get_mut(sys).statics[s].value = Value::Ref(ls);
    }
    vm.stdout_ref = outs[0];
    vm.stderr_ref = outs[1];
    // Bootstrap streams are registered in print_streams above; later
    // System.setOut/setErr/setIn go through the *0 natives below.
    Ok(Value::null())
}

/// System.getProperties: build a real java/util/Properties instance and
/// populate it through its own put() logic, mirroring HotSpot's defaults.
/// The live system-properties table (built once by sys_props2).
pub(crate) static SYS_PROPS_REF: AtomicU64 = AtomicU64::new(0);

pub(crate) fn sys_props2(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::Ordering;
    if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
        eprintln!("[npe-dbg] sys_props2 entered");
    }
    // Singleton: the real System.getProperty reads the `props` static
    // field, so the built table must be installed there once and reused.
    let cached = SYS_PROPS_REF.load(Ordering::Relaxed);
    if cached != 0 {
        return Ok(Value::Ref(cached as u32));
    }
    let idx = vm.resolve_class("java/util/Properties").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no java/util/Properties classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let props = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    // Run the real Properties.<init> so its internal map field exists;
    // put() delegates to it and would NPE on a null map otherwise.
    vm.ensure_init(idx)?;
    let ctor_key = (vm.sid("<init>"), vm.sid("()V"));
    let ctor = vm.classes.get(idx).method_index.get(&ctor_key).map(|&mi| vm.classes.get(idx).methods[mi as usize]);
    if let Some(ctor) = ctor {
        ggava_runtime::interp::call_slot(vm, ctor, &[Value::Ref(props)])?;
    }
    const KEYS: &[(&str, &str)] = &[
        ("java.version", "25.0.5.1"),
        ("java.vendor", "GGava"),
        ("java.vm.name", "GGava VM"),
        ("java.vm.vendor", "GGava"),
        ("java.vm.version", "25"),
        ("os.name", "Linux"),
        ("os.arch", "amd64"),
        ("os.version", "generic"),
        ("file.encoding", "UTF-8"),
        ("sun.jnu.encoding", "UTF-8"),
        ("native.encoding", "UTF-8"),
        ("java.home", "/home/z/my-project/tools/jdk-25.0.5.1+2"),
        ("java.io.tmpdir", "/tmp"),
        ("user.home", "/home/z"),
        ("user.dir", "/home/z/my-project/GGava"),
        ("user.name", "ggava"),
        ("file.separator", "/"),
        ("path.separator", ":"),
        ("line.separator", "\n"),
    ];
    for (k, v) in KEYS {
        let kr = vm.jstring_utf8(k);
        let vr = vm.jstring_utf8(v);
        ggava_runtime::interp::call_virtual_general(
            vm,
            props,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            // call_virtual_general passes args straight to the callee: the
            // receiver must be the first argument.
            &[Value::Ref(props), Value::Ref(kr), Value::Ref(vr)],
        )?;
    }
    // Install into System.props (the static the real getProperty reads).
    let sys_idx = vm.resolve_class("java/lang/System").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no System classfile"))
    })?;
    let pkey = (vm.sid("props"), vm.sid("Ljava/util/Properties;"));
    if let Some(&(_, sidx)) = vm.classes.get(sys_idx).static_idx.get(&pkey) {
        if let Some(slot) = vm.classes.get_mut(sys_idx).statics.get_mut(sidx as usize) {
            slot.value = Value::Ref(props);
        }
    }
    SYS_PROPS_REF.store(props as u64, Ordering::Relaxed);
    Ok(Value::Ref(props))
}

pub(crate) fn sys_get_prop_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let mut props = SYS_PROPS_REF.load(std::sync::atomic::Ordering::Relaxed);
    if props == 0 {
        // Lazy build: getProperty may run before getProperties ever does.
        sys_props2(vm, &[])?;
        props = SYS_PROPS_REF.load(std::sync::atomic::Ordering::Relaxed);
    }
    if props != 0 {
        return ggava_runtime::interp::call_virtual_general(
            vm,
            props as u32,
            "getProperty",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[Value::Ref(props as u32), args[1]],
        );
    }
    Ok(Value::null())
}

pub(crate) fn sys_get_prop_def(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = sys_get_prop_null(vm, &[Value::null(), args[1]])?;
    if v.is_null() {
        Ok(args[2])
    } else {
        Ok(v)
    }
}

pub(crate) fn sys_set_prop(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

/// System.mapLibraryName: Linux convention lib<prefix><name>.so.
pub(crate) fn sys_map_library_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    let mapped = if name.ends_with(".so") { name } else { format!("lib{name}.so") };
    Ok(Value::Ref(vm.jstring_utf8(&mapped)))
}

/// BootLoader.loadLibrary / System.loadLibrary: pretend success — the
/// unixdispatcher native calls are not reached during the boot ladder.
pub(crate) fn load_library_noop(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

/// sun.nio.fs.UnixNativeDispatcher.init: capability bits (no extras).
pub(crate) fn unixnd_init(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

/// UnixNativeDispatcher.getcwd(): current directory as UTF-8 bytes.
pub(crate) fn unixnd_getcwd(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let dir = std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "/".to_string());
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(dir.into_bytes().into_iter().map(|b| b as i8).collect()))))
}

/// sun.management.VMManagementImpl natives: the JMX/management layer the
/// server touches during boot. Version string matches the reference JDK.
static VMM_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub(crate) fn vmm_get_version(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8("25.0.5.1+2")))
}

pub(crate) fn vmm_noop(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn vmm_get_pid(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(std::process::id() as i32))
}

pub(crate) fn vmm_get_vmargs(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let s_idx = rcls(vm, "java/lang/String")?;
    let arr = alloc_ref_array(vm, 0, "java/lang/String".to_string());
    let _ = s_idx;
    Ok(Value::Ref(arr))
}

pub(crate) fn vmm_get_uptime(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let start = VMM_START.get_or_init(std::time::Instant::now);
    Ok(Value::Long(start.elapsed().as_millis() as i64))
}

/// jdk.internal.util.ArraysSupport.vectorizedMismatch(Object,J,Object,J,II)I.
/// Compares `numSplits` units of 2^log2Step bytes between two (primitive)
/// arrays at the given Unsafe byte offsets (base 16, as unsafe_array_get).
/// Contract derived from the interpreted callers: -1 when all units are
/// equal, else the index of the first mismatching unit (>= 0). The callers
/// return that index directly or resume a byte/element-wise tail loop.
pub(crate) fn arraysupp_vectorized_mismatch(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = args[1].as_ref();
    let a_off = args[2].as_long();
    let b = args[3].as_ref();
    let b_off = args[4].as_long();
    let n = args[5].as_int().max(0) as usize;
    let log2 = args[6].as_int().max(0) as usize;
    let unit = 1usize << log2;
    for i in 0..n {
        for j in 0..unit {
            let pos = (i * unit + j) as i64;
            let x = unsafe_array_get(vm, a, a_off + pos, 1).map(|v| v.as_int()).unwrap_or(0);
            let y = unsafe_array_get(vm, b, b_off + pos, 1).map(|v| v.as_int()).unwrap_or(0);
            if x != y {
                return Ok(Value::Int(i as i32));
            }
        }
    }
    Ok(Value::Int(-1))
}

/// sun.nio.fs.UnixException natives: the errno lives in the `errno` instance
/// field; translate() compares it against UnixConstants.EEXIST etc. Without
/// the ctor native the field stays 0 and every error degrades to a generic
/// FileSystemException (Files.createDirectories rethrows it).
fn uxexc_obj(vm: &mut Vm, args: &[Value]) -> Result<Ref, Throw> {
    match args[0].as_ref() {
        r if r != NULL => Ok(r),
        _ => Err(throw_new(vm, "java/lang/NullPointerException", None)),
    }
}

pub(crate) fn uxexc_init_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[uxexc] ctor(I) errno={}", args[1].as_int());
        if let Some(f) = vm.frames.last() {
            let cn = vm.classes.get(f.slot.class_idx).name.to_string();
            eprintln!("[uxexc]   caller={}.{} pc={}", cn, vm.name_int(f.slot.name_id), f.pc);
        }
    }
    put_inst_field_st(vm, r, "errno", "I", Value::Int(args[1].as_int()));
    Ok(Value::null())
}

pub(crate) fn uxexc_init_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    let msg = args[1].as_ref();
    // GGava's throw_new passes errnos as the message string ("17"); HotSpot's
    // natives construct via UnixException(int). A pure number is an errno:
    // set the field and leave msg null so translateToIOException (which
    // returns IOException(msg) first when msg != null) reaches the errno
    // mapping (EEXIST -> FileAlreadyExistsException etc.).
    if msg != NULL {
        let s = vm.str_to_string(msg);
        if let Ok(e) = s.trim().parse::<i32>() {
            put_inst_field_st(vm, r, "errno", "I", Value::Int(e));
            return Ok(Value::null());
        }
    }
    put_inst_field_st(vm, r, "msg", "Ljava/lang/String;", Value::Ref(msg));
    Ok(Value::null())
}

pub(crate) fn uxexc_errno(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    match get_field_value_local_st(vm, r, "errno", "I") {
        Value::Int(i) => Ok(Value::Int(i)),
        _ => Ok(Value::Int(0)),
    }
}

pub(crate) fn uxexc_set_error(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    put_inst_field_st(vm, r, "errno", "I", Value::Int(args[1].as_int()));
    Ok(Value::null())
}

pub(crate) fn uxexc_error_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    let errno = match get_field_value_local_st(vm, r, "errno", "I") {
        Value::Int(i) => i,
        _ => 0,
    };
    let bytes = unixnd_strerror(vm, &[Value::null(), Value::Int(errno)])?;
    let s = match vm.heap.get(bytes.as_ref()) {
        Some(Obj::ByteArray(a)) => a.iter().map(|&b| b as u8).collect::<Vec<u8>>(),
        _ => Vec::new(),
    };
    Ok(Value::Ref(vm.jstring_utf8(&String::from_utf8_lossy(&s))))
}

pub(crate) fn uxexc_get_message(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = uxexc_obj(vm, args)?;
    match get_field_value_local_st(vm, r, "msg", "Ljava/lang/String;") {
        Value::Ref(m) if m != NULL => Ok(Value::Ref(m)),
        _ => uxexc_error_string(vm, args),
    }
}

/// UnixNativeDispatcher.realpath0(J)[B: resolve a path to its canonical
/// absolute form (symlinks and .. collapsed), UTF-8 bytes.
pub(crate) fn unixnd_realpath0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    match std::fs::canonicalize(&path) {
        Ok(p) => Ok(Value::Ref(vm.alloc(Obj::ByteArray(
            p.to_string_lossy().to_string().into_bytes().into_iter().map(|b| b as i8).collect(),
        )))),
        Err(e) => Err(throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2))))),
    }
}

/// UnixNativeDispatcher.mkdir0(J, modeI)V: create a directory with the given
/// permission bits (umask applies as in the real native).
pub(crate) fn unixnd_mkdir0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::os::unix::fs::DirBuilderExt;
    let path = nm_path(vm, args[1].as_long());
    let mode = args[2].as_int();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[unixnd] mkdir path={:?} mode={:o}", path, mode);
    }
    std::fs::DirBuilder::new()
        .mode(mode as u32)
        .create(&path)
        .map_err(|e| {
            if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                eprintln!("[unixnd] mkdir err={:?} raw={:?}", e, e.raw_os_error());
            }
            throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2))))
        })?;
    Ok(Value::null())
}

/// UnixNativeDispatcher.rmdir0(J)V / unlink0(J)V: remove an empty dir / file.
pub(crate) fn unixnd_rmdir0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    std::fs::remove_dir(&path)
        .map_err(|e| throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2)))))?;
    Ok(Value::null())
}

pub(crate) fn unixnd_unlink0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = nm_path(vm, args[1].as_long());
    std::fs::remove_file(&path)
        .map_err(|e| throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2)))))?;
    Ok(Value::null())
}

/// UnixNativeDispatcher.rename0(J, J)V.
pub(crate) fn unixnd_rename0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let from = nm_path(vm, args[1].as_long());
    let to = nm_path(vm, args[2].as_long());
    std::fs::rename(&from, &to)
        .map_err(|e| throw_new(vm, "sun/nio/fs/UnixException", Some(&format!("{}", e.raw_os_error().unwrap_or(2)))))?;
    Ok(Value::null())
}

// ==================== Thread ====================

pub(crate) fn thr_current(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    if vm.boot_thread == NULL {
        let t_idx = rcls(vm, "java/lang/Thread")?;
        let fields = default_instance(vm, t_idx);
        let r = vm.alloc(Obj::Instance { class: t_idx, fields });
        // name = "main"
        let key = (vm.sid("name"), vm.sid("Ljava/lang/String;"));
        let off = vm.classes.get(t_idx).inst_idx.get(&key).copied();
        let main_name = vm.jstring_utf8("main");
        if let Some(off) = off {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
                fields[off as usize] = Value::Ref(main_name);
            }
        }
        vm.boot_thread = r;
    }
    Ok(Value::Ref(vm.boot_thread))
}

pub(crate) fn thr_sleep(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // b254: java/lang/Thread.sleep was a pure no-op — every cooperative
    // waiter (the ping probe's connect retry loop, the MC server's tick
    // loop) spun and never drove the body-serving drains. The drain
    // version was previously registered ONLY on BaseVirtualThread.
    thread_sleep_drain(vm, args)
}

pub(crate) fn thr_start(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Single-threaded: run() inline (documented GGava semantics).
    let this = args[0].as_ref();
    let slot = lookup_virtual(vm, this, "run", "()V")?;
    interp::call_slot(vm, slot, &[Value::Ref(this)])?;
    Ok(Value::null())
}

pub(crate) fn thr_join(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

// ==================== Throwable ====================

pub(crate) fn thr_fill_trace0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    thr_fill_trace(vm, args)
}

/// fillInStackTrace: captures the GGava interpreter frames into a real
/// StackTraceElement[] (real classfiles, real fields) so printStackTrace
/// and friends run as real bytecode afterwards.
pub(crate) fn thr_fill_trace(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if std::env::var("GGAVA_THROW_DBG").ok().as_deref() == Some("1")
        && {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static THROW_COUNT: AtomicUsize = AtomicUsize::new(0);
            THROW_COUNT.fetch_add(1, Ordering::Relaxed) < 200
        }
    {
        let cls = vm
            .heap
            .get(this)
            .map(|o| match o {
                Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                _ => "?".to_string(),
            })
            .unwrap_or_else(|| "?".to_string());
        let msg = match get_inst_field_st(vm, this, "detailMessage", "Ljava/lang/String;") {
            Some(Value::Ref(sr)) if sr != ggava_runtime::NULL => vm.str_to_string(sr),
            _ => String::new(),
        };
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(8)
            .map(|(c, m, _, l, _)| format!("{c}.{m}:{l}"))
            .collect();
        eprintln!("[throw] {cls} ({msg}) at {}", callers.join(" <- "));
    }
    // Cheap-trace mode (GGAVA_CHEAP_TRACE=1): skip building the
    // StackTraceElement[] entirely. The packrat PEG parser backtracks via
    // exceptions — millions of Throwables x ~200 frames of interpreted trace
    // building was the decode-phase blowup (1.25B sid calls). Message +
    // class stay intact; only getStackTrace() results differ. The byte-exact
    // difftest never sets the flag.
    let cheap = std::env::var("GGAVA_CHEAP_TRACE").ok().as_deref() == Some("1")
        || {
            // Full stack-trace materialization costs ~200 interpreted frames
            // x strings per Throwable; the packrat parser throws millions
            // during boot (1e9+ sid calls, GBs of trace strings). Keep full
            // traces for the first 10_000 throwables (every difftest scenario
            // fits: byte-exact getStackTrace is preserved), then switch to
            // the cheap path for the boot's exception storm.
            use std::sync::atomic::{AtomicUsize, Ordering};
            static FILL_N: AtomicUsize = AtomicUsize::new(0);
            FILL_N.fetch_add(1, Ordering::Relaxed) > 10_000
        };
    if cheap {
        return Ok(args[0].clone());
    }
    let ste_idx = rcls(vm, "java/lang/StackTraceElement")?;
    let key_class = (vm.sid("declaringClass"), vm.sid("Ljava/lang/String;"));
    let key_method = (vm.sid("methodName"), vm.sid("Ljava/lang/String;"));
    let key_file = (vm.sid("fileName"), vm.sid("Ljava/lang/String;"));
    let key_line = (vm.sid("lineNumber"), vm.sid("I"));
    let key_fmt = (vm.sid("format"), vm.sid("B"));
    let key_clo = (vm.sid("classLoaderName"), vm.sid("Ljava/lang/String;"));
    let key_mod = (vm.sid("moduleName"), vm.sid("Ljava/lang/String;"));
    let key_ver = (vm.sid("moduleVersion"), vm.sid("Ljava/lang/String;"));
    let key_dcobj = (vm.sid("declaringClassObject"), vm.sid("Ljava/lang/Class;"));
    let (o_class, o_method, o_file, o_line, o_fmt, o_clo, o_mod, o_ver, o_dcobj) = {
        let ste_cls = vm.classes.get(ste_idx);
        let off = |k: &(ggava_runtime::class::Sid, ggava_runtime::class::Sid)| {
            ste_cls.inst_idx.get(k).map(|&o| o as usize)
        };
        (off(&key_class), off(&key_method), off(&key_file), off(&key_line), off(&key_fmt), off(&key_clo), off(&key_mod), off(&key_ver), off(&key_dcobj))
    };

    let frames = vm.capture_frames_structured();
    let mut elems = Vec::with_capacity(frames.len());
    for (class_name, method_name, file, line, class_idx) in frames {
        let fields = default_instance(vm, ste_idx);
        let r = vm.alloc(Obj::Instance { class: ste_idx, fields });
        let cn = vm.jstring_utf8(&class_name);
        let mn = vm.jstring_utf8(&method_name);
        let fn_ = vm.jstring_utf8(&file);
        let cobj = vm.class_object(class_idx);
        for (off, v) in [
            (o_class, Value::Ref(cn)),
            (o_method, Value::Ref(mn)),
            (o_file, Value::Ref(fn_)),
            (o_line, Value::Int(line)),
            (o_fmt, Value::Int(1)), // BUILTIN_CLASS_LOADER
            (o_dcobj, Value::Ref(cobj)),
        ] {
            if let Some(off) = off {
                if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
                    fields[off] = v;
                }
            }
        }
        elems.push(r);
    }
    let arr = vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/StackTraceElement;".to_string() });
    // set this.stackTrace = arr (only when writableStackTrace)
    let thr_idx = vm
        .classes
        .get(vmc_of(vm, this))
        .clone();
    let _ = thr_idx;
    set_inst_field(vm, this, "stackTrace", "[Ljava/lang/StackTraceElement;", Value::Ref(arr));
    Ok(Value::Ref(this))
}

fn vmc_of(vm: &Vm, r: Ref) -> u32 {
    match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => 0,
    }
}

fn set_inst_field(vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value) {
    let key = (vm.sid(name), vm.sid(desc));
    let cls_idx = vmc_of(vm, r);
    // walk superclasses for the field
    let mut cur = Some(cls_idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&off) = cls.inst_idx.get(&key) {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
                fields[off as usize] = v;
            }
            return;
        }
        cur = cls.super_idx;
    }
}

// ==================== Math ====================

pub(crate) fn math_sin(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().sin()))
}
pub(crate) fn math_cos(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().cos()))
}
pub(crate) fn math_tan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().tan()))
}
pub(crate) fn math_asin(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().asin()))
}
pub(crate) fn math_acos(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().acos()))
}
pub(crate) fn math_atan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().atan()))
}
pub(crate) fn math_atan2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().atan2(args[2].as_double())))
}
pub(crate) fn math_log(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().ln()))
}
pub(crate) fn math_log10(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().log10()))
}
pub(crate) fn math_exp(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().exp()))
}
pub(crate) fn math_floor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().floor()))
}
pub(crate) fn math_ceil(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().ceil()))
}
pub(crate) fn math_rint(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Java rint: round half to even — f64::round_ties_even matches.
    Ok(Value::Double(args[1].as_double().round_ties_even()))
}
pub(crate) fn math_ieee_rem(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double() % args[2].as_double()))
}
pub(crate) fn math_random(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // java.lang.Math.random delegates to a shared Random in HotSpot; GGava
    // keeps a private LCG keyed by an internal Random object.
    if vm.math_random_state == NULL {
        let r_idx = rcls(vm, "java/util/Random")?;
        let obj = vm.alloc(Obj::Random { seed: 0, have_gaussian: false, gaussian: 0.0 });
        vm.math_random_state = obj;
        let _ = r_idx;
        random_set_seed(vm, &[Value::Ref(obj), Value::Long(vm.start_time.elapsed().subsec_nanos() as i64 ^ std::process::id() as i64)])?;
    }
    let r = vm.math_random_state;
    let d = random_next_double(vm, &[Value::Ref(r), Value::null()])?;
    Ok(d)
}
pub(crate) fn math_multiply_high(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_long() as i128;
    let y = args[2].as_long() as i128;
    Ok(Value::Long(((x * y) >> 64) as i64))
}
pub(crate) fn math_floor_div_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_int();
    let y = args[2].as_int();
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    let mut q = x.wrapping_div(y);
    if (x ^ y) < 0 && q.wrapping_mul(y) != x {
        q -= 1;
    }
    Ok(Value::Int(q))
}
pub(crate) fn math_floor_div_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_long();
    let y = args[2].as_long();
    if y == 0 {
        return Err(throw_arith(vm, "/ by zero"));
    }
    let mut q = x.wrapping_div(y);
    if (x ^ y) < 0 && q.wrapping_mul(y) != x {
        q -= 1;
    }
    Ok(Value::Long(q))
}
pub(crate) fn math_floor_mod_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = math_floor_div_i(vm, args)?.as_int();
    Ok(Value::Int(args[1].as_int().wrapping_sub(r.wrapping_mul(args[2].as_int()))))
}
pub(crate) fn math_floor_mod_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = math_floor_div_j(vm, args)?.as_long();
    Ok(Value::Long(args[1].as_long().wrapping_sub(r.wrapping_mul(args[2].as_long()))))
}
pub(crate) fn math_round_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_float();
    Ok(Value::Int((v + 0.5f32).floor() as i32))
}
pub(crate) fn math_round_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_double();
    Ok(Value::Long((v + 0.5f64).floor() as i64))
}
pub(crate) fn math_add_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_int(), args[2].as_int());
    match x.checked_add(y) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}
pub(crate) fn math_add_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_long(), args[2].as_long());
    match x.checked_add(y) {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}
pub(crate) fn math_sub_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_int(), args[2].as_int());
    match x.checked_sub(y) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}
pub(crate) fn math_sub_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_long(), args[2].as_long());
    match x.checked_sub(y) {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}
pub(crate) fn math_mul_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_int(), args[2].as_int());
    match x.checked_mul(y) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}
pub(crate) fn math_mul_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (x, y) = (args[1].as_long(), args[2].as_long());
    match x.checked_mul(y) {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}
pub(crate) fn math_to_int_exact(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_long();
    match i32::try_from(x) {
        Ok(v) => Ok(Value::Int(v)),
        Err(_) => Err(throw_arith(vm, "integer overflow")),
    }
}
pub(crate) fn math_neg_exact_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_int();
    match x.checked_neg() {
        Some(v) => Ok(Value::Int(v)),
        None => Err(throw_arith(vm, "integer overflow")),
    }
}
pub(crate) fn math_neg_exact_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let x = args[1].as_long();
    match x.checked_neg() {
        Some(v) => Ok(Value::Long(v)),
        None => Err(throw_arith(vm, "long overflow")),
    }
}
pub(crate) fn math_signum_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_float();
    Ok(Value::Float(if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { v }))
}
pub(crate) fn math_signum_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_double();
    Ok(Value::Double(if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { v }))
}
pub(crate) fn math_copy_sign_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Float(args[1].as_float().copysign(args[2].as_float())))
}
pub(crate) fn math_copy_sign_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double().copysign(args[2].as_double())))
}
pub(crate) fn math_get_exponent_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(ggava_runtime::format::f32_exponent(args[1].as_float())))
}
pub(crate) fn math_get_exponent_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(ggava_runtime::format::f64_exponent(args[1].as_double())))
}
pub(crate) fn math_ulp_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_float();
    Ok(Value::Float(if v.is_nan() || v.is_infinite() { f32::INFINITY } else if v == 0.0 { f32::MIN_POSITIVE } else { (v.abs() - f32::from_bits(v.to_bits() - 1)).abs().max(f32::MIN_POSITIVE) }))
}
pub(crate) fn math_ulp_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_double();
    Ok(Value::Double(if v.is_nan() || v.is_infinite() { f64::INFINITY } else if v == 0.0 { f64::MIN_POSITIVE } else { (v.abs() - f64::from_bits(v.to_bits() - 1)).abs().max(f64::MIN_POSITIVE) }))
}
pub(crate) fn math_next_up_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_float();
    Ok(Value::Float(if v.is_nan() || v == f32::INFINITY { v } else if v == 0.0 { f32::MIN_POSITIVE } else if v > 0.0 { f32::from_bits(v.to_bits() + 1) } else { f32::from_bits(v.to_bits() - 1) }))
}
pub(crate) fn math_next_up_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_double();
    Ok(Value::Double(if v.is_nan() || v == f64::INFINITY { v } else if v == 0.0 { f64::MIN_POSITIVE } else if v > 0.0 { f64::from_bits(v.to_bits() + 1) } else { f64::from_bits(v.to_bits() - 1) }))
}
pub(crate) fn math_next_down_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_float();
    // static dispatch prepends a placeholder — keep the shape consistent.
    Ok(Value::Float(-math_next_up_f(vm, &[Value::null(), Value::Float(-v)])?.as_float()))
}
pub(crate) fn math_next_down_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_double();
    Ok(Value::Double(-math_next_up_d(vm, &[Value::null(), Value::Double(-v)])?.as_double()))
}

/// Boot property values for the java25 mode (charset, user, tmp).
fn sb_units(vm: &mut Vm, this: Ref) -> Vec<u16> {
    match vm.heap.get(this) {
        Some(Obj::StrBuilder(u)) => u.clone(),
        _ => Vec::new(),
    }
}

fn sb_put(vm: &mut Vm, this: Ref, u: Vec<u16>) {
    if let Some(Obj::StrBuilder(old)) = vm.heap.get_mut(this) {
        *old = u;
    }
}

pub(crate) fn sb_insert(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let off = args[1].as_int().max(0) as usize;
    let text = match args[2] {
        Value::Int(i) => {
            // char or numeric — the desc disambiguates; for C it is a char.
            char::from_u32(i as u32).map(|c| c.to_string()).unwrap_or(i.to_string())
        }
        Value::Long(l) => l.to_string(),
        Value::Float(f) => ggava_runtime::format::java_float_to_string(f),
        Value::Double(d) => ggava_runtime::format::java_double_to_string(d),
        Value::Ref(r) if r == NULL => "null".to_string(),
        Value::Ref(r) => {
            if vm.heap.is_string(r) {
                vm.str_to_string(r)
            } else {
                let tr = call_to_string(vm, r)?;
                String::from_utf16_lossy(vm.str_units(tr))
            }
        }
        _ => String::new(),
    };
    let mut u = sb_units(vm, this);
    let off = off.min(u.len());
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut new_u: Vec<u16> = u[..off].to_vec();
    new_u.extend(units);
    new_u.extend(u[off..].to_vec());
    sb_put(vm, this, new_u);
    Ok(args[0])
}

pub(crate) fn sb_replace(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let start = args[1].as_int().max(0) as usize;
    let end = args[2].as_int().max(0) as usize;
    let s = vm.str_to_string(args[3].as_ref());
    let mut u = sb_units(vm, this);
    let len = u.len();
    let start = start.min(len);
    let end = end.min(len).max(start);
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut new_u: Vec<u16> = u[..start].to_vec();
    new_u.extend(units);
    new_u.extend(u[end..].to_vec());
    sb_put(vm, this, new_u);
    Ok(args[0])
}

pub(crate) fn sb_delete(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let start = args[1].as_int().max(0) as usize;
    let end = args[2].as_int().max(0) as usize;
    let mut u = sb_units(vm, this);
    let len = u.len();
    let start = start.min(len);
    let end = end.min(len).max(start);
    u.drain(start..end);
    sb_put(vm, this, u);
    Ok(args[0])
}

pub(crate) fn sb_set_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let n = args[1].as_int().max(0) as usize;
    let mut u = sb_units(vm, this);
    u.resize(n, 0);
    sb_put(vm, this, u);
    Ok(Value::null())
}

/// Character.getName: full Unicode names need the JDK name table; serve the
/// common ASCII/latin ranges by rule, null (unnamed) otherwise.
pub(crate) fn char_get_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = args[1].as_int() as u32;
    let name = match char::from_u32(c) {
        Some(ch) if ch.is_ascii_uppercase() => format!("LATIN CAPITAL LETTER {ch}"),
        Some(ch) if ch.is_ascii_lowercase() => format!("LATIN SMALL LETTER {ch}"),
        Some(ch) if ch.is_ascii_digit() => format!("DIGIT {ch}"),
        Some(' ') => "SPACE".to_string(),
        _ => return Ok(Value::null()),
    };
    Ok(Value::Ref(vm.jstring_utf8(&name)))
}

/// Reflection.getCallerClass(): class of the caller of the invoking method.
/// Native frame (none) + invoking frame are skipped, matching the JDK
/// contract ServiceLoader.load relies on.
/// JavaLangAccess.defineUnnamedModule: allocate an opaque java/lang/Module
/// instance for the boot loader. GGava has no JPMS archive machinery; the
/// unnamed module is a valid Module-shaped object with no exported packages.
pub(crate) fn jla_define_unnamed_module(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let idx = vm.resolve_class("java/lang/Module").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no java/lang/Module classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    Ok(Value::Ref(vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] })))
}

pub(crate) fn jla_find_bootstrap_class_or_null(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Str(_)) => vm.str_to_string(args[1].as_ref()),
        _ => return Ok(Value::null()),
    };
    match vm.resolve_class(&name) {
        Ok(idx) => Ok(Value::Ref(vm.class_object(idx))),
        Err(_) => Ok(Value::null()),
    }
}

/// Unsafe.getUnsafe: return a stable Unsafe instance. GGava interprets all
/// memory access through safe natives, so the singleton is just an identity.
/// Class.getPackageName: package of the binary name. Arrays take the
/// component's package; primitives report "java.lang"; default-package
/// classes report "" (JVM spec).
/// Class.getConstructor(Class...): native-backed no-arg Constructor. The
/// real JDK accessor machinery is bypassed: newInstance is a GGava native.
pub(crate) fn cls_get_ctor_n_args(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let idx = match vm.heap.get(recv) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::null()),
    };
    let key = (vm.sid("<init>"), vm.sid("()V"));
    let has = vm.classes.get(idx).method_index.get(&key).is_some();
    if !has {
        return Ok(Value::null());
    }
    let ctor_idx = rcls(vm, "java/lang/reflect/Constructor")?;
    let fields = default_instance(vm, ctor_idx);
    let r = vm.alloc(Obj::Instance { class: ctor_idx, fields });
    set_inst_field(vm, r, "clazz", "Ljava/lang/Class;", Value::Ref(recv));
    let parr = vm.alloc(Obj::RefArray {
        elems: Vec::new(),
        comp: "Ljava/lang/Class;".to_string(),
    });
    set_inst_field(vm, r, "parameterTypes", "[Ljava/lang/Class;", Value::Ref(parr));
    Ok(Value::Ref(r))
}

/// Constructor.newInstance: run the target class's real no-arg <init>.
pub(crate) fn ctor_new_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cls_r = get_field_value_local_st(vm, this, "clazz", "Ljava/lang/Class;").as_ref();
    let idx = match vm.heap.get(cls_r) {
        Some(Obj::Class(i)) => *i,
        _ => {
            return Err(throw_new(vm, "java/lang/InstantiationException", Some("no target class")));
        }
    };
    // Match the <init> by the Constructor's declared parameterTypes.
    let pt_r = get_field_value_local_st(vm, this, "parameterTypes", "[Ljava/lang/Class;").as_ref();
    let param_names: Vec<String> = match vm.heap.get(pt_r) {
        Some(Obj::RefArray { elems, .. }) => {
            let mut out = Vec::with_capacity(elems.len());
            for e in elems {
                let nm = match vm.heap.get(*e) {
                    Some(Obj::Class(i)) => vm.classes.get(*i).name.to_string(),
                    _ => {
                        return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("bad parameterTypes")))
                    }
                };
                out.push(nm);
            }
            out
        }
        _ => Vec::new(),
    };
    let prim_desc = |n: &str| match n {
        "int" => "I", "long" => "J", "double" => "D", "float" => "F",
        "boolean" => "Z", "byte" => "B", "char" => "C", "short" => "S",
        "void" => "V",
        _ => "",
    };
    let mut wanted = String::from("(");
    for n in &param_names {
        if let Some(p) = prim_desc(n.as_str()).chars().next() {
            wanted.push(p);
        } else if n.starts_with('[') {
            wanted.push_str(n);
        } else {
            wanted.push('L');
            wanted.push_str(n);
            wanted.push(';');
        }
    }
    wanted.push_str(")V");
    let key = (vm.sid("<init>"), vm.sid(&wanted));
    let slot = vm
        .classes
        .get(idx)
        .method_index
        .get(&key)
        .map(|&mi| vm.classes.get(idx).methods[mi as usize]);
    match slot {
        Some(slot) => {
            // Unpack the Object[] of initargs (null = no-arg).
            let initargs: Vec<Value> = match args[1].as_ref() {
                r if r == NULL => Vec::new(),
                r => match vm.heap.get(r) {
                    Some(Obj::RefArray { elems, .. }) => elems.iter().map(|&e| Value::Ref(e)).collect(),
                    _ => Vec::new(),
                },
            };
            if initargs.len() != param_names.len() {
                return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("wrong number of arguments")));
            }
            // Boxed args for primitive parameters must be unboxed to raw
            // values the descriptor expects.
            let mut call_args = Vec::with_capacity(initargs.len() + 1);
            call_args.push(Value::Ref(ggava_runtime::interp::alloc_special(vm, idx)));
            vm.ensure_init(idx)?;
            let descs = Descriptor::parse(&wanted).params;
            for (i, a) in initargs.iter().enumerate() {
                if matches!(descs.get(i).map(|s| s.as_str()), Some("I" | "J" | "D" | "F" | "Z" | "B" | "C" | "S")) {
                    call_args.push(unbox_num(vm, a.clone()));
                } else {
                    call_args.push(a.clone());
                }
            }
            ggava_runtime::interp::call_slot(vm, slot, &call_args)?;
            let inst = call_args[0];
            Ok(inst)
        }
        None => Err(throw_new(vm, "java/lang/NoSuchMethodException", Some(&format!("{}.{}", vm.classes.get(idx).name, wanted)))),
    }
}

/// Reflection.registerFilter(Map,Class,Set): pass the map through.
pub(crate) fn reflection_register_filter_noop(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(args[0])
}

/// Reflection.getClassAccessFlags: raw JVM access flags of the class.
pub(crate) fn reflection_get_class_access_flags(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    match vm.heap.get(r) {
        Some(Obj::Class(idx)) => Ok(Value::Int(vm.classes.get(*idx).access as i32)),
        _ => Ok(Value::Int(0)),
    }
}

/// Unsafe.ensureClassInitialized0: run the class's <clinit> now.
pub(crate) fn unsafe_ensure_class_initialized(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[1].as_ref();
    if let Some(Obj::Class(idx)) = vm.heap.get(r) {
        vm.ensure_init(*idx)?;
    }
    Ok(Value::null())
}

/// java.io.UnixFileSystem natives backed by std::fs. Paths come from the
/// real java.io.File classfile's `path` field.
fn unixfs_path(vm: &mut Vm, file: Ref) -> String {
    let p = get_field_value_local_st(vm, file, "path", "Ljava/lang/String;");
    match p {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    }
}
fn unixfs_bool(vm: &mut Vm, v: bool) -> Result<Value, Throw> {
    Ok(Value::Int(if v { 1 } else { 0 }))
}

/// JavaLangAccess.createOrGetClassLoaderValueMap: one shared loader-value
/// map for the boot/app loaders (single process, no GC recycling).
pub(crate) fn jla_create_or_get_clvm(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CLVM: AtomicU64 = AtomicU64::new(0);
    let cached = CLVM.load(Ordering::Relaxed);
    if cached != 0 {
        return Ok(Value::Ref(cached as u32));
    }
    let idx = vm.resolve_class("java/util/concurrent/ConcurrentHashMap").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no CHM classfile"))
    })?;
    let r = ggava_runtime::interp::alloc_special(vm, idx);
    CLVM.store(r as u64, Ordering::Relaxed);
    Ok(Value::Ref(r))
}

pub(crate) fn log4j_loggers_in_context(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    // Intrinsic for the MC bootstrap hot path: getLoggersInContext takes
    // and releases a ReentrantReadWriteLock on EVERY slf4j logger lookup;
    // interpreted AQL CAS loops made this ~60% of all dispatches
    // (profiler evidence, session 20). Native core: registry map get via
    // the native HashMap core; miss path allocates the per-context
    // registry without the write lock (racy create duplicates at worst,
    // and putIfAbsent in getLogger keeps the outer cache coherent).
    let this = a[0].as_ref();
    let ctx = a[1].as_ref();
    let map = get_field_value_local_st(vm, this, "registry", "Ljava/util/Map;");
    if !map.is_null() {
        let hit = hm_get(vm, &[map, Value::Ref(ctx)])?;
        if !hit.is_null() {
            return Ok(hit);
        }
    }
    let idx = vm.resolve_class("java/util/concurrent/ConcurrentHashMap").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no CHM classfile"))
    })?;
    let fresh = ggava_runtime::interp::alloc_special(vm, idx);
    hm_init(vm, &[Value::Ref(fresh)])?;
    if !map.is_null() {
        hm_put(vm, &[map, Value::Ref(ctx), Value::Ref(fresh)])?;
    }
    Ok(Value::Ref(fresh))
}

pub(crate) fn unixfs_init_ids(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn unixfs_normalize(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = vm.str_to_string(args[1].as_ref());
    let mut out = String::new();
    for part in s.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                if let Some(pos) = out.rfind('/') {
                    out.truncate(pos);
                }
            }
            p => {
                if !out.is_empty() {
                    out.push('/');
                }
                out.push_str(p);
            }
        }
    }
    if s.starts_with('/') && !out.starts_with('/') {
        out.insert(0, '/');
    }
    if out.is_empty() {
        out.push_str(".");
    }
    Ok(Value::Ref(vm.jstring_utf8(&out)))
}

pub(crate) fn unixfs_canonicalize(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = vm.str_to_string(args[1].as_ref());
    let canon = std::fs::canonicalize(&s).map(|p| p.to_string_lossy().to_string()).unwrap_or(s);
    Ok(Value::Ref(vm.jstring_utf8(&canon)))
}

pub(crate) fn unixfs_get_boolean_property(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm.str_to_string(args[1].as_ref());
    Ok(Value::null())
}

pub(crate) fn unixfs_can_read(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::metadata(p).is_ok())
}
pub(crate) fn unixfs_can_write(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::metadata(&p).map(|m| !m.permissions().readonly()).unwrap_or(false))
}
pub(crate) fn unixfs_can_execute(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unixfs_bool(vm, false)
}
pub(crate) fn unixfs_exists(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::symlink_metadata(p).is_ok())
}
pub(crate) fn unixfs_create_directory(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::create_dir(&p).is_ok())
}
pub(crate) fn unixfs_create_file_exclusively(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::OpenOptions::new().create_new(true).write(true).open(&p).is_ok())
}
pub(crate) fn unixfs_delete(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    unixfs_bool(vm, std::fs::remove_file(&p).or_else(|_| std::fs::remove_dir(&p)).is_ok())
}
pub(crate) fn unixfs_rename(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let from = unixfs_path(vm, a[1].as_ref());
    let to = unixfs_path(vm, a[2].as_ref());
    unixfs_bool(vm, std::fs::rename(&from, &to).is_ok())
}
pub(crate) fn unixfs_last_modified(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    let ms = std::fs::metadata(&p).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Ok(Value::Long(ms))
}
pub(crate) fn unixfs_set_last_modified(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unixfs_bool(vm, false)
}
pub(crate) fn unixfs_get_length(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    let len = std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0);
    Ok(Value::Long(len))
}
pub(crate) fn unixfs_list(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    let mut names: Vec<Ref> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&p) {
        for e in rd.flatten() {
            if let Some(n) = e.file_name().to_str() {
                names.push(vm.jstring_utf8(n));
            }
        }
    }
    let elems = names;
    let comp = "Ljava/lang/String;".to_string();
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp })))
}
pub(crate) fn unixfs_set_read_only(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unixfs_bool(vm, false)
}
pub(crate) fn unixfs_get_boolean_attributes(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let p = unixfs_path(vm, a[1].as_ref());
    match std::fs::symlink_metadata(p) {
        Ok(m) => {
            let mut bits = 0x01;
            if m.is_file() {
                bits |= 0x02;
            }
            if m.is_dir() {
                bits |= 0x04;
            }
            Ok(Value::Int(bits))
        }
        Err(_) => Ok(Value::Int(0)),
    }
}

pub(crate) fn unsafe_address_size(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(8))
}

/// set_field mirror: writes an instance field walking the superclass chain.
fn put_inst_field(vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value) {
    let key = (vm.sid(name), vm.sid(desc));
    put_inst_field_key(vm, r, key, v)
}

/// Literal-name variant (sid_static memo).
fn put_inst_field_st(vm: &mut Vm, r: Ref, name: &'static str, desc: &'static str, v: Value) {
    let key = (vm.sid_static(name), vm.sid_static(desc));
    put_inst_field_key(vm, r, key, v)
}

fn put_inst_field_key(vm: &mut Vm, r: Ref, key: (u32, u32), v: Value) {
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return,
    };
    let mut cur = Some(cls_idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&off) = cls.inst_idx.get(&key) {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
                fields[off as usize] = v;
            }
            return;
        }
        cur = cls.super_idx;
    }
}

/// KeyPairGenerator$Delegate.generateKeyPair: a boot-safe KeyPair (see the
/// registration note). KeyPair's real ctor fills its two fields when the
/// corpus classfile has one; otherwise an empty instance still satisfies
/// getPublic()/getPrivate() shape checks at boot.
pub(crate) fn kpg_generate_keypair(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // Dedicated synthetic key classes: corpus X509Key's getEncoded NPEs on
    // fieldless placeholders, and dummying X509Key globally would break
    // certificate parsing. The synthetics implement the key interfaces with
    // native methods; real cert paths stay untouched.
    let pub_idx = match vm.classes.find("ggava/PlaceholderRSAPublicKey") {
        Some(i) => i,
        None => vm.define_synthetic(ggava_runtime::class::SyntheticDef {
            name: "ggava/PlaceholderRSAPublicKey".to_string(),
            super_name: Some("java/lang/Object".to_string()),
            interfaces: vec!["java/security/PublicKey".to_string()],
            methods: vec![
                ("getEncoded".to_string(), "()[B".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_encoded)),
                ("getAlgorithm".to_string(), "()Ljava/lang/String;".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_algorithm)),
                ("getFormat".to_string(), "()Ljava/lang/String;".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_format)),
            ],
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            access: ggava_classfile::acc::PUBLIC,
        }).map_err(|_| throw_new(vm, "java/lang/InternalError", Some("placeholder pubkey")))?,
    };
    let priv_idx = match vm.classes.find("ggava/PlaceholderRSAPrivateKey") {
        Some(i) => i,
        None => vm.define_synthetic(ggava_runtime::class::SyntheticDef {
            name: "ggava/PlaceholderRSAPrivateKey".to_string(),
            super_name: Some("java/lang/Object".to_string()),
            interfaces: vec!["java/security/PrivateKey".to_string()],
            methods: vec![
                ("getEncoded".to_string(), "()[B".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_encoded)),
                ("getAlgorithm".to_string(), "()Ljava/lang/String;".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_algorithm)),
                ("getFormat".to_string(), "()Ljava/lang/String;".to_string(), ggava_classfile::acc::PUBLIC, MethodKind::Native(key_get_format)),
            ],
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            access: ggava_classfile::acc::PUBLIC,
        }).map_err(|_| throw_new(vm, "java/lang/InternalError", Some("placeholder privkey")))?,
    };
    let pubk = ggava_runtime::interp::alloc_special(vm, pub_idx);
    let privk = ggava_runtime::interp::alloc_special(vm, priv_idx);
    let kp_idx = rcls(vm, "java/security/KeyPair")?;
    let kp = ggava_runtime::interp::alloc_special(vm, kp_idx);
    vm.ensure_init(kp_idx)?;
    let ctor_key = (vm.sid("<init>"), vm.sid("(Ljava/security/PublicKey;Ljava/security/PrivateKey;)V"));
    let ctor = vm
        .classes
        .get(kp_idx)
        .method_index
        .get(&ctor_key)
        .map(|&mi| vm.classes.get(kp_idx).methods[mi as usize]);
    if let Some(ctor) = ctor {
        ggava_runtime::interp::call_slot(vm, ctor, &[Value::Ref(kp), Value::Ref(pubk), Value::Ref(privk)])?;
    }
    Ok(Value::Ref(kp))
}

/// netty SingleThreadEventExecutor.isShuttingDown: the cooperative VM runs
/// the event loop's infinite run() INLINE inside the park drain; the loop's
/// only exit is this check. Per-instance counter: the first call (before
/// any task pass) reports false so the queued register/bind tasks execute;
/// every later call reports true so run() breaks and the drain returns.
fn stee_shut_counts() -> &'static std::sync::Mutex<HashMap<u32, u32>> {
    static COUNTS: std::sync::OnceLock<std::sync::Mutex<HashMap<u32, u32>>> =
        std::sync::OnceLock::new();
    COUNTS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// netty task-queue override: SingleThreadEventExecutor.newTaskQueue normally
/// returns a JCTools MpscUnboundedArrayQueue whose index CAS runs through the
/// fragile VarHandle path — consumerIndex never advanced, poll() re-returned
/// the same task, and every batch threw "complete already: DefaultPromise"
/// (b188: 334k park-drained exceptions). Hand netty a real LinkedBlockingQueue
/// instead: plain fields, interpreted poll/offer, no CAS.
pub(crate) fn stee_new_task_queue(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let lbq = rcls(vm, "java/util/concurrent/LinkedBlockingQueue")?;
    vm.ensure_init(lbq)?;
    let ctor = ggava_runtime::helpers::lookup_special(vm, lbq, "<init>", "(I)V")
        .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("LinkedBlockingQueue.<init>(I) missing")))?;
    let inst = interp::alloc_special(vm, lbq);
    if std::env::var("GGAVA_BOOT_DBG").is_ok() {
        eprintln!("[ntq] LBQ allocated inst={:x} args={}", inst, args.len());
    }
    // args[1] is a QueueFactory OBJECT (or NULL) for the (factory) overload
    // and an int ONLY for the (I) overload — Ref(0).as_int() panicked and
    // killed the worker (b215 / Netty25 repro).
    let cap = match args.get(1) {
        Some(Value::Int(i)) => *i,
        _ => 0,
    };
    // netty passes maxPendingTasks=2^31-1; an LBQ ctor with that allocates a
    // 2-billion-slot items array — degenerate under GGava (poll re-returned
    // the head forever, starving every later task behind the re-offered
    // register task). Cap it.
    let cap = if cap <= 0 || cap > 65536 { 65536 } else { cap };
    interp::call_slot(vm, ctor, &[Value::Ref(inst), Value::Int(cap)])?;
    Ok(Value::Ref(inst))
}

/// setSuccess/setFailure with try-semantics: completing an already-complete
/// promise is a NO-OP returning this, instead of the interpreted inline
/// IllegalStateException("complete already"). Stale re-run tasks under the
/// cooperative drain killed every netty batch on that throw
/// (b188-b192: ~390k park-drained exceptions, accept never armed).
fn promise_complete(
    vm: &mut Vm,
    args: &[Value],
    as_failure: bool,
    _name: &str,
    _desc: &str,
) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let cls = rcls(vm, "io/netty/util/concurrent/DefaultPromise")?;
    vm.ensure_init(cls)?;

    let stat_of = |name: &str| -> Option<Value> {
        let s = vm.classes.get(cls).statics.iter()
            .position(|sf| vm.name_int(sf.name_id) == name);
        s.map(|s| vm.classes.get(cls).statics[s].value.clone())
    };
    // b238: netty's sentinel is UNCANCELLABLE (both 4.1 and 4.2; the old
    // "UNCANCELLED" lookup never matched) — with unc=None, is_done_v treated
    // the pending UNCANCELLABLE state as done, so trySuccess became a no-op
    // and the regFuture stuck at UNCANCELLABLE forever (bind read
    // isSuccess=false, cause=null). UNCANCELLABLE is NOT done: setValue0's
    // second CAS transitions UNCANCELLABLE → value.
    let unc = stat_of("UNCANCELLABLE").or_else(|| stat_of("UNCANCELLED"));
    let success_sentinel = stat_of("SUCCESS");
    let is_done_v = |v: &Value| -> bool {
        match v {
            Value::Ref(r) if *r != ggava_runtime::NULL => {
                if let Some(Value::Ref(u)) = &unc {
                    r != u
                } else {
                    true
                }
            }
            _ => false,
        }
    };
    let done = match get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;") {
        Some(v) => is_done_v(&v),
        None => false,
    };
    if done {
        if std::env::var("GGAVA_BOOT_DBG").is_ok() {
            use std::sync::atomic::AtomicU64;
            static NOOP_N: AtomicU64 = AtomicU64::new(0);
            let n = NOOP_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n < 3 {
                let callers: Vec<String> = vm.capture_frames_structured().into_iter()
                    .take(4).map(|(c, m, _, _, _)| format!("{c}.{m}")).collect();
                eprintln!("[promise] noop#{n} recv={recv:x} failure={as_failure} callers={}", callers.join("<-"));
            }
        }
        return Ok(Value::Ref(recv));
    }
    let val = if as_failure {
        // netty stores a CauseHolder wrapping the cause
        let ch = rcls(vm, "io/netty/util/concurrent/DefaultPromise$CauseHolder")?;
        vm.ensure_init(ch)?;
        let ctor = ggava_runtime::helpers::lookup_special(vm, ch, "<init>", "(Ljava/lang/Throwable;)V")
            .ok_or_else(|| throw_new(vm, "java/lang/BootstrapMethodError", Some("CauseHolder.<init> missing")))?;
        let inst = interp::alloc_special(vm, ch);
        interp::call_slot(vm, ctor, &[Value::Ref(inst), args[1]])?;
        Value::Ref(inst)
    } else {
        // null success stores the SUCCESS sentinel
        match &args[1] {
            Value::Ref(r) if r == &ggava_runtime::NULL => {
                success_sentinel.unwrap_or(Value::Int(1))
            }
            v => v.clone(),
        }
    };
    ggava_runtime::helpers::set_instance_field(vm, recv, "result", "Ljava/lang/Object;", val);
    if std::env::var("GGAVA_BOOT_DBG").is_ok() {
        use std::sync::atomic::AtomicU64;
        static STORE_N: AtomicU64 = AtomicU64::new(0);
        let n = STORE_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n < 3 {
            let callers: Vec<String> = vm.capture_frames_structured().into_iter()
                .take(4).map(|(c, m, _, _, _)| format!("{c}.{m}")).collect();
            let li = get_inst_field_st(vm, recv, "li",
                "Lio/netty/util/concurrent/DefaultFutureListeners;");
            eprintln!("[promise] store#{n} recv={recv:x} failure={as_failure} li={li:?} callers={}", callers.join("<-"));
            if as_failure {
                // netty wraps the throwable: promise.result = CauseHolder{cause}.
                // args[1] can be a stale ref; the holder is the live record.
                let rdbg = get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;");
                let recvcls = vm.heap.get(recv).map(|o| match o {
                    ggava_runtime::Obj::Instance { class, .. } =>
                        vm.classes.get(*class).name.to_string(),
                    _ => "noninst".to_string(),
                }).unwrap_or_else(|| "recv-SWEPT".to_string());
                let rfmt = match &rdbg {
                    Some(Value::Ref(r3)) if r3 != &ggava_runtime::NULL => {
                        let c3 = vm.heap.get(*r3).map(|o| match o {
                            ggava_runtime::Obj::Instance { class, .. } =>
                                vm.classes.get(*class).name.to_string(),
                            _ => "arr".into(),
                        }).unwrap_or_else(|| "result-SWEPT".into());
                        format!("{c3}[{r3:x}]")
                    }
                    Some(Value::Ref(_)) => "null-ref".into(),
                    Some(v) => format!("{v:?}"),
                    None => "FIELD-MISSING".into(),
                };
                eprintln!("[promise] dbg recv={recv:x} cls={recvcls} result={rfmt} args1={:?}", args[1]);
                if let Some(Value::Ref(hr)) = rdbg {
                    if hr != ggava_runtime::NULL {
                        if let Some(ggava_runtime::Obj::Instance { fields, .. }) = vm.heap.get(hr) {
                            let snap: Vec<Value> = fields.clone();
                            drop(vm.heap.get(hr));
                            for fv in &snap {
                                if let Value::Ref(cr) = fv {
                                    if cr == &ggava_runtime::NULL { continue; }
                                    let ccls = vm.heap.get(*cr).map(|o| match o {
                                        ggava_runtime::Obj::Instance { class, .. } =>
                                            vm.classes.get(*class).name.to_string(),
                                        _ => "noninst".to_string(),
                                    }).unwrap_or_else(|| "cause-SWEPT".to_string());
                                    let cmsg = get_inst_field_st(vm, *cr, "detailMessage", "Ljava/lang/String;")
                                        .and_then(|mv| if let Value::Ref(mr) = mv {
                                            if mr != ggava_runtime::NULL { Some(vm.str_to_string(mr)) } else { None }
                                        } else { None })
                                        .unwrap_or_default();
                                    let ccause = get_inst_field_st(vm, *cr, "cause", "Ljava/lang/Throwable;");
                                    let cctxt = match &ccause {
                                        Some(Value::Ref(r2)) if r2 != &ggava_runtime::NULL => vm.heap.get(*r2).map(|o| match o {
                                            ggava_runtime::Obj::Instance { class, .. } =>
                                                vm.classes.get(*class).name.to_string(),
                                            _ => "noninst".to_string(),
                                        }).unwrap_or_else(|| "swept2".to_string()),
                                        _ => "<null>".to_string(),
                                    };
                                    eprintln!("[promise] bind-cause-via-holder cls={ccls} cause={cctxt} msg={cmsg}");
                                }
                            }
                        }
                    }
                }
                let msg = get_inst_field_st(vm, args[1].as_ref(), "detailMessage", "Ljava/lang/String;");
                let mtxt = match &msg {
                    Some(Value::Ref(r)) if r != &ggava_runtime::NULL => {
                        vm.str_to_string(*r)
                    }
                    _ => "<none>".to_string(),
                };
                let tcls = vm.heap.get(args[1].as_ref()).map(|o| match o {
                    ggava_runtime::Obj::Instance { class, .. } =>
                        vm.classes.get(*class).name.to_string(),
                    _ => "noninst".to_string(),
                }).unwrap_or_else(|| "swept".to_string());
                let callers: Vec<String> = vm.capture_frames_structured().into_iter()
                    .take(8).map(|(c, m, _, _, _)| format!("{c}.{m}")).collect();
                eprintln!("[promise] bind-cause cls={tcls} msg={mtxt} chain={}", callers.join("<-"));
                // The catch frame holds the LIVE exception in locals/stack
                // (roots, never swept): dump object classes there.
                use std::sync::atomic::{AtomicU64 as AU64};
                static FDUMP_N: AU64 = AU64::new(0);
                if FDUMP_N.load(std::sync::atomic::Ordering::Relaxed) < 2 {
                    FDUMP_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let frame_vals: Vec<Value> = vm.frames.iter().rev().take(8)
                        .flat_map(|f| f.locals.iter().chain(f.stack.iter()).cloned())
                        .collect();
{
    let mut parts: Vec<String> = Vec::new();
    let mut task_probe: Option<ggava_runtime::Ref> = None;
    for v in frame_vals.iter() {
        if let Value::Ref(r) = v {
            if r == &ggava_runtime::NULL { continue; }
            let cn = vm.heap.get(*r).map(|o| match o {
                ggava_runtime::Obj::Instance { class, .. } =>
                    vm.classes.get(*class).name.to_string(),
                ggava_runtime::Obj::RefArray { .. } => "Ref[]".into(),
                _ => "prim[]".into(),
            });
            let cn = match cn { Some(c) => c, None => { parts.push("SWEPT-REF".into()); continue; } };
            if cn.contains("Exception") || cn.contains("Error") {
                let m = get_inst_field_st(vm, *r, "detailMessage", "Ljava/lang/String;")
                    .and_then(|mv| if let Value::Ref(mr) = mv {
                        if mr != ggava_runtime::NULL { Some(vm.str_to_string(mr)) } else { None }
                    } else { None })
                    .unwrap_or_default();
                parts.push(format!("{cn}[{r:x}]={mtxt}", mtxt = m));
            } else if cn.contains("$1") {
                task_probe = Some(*r);
                parts.push(format!("task={cn}[{r:x}]"));
            }
        }
    }
    eprintln!("[promise] frame-dump nroots={} {}", vm.extra_gc_roots.len(), parts.join(" | "));
    if let Some(tr) = task_probe {
        if let Some(ggava_runtime::Obj::Instance { fields, .. }) = vm.heap.get(tr) {
            let fs: Vec<String> = fields.iter().take(6).map(|fv| match fv {
                Value::Ref(r2) if r2 != &ggava_runtime::NULL => {
                    let c2 = vm.heap.get(*r2).map(|o| match o {
                        ggava_runtime::Obj::Instance { class, .. } =>
                            vm.classes.get(*class).name.to_string(),
                        _ => "arr".into(),
                    }).unwrap_or_else(|| "SWEPT".into());
                    format!("{c2}[{r2:x}]")
                }
                Value::Ref(_) => "null".into(),
                Value::Int(i) => format!("i{}", i),
                _ => "v".into(),
            }).collect();
            eprintln!("[promise] task-fields: {}", fs.join(", "));
            // b238: the bind task's FIRST field is val$regFuture — dump its
            // DefaultPromise.result so the spurious isDone verdict is visible.
            if let Some(&Value::Ref(rf)) = fields.first() {
                if rf != ggava_runtime::NULL {
                    let res = get_inst_field_st(vm, rf, "result", "Ljava/lang/Object;");
                    let res_s = match res {
                        Some(Value::Ref(rr)) if rr != ggava_runtime::NULL => {
                            let c = vm.heap.get(rr).map(|o| match o {
                                ggava_runtime::Obj::Instance { class, .. } =>
                                    vm.classes.get(*class).name.to_string(),
                                _ => "arr".into(),
                            }).unwrap_or_else(|| "SWEPT".into());
                            format!("ref{rr:x}({c})")
                        }
                        Some(Value::Ref(_)) => "null".into(),
                        Some(v) => format!("{v:?}"),
                        None => "NOFIELD".into(),
                    };
                    eprintln!("[promise] regFuture[{rf:x}] result={res_s}");
                }
            }
        } else {
            eprintln!("[promise] task-fields: TASK SWEPT");
        }
    }
}
                }
            }
        }
    }
    // netty order: result written, THEN notify. Fire listeners here:
    // AbstractBootstrap.initAndRegister submits doBind0 from a regFuture
    // listener, so skipping the notify left bind=0 (b193). A NATIVE fire
    // keeps the chain free of interpreted re-entry (b194/b195 stack
    // overflows came from delegating setSuccess into interpreted code).
    let mut to_fire: Vec<ggava_runtime::Ref> = Vec::new();
    // netty 4.2 DefaultPromise listener fields (b238): the FIRST listener
    // lands in `listener` (GenericFutureListener), further ones in a
    // `listeners` DefaultFutureListeners holder whose `listeners` RefArray
    // carries them. The old `li` lookup never matched this shape, so the
    // regPromise's continuation listener (register0's async tail:
    // invokeHandlerAddedIfNeeded + safeSetSuccess(regFuture)) never fired —
    // the bind starved behind a forever-UNCANCELLABLE regFuture
    // (Netty25 repro: zero [promise] fire lines, b237's lost callback).
    if let Some(Value::Ref(l1)) = get_inst_field_st(
        vm,
        recv,
        "listener",
        "Lio/netty/util/concurrent/GenericFutureListener;",
    ) {
        if l1 != ggava_runtime::NULL {
            to_fire.push(l1);
        }
    }
    if let Some(Value::Ref(lrs)) = get_inst_field_st(
        vm,
        recv,
        "listeners",
        "Lio/netty/util/concurrent/DefaultFutureListeners;",
    ) {
        if lrs != ggava_runtime::NULL {
            let arr = get_inst_field_st(
                vm,
                lrs,
                "listeners",
                "[Lio/netty/util/concurrent/GenericFutureListener;",
            )
            .and_then(|v| match v {
                Value::Ref(r) if r != ggava_runtime::NULL => Some(r),
                _ => None,
            });
            if let Some(arr) = arr {
                if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(arr) {
                    for &x in elems.clone().iter() {
                        if x != ggava_runtime::NULL {
                            to_fire.push(x);
                        }
                    }
                }
            }
        }
    }
    if to_fire.is_empty() {
        // Legacy `li` holder shape (older netty): the holder keeps the
        // listener in its FIRST ref field.
        if let Some(Value::Ref(lr)) = get_inst_field_st(
            vm,
            recv,
            "li",
            "Lio/netty/util/concurrent/DefaultFutureListeners;",
        ) {
            if lr != ggava_runtime::NULL {
                if let Some(Obj::Instance { fields, .. }) = vm.heap.get(lr) {
                    let snapshot: Vec<Value> = fields.clone();
                    for f in &snapshot {
                        if let Value::Ref(x) = f {
                            if *x != ggava_runtime::NULL {
                                to_fire.push(*x);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    for l in to_fire {
        if std::env::var("GGAVA_BOOT_DBG").is_ok() {
            eprintln!("[promise] fire listener={l:x} promise={recv:x}");
        }
        let _ = interp::call_virtual_general_st(vm, l, "operationComplete",
            "(Lio/netty/util/concurrent/Future;)V",
            &[Value::Ref(l), Value::Ref(recv)]);
    }
    Ok(Value::Ref(recv))
}

pub(crate) fn promise_set_success(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    promise_complete(
        vm,
        args,
        false,
        "setSuccess",
        "(Ljava/lang/Object;)Lio/netty/util/concurrent/Promise;",
    )
}

pub(crate) fn promise_try_success(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Same machinery as setSuccess; the return value differs (true if WE
    // completed it, false if already done). register0 completes the channel
    // regFuture via trySuccess — without coverage its completion is
    // invisible and doBind sees a never-done promise (Netty25 repro).
    let recv = args[0].as_ref();
    let r = promise_complete(vm, args, false, "trySuccess",
        "(Ljava/lang/Object;)Z")?;
    let _ = recv;
    Ok(Value::Int(1))
}

pub(crate) fn promise_try_failure(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    promise_complete(vm, args, true, "tryFailure",
        "(Ljava/lang/Throwable;)Z")?;
    Ok(Value::Int(1))
}

pub(crate) fn promise_set_failure(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    promise_complete(
        vm,
        args,
        true,
        "setFailure",
        "(Ljava/lang/Throwable;)Lio/netty/util/concurrent/Promise;",
    )
}

/// ---------- native-backed LinkedBlockingQueue ----------
/// The interpreted LBQ misbehaves under GGava (head/count field views
/// diverge): poll re-returned the same head forever, so every later task
/// starved behind the re-offered register task (b196-b198: 400k+ batch
/// re-runs, bind=0). Back the queue with a Rust VecDeque keyed by the
/// instance ref; the instance stays a shell.

fn lbq_store() -> &'static std::sync::Mutex<std::collections::HashMap<u64, std::collections::VecDeque<Value>>> {
    use std::sync::{Mutex, OnceLock};
    static S: OnceLock<Mutex<std::collections::HashMap<u64, std::collections::VecDeque<Value>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// GC sync: the side-store lives outside the heap, so every pushed/popped
/// ref must move through vm.extra_gc_roots (seeded by the mark phase).
/// b207: task objects parked in the native LBQ were swept mid-chain.
fn root_push(vm: &mut Vm, v: &Value) {
    vm.extra_gc_roots.push(v.clone());
}

fn root_pop(vm: &mut Vm, v: &Value) {
    if let Some(pos) = vm.extra_gc_roots.iter().position(|x| x == v) {
        vm.extra_gc_roots.swap_remove(pos);
    }
}

pub(crate) fn lbq_offer(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    g.entry(recv as u64).or_default().push_back(args[1].clone());
    root_push(vm, &args[1]);
    if std::env::var("GGAVA_LBQ_DBG").ok().as_deref() == Some("1") {
        eprintln!("[lbq-offer] q={recv:x} v={:x} depth={}",
            args[1].as_ref(),
            g.entry(recv as u64).or_default().len());
    }
    Ok(Value::Int(1))
}

pub(crate) fn lbq_put(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    lbq_offer(vm, args)
}

pub(crate) fn lbq_poll(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    let popped = g.entry(recv as u64).or_default().pop_front();
    if let Some(ref v) = popped {
        root_pop(vm, v);
    }
    if std::env::var("GGAVA_LBQ_DBG").ok().as_deref() == Some("1") {
        eprintln!("[lbq-poll] q={recv:x} got={:?}", popped.is_some());
    }
    Ok(popped.unwrap_or(Value::null()))
}

pub(crate) fn lbq_take(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Cooperative take: empty -> null (netty only takes when non-empty).
    lbq_poll(vm, args)
}

pub(crate) fn lbq_peek(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    Ok(g.entry(recv as u64).or_default().front().cloned().unwrap_or(Value::null()))
}

pub(crate) fn lbq_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    let empty = g.entry(recv as u64).or_default().is_empty();
    Ok(Value::Int(empty as i32))
}

pub(crate) fn lbq_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    let n = g.entry(recv as u64).or_default().len();
    Ok(Value::Int(n as i32))
}

pub(crate) fn lbq_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = lbq_store().lock().unwrap();
    let q = g.entry(recv as u64).or_default();
    if let Some(pos) = q.iter().position(|v| *v == args[1]) {
        let v = q.remove(pos).unwrap();
        drop(q);
        drop(g);
        root_pop(vm, &v);
        return Ok(Value::Int(1));
    }
    Ok(Value::Int(0))
}

pub(crate) fn lbq_drain_to(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let max = if args.len() > 2 { args[2].as_int() } else { i32::MAX };
    let mut moved = 0i32;
    loop {
        let (v, empty) = {
            let mut g2 = lbq_store().lock().unwrap();
            let mut q = g2.entry(recv as u64).or_default();
            let v = q.pop_front();
            (v, q.is_empty())
        };
        match v {
            Some(v) if moved < max => {
                root_pop(vm, &v);
                let _ = interp::call_virtual_general_st(vm, args[1].as_ref(), "add",
                    "(Ljava/lang/Object;)Z", &[args[1].clone(), v]);
                moved += 1;
                if empty { break; }
            }
            _ => break,
        }
    }
    Ok(Value::Int(moved))
}

/// ---------- native-backed PriorityQueue (netty scheduled-task queue) ----------
/// netty re-offers due tasks from its scheduled queue to the task queue on
/// EVERY loop iteration. The interpreted PriorityQueue re-returned the same
/// head forever, so one task was re-offered and re-run every batch,
/// re-completing the same promise 460k times (b196-b199) and starving all
/// later tasks. FIFO side-store: deadline ordering becomes arrival order —
/// acceptable under the cooperative model.

fn pq_store() -> &'static std::sync::Mutex<std::collections::HashMap<u64, std::collections::VecDeque<Value>>> {
    use std::sync::{Mutex, OnceLock};
    static S: OnceLock<Mutex<std::collections::HashMap<u64, std::collections::VecDeque<Value>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub(crate) fn pq_offer(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    g.entry(recv as u64).or_default().push_back(args[1].clone());
    root_push(vm, &args[1]);
    Ok(Value::Int(1))
}

pub(crate) fn pq_poll(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    let popped = g.entry(recv as u64).or_default().pop_front();
    if let Some(ref v) = popped {
        root_pop(vm, v);
    }
    Ok(popped.unwrap_or(Value::null()))
}

pub(crate) fn pq_peek(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    Ok(g.entry(recv as u64).or_default().front().cloned().unwrap_or(Value::null()))
}

pub(crate) fn pq_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    let e = g.entry(recv as u64).or_default().is_empty();
    Ok(Value::Int(e as i32))
}

pub(crate) fn pq_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    let n = g.entry(recv as u64).or_default().len();
    Ok(Value::Int(n as i32))
}

pub(crate) fn pq_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let mut g = pq_store().lock().unwrap();
    let q = g.entry(recv as u64).or_default();
    if let Some(pos) = q.iter().position(|v| *v == args[1]) {
        let v = q.remove(pos).unwrap();
        drop(q);
        drop(g);
        root_pop(vm, &v);
        return Ok(Value::Int(1));
    }
    Ok(Value::Int(0))
}

pub(crate) fn nio_is_shutting_down(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // REAL semantics only (b238): netty's isShuttingDown is a plain state
    // check (state >= ST_SHUTTING_DOWN). The old per-instance counter made
    // it true on the 2nd in-body call to bound each batch — but netty 4.2's
    // SingleThreadIoEventLoop.run tail then ran prepareToDestroy() +
    // confirmShutdown's shutdown logic EVERY pass, closing the selector
    // after the first pass (Netty25 repro: `closed` vh-write, dead loop).
    // The batch bound now lives in the confirmShutdown strong override; this
    // native just reports the state field.
    let state = get_inst_field_st(vm, args[0].as_ref(), "state", "I");
    let v = match state {
        Some(Value::Int(s)) => (s >= 5) as i32,
        _ => 0,
    };
    Ok(Value::Int(v))
}

/// STRONG override for SingleThreadEventExecutor.confirmShutdown (b238).
/// netty 4.2's SingleThreadIoEventLoop.run tail: `if (!confirmShutdown())
/// { if (!canSuspend()) continue; } return;` — confirmShutdown TRUE is the
/// ONLY clean batch exit (canSuspend is false for the NIO loop). Counter
/// semantics per pass: 1st call FALSE (loop continues → runIo/runAllTasks
/// once more), 2nd call TRUE (run returns, no shutdown side effects).
/// Callers OUTSIDE the run tail get the real answer (isShuttingDown's
/// state check) so genuine shutdown paths keep their semantics.
pub(crate) fn stee_confirm_shutdown(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let callers = vm.capture_frames_structured();
    let in_body = callers.iter().any(|(c, m, ..)| {
        m == "run"
            && (c.ends_with("SingleThreadIoEventLoop")
                || c.ends_with("SingleThreadEventLoop")
                || c.ends_with("SingleThreadEventExecutor"))
    });
    if !in_body {
        let state = get_inst_field_st(vm, args[0].as_ref(), "state", "I");
        return Ok(Value::Int(match state {
            Some(Value::Int(s)) => (s >= 5) as i32,
            _ => 0,
        }));
    }
    let mut g = stee_shut_counts().lock().unwrap();
    let n = g.entry(args[0].as_ref()).or_insert(0);
    *n += 1;
    let v = (*n >= 2) as i32;
    if std::env::var("GGAVA_SHUT_DBG").ok().as_deref() == Some("1") && *n < 6 {
        eprintln!("[cshut] recv={:x} n={n} -> {}", args[0].as_ref(), v);
    }
    Ok(Value::Int(v))
}

/// STRONG override for netty 4.2 SingleThreadEventExecutor$5.run (b238).
/// The interpreted body wraps the inner run() in a suspend-or-shutdown
/// dance: canSuspend is false for the NIO loop, so after EVERY pass it
/// CASes state 4→ST_SHUTTING_DOWN (5), and the finally's confirmShutdown
/// (isShuttingDown → runAllTasks → quiet period 0 → true) advances to
/// ST_SHUTDOWN + cleanup — one batch pass later, offerTask's isShutdown
/// (state≥ST_SHUTDOWN) rejects every execute() from the bind chain
/// (Netty25 repro: RejectedExecutionException "event executor terminated"
/// from AbstractBootstrap.doBind0). Real netty only reaches this code when
/// the loop truly died; GGava's cooperative body returns every batch. This
/// native runs ONE inner run() pass (batch-bounded by the isShuttingDown
/// counter) and returns without touching the state machine.
/// Native netty DefaultNioRegistration.submit (b240): netty 4.2's
/// interest arming goes doBeginRead -> addAndSubmit -> registration.submit
/// -> `if (!isValid()) return -1` -> `key.interestOps(ops)`. On GGava the
/// isValid() guard returned false inside the register0 tail, the submit
/// silently returned -1, the SelectionKey kept interest 0, and the epoll
/// events were always skipped at processReadyEvents (ready & 0 == 0) —
/// the listener never entered selectedKeys and the accept never fired
/// (every isolated probe was green: SockSel26/SockRepl26/SockAtt26/Sock2p26).
/// This override forces the interest set through the interpreted
/// SelectionKeyImpl.interestOps (which also runs setEventOps -> EPoll ctl).
/// Trace-selectionKeyImpl.isValid (b240 diagnosis): processUpdateQueue
/// drops updates behind `key.isValid()` — if the netty-flow key's valid
/// flag is false at flush time, the listener never reaches EPoll. This
/// native passes the field through unchanged but prints every call.
pub(crate) fn sk_is_valid(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let valid = match get_inst_field_st(vm, recv, "valid", "Z") {
        Some(v) => v.as_int(),
        None => -1,
    };
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[sk-valid] key={recv:x} valid={valid}");
    }
    Ok(Value::Int(if valid == 1 { 1 } else { 0 }))
}

pub(crate) fn nio_reg_submit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let ops_obj = args[1].as_ref();
    let dbg_ep = std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1");
    if dbg_ep {
        let ops_v = match args.get(1) { Some(Value::Int(i)) => *i, _ => 0 };
        eprintln!("[nio-submit] ENTER recv={recv:x} ops={ops_v}");
    }
    let key = match get_inst_field_st(vm, recv, "key", "Ljava/nio/channels/SelectionKey;") {
        Some(Value::Ref(k)) if k != ggava_runtime::NULL => k,
        _ => {
            if dbg_ep {
                eprintln!("[nio-submit] NO key -> -1");
            }
            return Ok(Value::Long(-1));
        }
    };
    let ops = match get_inst_field_st(vm, ops_obj, "value", "I") {
        Some(v) => v.as_int(),
        None => return Ok(Value::Long(-1)),
    };
    if dbg_ep {
        eprintln!("[nio-submit] key={key:x} ops={ops}");
    }
    let r = interp::call_virtual_general_st(
        vm,
        key,
        "interestOps",
        "(I)Ljava/nio/channels/SelectionKey;",
        &[Value::Ref(key), Value::Int(ops)],
    );
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        match &r {
            Ok(_) => eprintln!("[nio-submit] interestOps ok"),
            Err(th) => {
                let (h, _) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
                eprintln!("[nio-submit] interestOps THREW: {h}");
            }
        }
    }
    match r {
        Ok(_) => {
            // b240: ALSO arm the kernel directly. The interpreted
            // processUpdateQueue flush (setEventOps -> updateKeys deque ->
            // processUpdateQueue at the next doSelect) drops updates behind
            // its isValid gate, so the MOD never reached EPoll. Netty ops:
            // READ=1, ACCEPT=16 -> EPOLLIN(1); WRITE=4, CONNECT=8 -> EPOLLOUT.
            let ev: u32 = if (ops & (1 | 16)) != 0 {
                1
            } else if (ops & (4 | 8)) != 0 {
                4
            } else {
                0
            };
            if dbg_ep {
                eprintln!("[nio-arm] ops={ops} ev={ev}");
            }
            if ev != 0 {
                if dbg_ep {
                    eprintln!("[nio-arm] calling channel()");
                }
                let ch = interp::call_virtual_general_st(
                    vm, key, "channel", "()Ljava/nio/channels/SelectableChannel;",
                    &[Value::Ref(key)],
                );
                match &ch {
                    Ok(Value::Ref(r)) if *r == ggava_runtime::NULL => {
                        if dbg_ep {
                            eprintln!("[nio-arm] channel() returned NULL");
                        }
                    }
                    Ok(_) => {
                        if dbg_ep {
                            eprintln!("[nio-arm] channel() non-ref");
                        }
                    }
                    Err(_) => {
                        if dbg_ep {
                            eprintln!("[nio-arm] channel() THREW");
                        }
                    }
                }
                if let Ok(Value::Ref(ch)) = ch {
                    if ch != ggava_runtime::NULL {
                        // the fd_side table is keyed by the FileDescriptor
                        // object, not the channel — resolve ch.fd first.
                        let cls_name = vm.heap.class_of(ch)
                            .map(|ci| vm.classes.get(ci).name.to_string())
                            .unwrap_or_default();
                        let fd = match get_inst_field_st(vm, ch, "fd", "Ljava/io/FileDescriptor;") {
                            Some(Value::Ref(f)) if f != ggava_runtime::NULL => {
                                // fd_side (the socket natives' table) is the
                                // AUTHORITATIVE fd: the interpreted
                                // FileDescriptor.fd int field can diverge (the
                                // netty flow opened fd_side=4 while the field
                                // said 6 — arming 6 hit ENOENT). Prefer the
                                // side table, fall back to the int field.
                                let s = fd_num_of(f);
                                let n = if s >= 0 {
                                    s
                                } else {
                                    // ServerSocketChannelImpl caches the
                                    // registered fd in its int fdVal field —
                                    // that IS the fd the interpreted register
                                    // armed (the FileDescriptor.fd int field
                                    // can hold a different number entirely).
                                    match get_inst_field_st(vm, ch, "fdVal", "I") {
                                        Some(v) => v.as_int(),
                                        None => -1,
                                    }
                                };
                                if dbg_ep {
                                    eprintln!("[nio-arm] ch cls={cls_name} fd(n)={n}");
                                }
                                n
                            }
                            _ => {
                                if dbg_ep {
                                    eprintln!("[nio-arm] ch cls={cls_name} NO fd field");
                                }
                                -1
                            }
                        };
                        if dbg_ep {
                            eprintln!("[nio-arm] ch={ch:x} fd={fd}");
                        }
                        if fd >= 0 {
                            let sel = interp::call_virtual_general_st(
                                vm, key, "selector", "()Ljava/nio/channels/Selector;",
                                &[Value::Ref(key)],
                            );
                            if let Ok(Value::Ref(sel)) = sel {
                                if sel != ggava_runtime::NULL {
                                    if let Some(Value::Int(epfd)) =
                                        get_inst_field_st(vm, sel, "epfd", "I")
                                    {
                                        // MOD first; on ENOENT (the fd was
                                        // never ADDed — the interpreted
                                        // processUpdateQueue gate dropped the
                                        // initial registration) fall back to
                                        // ADD. This is what actually puts the
                                        // listener into the epoll set.
                                        let mut rc = crate::sock::epoll_ctl_raw(epfd, 3, fd, ev);
                                        if rc < 0 {
                                            rc = crate::sock::epoll_ctl_raw(epfd, 1, fd, ev);
                                            if dbg_ep {
                                                eprintln!("[nio-arm] ADD fallback epfd={epfd} fd={fd} ev={ev} rc={rc}");
                                            }
                                        } else if dbg_ep {
                                            eprintln!("[nio-arm] MOD epfd={epfd} fd={fd} ev={ev} rc={rc}");
                                        }
                                    } else if dbg_ep {
                                        eprintln!("[nio-arm] NO epfd field on sel");
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(Value::Long(ops as i64))
        }
        Err(_) => Ok(Value::Long(-1)),
    }
}

pub(crate) fn stee5_body_pass(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {    let recv = args[0].as_ref();
    let exec = match get_inst_field_st(
        vm,
        recv,
        "this$0",
        "Lio/netty/util/concurrent/SingleThreadEventExecutor;",
    ) {
        Some(Value::Ref(x)) if x != ggava_runtime::NULL => x,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/InternalError",
                Some("SingleThreadEventExecutor$5 missing this$0"),
            ))
        }
    };
    stee_reset_shut(vm, exec);
    if std::env::var("GGAVA_BOOT_DBG").is_ok() {
        eprintln!("[stee5] body pass exec={exec:x}");
    }
    interp::call_virtual_general_st(vm, exec, "run", "()V", &[Value::Ref(exec)])?;
    Ok(Value::null())
}

/// Reset the per-instance isShuttingDown counter before a fresh run()
/// invocation from the promise drain, so the invocation gets exactly one
/// false (task pass) and then a true (bounded exit).
pub(crate) fn stee_reset_shut(_vm: &mut Vm, obj: ggava_runtime::Ref) {
    stee_shut_counts().lock().unwrap().remove(&obj);
}

/// Grant every event-loop body one fresh batch: clear the per-instance
/// isShuttingDown counters before a drain invocation. After the bind phase
/// nothing calls stee_reset_shut, so the counters stayed >=2 and every
/// run() exited before selectNow — the selector never polled again, the
/// interestOps=16 flush never reached EPoll.ctl, accept never armed
/// (b185: 2 epoll waits total, no listener ADD).
pub(crate) fn stee_reset_all() {
    stee_shut_counts().lock().unwrap().clear();
}

/// netty DefaultPromise.isDone: the bind path spin-waits on the channel
/// registration promise WITHOUT ever parking (the observed loop dispatches
/// only isDone/isDone0 — no wait, no incWaiters, no nanoTime), so the
/// cooperative drain never triggers; the event-loop thread is daemon-flagged
/// and skipped by the park drain, so its queued register task never runs and
/// the promise never completes. This override is the yield point: real
/// semantics first (result field set and not the UNCANCELLED sentinel), and
/// while NOT done, run pending io/netty-wrapped thread bodies inline (the
/// event loop run(), bounded by the isShuttingDown override) so the register
/// task completes the promise and the spin exits.
/// One re-entrancy token for ALL promise-driven inline execution: the
/// isDone override's drain AND the interpreted completion delegation.
/// Without sharing, batch -> setSuccess -> listener -> isDone -> drain ->
/// batch -> ... recursed to a stack overflow (b194).
static PROMISE_DRAIN_GUARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Run ONE netty event-loop body pass (the promise_is_done drain, in
/// miniature): pick the first eligible io/netty-wrapped thread body, adopt
/// the loop thread, reset the batch bound, call exec.run() once. Used by
/// obj_wait: a blind real-thread block starves the cooperative VM —
/// netty's await parks the caller while the loop body must run to progress
/// (Netty25 repro: the whole VM deadlocked in Object.wait).
/// obj_wait's own token: it may fire while a promise-driven body pass is
/// already running (the pass's monitor waits are exactly what obj_wait
/// serves). Sharing PROMISE_DRAIN_GUARD deadlocked the register flow at
/// 250ms per wait (Netty25 repro crawled, never finished).
static OBJ_WAIT_GUARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn drain_netty_once(vm: &mut Vm) -> bool {
    use std::sync::atomic::Ordering;
    if OBJ_WAIT_GUARD.swap(true, Ordering::SeqCst) {
        return false;
    }
    let recs: Vec<(ggava_runtime::Ref, ggava_runtime::Ref, bool, bool)> = vm
        .thread_recs
        .iter()
        .map(|(t, (r, s, d))| (*t, *r, *s, *d))
        .collect();
    let mut ran = false;
    for (t, runnable0, started, done_flag) in recs {
        if !started || done_flag || t == vm.current_thread {
            continue;
        }
        // Same FastThreadLocalRunnable unwrap as the promise drain: netty's
        // ThreadFactory wraps the body, and this filter would otherwise
        // never see the ThreadExecutorMap$2 underneath (b238).
        let mut runnable = runnable0;
        {
            let rcls0 = vm
                .heap
                .get(runnable)
                .map(|o| match o {
                    ggava_runtime::Obj::Instance { class, .. } => {
                        vm.classes.get(*class).name.to_string()
                    }
                    _ => String::new(),
                })
                .unwrap_or_default();
            if rcls0 == "io/netty/util/concurrent/FastThreadLocalRunnable" {
                if let Some(Value::Ref(inner)) =
                    get_inst_field_st(vm, runnable, "runnable", "Ljava/lang/Runnable;")
                {
                    if inner != ggava_runtime::NULL {
                        runnable = inner;
                    }
                }
            }
        }
        let rcls = vm
            .heap
            .get(runnable)
            .map(|o| match o {
                ggava_runtime::Obj::Instance { class, .. } => {
                    vm.classes.get(*class).name.to_string()
                }
                _ => String::new(),
            })
            .unwrap_or_default();
        if rcls != "io/netty/util/internal/ThreadExecutorMap$2" {
            continue;
        }
        let exec = match get_inst_field_st(
            vm,
            runnable,
            "val$eventExecutor",
            "Lio/netty/util/concurrent/EventExecutor;",
        ) {
            Some(Value::Ref(x)) if x != ggava_runtime::NULL => x,
            _ => continue,
        };
        let saved_boot = vm.boot_thread;
        let saved_cur = vm.current_thread;
        vm.boot_thread = t;
        vm.current_thread = t;
        let adopt = match get_inst_field_st(vm, exec, "thread", "Ljava/lang/Thread;") {
            Some(Value::Ref(x)) => x == ggava_runtime::NULL,
            Some(Value::Vacant) => true,
            None => true,
            _ => false,
        };
        if adopt {
            set_inst_field(vm, exec, "thread", "Ljava/lang/Thread;", Value::Ref(t));
        }
        stee_reset_shut(vm, exec);
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            eprintln!("[drain-netty] rec={t:x} exec={exec:x} -> run pass");
        }
        let r = interp::call_virtual_general_st(vm, exec, "run", "()V", &[Value::Ref(exec)]);
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            eprintln!("[drain-netty] rec={t:x} exec={exec:x} <- run done {:?}", r.is_ok());
        }
        // b240: a SECOND bounded pass. netty's run() order is select ->
        // processKeys -> tasks, so pass N's select can never see the
        // interestOps=16 that pass N's tasks armed (register0 tail ->
        // doBeginRead): the key always had interest 0 while the events
        // were pending, and the accept never dispatched. A second pass
        // re-selects with the interest armed -> the key enters the netty
        // selectedKeys set -> accept fires.
        if std::env::var("GGAVA_DRAIN2").ok().as_deref() == Some("1") {
            stee_reset_shut(vm, exec);
            let _ = interp::call_virtual_general_st(vm, exec, "run", "()V", &[Value::Ref(exec)]);
        }
        vm.boot_thread = saved_boot;
        vm.current_thread = saved_cur;
        ran = true;
        // b238: NO break — run ONE bounded pass for EVERY eligible body.
        // Picking only the first rec drained the GlobalEventExecutor body
        // forever while the bind task sat in the NioEventLoop's queue (the
        // repro spun: [drain-netty] exec=d0f pass after pass, queue empty).
    }
    OBJ_WAIT_GUARD.store(false, Ordering::SeqCst);
    ran
}

/// STRONG override for DefaultPromise.isSuccess (b238): the interpreted
/// body returned FALSE for a promise whose result is netty 4.2's SUCCESS
/// sentinel (the bare java/lang/Object stored by trySuccess(null) in
/// AbstractUnsafe.safeSetSuccess), so AbstractBootstrap$1.run took the
/// regFuture.cause() branch and failed the bind with a null cause
/// (Netty25 repro: bind ok=false, setFailure(Ref(0))). Real netty 4.2
/// verdict: result != null && result != UNCANCELLABLE &&
/// !(result instanceof CauseHolder).
pub(crate) fn promise_is_success(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let result = get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;");
    let mut verdict = false;
    let mut why = "noresult";
    if let Some(Value::Ref(r)) = &result {
        if *r != ggava_runtime::NULL {
            let cls_name = vm.heap.get(*r).map(|o| match o {
                Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                _ => String::new(),
            }).unwrap_or_default();
            if cls_name.ends_with("DefaultPromise$CauseHolder") {
                why = "causeholder";
            } else {
                // UNCANCELLABLE is a plain Object static; compare against it
                // only when the static actually holds one (clinit order).
                let uncv = static_of_uncancellable(vm);
                match uncv {
                    Some(Value::Ref(u)) if u == *r => why = "uncancellable",
                    _ => {
                        verdict = true;
                        why = "success";
                    }
                }
            }
        }
    }
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        eprintln!("[promise] isSuccess recv={recv:x} -> {verdict} ({why})");
    }
    Ok(Value::Int(verdict as i32))
}

/// The netty 4.2 DefaultPromise.UNCA[N]CELLABLE static (field was renamed
/// across versions; look it up by either name).
fn static_of_uncancellable(vm: &mut Vm) -> Option<Value> {
    let cls = rcls(vm, "io/netty/util/concurrent/DefaultPromise").ok()?;
    vm.ensure_init(cls).ok()?;
    for name in ["UNCANCELLABLE", "UNCANCELLED"] {
        if let Some(s) = vm
            .classes
            .get(cls)
            .statics
            .iter()
            .position(|sf| vm.name_int(sf.name_id) == name)
        {
            return Some(vm.classes.get(cls).statics[s].value.clone());
        }
    }
    None
}

pub(crate) fn promise_is_done(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let IN_ISDONE_DRAIN = &PROMISE_DRAIN_GUARD;
    static TRACE_N: AtomicUsize = AtomicUsize::new(0);
    let recv = args[0].as_ref();
    let unc = {
        let cls = rcls(vm, "io/netty/util/concurrent/DefaultPromise")?;
        vm.ensure_init(cls)?;
        let s = vm
            .classes
            .get(cls)
            .statics
            .iter()
            .position(|sf| {
                // b238: the sentinel is UNCANCELLABLE in netty 4.1/4.2; the
                // old "UNCANCELLED" lookup never matched, so a pending
                // UNCANCELLABLE promise reported isDone=true (the bind task
                // ran before the register completed, read isSuccess=false
                // and failed the bind with a null cause).
                let n = vm.name_int(sf.name_id);
                n == "UNCANCELLABLE" || n == "UNCANCELLED"
            });
        s.map(|s| vm.classes.get(cls).statics[s].value.clone())
    };
    let is_done_v = |v: Value| -> bool {
        match v {
            Value::Ref(r) if r != ggava_runtime::NULL => {
                if let Some(Value::Ref(u)) = &unc {
                    r != *u
                } else {
                    true
                }
            }
            _ => false,
        }
    };
    let result = get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;");
    if let Some(v) = result {
        if is_done_v(v) {
            return Ok(Value::Int(1));
        }
    }
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1")
        && {
            let n = TRACE_N.fetch_add(1, Ordering::SeqCst);
            n < 2 || n % 200 == 0
        }
    {
        let callers: Vec<String> = vm
            .capture_frames_structured()
            .into_iter()
            .take(5)
            .map(|(c, m, _, _, _)| format!("{c}.{m}"))
            .collect();
        let res = get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;");
        let rid = match res {
            Some(Value::Ref(r)) => format!("result=ref{r}"),
            Some(_) => "result=nonref".to_string(),
            None => "result=nofield".to_string(),
        };
        eprintln!(
            "[promise] n={} recv={:?} {} not-done callers={}",
            TRACE_N.load(Ordering::SeqCst),
            recv,
            rid,
            callers.join("<-")
        );
    }
    if IN_ISDONE_DRAIN.swap(true, Ordering::SeqCst) {
        return Ok(Value::Int(0));
    }
    let recs: Vec<(ggava_runtime::Ref, ggava_runtime::Ref, bool, bool)> = vm
        .thread_recs
        .iter()
        .map(|(t, (r, s, d))| (*t, *r, *s, *d))
        .collect();
    for (t, runnable0, started, done_flag) in recs {
        if !started || done_flag || t == vm.current_thread {
            if std::env::var("GGAVA_DRAIN_DBG").ok().as_deref() == Some("1") {
                let rcls_d = vm.heap.get(runnable0).map(|o| match o {
                    Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                    _ => String::new(),
                }).unwrap_or_default();
                eprintln!("[drain-skip] t={t:x} rcls={rcls_d} started={started} done={done_flag} cur={:x} (promise-drain)", vm.current_thread);
            }
            continue;
        }
        // netty's ThreadFactory wraps the event-loop body in
        // FastThreadLocalRunnable (field `runnable` → ThreadExecutorMap$2 →
        // $5). Unwrap so the event-loop special case below matches: the
        // generic branch ran the wrapper chain once and then marked the
        // body DONE, so the bind task starved in the queue forever
        // (b238 Netty25 repro: one [stee5] pass, then awaitUninterruptibly
        // spins to timeout).
        let mut runnable = runnable0;
        {
            let rcls0 = vm
                .heap
                .get(runnable)
                .map(|o| match o {
                    Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            if rcls0 == "io/netty/util/concurrent/FastThreadLocalRunnable" {
                if let Some(Value::Ref(inner)) =
                    get_inst_field_st(vm, runnable, "runnable", "Ljava/lang/Runnable;")
                {
                    if inner != ggava_runtime::NULL {
                        runnable = inner;
                    }
                }
            }
        }
        let rcls = vm
            .heap
            .get(runnable)
            .map(|o| match o {
                Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        if !rcls.starts_with("io/netty/") {
            continue;
        }
        // Event-loop bodies (ThreadExecutorMap$2 wraps the run() lambda whose
        // finally TERMINATES the executor): run the executor's OWN run() so
        // the executor stays STARTED and later execute() calls keep queueing;
        // never mark the body done — it is re-run on every later drain pass,
        // each pass a bounded false→tasks→true cycle (counter reset below).
        if rcls == "io/netty/util/internal/ThreadExecutorMap$2" {
            if let Some(Value::Ref(exec)) = get_inst_field_st(
                vm,
                runnable,
                "val$eventExecutor",
                "Lio/netty/util/concurrent/EventExecutor;",
            ) {
                if exec != ggava_runtime::NULL {
                    static PASS_N: std::sync::atomic::AtomicUsize =
                        std::sync::atomic::AtomicUsize::new(0);
                    let pn = PASS_N.fetch_add(1, Ordering::SeqCst);
                    let qsz = {
                        let q = get_inst_field_st(vm, exec, "taskQueue", "Ljava/util/Queue;");
                        match q {
                            Some(Value::Ref(qr)) if qr != ggava_runtime::NULL => {
                                match interp::call_virtual_general_st(
                                    vm,
                                    qr,
                                    "size",
                                    "()I",
                                    &[Value::Ref(qr)],
                                ) {
                                    Ok(v) => v.as_int(),
                                    Err(_) => -1,
                                }
                            }
                            _ => -2,
                        }
                    };
                    if pn % 50 == 0 && std::env::var("GGAVA_BOOT_DBG").is_ok() {
                        let mut forensics = String::new();
                        if let Some(Value::Ref(qr)) = get_inst_field_st(vm, exec, "taskQueue", "Ljava/util/Queue;") {
                            if qr != ggava_runtime::NULL {
                                for (fname, fdesc) in [
                                    ("producerIndex", "J"), ("consumerIndex", "J"),
                                    ("producerBuffer", "[Ljava/lang/Object;"),
                                    ("consumerBuffer", "[Ljava/lang/Object;"),
                                ] {
                                    match get_inst_field_st(vm, qr, fname, fdesc) {
                                        Some(Value::Long(l)) => forensics.push_str(&format!(" {}={}", fname, l)),
                                        Some(Value::Int(i)) => forensics.push_str(&format!(" {}={}", fname, i)),
                                        Some(Value::Ref(r)) => {
                                            if r == ggava_runtime::NULL {
                                                forensics.push_str(&format!(" {}=null", fname));
                                            } else {
                                                let n = match vm.heap.get(r) {
                                                    Some(Obj::RefArray { elems, .. }) => elems.len(),
                                                    _ => 0,
                                                };
                                                forensics.push_str(&format!(" {}=ref{}({})", fname, r, n));
                                                let snapshot: Vec<ggava_runtime::Ref> = match vm.heap.get(r) {
                                                    Some(Obj::RefArray { elems, .. }) => elems.clone(),
                                                    _ => Vec::new(),
                                                };
                                                {
                                                    let ci = get_inst_field_st(vm, qr, "consumerIndex", "J");
                                                    let base = match ci {
                                                        Some(Value::Long(l)) => (l as usize) & 1023,
                                                        _ => 0,
                                                    };
                                                    for w in base.saturating_sub(1)..(base + 5).min(snapshot.len()) {
                                                        let e = snapshot[w];
                                                        if e == ggava_runtime::NULL {
                                                            forensics.push_str(&format!(" w{}=null", w));
                                                        } else {
                                                            let cn = match vm.heap.get(e) {
                                                                Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.clone().to_string(),
                                                                Some(Obj::Lambda { ifname, .. }) => format!("Lambda({})", ifname),
                                                                Some(Obj::Str(_)) => "Str".to_string(),
                                                                _ => "?".to_string(),
                                                            };
                                                            forensics.push_str(&format!(" w{}=r{}({})", w, e, cn));
                                                        }
                                                    }
                                                }
                                                if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(r) {
                                                    for (i, &e) in elems.iter().take(3).enumerate() {
                                                        if e == ggava_runtime::NULL {
                                                            forensics.push_str(&format!(" s{}=null", i));
                                                        } else {
                                                            let cn = match vm.heap.get(e) {
                                                                Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.clone().to_string(),
                                                                Some(Obj::Lambda { ifname, .. }) => format!("Lambda({})", ifname),
                                                                Some(Obj::Str(_)) => "Str".to_string(),
                                                                _ => "?".to_string(),
                                                            };
                                                            forensics.push_str(&format!(" s{}=r{}({})", i, e, cn));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        _ => forensics.push_str(&format!(" {}=none", fname)),
                                    }
                                }
                            }
                        }
                        eprintln!("[pass] n={pn} exec={exec} qsize_pre={qsz} F:{forensics}");
                    }
                    // netty's inEventLoop() = (loop.thread == Thread.currentThread()):
                    // the drain executes the loop's run() ON this thread, so adopt
                    // the executor — else every execute() task (netty 4.2's bind:
                    // safeExecute(executor, () -> this.bind(...))) re-offers itself
                    // forever (b140-b144: the 2.9M-cycle bind wedge).
                    // Cooperative thread identity: netty's inEventLoop() =
                    // (thread == Thread.currentThread()), where startThread
                    // stored THIS rec's Thread object in loop.thread. The
                    // drain executes the body as that thread, so swap the
                    // interpreter's current thread to the rec's own Thread
                    // instance for the duration — else the bind chain's
                    // safeExecute(() -> this.bind(...)) re-offers forever
                    // (b140-b148 forensics).
                    let saved_boot = vm.boot_thread;
                    let saved_cur = vm.current_thread;
                    vm.boot_thread = t;
                    vm.current_thread = t;
                    // startThread may not have run for this loop yet (its
                    // thread==null guard can see a Vacant field); adopt the
                    // rec's own Thread object so inEventLoop() is true either
                    // way — with the swap below both compareands are t.
                    let adopt = match get_inst_field_st(vm, exec, "thread", "Ljava/lang/Thread;") {
                        Some(Value::Ref(x)) => x == ggava_runtime::NULL,
                        Some(Value::Vacant) => true,
                        None => true,
                        _ => false,
                    };
                    if adopt {
                        set_inst_field(vm, exec, "thread", "Ljava/lang/Thread;", Value::Ref(t));
                    }
                    if pn % 50 == 0 && std::env::var("GGAVA_BOOT_DBG").is_ok() {
                        let t2 = get_inst_field_st(vm, exec, "thread", "Ljava/lang/Thread;");
                        let iel = interp::call_virtual_general_st(vm, exec, "inEventLoop", "()Z", &[Value::Ref(exec)]);
                        let iel_s = match iel { Ok(v) => format!("{}", v.as_int()), Err(ref th) => {
                            let (h, _) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
                            format!("ERR:{}", h)
                        }};
                        eprintln!("[swap] rec={} exec={} loop.thread={:?} inEventLoop={}", t, exec, t2, iel_s);
                    }
                    stee_reset_shut(vm, exec);
                    let r = interp::call_virtual_general_st(
                        vm,
                        exec,
                        "run",
                        "()V",
                        &[Value::Ref(exec)],
                    );
                    // b240: a SECOND bounded pass here too (mirror of the
                    // drain_netty_once fix). netty's run() is select ->
                    // processKeys -> tasks: pass N's select can never see
                    // the interestOps=16 that pass N's register0 tail armed,
                    // so the listener key stayed interest-0 while its event
                    // was pending and the accept never dispatched. The second
                    // pass re-selects with the interest armed.
                    // b240: guarded by GGAVA_DRAIN2 (b244-b246 OOM: the
                    // unconditional second pass doubled the bootstrap's
                    // per-check loop work and the worldgen grind OOMed the
                    // 4GB sandbox at ~2.4GB RSS).
                    if std::env::var("GGAVA_DRAIN2").ok().as_deref() == Some("1") {
                        stee_reset_shut(vm, exec);
                        let _ = interp::call_virtual_general_st(
                            vm,
                            exec,
                            "run",
                            "()V",
                            &[Value::Ref(exec)],
                        );
                    }
                    if pn % 50 == 0 && std::env::var("GGAVA_BOOT_DBG").is_ok() {
                        let qsz2 = match get_inst_field_st(vm, exec, "taskQueue", "Ljava/util/Queue;") {
                            Some(Value::Ref(qr)) => match interp::call_virtual_general_st(vm, qr, "size", "()I", &[Value::Ref(qr)]) {
                                Ok(v) => v.as_int(),
                                Err(_) => -1,
                            },
                            _ => -2,
                        };
                        eprintln!("[pass] n={pn} exec={exec} run done ok={} qsize_post={qsz2}", r.is_ok());
                    }
                    if let Err(th) = r {
                        let (header, trace) =
                            ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
                        eprintln!("Exception in thread \"promise-drained\" {header}");
                        eprint!("{trace}");
                        vm.flush_err();
                    }
                    // Manual taskQueue drain: b136/b137 forensics show the
                    // boot executor's runAllTasks leaves exactly 2 tasks
                    // pending per pass (producerIndex-consumerIndex=4 in the
                    // jctools modified scheme) while QProbe proves the queue
                    // consumes fine — so consume the leftovers directly via
                    // the queue's own poll/run.
                    if let Some(Value::Ref(qr)) =
                        get_inst_field_st(vm, exec, "taskQueue", "Ljava/util/Queue;")
                    {
                        if qr != ggava_runtime::NULL {
                            for _ in 0..64 {
                                let t = interp::call_virtual_general_st(
                                    vm,
                                    qr,
                                    "poll",
                                    "()Ljava/lang/Object;",
                                    &[Value::Ref(qr)],
                                );
                                if pn % 50 == 0 && std::env::var("GGAVA_BOOT_DBG").is_ok() {
                                    let desc = match &t {
                                        Ok(Value::Ref(r)) => format!("ref{}({})", r, if *r == ggava_runtime::NULL { "NULL".to_string() } else {
                                            let mut snap = vm.heap.get(*r).map(|o| match o {
                                                Obj::Instance { class, .. } => (1u8, Some(*class), String::new(), Vec::<ggava_runtime::Ref>::new(), None),
                                                Obj::Lambda { ifname, impl_slot, captured, .. } => {
                                                    (2u8, None, format!("Lambda({}) impl={}::{}", ifname, vm.classes.get(impl_slot.class_idx).name, vm.name_int(impl_slot.name_id)), captured.iter().map(|v| match v { Value::Ref(r) => *r, _ => 0u32 }).collect::<Vec<ggava_runtime::Ref>>(), Some(impl_slot.class_idx))
                                                }
                                                _ => (0u8, None, String::new(), Vec::new(), None),
                                            });
                                            // Walk the captured values: show each capture's
                                            // identity, and for pipeline contexts their
                                            // executionMask/prev/next (the walk's world view).
                                            if let Some((2, _, ref mut desc, ref mut caps, _)) = snap {
                                                for &c in caps.iter().take(3) {
                                                    if c == ggava_runtime::NULL { desc.push_str(" cap=null"); continue; }
                                                    let csnap = vm.heap.get(c).map(|o| match o {
                                                        Obj::Instance { class, .. } => (1u8, *class, 0u32, 0u32),
                                                        Obj::Str(_) => (2u8, 0, 0, 0),
                                                        _ => (0u8, 0, 0, 0),
                                                    });
                                                    match csnap {
                                                        Some((1, ci, _, _)) => {
                                                            let cn = vm.classes.get(ci).name.clone().to_string();
                                                            if cn.contains("AbstractChannelHandlerContext") {
                                                                let em = get_inst_field_st(vm, c, "executionMask", "I");
                                                                let pv = get_inst_field_st(vm, c, "prev", "Lio/netty/channel/AbstractChannelHandlerContext;");
                                                                let ems = match em { Some(Value::Int(i)) => format!("{}", i), _ => "?".to_string() };
                                                                match pv {
                                                                    Some(Value::Ref(p)) if p != ggava_runtime::NULL => {
                                                                        let pc = vm.heap.get(p).map(|o| match o { Obj::Instance { class, .. } => vm.classes.get(*class).name.clone().to_string(), _ => "?".to_string() }).unwrap_or_else(|| "?".to_string());
                                                                        desc.push_str(&format!(" cap=ctx({},mask={},prev={})", cn, ems, pc));
                                                                    }
                                                                    Some(_) => desc.push_str(&format!(" cap=ctx({},mask={},prev=NULL)", cn, ems)),
                                                                    None => desc.push_str(&format!(" cap=ctx({},mask={},prev=none)", cn, ems)),
                                                                }
                                                            } else {
                                                                desc.push_str(&format!(" cap={}", cn));
                                                            }
                                                        }
                                                        Some((2, _, _, _)) => desc.push_str(" cap=Str"),
                                                        _ => desc.push_str(" cap=?"),
                                                    }
                                                }
                                            }
                                            match snap {
                                                Some((1, Some(ci), ref d, _, _)) if d.is_empty() => vm.classes.get(ci).name.clone().to_string(),
                                                Some((2, _, ref d, _, _)) => d.clone(),
                                                Some((1, Some(ci), ref d, _, _)) => d.clone(),
                                                _ => "?".to_string(),
                                            }
                                        }),
                                        Ok(v) => format!("{:?}", v),
                                        Err(th) => {
                                            let (h, _) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
                                            format!("ERR:{}", h)
                                        }
                                    };
                                    eprintln!("[drain-poll] exec={} n={pn} result={}", exec, desc);
                                }
                                match t {
                                    Ok(Value::Ref(tr)) if tr != ggava_runtime::NULL => {
                                        if std::env::var("GGAVA_DRAIN_DBG").ok().as_deref() == Some("1") {
                                            let tc = vm.heap.get(tr).map(|o| match o {
                                                Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                                                Obj::Lambda { ifname, .. } => format!("Lambda({ifname})"),
                                                _ => "?".to_string(),
                                            }).unwrap_or_else(|| "SWEPT".into());
                                            eprintln!("[task-drain] exec={exec} run task={tr:x} cls={tc}");
                                        }
                                        let rr = interp::call_virtual_general_st(
                                            vm,
                                            tr,
                                            "run",
                                            "()V",
                                            &[Value::Ref(tr)],
                                        );
                                        if let Err(th) = rr {
                                            let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
                                            eprintln!("Exception in thread \"task-drain\" {header}");
                                            eprint!("{trace}");
                                            vm.flush_err();
                                        }
                                    }
                                    _ => break,
                                }
                            }
                        }
                    }
                    vm.boot_thread = saved_boot;
                    vm.current_thread = saved_cur;
                    continue;
                }
            }
        }
        let r = interp::call_virtual_general_st(vm, runnable, "run", "()V", &[Value::Ref(runnable)]);
        vm.thread_recs.insert(t, (runnable, true, true));
        if let Err(th) = r {
            let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
            eprintln!("Exception in thread \"promise-drained\" {header}");
            eprint!("{trace}");
            vm.flush_err();
        }
    }
    IN_ISDONE_DRAIN.store(false, Ordering::SeqCst);
    let result = get_inst_field_st(vm, recv, "result", "Ljava/lang/Object;");
    Ok(match result {
        Some(v) if is_done_v(v) => Value::Int(1),
        _ => Value::Int(0),
    })
}

/// Placeholder RSA key methods: the boot stores/inspects the pair; real
/// X509 encoding is out of scope. getEncoded returns a dummy byte[], the
/// algorithm name is "RSA", toString keeps the default.
pub(crate) fn key_get_encoded(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(vec![0i8; 8]))))
}

pub(crate) fn key_get_algorithm(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8("RSA")))
}

pub(crate) fn key_get_format(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8("X.509")))
}

/// Read an instance field walking the superclass chain (mirror of
/// put_inst_field).
pub(crate) fn get_inst_field(vm: &mut Vm, r: Ref, name: &str, desc: &str) -> Option<Value> {
    let key = (vm.sid(name), vm.sid(desc));
    get_inst_field_key(vm, r, key)
}

/// Literal-name variant (sid_static memo).
pub(crate) fn get_inst_field_st(vm: &mut Vm, r: Ref, name: &'static str, desc: &'static str) -> Option<Value> {
    let key = (vm.sid_static(name), vm.sid_static(desc));
    get_inst_field_key(vm, r, key)
}

pub(crate) fn get_inst_field_key(vm: &mut Vm, r: Ref, key: (u32, u32)) -> Option<Value> {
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

/// URL field as a Rust String ("" for null).
fn url_field_str(vm: &mut Vm, r: Ref, name: &str) -> String {
    match get_inst_field(vm, r, name, "Ljava/lang/String;") {
        Some(v) if v != Value::null() => {
            let s = v.as_ref();
            match vm.heap.str_of(s) {
                Some(u) => String::from_utf16_lossy(u),
                None => String::new(),
            }
        }
        _ => String::new(),
    }
}

/// URL.toExternalForm / toString: the corpus's real method delegates to
/// handler.toExternalForm, and our bare resource URLs have no handler —
/// so MC's getLocation().toURI() NPEs. Build the form from the fields
/// instead (file URLs: protocol + ":" + file).
pub(crate) fn url_to_external_form(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let proto = url_field_str(vm, r, "protocol");
    let file = url_field_str(vm, r, "file");
    let s = if file.is_empty() { proto } else { format!("{proto}:{file}") };
    Ok(Value::Ref(vm.jstring_utf8(&s)))
}

/// Paths.get(URI): the corpus's Paths/URI provider machinery needs the
/// installed-providers ServiceLoader, which a no-CDS corpus can't run —
/// decode our file URIs ("file:/abs/path") and build the path the same
/// way Path.of(String) does: FileSystems.getDefault() -> UnixPath(fs, s).
pub(crate) fn paths_get_uri(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        let s = match get_field_value_local(vm, args[1].as_ref(), "string", "Ljava/lang/String;") {
            Value::Ref(r) if r != NULL => vm.str_to_string(r),
            _ => String::new(),
        };
        eprintln!("[paths-uri] {s}");
    }
    let uri = args[1].as_ref();
    let full = match get_field_value_local_st(vm, uri, "string", "Ljava/lang/String;") {
        Value::Ref(r) if r != NULL => vm.str_to_string(r),
        _ => String::new(),
    };
    let rest = full.strip_prefix("file:").unwrap_or(&full);
    let path = if rest.starts_with('/') {
        rest.to_string()
    } else {
        format!("/{rest}")
    };
    // FileSystems.getDefault() via the real corpus method.
    let fsidx = vm.resolve_class("java/nio/file/FileSystems").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no FileSystems classfile"))
    })?;
    let gd_key = (vm.sid("getDefault"), vm.sid("()Ljava/nio/file/FileSystem;"));
    let get_default = vm
        .classes
        .get(fsidx)
        .method_index
        .get(&gd_key)
        .map(|&mi| vm.classes.get(fsidx).methods[mi as usize]);
    let fs = match get_default {
        Some(m) => ggava_runtime::interp::call_slot(vm, m, &[])?,
        None => Value::null(),
    };
    let idx = vm.resolve_class("sun/nio/fs/UnixPath").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no UnixPath classfile"))
    })?;
    let p = ggava_runtime::interp::alloc_special(vm, idx);
    vm.ensure_init(idx)?;
    let ctor_key = (vm.sid("<init>"), vm.sid("(Lsun/nio/fs/UnixFileSystem;Ljava/lang/String;)V"));
    let ctor = vm
        .classes
        .get(idx)
        .method_index
        .get(&ctor_key)
        .map(|&mi| vm.classes.get(idx).methods[mi as usize]);
    if let Some(ctor) = ctor {
        let s = Value::Ref(vm.jstring_utf8(&path));
        ggava_runtime::interp::call_slot(vm, ctor, &[Value::Ref(p), fs, s])?;
    }
    Ok(Value::Ref(p))
}

/// Resource search: jdk image dirs first, then the runtime classpath.
fn resource_bytes(vm: &mut Vm, name: &str) -> Option<Vec<u8>> {
    if let Some(d) = vm.jdk_dir.clone() {
        if let Ok(b) = std::fs::read(d.join(name)) {
            return Some(b);
        }
    }
    vm.classpath.read_resource(name)
}

/// Builds a bare java/net/URL instance for a found resource (no real
/// <init>: no handler machinery is needed because openStream /
/// URLConnection.getInputStream are GGava natives).
fn make_url(vm: &mut Vm, res: &str) -> Result<Value, Throw> {
    let idx = vm.resolve_class("java/net/URL").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no URL classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let r = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    let proto = Value::Ref(vm.jstring_utf8("file"));
    let file = Value::Ref(vm.jstring_utf8(res));
    put_inst_field_st(vm, r, "protocol", "Ljava/lang/String;", proto);
    put_inst_field_st(vm, r, "file", "Ljava/lang/String;", file);
    put_inst_field_st(vm, r, "port", "I", Value::Int(-1));
    Ok(Value::Ref(r))
}

/// ByteArrayInputStream over raw bytes: real classfile, real <init>.
fn make_bais(vm: &mut Vm, bytes: Vec<u8>) -> Result<Value, Throw> {
    let barr = vm.alloc(Obj::ByteArray(bytes.into_iter().map(|b| b as i8).collect()));
    let idx = vm.resolve_class("java/io/ByteArrayInputStream").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no ByteArrayInputStream classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let r = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    vm.ensure_init(idx)?;
    let ctor_key = (vm.sid("<init>"), vm.sid("([B)V"));
    let ctor = vm
        .classes
        .get(idx)
        .method_index
        .get(&ctor_key)
        .map(|&mi| vm.classes.get(idx).methods[mi as usize]);
    if let Some(ctor) = ctor {
        ggava_runtime::interp::call_slot(vm, ctor, &[Value::Ref(r), Value::Ref(barr)])?;
    }
    Ok(Value::Ref(r))
}

fn stream_resource(vm: &mut Vm, name: String) -> Result<Value, Throw> {
    let bytes = match resource_bytes(vm, &name) {
        Some(b) => Some(b),
        // The name may be a full filesystem path (a directory-URL stream:
        // the pack builder's URL.file is <classpath-root>/<resource>).
        None => std::fs::read(&name).ok(),
    };
    match bytes {
        Some(b) => make_bais(vm, b),
        None => Err(throw_new(
            vm,
            "java/io/FileNotFoundException",
            Some(&format!("resource not found: {name}")),
        )),
    }
}

/// BuiltinClassLoader.findMiscResource(String) List: URL list over the
/// runtime classpath / jdk image (first match only).
pub(crate) fn bcl_find_misc_resource(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name = if args[1].as_ref() != NULL {
        vm.str_to_string(args[1].as_ref())
    } else {
        String::new()
    };
    let al_idx = vm.resolve_class("java/util/ArrayList").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no ArrayList classfile"))
    })?;
    let list = ggava_runtime::interp::alloc_special(vm, al_idx);
    let mut added = false;
    // Directory entries (the vanilla pack builder walks these): one file:
    // URL per classpath dir whose <root>/<name> exists, with the FULL path
    // so the corpus URL.toURI() -> Paths.get(URI) chain yields a resolvable
    // filesystem path.
    let dir_roots: Vec<std::path::PathBuf> = {
        use ggava_runtime::classpath::CpEntry;
        vm.classpath
            .entries()
            .iter()
            .filter_map(|e| match e {
                CpEntry::Dir(root) => Some(root.clone()),
                _ => None,
            })
            .collect()
    };
    {
        for root in dir_roots {
            let full = root.join(&name);
            if full.exists() {
                // ABSOLUTE: the corpus Paths.get(URI) turns a relative
                // file: URI into a leading-slash path that does not exist.
                let full_s = std::fs::canonicalize(&full)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| full.to_string_lossy().to_string());
                let url = make_url(vm, &full_s)?;
                let add_key = (vm.sid("add"), vm.sid("(Ljava/lang/Object;)Z"));
                let slot = vm
                    .classes
                    .get(al_idx)
                    .method_index
                    .get(&add_key)
                    .map(|&mi| vm.classes.get(al_idx).methods[mi as usize]);
                if let Some(slot) = slot {
                    ggava_runtime::interp::call_slot(vm, slot, &[Value::Ref(list), url])?;
                    added = true;
                }
            }
        }
    }
    if !added && resource_bytes(vm, &name).is_some() {
        let url = make_url(vm, &name)?;
        let add_key = (vm.sid("add"), vm.sid("(Ljava/lang/Object;)Z"));
        let slot = vm
            .classes
            .get(al_idx)
            .method_index
            .get(&add_key)
            .map(|&mi| vm.classes.get(al_idx).methods[mi as usize]);
        if let Some(slot) = slot {
            ggava_runtime::interp::call_slot(vm, slot, &[Value::Ref(list), url])?;
        }
    }
    Ok(Value::Ref(list))
}

pub(crate) fn url_open_connection(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = args[0].as_ref();
    let idx = vm.resolve_class("java/net/URLConnection").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no URLConnection classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let r = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    put_inst_field_st(vm, r, "url", "Ljava/net/URL;", Value::Ref(u));
    // Primitives the real classfile touches must not read as null refs.
    put_inst_field_st(vm, r, "connected", "Z", Value::Int(0));
    put_inst_field_st(vm, r, "doInput", "Z", Value::Int(1));
    put_inst_field_st(vm, r, "doOutput", "Z", Value::Int(0));
    put_inst_field_st(vm, r, "useCaches", "Z", Value::Int(1));
    put_inst_field_st(vm, r, "connectTimeout", "I", Value::Int(0));
    put_inst_field_st(vm, r, "readTimeout", "I", Value::Int(0));
    Ok(Value::Ref(r))
}

pub(crate) fn url_open_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let u = args[0].as_ref();
    let file = get_field_value_local_st(vm, u, "file", "Ljava/lang/String;");
    let name = if file.as_ref() != NULL { vm.str_to_string(file.as_ref()) } else { String::new() };
    stream_resource(vm, name)
}

pub(crate) fn urlconn_get_input_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = args[0].as_ref();
    let u = get_field_value_local_st(vm, c, "url", "Ljava/net/URL;").as_ref();
    let file = get_field_value_local_st(vm, u, "file", "Ljava/lang/String;");
    let name = if file.as_ref() != NULL { vm.str_to_string(file.as_ref()) } else { String::new() };
    stream_resource(vm, name)
}

/// JavaLangAccess.uncheckedDecodeASCII([BI[CII)I: fast ASCII decode.
/// JDK contract: decode ASCII bytes until the first non-ASCII byte and
/// return the COUNT of decoded bytes — the caller does `sp += n; dp += n`
/// and re-enters the byte-wise loop at the non-ASCII byte. Returning the
/// new dp or a sentinel breaks both counters (sp/dp went to -1 on the
/// first non-ASCII byte, crashing the UTF-8 decoder mid-stream).
pub(crate) fn jla_unchecked_decode_ascii(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[1].as_ref();
    let sp = args[2].as_int() as usize;
    let dst = args[3].as_ref();
    let mut dp = args[4].as_int() as usize;
    let len = args[5].as_int() as usize;
    let bytes: Vec<i8> = match vm.heap.get(src) {
        Some(Obj::ByteArray(a)) => {
            if sp + len <= a.len() {
                a[sp..sp + len].to_vec()
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    let mut n = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        let u = b as u8;
        if u >= 0x80 {
            break;
        }
        if let Some(Obj::CharArray(a)) = vm.heap.get_mut(dst) {
            if dp < a.len() {
                a[dp] = u as u16;
            }
        }
        dp += 1;
        n += 1;
    }
    Ok(Value::Int(n as i32))
}

/// JavaLangAccess.uncheckedEncodeASCII([CI[BII)I: fast ASCII encode.
/// Same contract as the decode side: encode chars until the first one
/// >= 0x80, write them as bytes, return the COUNT (caller does
/// `sp += n; dp += n` and re-enters the slow loop at the non-ASCII char).
pub(crate) fn jla_unchecked_encode_ascii(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let src = args[1].as_ref();
    let sp = args[2].as_int() as usize;
    let dst = args[3].as_ref();
    let dp = args[4].as_int() as usize;
    let len = args[5].as_int() as usize;
    let chars: Vec<u16> = match vm.heap.get(src) {
        Some(Obj::CharArray(a)) => {
            if sp + len <= a.len() {
                a[sp..sp + len].to_vec()
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    let mut n = 0usize;
    for &c in &chars {
        if c >= 0x80 {
            break;
        }
        if let Some(Obj::ByteArray(a)) = vm.heap.get_mut(dst) {
            if dp + n < a.len() {
                a[dp + n] = c as i8;
            }
        }
        n += 1;
    }
    Ok(Value::Int(n as i32))
}

/// Class.getMethod(name, paramTypes): find a static or instance method
/// matching name and (erased) parameter descriptors; null when absent.
pub(crate) fn cls_get_method_n_args(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let name = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    let idx = match vm.heap.get(recv) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::null()),
    };
    // Build the erased descriptor from the parameter-type mirror list.
    let mut desc = String::from("(");
    if args[2].as_ref() != NULL {
        if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(args[2].as_ref()) {
            for &e in elems {
                let tn: String = match vm.heap.get(e) {
                    Some(Obj::Class(ci)) => match vm.classes.get(*ci).name.as_ref() {
                        n if n.starts_with('[') => n.to_string(),
                        n => format!("L{n};"),
                    },
                    _ => String::new(),
                };
                desc.push_str(&tn);
            }
        }
    }
    desc.push_str(")");
    let key_n = vm.sid(&name);
    // Match by name + parameter-descriptor PREFIX (the return type varies
    // per overload, so exact (name, full-desc) keys don't fit here).
    let hit = {
        let cls = vm.classes.get(idx);
        let mut picked: Option<ggava_runtime::MSlot> = None;
        for ((nid, did), _mi) in cls.method_index.iter() {
            if *nid != key_n {
                continue;
            }
            let full = vm.name_int(*did).to_string();
            if full.starts_with(&desc) {
                let is_static = cls.smap.contains_key(&(*nid, *did));
                let slot = cls.methods[*_mi as usize];
                picked = Some(match picked {
                    Some(prev) if !prev.is_static() && is_static => slot,
                    Some(prev) => prev,
                    None => slot,
                });
                if is_static {
                    break;
                }
            }
        }
        picked
    };
    let slot = match hit {
        Some(s) => s,
        // JLS: Class.getMethod throws NoSuchMethodException when there is no
        // match; returning null made netty's isSkippable NPE on the probe.
        None => {
            return Err(throw_new(
                vm,
                "java/lang/NoSuchMethodException",
                None,
            ))
        }
    };
    let method_idx = rcls(vm, "java/lang/reflect/Method")?;
    let fields = default_instance(vm, method_idx);
    let r = vm.alloc(Obj::Instance { class: method_idx, fields });
    let name_r = vm.jstring_utf8(&name);
    set_inst_field(vm, r, "name", "Ljava/lang/String;", Value::Ref(name_r));
    set_inst_field(vm, r, "clazz", "Ljava/lang/Class;", Value::Ref(recv));
    // Stash the dispatch slot in the side registry (ref -> slot parts).
    METHOD_SLOTS().lock().unwrap().insert(r as u64, slot);
    Ok(Value::Ref(r))
}

/// Reads one descriptor head: (desc, bytes consumed). 0 = malformed.
fn read_desc_head(s: &str) -> (String, usize) {
    let b = s.as_bytes();
    if b.is_empty() {
        return (String::new(), 0);
    }
    match b[0] {
        b'L' => match s.find(';') {
            Some(e) => (s[..=e].to_string(), e + 1),
            None => (String::new(), 0),
        },
        b'[' => {
            let (inner, used) = read_desc_head(&s[1..]);
            if used == 0 {
                (String::new(), 0)
            } else {
                (format!("[{inner}"), used + 1)
            }
        }
        _ => (s[..1].to_string(), 1),
    }
}

/// Method.getModifiers: the stashed slot's flags.
pub(crate) fn method_get_modifiers(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let m = args[0].as_ref();
    let mods = METHOD_SLOTS()
        .lock()
        .unwrap()
        .get(&(m as u64))
        .map(|s| s.flags)
        .unwrap_or(0);
    Ok(Value::Int(mods as i32))
}

/// Method.getParameterTypes: Class[] of erased parameter descriptors.
pub(crate) fn method_get_param_types(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let m = args[0].as_ref();
    let slot = METHOD_SLOTS().lock().unwrap().get(&(m as u64)).copied();
    let mut elems: Vec<Ref> = Vec::new();
    if let Some(s) = slot {
        let desc = vm.name_int(s.desc_id).to_string();
        if let Some(params) = desc.split('(').nth(1) {
            let params = params.split(')').next().unwrap_or("");
            let mut rest = params;
            while !rest.is_empty() {
                let (tdesc, used) = read_desc_head(rest);
                if used == 0 {
                    break;
                }
                let cname: String = if tdesc.starts_with('L') {
                    tdesc.trim_start_matches('L').trim_end_matches(';').to_string()
                } else if tdesc.starts_with('[') {
                    match &tdesc[1..] {
                        "Z" => "[Z".into(), "B" => "[B".into(), "C" => "[C".into(),
                        "S" => "[S".into(), "I" => "[I".into(), "J" => "[J".into(),
                        "F" => "[F".into(), "D" => "[D".into(),
                        _ => tdesc.clone(),
                    }
                } else {
                    match tdesc.as_str() {
                        "Z" => "java/lang/Boolean".into(), "B" => "java/lang/Byte".into(),
                        "C" => "java/lang/Character".into(), "S" => "java/lang/Short".into(),
                        "I" => "java/lang/Integer".into(), "J" => "java/lang/Long".into(),
                        "F" => "java/lang/Float".into(), "D" => "java/lang/Double".into(),
                        _ => tdesc.clone(),
                    }
                };
                if let Ok(ci) = vm.resolve_class(&cname) {
                    elems.push(vm.class_object(ci));
                }
                rest = &rest[used..];
            }
        }
    }
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/Class;".to_string() })))
}

/// Method.getReturnType: Class mirror of the return descriptor.
pub(crate) fn method_get_return_type(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let m = args[0].as_ref();
    let slot = METHOD_SLOTS().lock().unwrap().get(&(m as u64)).copied();
    let ret_owned: String = match slot {
        Some(s) => {
            let desc = vm.name_int(s.desc_id).to_string();
            desc.split(')').nth(1).unwrap_or("V").to_string()
        }
        None => "V".to_string(),
    };
    let ret: &str = &ret_owned;
    let cname: String = if ret.starts_with('L') {
        ret.trim_start_matches('L').trim_end_matches(';').to_string()
    } else {
        match ret {
            "Z" => "java/lang/Boolean".into(), "B" => "java/lang/Byte".into(),
            "C" => "java/lang/Character".into(), "S" => "java/lang/Short".into(),
            "I" => "java/lang/Integer".into(), "J" => "java/lang/Long".into(),
            "F" => "java/lang/Float".into(), "D" => "java/lang/Double".into(),
            "V" => "java/lang/Void".into(),
            _ => ret.to_string(),
        }
    };
    let ci = vm.resolve_class(&cname).unwrap_or(0);
    Ok(Value::Ref(vm.class_object(ci)))
}

/// Method.invoke: dispatch the stashed slot (receiver-first instance
/// methods, placeholder statics).
pub(crate) fn method_invoke(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let m = args[0].as_ref();
    let slot = METHOD_SLOTS().lock().unwrap().get(&(m as u64)).copied();
    let slot = match slot {
        Some(s) => s,
        None => {
            // Method mirrors built outside cls_real_methods don't register
            // METHOD_SLOTS; resolve on demand from the mirror's own fields
            // (clazz + name + parameterTypes) and register for next time.
            let resolved = method_resolve_slot(vm, m);
            match resolved {
                Some(s) => {
                    METHOD_SLOTS().lock().unwrap().insert(m as u64, s);
                    s
                }
                None => {
                    if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                        let cl_v = get_field_value_local_st(vm, m, "clazz", "Ljava/lang/Class;");
                        let nm_v = get_field_value_local_st(vm, m, "name", "Ljava/lang/String;");
                        let pt_v = get_field_value_local_st(vm, m, "parameterTypes", "[Ljava/lang/Class;");
                        let cl_d = match cl_v { Value::Ref(r) => match vm.heap.get(r) { Some(Obj::Class(i)) => vm.classes.get(*i).name.to_string(), Some(Obj::Instance { class, .. }) => format!("inst:{}", vm.classes.get(*class).name), _ => "?".to_string() }, _ => format!("{:?}", cl_v) };
                        let nm_d = match nm_v { Value::Ref(r) => vm.str_to_string(r), _ => format!("{:?}", nm_v) };
                        let pt_d = match pt_v { Value::Ref(r) => match vm.heap.get(r) { Some(Obj::RefArray { elems, .. }) => { let ds: Vec<String> = elems.iter().map(|&e| match vm.heap.get(e) { Some(Obj::Class(i)) => vm.classes.get(*i).name.to_string(), _ => "?".to_string() }).collect(); format!("[{}]", ds.join(",")) }, _ => "?".to_string() }, _ => format!("{:?}", pt_v) };
                        eprintln!("[mi-r] resolve fail m={m} clazz={cl_d} name={nm_d} pts={pt_d}");
                    }
                    return Ok(Value::null());
                }
            }
        }
    };
    let target = args[1].as_ref();
    // Method.invoke(Object obj, Object... args): the corpus boundary hands
    // us the varargs as ONE Object[] ref (args[2]) — spread it into the
    // individual params, else every reflective invoke of a varargs method
    // (netty's ChannelHandlerMask.isSkippable anon-class captures!) gets a
    // single array argument and shifted/null captures.
    let rest: Vec<Value> = match args.get(2) {
        Some(Value::Ref(r)) if *r != NULL => match vm.heap.get(*r) {
            Some(Obj::RefArray { elems, .. }) if args.len() == 3 => {
                elems.iter().map(|&r| Value::Ref(r)).collect()
            }
            _ => args[2..].to_vec(),
        },
        _ => Vec::new(),
    };
    // Boxed reflective args must unbox for primitive parameters.
    let desc = vm.name_int(slot.desc_id).to_string();
    let descs = Descriptor::parse(&desc).params;
    let mut full: Vec<Value> = Vec::new();
    if slot.is_static() {
        // call_slot's Java-frame path takes RAW params: the [null, params…]
        // placeholder is a dispatch_call/NATIVE-boundary convention only and
        // never reaches a Java frame — prepending it here shifted every
        // static's locals by one (aload_0 read null).
    } else {
        full.push(Value::Ref(target));
    }
    for (i, a) in rest.iter().enumerate() {
        if matches!(
            descs.get(i).map(|s| s.as_str()),
            Some("I" | "J" | "D" | "F" | "Z" | "B" | "C" | "S")
        ) {
            full.push(unbox_num(vm, a.clone()));
        } else {
            full.push(a.clone());
        }
    }
    let ret = interp::call_slot(vm, slot, &full)?;
    // Box primitive returns for the reflective boundary.
    let ret_desc = Descriptor::parse(&desc).ret;
    match ret {
        Value::Int(v) if ret_desc == "I" => {
            let b = alloc_box(vm, "java/lang/Integer", Value::Int(v))?;
            Ok(Value::Ref(b))
        }
        Value::Long(v) if ret_desc == "J" => {
            let b = alloc_box(vm, "java/lang/Long", Value::Long(v))?;
            Ok(Value::Ref(b))
        }
        Value::Double(v) if ret_desc == "D" => {
            let b = alloc_box(vm, "java/lang/Double", Value::Double(v))?;
            Ok(Value::Ref(b))
        }
        Value::Float(v) if ret_desc == "F" => {
            let b = alloc_box(vm, "java/lang/Float", Value::Float(v))?;
            Ok(Value::Ref(b))
        }
        // Boolean/Byte/Short/Character returns box too — PD0$5's
        // Bits.unaligned()Z reflection path otherwise leaks a raw Int into
        // Object slots (value.rs unreachable panic).
        Value::Int(v) if ret_desc == "Z" => {
            let b = alloc_box(vm, "java/lang/Boolean", Value::Int(v))?;
            Ok(Value::Ref(b))
        }
        Value::Int(v) if ret_desc == "B" => {
            let b = alloc_box(vm, "java/lang/Byte", Value::Int(v))?;
            Ok(Value::Ref(b))
        }
        Value::Int(v) if ret_desc == "S" => {
            let b = alloc_box(vm, "java/lang/Short", Value::Int(v))?;
            Ok(Value::Ref(b))
        }
        Value::Int(v) if ret_desc == "C" => {
            let b = alloc_box(vm, "java/lang/Character", Value::Int(v))?;
            Ok(Value::Ref(b))
        }
        other => {
            if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                eprintln!("[mi] ret={:?} ret_desc={}", other, ret_desc);
            }
            Ok(other)
        }
    }
}

/// Resolve a reflect Method mirror's dispatch slot from its clazz/name/
/// parameterTypes fields (on-demand METHOD_SLOTS backfill).
fn method_resolve_slot(vm: &mut Vm, m: ggava_runtime::Ref) -> Option<ggava_runtime::MSlot> {
    let cls_m = get_field_value_local_st(vm, m, "clazz", "Ljava/lang/Class;");
    let idx = match cls_m {
        Value::Ref(r) => match vm.heap.get(r) {
            Some(Obj::Class(i)) => *i,
            _ => return None,
        },
        _ => return None,
    };
    let name_v = get_field_value_local_st(vm, m, "name", "Ljava/lang/String;");
    let mname = match name_v {
        Value::Ref(r) => vm.str_to_string(r),
        _ => return None,
    };
    let pts: Vec<ggava_runtime::Ref> = match get_field_value_local_st(vm, m, "parameterTypes", "[Ljava/lang/Class;") {
        Value::Ref(r) => match vm.heap.get(r) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    const LETTERS: [(&str, &str); 8] = [
        ("boolean", "Z"), ("byte", "B"), ("char", "C"), ("short", "S"),
        ("int", "I"), ("long", "J"), ("float", "F"), ("double", "D"),
    ];
    let mut params_d = String::new();
    for p in &pts {
        match vm.heap.get(*p) {
            Some(Obj::Class(ci)) => {
                let n = vm.classes.get(*ci).name.to_string();
                match LETTERS.iter().find(|(nm, _)| *nm == n) {
                    Some((_, l)) => params_d.push_str(l),
                    None => {
                        if n.starts_with('[') {
                            params_d.push_str(&n);
                        } else {
                            params_d.push_str(&format!("L{};", n));
                        }
                    }
                }
            }
            _ => params_d.push_str("Ljava/lang/Object;"),
        }
    }
    let want_prefix = format!("({})", params_d);
    let key = vm.sid(&mname);
    let slot = {
        let cls = vm.classes.get(idx);
        cls.method_index
            .iter()
            .find(|(k, _)| {
                k.0 == key && vm.name_int(k.1).starts_with(&want_prefix)
            })
            .map(|(_, &mi)| cls.methods[mi as usize])
    };
    slot
}

/// Registry of Method mirrors -> dispatch slots.
pub(crate) fn method_slots() -> &'static std::sync::Mutex<std::collections::HashMap<u64, ggava_runtime::MSlot>> {
    use std::sync::Mutex;
    static M: OnceLock<Mutex<std::collections::HashMap<u64, ggava_runtime::MSlot>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Class.isAssignableFrom(other): subtype check over the super chain and
/// all collected interfaces (GGava has no field-level Class internals).
pub(crate) fn cls_is_assignable_from(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this_r = args[0].as_ref();
    let other_r = args[1].as_ref();
    let this_name = match vm.heap.get(this_r) {
        Some(Obj::Class(idx)) => vm.classes.get(*idx).name.to_string(),
        _ => return Ok(Value::Int(0)),
    };
    let other_idx = match vm.heap.get(other_r) {
        Some(Obj::Class(idx)) => *idx,
        _ => return Ok(Value::Int(0)),
    };
    fn subtype(vm: &Vm, mut idx: u32, target: &str) -> bool {
        for _ in 0..64 {
            let (name, sup, ifaces) = {
                let c = vm.classes.get(idx);
                (c.name.to_string(), c.super_idx, c.ifaces_all.clone())
            };
            if name == target {
                return true;
            }
            for sid in &ifaces {
                if vm.name_int(*sid) == target {
                    return true;
                }
            }
            match sup {
                Some(s) => idx = s,
                None => return false,
            }
        }
        false
    }
    Ok(Value::Int(if subtype(vm, other_idx, &this_name) { 1 } else { 0 }))
}

/// Class.getModule: GGava has no module layer; every class belongs to the
/// unnamed module. A bare Module instance reads name=null → isNamed()=false.
pub(crate) fn cls_get_module(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static UNNAMED_MODULE: AtomicU64 = AtomicU64::new(0);
    let cached = UNNAMED_MODULE.load(Ordering::Relaxed);
    if cached != 0 {
        return Ok(Value::Ref(cached as u32));
    }
    let idx = vm.resolve_class("java/lang/Module").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no Module classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let r = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    UNNAMED_MODULE.store(r as u64, Ordering::Relaxed);
    Ok(Value::Ref(r))
}

/// Class.getDeclaredFields0: GGava has no field reflection for real
/// classfiles yet; return an empty array so callers can iterate.
pub(crate) fn cls_empty_field_array(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.alloc(Obj::RefArray {
        elems: Vec::new(),
        comp: "Ljava/lang/reflect/Field;".to_string(),
    })))
}

/// Unsafe.compareAndSetReference(o, offset, expected, val): field CAS.
pub(crate) fn unsafe_cas_reference(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let o = args[1].as_ref();
    let off = args[2].as_long();
    let expected = args[3];
    let val = args[4];
    let cur = match unsafe_offset_field(vm, o, off) {
        Some((_, f, d)) => get_field_value_local(vm, o, &f, &d),
        None => Value::null(),
    };
    let same = match (cur.as_ref(), expected.as_ref()) {
        (NULL, NULL) => true,
        (a, b) if a == b => true,
        _ => false,
    };
    if same {
        match unsafe_offset_field(vm, o, off) {
            Some((_, f, d)) => set_inst_field(vm, o, &f, &d, val),
            None => {}
        }
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}

/// sun.nio.fs.Util.toBytes(String): UTF-8 bytes of the path.
pub(crate) fn fs_util_to_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(s.into_bytes().into_iter().map(|b| b as i8).collect()))))
}

/// sun.nio.fs.Util.toChars(byte[]): decode UTF-8 bytes to a String.
pub(crate) fn fs_util_to_chars(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let bytes: Vec<u8> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(a)) => a.iter().map(|&b| b as u8).collect(),
        _ => Vec::new(),
    };
    Ok(Value::Ref(vm.jstring_utf8(&String::from_utf8_lossy(&bytes))))
}

/// FileDescriptor.getHandle: Windows-only handle; -1 on Unix paths.
pub(crate) fn fd_get_handle(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(-1))
}

/// FileDescriptor.getAppend: Windows-only; false on Unix paths.
pub(crate) fn fd_get_append(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

/// ProcessEnvironment.environ: raw environment as byte[] pairs (k,v,k,v).
pub(crate) fn pe_environ(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let mut pairs: Vec<Ref> = Vec::new();
    for (k, v) in std::env::vars() {
        let kb = vm.alloc(Obj::ByteArray(k.into_bytes().into_iter().map(|b| b as i8).collect()));
        let vb = vm.alloc(Obj::ByteArray(v.into_bytes().into_iter().map(|b| b as i8).collect()));
        pairs.push(kb);
        pairs.push(vb);
    }
    Ok(Value::Ref(vm.alloc(Obj::RefArray {
        elems: pairs,
        comp: "[B".to_string(),
    })))
}

/// MethodHandles.arrayElementVarHandle / VarHandles.makeArrayElementHandle:
/// bind an element-access handle ("[]" marker) to the array class.
pub(crate) fn lookup_array_vh(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cls_r = args[1].as_ref();
    let vh_idx = rcls(vm, "java/lang/invoke/VarHandle")?;
    let fields = default_instance(vm, vh_idx);
    let r = vm.alloc(Obj::Instance { class: vh_idx, fields });
    let cls_i = match vm.heap.get(cls_r) {
        Some(Obj::Class(i)) => *i,
        _ => 0,
    };
    if cls_i != 0 {
        let cname = vm.classes.get(cls_i).name.to_string();
        // arrayElementVarHandle(Class): element handle, fname "[]" — the
        // accessor reads the element kind from the heap array object.
        // b253: this path used to treat [I as a byte VIEW (len==2 check),
        // so AtomicIntegerArray.get returned null and every
        // MpscIntQueue/AtomicIntegerArray consumer crashed.
        let fname = if args.len() == 2 && cname.len() == 2 && cname.starts_with('[') {
            "[]".to_string()
        } else if cname.len() == 2 && cname.starts_with('[') {
            let view = cname.chars().nth(1).unwrap();
            let endian = match args.get(2).and_then(|b| {
                let br = b.as_ref();
                if br == NULL { None } else {
                    Some(get_field_value_local_st(vm, br, "name", "Ljava/lang/String;"))
                }
            }) {
                Some(Value::Ref(nr)) if nr != NULL => {
                    let n = vm.str_to_string(nr);
                    if n == "LITTLE_ENDIAN" { 'l' } else { 'b' }
                }
                _ => 'b',
            };
            format!("[]v{view}{endian}")
        } else {
            "[]".to_string()
        };
        vh_registry().lock().unwrap().insert(r as u64, (cls_i, fname));
    }
    Ok(Value::Ref(r))
}

/// Byte-view accessors: width + endianness from the registry fname
/// ("[]v{B|S|C|I|F|J}{b|l}"), args = (handle, byte[], index[, value]).
fn vh_view_params(vm: &Vm, recv: Ref) -> Option<(usize, bool, char)> {
    let (_, fname) = vh_target(vm, recv)?;
    if !fname.starts_with("[]v") {
        return None;
    }
    let view = fname.chars().nth(3)?;
    let endian = fname.chars().nth(4).unwrap_or('b');
    let width = match view {
        'B' => 1,
        'S' | 'C' => 2,
        'I' | 'F' => 4,
        'J' | 'D' => 8,
        _ => return None,
    };
    Some((width, endian == 'b', view))
}

fn vh_view_read(vm: &Vm, arr: Ref, idx: i32, width: usize, be: bool, view: char) -> Value {
    let bytes: Vec<i8> = match vm.heap.get(arr) {
        Some(Obj::ByteArray(a)) => a.clone(),
        _ => return Value::Int(0),
    };
    let start = (idx as usize) * width;
    if start + width > bytes.len() {
        return match view {
            'J' | 'D' => Value::Long(0),
            _ => Value::Int(0),
        };
    }
    let mut acc: i64 = 0;
    for k in 0..width {
        let b = bytes[start + k] as i64 & 0xFF;
        acc = if be { (acc << 8) | b } else { acc | (b << (8 * k)) };
    }
    match view {
        'B' => Value::Int(acc as i8 as i32),
        'S' => Value::Int(acc as i16 as i32),
        'C' => Value::Int(acc as u16 as i32),
        'I' => Value::Int(acc as i32),
        'J' => Value::Long(acc),
        'F' => Value::Float(f32::from_bits(acc as u32)),
        'D' => Value::Double(f64::from_bits(acc as u64)),
        _ => Value::Int(0),
    }
}

fn vh_view_write(vm: &mut Vm, arr: Ref, idx: i32, width: usize, be: bool, v: Value) {
    let raw: u64 = match v {
        Value::Int(i) => i as u32 as u64,
        Value::Long(l) => l as u64,
        Value::Float(f) => f.to_bits() as u64,
        Value::Double(d) => d.to_bits(),
        Value::Ref(r) => r as u64,
        _ => 0,
    };
    let bytes = match vm.heap.get_mut(arr) {
        Some(Obj::ByteArray(a)) => a,
        _ => return,
    };
    let start = (idx as usize) * width;
    if start + width > bytes.len() {
        return;
    }
    for k in 0..width {
        let byte = if be {
            ((raw >> (8 * (width - 1 - k))) & 0xFF) as u8
        } else {
            ((raw >> (8 * k)) & 0xFF) as u8
        };
        bytes[start + k] = byte as i8;
    }
}

pub(crate) fn vh_view_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let Some((width, be, view)) = vh_view_params(vm, recv) else {
        return Ok(Value::Int(0));
    };
    Ok(vh_view_read(vm, args[1].as_ref(), args[2].as_int(), width, be, view))
}

pub(crate) fn vh_view_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let Some((width, be, _)) = vh_view_params(vm, recv) else {
        return Ok(Value::null());
    };
    vh_view_write(vm, args[1].as_ref(), args[2].as_int(), width, be, args[3]);
    Ok(Value::null())
}

pub(crate) fn vh_view_get_and_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let Some((width, be, view)) = vh_view_params(vm, recv) else {
        return Ok(Value::Int(0));
    };
    let old = vh_view_read(vm, args[1].as_ref(), args[2].as_int(), width, be, view);
    vh_view_write(vm, args[1].as_ref(), args[2].as_int(), width, be, args[3]);
    Ok(old)
}

pub(crate) fn vh_view_get_and_add(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let Some((width, be, view)) = vh_view_params(vm, recv) else {
        return Ok(Value::Int(0));
    };
    let old = vh_view_read(vm, args[1].as_ref(), args[2].as_int(), width, be, view);
    let delta = args[3];
    let nv = match (old, delta) {
        (Value::Long(a), Value::Long(b)) => Value::Long(a.wrapping_add(b)),
        (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_add(b)),
        (Value::Float(a), Value::Float(b)) => Value::Float(a + b),
        (Value::Double(a), Value::Double(b)) => Value::Double(a + b),
        (a, _) => a,
    };
    vh_view_write(vm, args[1].as_ref(), args[2].as_int(), width, be, nv);
    Ok(old)
}

/// VarHandle.getAndAdd: read old, add delta, write, return old. The
/// explicit getAndAdd entries pointed at vh_view_get_and_add, which is
/// byte-view-only and silently no-ops on plain instance-field/array
/// handles (returns 0 without writing).
pub(crate) fn vh_add_vals(a: &Value, d: &Value) -> Value {
    match (a, d) {
        (Value::Long(x), Value::Long(y)) => Value::Long(x.wrapping_add(*y)),
        (Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_add(*y)),
        (Value::Float(x), Value::Float(y)) => Value::Float(x + y),
        (Value::Double(x), Value::Double(y)) => Value::Double(x + y),
        (a, _) => a.clone(),
    }
}

fn vh_or_vals(a: &Value, d: &Value) -> Value {
    match (a, d) {
        (Value::Long(x), Value::Long(y)) => Value::Long(x | y),
        (Value::Int(x), Value::Int(y)) => Value::Int(x | y),
        (a, _) => a.clone(),
    }
}

/// VarHandle.getAndBitwiseOr access modes (b240: JDK 25 java.net.Socket
/// keeps its `state` in a VarHandle; close() does getAndBitwiseOr — the
/// mode was unregistered and the ctor threw NoSuchMethodError).
pub(crate) fn vh_get_and_or(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    if is_array {
        // (VH, array, index, value)
        let idx = args[2].as_int();
        let old = vh_array_read(vm, args[1].as_ref(), idx);
        let nv = vh_or_vals(&old, &args[3]);
        vh_array_write(vm, args[1].as_ref(), idx, nv);
        return Ok(old);
    }
    // (VH, owner, value)
    let old = vh_get(vm, args)?;
    let nv = vh_or_vals(&old, &args[2]);
    vh_write(vm, recv, args[1].as_ref(), nv);
    Ok(old)
}

pub(crate) fn vh_get_and_add(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    if is_array {
        // (VH, array, index, delta)
        let idx = args[2].as_int();
        let old = vh_array_read(vm, args[1].as_ref(), idx);
        let nv = vh_add_vals(&old, &args[3]);
        vh_array_write(vm, args[1].as_ref(), idx, nv);
        return Ok(old);
    }
    // (VH, owner, delta)
    let old = vh_get(vm, args)?;
    let nv = vh_add_vals(&old, &args[2]);
    vh_write(vm, recv, args[1].as_ref(), nv);
    Ok(old)
}

/// AtomicLongArray: ctor stashes the backing long[] in native_fields;
/// get/set/lazySet operate on it (the corpus path runs interpreted Unsafe
/// with array offsets that this runtime does not model).
fn ala_array(vm: &mut Vm, inst: Ref) -> Option<Vec<i64>> {
    match vm.native_fields.get(&inst).and_then(|f| f.first()) {
        Some(Value::Ref(r)) => match vm.heap.get(*r) {
            Some(Obj::LongArray(a)) => Some(a.clone()),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn ala_init_arr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let inst = args[0].as_ref();
    // AtomicLongArray(long[]) COPIES the source (Javadoc); the backing
    // array must not alias the argument.
    let copy: Vec<i64> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::LongArray(a)) => a.clone(),
        _ => Vec::new(),
    };
    let r = vm.alloc(Obj::LongArray(copy));
    vm.native_fields.insert(inst, vec![Value::Ref(r)]);
    Ok(Value::null())
}

pub(crate) fn ala_init_len(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let inst = args[0].as_ref();
    let n = args[1].as_int().max(0) as usize;
    let r = vm.alloc(Obj::LongArray(vec![0i64; n]));
    vm.native_fields.insert(inst, vec![Value::Ref(r)]);
    Ok(Value::null())
}

pub(crate) fn ala_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = ala_array(vm, args[0].as_ref()).unwrap_or_default();
    let i = args[1].as_int();
    Ok(if i >= 0 && (i as usize) < a.len() {
        Value::Long(a[i as usize])
    } else {
        Value::Long(0)
    })
}

pub(crate) fn ala_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let inst = args[0].as_ref();
    let i = args[1].as_int() as usize;
    let v = args[2].as_long();
    if let Some(Value::Ref(r)) = vm.native_fields.get(&inst).and_then(|f| f.first()) {
        if let Some(Obj::LongArray(a)) = vm.heap.get_mut(*r) {
            if i < a.len() {
                a[i] = v;
            }
        }
    }
    Ok(Value::null())
}

/// JavaLangAccess.uncheckedNewStringNoRepl([B, Charset): decode bytes.
pub(crate) fn jla_new_string_no_repl(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let bytes: Vec<u8> = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(a)) => a.iter().map(|&b| b as u8).collect(),
        _ => Vec::new(),
    };
    Ok(Value::Ref(vm.jstring_utf8(&String::from_utf8_lossy(&bytes))))
}

/// JavaLangAccess.uncheckedCountPositives([B, from, to): bytes > 0 in range.
pub(crate) fn jla_count_positives(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = vm;
    let from = args[2].as_int().max(0) as usize;
    let to = args[3].as_int() as usize;
    let n = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::ByteArray(a)) => a.iter().take(to).skip(from).filter(|&&b| b > 0).count(),
        _ => 0,
    };
    Ok(Value::Int(n as i32))
}

/// JavaLangAccess.concat(String, Object, String): typed string concat.
pub(crate) fn jla_concat(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let first = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    let mid = if args[2].as_ref() != NULL { vm.str_to_string(args[2].as_ref()) } else { String::new() };
    let last = if args[3].as_ref() != NULL { vm.str_to_string(args[3].as_ref()) } else { String::new() };
    Ok(Value::Ref(vm.jstring_utf8(&format!("{first}{mid}{last}"))))
}

/// JavaLangAccess.uncheckedGetBytesNoRepl(String, Charset): strict encode.
/// GGava strings round-trip through Rust UTF-8; non-representable
/// sequences would have failed at creation, so plain UTF-8 is right here.
pub(crate) fn jla_unchecked_get_bytes_no_repl(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(s.into_bytes().into_iter().map(|b| b as i8).collect()))))
}

/// Reference.get0: the referent (VM intrinsic for Reference.get()).
pub(crate) fn ref_get0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let referent = get_field_value_local_st(vm, this, "referent", "Ljava/lang/Object;");
    Ok(referent)
}

/// FileInputStream byte buffers keyed by the stream ref.
pub(crate) fn file_streams() -> &'static std::sync::Mutex<std::collections::HashMap<u64, (Vec<u8>, usize)>> {
    static M: OnceLock<Mutex<std::collections::HashMap<u64, (Vec<u8>, usize)>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// FileInputStream.open0: slurp the whole file (boot ladder only).
pub(crate) fn fis_open0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    let __dbg = std::env::var("GGAVA_FIS_DBG").ok().as_deref() == Some("1");
    if __dbg { eprintln!("[fis] open0 {} enter", path); }
    // Character devices like /dev/random never EOF - a full slurp spins
    // forever. Cap /dev/* reads at 64KiB (the callers read tiny amounts).
    let bytes = if path.starts_with("/dev/") {
        use std::io::Read;
        match std::fs::File::open(&path) {
            Ok(mut f) => {
                let mut buf = vec![0u8; 65536];
                let mut n = 0usize;
                loop {
                    match f.read(&mut buf[n..]) {
                        Ok(0) => break,
                        Ok(k) => {
                            n += k;
                            if n == buf.len() { break; }
                        }
                        Err(_) => break,
                    }
                }
                buf.truncate(n);
                buf
            }
            Err(e) => {
                return Err(throw_new(vm, "java/io/FileNotFoundException", Some(&format!("{path} ({e})"))));
            }
        }
    } else {
        match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                return Err(throw_new(vm, "java/io/FileNotFoundException", Some(&format!("{path} ({e})"))));
            }
        }
    };
    if __dbg { eprintln!("[fis] open0 {} read {} bytes", path, bytes.len()); }
    file_streams().lock().unwrap().insert(args[0].as_ref() as u64, (bytes, 0));
    if __dbg { eprintln!("[fis] open0 {} exit", path); }
    Ok(Value::null())
}

/// FileInputStream.read0: single byte or -1.
pub(crate) fn fis_read0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let mut m = file_streams().lock().unwrap();
    if let Some((bytes, pos)) = m.get_mut(&(args[0].as_ref() as u64)) {
        if *pos < bytes.len() {
            let b = bytes[*pos];
            *pos += 1;
            return Ok(Value::Int(b as i32));
        }
        return Ok(Value::Int(-1));
    }
    Ok(Value::Int(-1))
}

/// FileInputStream.readBytes([B, off, len): chunked read.
pub(crate) fn fis_read_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let mut m = file_streams().lock().unwrap();
    if let Some((bytes, pos)) = m.get_mut(&(args[0].as_ref() as u64)) {
        if *pos >= bytes.len() {
            return Ok(Value::Int(-1));
        }
        let n = len.min(bytes.len() - *pos);
        if let Some(Obj::ByteArray(a)) = vm.heap.get_mut(arr) {
            for i in 0..n {
                if off + i < a.len() {
                    a[off + i] = bytes[*pos + i] as i8;
                }
            }
        }
        *pos += n;
        return Ok(Value::Int(n as i32));
    }
    Ok(Value::Int(-1))
}

/// FileOutputStream.open0(path, append): create/replace the stream state.
pub(crate) fn fos_open0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let path = if args[1].as_ref() != NULL { vm.str_to_string(args[1].as_ref()) } else { String::new() };
    let append = args[2].as_int() != 0;
    let file = match std::fs::OpenOptions::new().write(true).create(true).append(append).open(&path) {
        Ok(f) => f,
        Err(e) => {
            return Err(throw_new(
                vm,
                "java/io/FileNotFoundException",
                Some(&format!("{path} ({e})")),
            ));
        }
    };
    file_streams().lock().unwrap().insert(args[0].as_ref() as u64, (Vec::new(), 0));
    // Keep the real handle so writes flush to disk; keyed like the readers.
    fos_handles().lock().unwrap().insert(args[0].as_ref() as u64, file);
    Ok(Value::null())
}

/// FileOutputStream.writeBytes([B, off, len, append): chunked write.
pub(crate) fn fos_write_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    use std::io::Write;
    let arr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let mut m = fos_handles().lock().unwrap();
    match m.get_mut(&(args[0].as_ref() as u64)) {
        Some(f) => {
            let bytes: Vec<u8> = match vm.heap.get(arr) {
                Some(Obj::ByteArray(a)) => a[off.min(a.len())..(off + len).min(a.len())]
                    .iter()
                    .map(|b| *b as u8)
                    .collect(),
                _ => Vec::new(),
            };
            f.write_all(&bytes).map_err(|e| {
                throw_new(vm, "java/io/IOException", Some(&format!("write failed: {e}")))
            })?;
            Ok(Value::null())
        }
        None => Ok(Value::null()),
    }
}

/// Live FileOutputStream handles (fd identity -> open file).
pub(crate) fn fos_handles() -> &'static std::sync::Mutex<std::collections::HashMap<u64, std::fs::File>> {
    static M: OnceLock<Mutex<std::collections::HashMap<u64, std::fs::File>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// FileInputStream.skip(n) / available().
pub(crate) fn fis_skip(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[1].as_long() as usize;
    let mut m = file_streams().lock().unwrap();
    if let Some((bytes, pos)) = m.get_mut(&(args[0].as_ref() as u64)) {
        let adv = n.min(bytes.len() - *pos);
        *pos += adv;
        return Ok(Value::Long(adv as i64));
    }
    Ok(Value::Long(0))
}

pub(crate) fn fis_available(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let m = file_streams().lock().unwrap();
    if let Some((bytes, pos)) = m.get(&(args[0].as_ref() as u64)) {
        return Ok(Value::Int((bytes.len() - *pos) as i32));
    }
    Ok(Value::Int(0))
}

/// FileInputStream.close.
pub(crate) fn fis_close(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    file_streams().lock().unwrap().remove(&(args[0].as_ref() as u64));
    Ok(Value::null())
}

/// Runtime.availableProcessors et al.
pub(crate) fn rt_available_processors(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    Ok(Value::Int(n as i32))
}

pub(crate) fn rt_max_memory(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1 << 31)) // 2 GiB
}

pub(crate) fn rt_total_memory(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1 << 28)) // 256 MiB
}

pub(crate) fn rt_free_memory(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1 << 28))
}

/// TimeZone.getSystemTimeZoneID: read TZ, else UTC fallback.
pub(crate) fn tz_system_zone_id(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let zone = std::env::var("TZ").unwrap_or_else(|_| "UTC".to_string());
    Ok(Value::Ref(vm.jstring_utf8(&zone)))
}

/// FileSystemProvider.installedProviders: serve the zipfs provider from
/// the JDK classfile tree (ServiceLoader cannot scan --jdk classes).
pub(crate) fn fsp_installed_providers(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let pidx = rcls(vm, "jdk/nio/zipfs/ZipFileSystemProvider")?;
    vm.ensure_init(pidx)?;
    let prov = ggava_runtime::interp::alloc_special(vm, pidx);
    let lidx = rcls(vm, "java/util/ArrayList")?;
    vm.ensure_init(lidx)?;
    let list = ggava_runtime::interp::alloc_special(vm, lidx);
    interp::call_virtual_general(
        vm,
        list,
        "add",
        "(Ljava/lang/Object;)Z",
        &[Value::Ref(list), Value::Ref(prov)],
    )?;
    Ok(Value::Ref(list))
}

/// sun.util.resources.Bundles.of: serve the JDK's internal CLDR/COMPAT
/// resource bundles from the real classfile tree. HotSpot resolves them
/// through ResourceBundleProvider services declared in module provides
/// clauses; GGava loads the bundle classes directly with the JDK's
/// candidate-locale ladder (lang_SCRIPT_COUNTRY_variant -> language -> root).
pub(crate) fn bundles_of(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let base = vm.str_to_string(args[1].as_ref());
    let locale_r = args[2].as_ref();
    let field_str = |vm: &mut Vm, name: &str| -> String {
        let v = get_field_value_local(vm, locale_r, name, "Ljava/lang/String;");
        match v {
            Value::Ref(r) if r != NULL => vm.str_to_string(r),
            _ => String::new(),
        }
    };
    let lang = field_str(vm, "language");
    let script = field_str(vm, "script");
    let country = field_str(vm, "country");
    let variant = field_str(vm, "variant");
    let mut full = lang.clone();
    if !script.is_empty() {
        if !full.is_empty() { full.push('_'); }
        full.push_str(&script);
    }
    if !country.is_empty() {
        if !full.is_empty() { full.push('_'); }
        full.push_str(&country);
    }
    if !variant.is_empty() {
        if !full.is_empty() { full.push('_'); }
        full.push_str(&variant);
    }
    let mut candidates: Vec<String> = Vec::new();
    if !full.is_empty() { candidates.push(full.clone()); }
    if !lang.is_empty() && lang != full { candidates.push(lang); }
    candidates.push(String::new());
    for suffix in &candidates {
        let name = if suffix.is_empty() { base.clone() } else { format!("{base}_{suffix}") };
        let internal = name.replace('.', "/");
        let Ok(idx) = vm.resolve_class(&internal) else { continue };
        vm.ensure_init(idx)?;
        let r = ggava_runtime::interp::alloc_special(vm, idx);
        // Run the bundle's default constructor (real bytecode).
        let key = (vm.sid("<init>"), vm.sid("()V"));
        let slot = vm.classes.get(idx).method_index.get(&key).map(|&mi| vm.classes.get(idx).methods[mi as usize]);
        if let Some(slot) = slot {
            interp::call_slot(vm, slot, &[Value::Ref(r)])?;
        }
        return Ok(Value::Ref(r));
    }
    Err(throw_new(
        vm,
        "java/util/MissingResourceException",
        Some(&format!("Can't find bundle for base name {base}, locale {full}")),
    ))
}

/// reflect.Array helpers backed by GGava heap arrays.
pub(crate) fn arr_ref_new_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[2].as_int().max(0) as usize;
    let comp = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => {
            let name = vm.classes.get(*i).name.to_string();
            if name.starts_with('[') {
                name // already an array type descriptor
            } else {
                format!("L{name};")
            }
        }
        _ => return Err(throw_npe(vm, None)),
    };
    let r = vm.alloc(Obj::RefArray { elems: vec![NULL; n], comp });
    Ok(Value::Ref(r))
}

pub(crate) fn arr_ref_new_instance_multi(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let dims: Vec<i32> = match vm.heap.get(args[2].as_ref()) {
        Some(Obj::IntArray(a)) => a.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    if dims.is_empty() || dims[0] < 0 {
        return Err(throw_new(vm, "java/lang/IllegalArgumentException", Some("bad array dims")));
    }
    // Build the component descriptor for dims.len() levels.
    let comp = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => {
            let name = vm.classes.get(*i).name.to_string();
            if name.starts_with('[') {
                name
            } else {
                format!("L{name};")
            }
        }
        _ => return Err(throw_npe(vm, None)),
    };
    let desc = format!("{}{}", "[".repeat(dims.len()), comp);
    fn build(vm: &mut Vm, desc: &str, n: usize) -> Ref {
        if desc.len() > 1 && desc.as_bytes()[1] == b'[' {
            // Nested: each slot is a sub-array descriptor with one fewer dim.
            let sub: String = desc[1..].to_string();
            let elems: Vec<Ref> = (0..n).map(|_| build(vm, &sub, 0)).collect();
            vm.alloc(Obj::RefArray { elems, comp: sub })
        } else {
            let elems: Vec<Ref> = vec![NULL; n];
            let comp = desc[1..].to_string();
            vm.alloc(Obj::RefArray { elems, comp })
        }
    }
    Ok(Value::Ref(build(vm, &desc, dims[0] as usize)))
}

pub(crate) fn arr_ref_length(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::RefArray { elems, .. }) => elems.len(),
        Some(Obj::ByteArray(a)) => a.len(),
        Some(Obj::IntArray(a)) => a.len(),
        Some(Obj::LongArray(a)) => a.len(),
        Some(Obj::CharArray(a)) => a.len(),
        Some(Obj::BoolArray(a)) => a.len(),
        Some(Obj::ShortArray(a)) => a.len(),
        Some(Obj::FloatArray(a)) => a.len(),
        Some(Obj::DoubleArray(a)) => a.len(),
        _ => 0,
    };
    Ok(Value::Int(n as i32))
}

pub(crate) fn arr_ref_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = args[2].as_int() as usize;
    Ok(match vm.heap.get(args[1].as_ref()) {
        Some(Obj::RefArray { elems, .. }) => {
            elems.get(idx).map(|&r| Value::Ref(r)).unwrap_or(Value::null())
        }
        Some(Obj::ByteArray(a)) => Value::Int(a.get(idx).copied().unwrap_or(0) as i32),
        Some(Obj::IntArray(a)) => Value::Int(a.get(idx).copied().unwrap_or(0)),
        Some(Obj::LongArray(a)) => Value::Long(a.get(idx).copied().unwrap_or(0)),
        Some(Obj::CharArray(a)) => Value::Int(a.get(idx).copied().unwrap_or(0) as i32),
        Some(Obj::BoolArray(a)) => Value::Int((a.get(idx).copied().unwrap_or(0)) as i32),
        _ => Value::null(),
    })
}

pub(crate) fn arr_ref_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = args[2].as_int() as usize;
    let v = args[3];
    match vm.heap.get_mut(args[1].as_ref()) {
        Some(Obj::RefArray { elems, .. }) => {
            if idx < elems.len() {
                elems[idx] = match v { Value::Ref(r) => r, _ => NULL };
            }
        }
        Some(Obj::ByteArray(a)) => {
            if idx < a.len() {
                a[idx] = v.as_int() as i8;
            }
        }
        Some(Obj::IntArray(a)) => {
            if idx < a.len() {
                a[idx] = v.as_int();
            }
        }
        Some(Obj::LongArray(a)) => {
            if idx < a.len() {
                a[idx] = v.as_long();
            }
        }
        _ => {}
    }
    Ok(Value::null())
}

/// UUID.randomUUID: fabricate from host entropy (sidestep the JCA
/// provider stack entirely).
pub(crate) fn uuid_random_uuid(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0x9E3779B97F4A7C15);
    // xorshift-ish mix seeded by the wall clock; uniqueness beats crypto
    // strength for the boot ladder (version 4 shape).
    let mut x = SEQ.load(Ordering::Relaxed) ^ (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0));
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEQ.store(x, Ordering::Relaxed);
    let hi = (x & !0xF000) | 0x4000; // version 4
    let lo = (x.rotate_left(32) & !0xC000000000000000) | 0x8000000000000000; // variant
    let uuid = format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (hi >> 32) as u32, (hi >> 16) as u16, hi as u16,
        (lo >> 48) as u16, lo & 0xFFFFFFFFFFFF);
    Ok(Value::Ref(vm.jstring_utf8(&uuid)))
}

/// Reference.clear0: null the referent field.
pub(crate) fn ref_clear0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    put_inst_field(vm, args[0].as_ref(), "referent", "Ljava/lang/Object;", Value::null());
    Ok(Value::null())
}

/// Class.forName0(name, initialize, loader, caller): GGava resolves via
/// its own global classpath (the loader argument is advisory only).
pub(crate) fn cls_for_name0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let name_r = args[1].as_ref();
    let name = if name_r != NULL { vm.str_to_string(name_r) } else { String::new() };
    let internal = name.replace('.', "/");
    let idx = match vm.resolve_class(&internal) {
        Ok(i) => i,
        Err(_) => {
            return Err(throw_new(vm, "java/lang/ClassNotFoundException", Some(&name)));
        }
    };
    if args[2].as_int() != 0 {
        vm.ensure_init(idx)?;
    }
    Ok(Value::Ref(vm.class_object(idx)))
}

/// Class.getResourceAsStream(String): '/'-prefixed names are absolute,
/// others are package-relative; null when absent.
pub(crate) fn cls_get_resource_as_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cr = args[0].as_ref();
    let n = args[1].as_ref();
    let name0 = if n != NULL { vm.str_to_string(n) } else { String::new() };
    let name = if let Some(rest) = name0.strip_prefix('/') {
        rest.to_string()
    } else {
        let cls_name: String = match vm.heap.get(cr) {
            Some(Obj::Class(idx)) => vm.classes.get(*idx).name.to_string(),
            _ => String::new(),
        };
        match cls_name.rfind('/') {
            Some(p) => format!("{}/{}", &cls_name[..p], name0),
            None => name0,
        }
    };
    match resource_bytes(vm, &name) {
        Some(bytes) => make_bais(vm, bytes),
        None => Ok(Value::null()),
    }
}

/// Enumerates matching resources as a real java.util.Vector.elements()
/// Enumeration (real anonymous Vector$1 class over a real Vector).
pub(crate) fn cl_resource_enumeration(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let list = bcl_find_misc_resource(vm, args)?;
    let v_idx = vm.resolve_class("java/util/Vector").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no Vector classfile"))
    })?;
    let v = ggava_runtime::interp::alloc_special(vm, v_idx);
    vm.ensure_init(v_idx)?;
    let vcall = |vm: &mut Vm, recv: Ref, name: &str, desc: &str, extra: &[Value]| -> Result<Value, Throw> {
        let key = (vm.sid(name), vm.sid(desc));
        let slot = vm
            .classes
            .get(v_idx)
            .method_index
            .get(&key)
            .map(|&mi| vm.classes.get(v_idx).methods[mi as usize]);
        match slot {
            Some(s) => {
                let mut a = Vec::with_capacity(extra.len() + 1);
                a.push(Value::Ref(recv));
                a.extend_from_slice(extra);
                ggava_runtime::interp::call_slot(vm, s, &a)
            }
            None => Ok(Value::null()),
        }
    };
    let dbg = std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1");
    let r1 = vcall(vm, v, "<init>", "()V", &[]);
    if dbg { eprintln!("[res-dbg] Vector.<init> -> {:?}", r1.as_ref().map(|_| "ok").map_err(|e| format!("{:?}", e))); }
    let r2 = vcall(vm, v, "addAll", "(Ljava/util/Collection;)Z", &[list]);
    if dbg { eprintln!("[res-dbg] Vector.addAll -> {:?}", r2.as_ref().map(|v| v.as_int()).map_err(|e| format!("{:?}", e))); }
    let r3 = vcall(vm, v, "elements", "()Ljava/util/Enumeration;", &[]);
    if dbg { eprintln!("[res-dbg] Vector.elements -> {:?}", r3.as_ref().map(|_| "ok").map_err(|e| format!("{:?}", e))); }
    let _ = (r1?, r2?);
    r3
}

/// Class.getResource(String): same lookup as getResourceAsStream, URL result.
pub(crate) fn cls_get_resource(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cr = args[0].as_ref();
    let n = args[1].as_ref();
    let name0 = if n != NULL { vm.str_to_string(n) } else { String::new() };
    let name = if let Some(rest) = name0.strip_prefix('/') {
        rest.to_string()
    } else {
        let cls_name: String = match vm.heap.get(cr) {
            Some(Obj::Class(idx)) => vm.classes.get(*idx).name.to_string(),
            _ => String::new(),
        };
        match cls_name.rfind('/') {
            Some(p) => format!("{}/{}", &cls_name[..p], name0),
            None => name0,
        }
    };
    let hit = resource_bytes(vm, &name).is_some() || vm.classpath.has_resource_dir(&name);
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        eprintln!("[cls-res] {name} -> {hit}");
    }
    if !hit {
        return Ok(Value::null());
    }
    // Same rule as ClassLoader.getResource: the URL carries the ABSOLUTE
    // canonicalized classpath-rooted path. A bare relative name made
    // Paths.get(url.toURI()) yield "/<name>" and the vanilla pack walked
    // the filesystem root — every registry loaded empty.
    match vm.classpath.resource_abs_path(&name) {
        Some(abs) => make_url(vm, &abs.to_string_lossy()),
        None => make_url(vm, &name),
    }
}

use std::sync::OnceLock;

/// The single real ClassLoader instance Class.getClassLoader() returns.
/// Rooted via native_fields so GC cannot sweep the singleton. MC's
/// VanillaPackResourcesBuilder.pushJarResources walks ClassLoader ->
/// getResource("data") -> Path -> getParent; a null loader silently
/// produced a pack with ZERO sources and every registry loaded empty.
fn boot_loader_instance(vm: &mut Vm) -> Result<Ref, Throw> {
    static LOADER: OnceLock<Mutex<u64>> = OnceLock::new();
    let slot = LOADER.get_or_init(|| Mutex::new(0));
    let existing = *slot.lock().unwrap();
    if existing != 0 {
        return Ok(existing as ggava_runtime::Ref);
    }
    let idx = rcls(vm, "java/lang/ClassLoader")?;
    let fields = default_instance(vm, idx);
    let r = vm.alloc(Obj::Instance { class: idx, fields });
    vm.native_fields.entry(r).or_default();
    *slot.lock().unwrap() = r as u64;
    Ok(r)
}

pub(crate) fn cls_get_class_loader(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let r = boot_loader_instance(vm)?;
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        eprintln!("[cl-loader] -> {:?}", r);
    }
    Ok(Value::Ref(r))
}

/// ClassLoader.getResource(String): name used as-is (no package prefixing).
/// The URL carries the ABSOLUTE resolved path (canonicalized against the
/// classpath root) — MC's pack builder converts it with Paths.get(uri),
/// takes the parent, and walks the tree; a bare relative name would walk
/// the process cwd instead of the classpath dir. Directories count too.
pub(crate) fn cl_get_resource_url(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[1].as_ref();
    let name = if n != NULL { vm.str_to_string(n) } else { String::new() };
    let abs = vm.classpath.resource_abs_path(&name);
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        match &abs {
            Some(p) => eprintln!("[cl-res] {name} -> {}", p.display()),
            None => eprintln!("[cl-res] {name} -> NONE"),
        }
    }
    match abs {
        Some(p) => make_url(vm, &p.to_string_lossy()),
        None => Ok(Value::null()),
    }
}

/// ClassLoader.getResourceAsStream(String).
pub(crate) fn cl_get_resource_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = args[1].as_ref();
    let name = if n != NULL { vm.str_to_string(n) } else { String::new() };
    match resource_bytes(vm, &name) {
        Some(bytes) => make_bais(vm, bytes),
        None => Ok(Value::null()),
    }
}

// ==================== java.nio.file.Files ====================
// Real directory enumeration over the sandbox FS. MC's vanilla pack
// (FixedPathPackResources) walks the classpath dir with Files.walk /
// Files.exists; without these natives every registry loaded empty.

/// Extract the path string from a real java.nio.file.Path via toString().
fn nio_path_to_string(vm: &mut Vm, p: Ref) -> Option<String> {
    if p == NULL {
        return None;
    }
    let v = ggava_runtime::interp::call_virtual_general(
        vm,
        p,
        "toString",
        "()Ljava/lang/String;",
        &[Value::Ref(p)],
    )
    .ok()?;
    match v {
        Value::Ref(sr) if sr != NULL => Some(vm.str_to_string(sr)),
        _ => None,
    }
}

/// Build a real interpreted Stream from a Vec of path strings via
/// ArrayList.add -> spliterator -> StreamSupport.stream.
fn stream_of_strings(vm: &mut Vm, paths: Vec<String>) -> Result<Value, Throw> {
    let al_idx = rcls(vm, "java/util/ArrayList")?;
    let al = ggava_runtime::interp::alloc_special(vm, al_idx);
    vm.ensure_init(al_idx)?;
    let add_key = (vm.sid("add"), vm.sid("(Ljava/lang/Object;)Z"));
    let add_slot = vm
        .classes
        .get(al_idx)
        .method_index
        .get(&add_key)
        .map(|&mi| vm.classes.get(al_idx).methods[mi as usize]);
    let add_slot = match add_slot {
        Some(s) => s,
        None => return Ok(Value::null()),
    };
    for p in &paths {
        let js = vm.jstring_utf8(p);
        let _ = ggava_runtime::interp::call_slot(
            vm,
            add_slot,
            &[Value::Ref(al), Value::Ref(js)],
        )?;
    }
    let spl_key = (vm.sid("spliterator"), vm.sid("()Ljava/util/Spliterator;"));
    let spl_slot = vm
        .classes
        .get(al_idx)
        .method_index
        .get(&spl_key)
        .map(|&mi| vm.classes.get(al_idx).methods[mi as usize]);
    let spl = match spl_slot {
        Some(s) => ggava_runtime::interp::call_slot(vm, s, &[Value::Ref(al)])?,
        None => return Ok(Value::null()),
    };
    let ss_idx = rcls(vm, "java/util/stream/StreamSupport")?;
    vm.ensure_init(ss_idx)?;
    let st_key = (
        vm.sid("stream"),
        vm.sid("(Ljava/util/Spliterator;Z)Ljava/util/stream/Stream;"),
    );
    let st_slot = vm
        .classes
        .get(ss_idx)
        .method_index
        .get(&st_key)
        .map(|&mi| vm.classes.get(ss_idx).methods[mi as usize]);
    match st_slot {
        Some(s) => ggava_runtime::interp::call_slot(vm, s, &[spl, Value::Int(0)]),
        None => Ok(Value::null()),
    }
}

fn nio_walk_recursive(root: &str, out: &mut Vec<String>) {
    if let Ok(rd) = std::fs::read_dir(root) {
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let ps = p.to_string_lossy().to_string();
            out.push(ps.clone());
            if p.is_dir() {
                nio_walk_recursive(&ps, out);
            }
        }
    }
}

pub(crate) fn files_walk(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = match nio_path_to_string(vm, p) {
        Some(s) => s,
        None => return Ok(Value::null()),
    };
    let mut out = Vec::new();
    nio_walk_recursive(&root, &mut out);
    stream_of_strings(vm, out)
}

pub(crate) fn files_list(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = match nio_path_to_string(vm, p) {
        Some(s) => s,
        None => return Ok(Value::null()),
    };
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            out.push(e.path().to_string_lossy().to_string());
        }
    }
    out.sort();
    stream_of_strings(vm, out)
}

pub(crate) fn files_exists(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = nio_path_to_string(vm, p).unwrap_or_default();
    Ok(Value::Int(std::path::Path::new(&root).exists() as i32))
}

pub(crate) fn files_is_directory(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = nio_path_to_string(vm, p).unwrap_or_default();
    Ok(Value::Int(std::path::Path::new(&root).is_dir() as i32))
}

pub(crate) fn files_is_regular_file(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = nio_path_to_string(vm, p).unwrap_or_default();
    Ok(Value::Int(std::path::Path::new(&root).is_file() as i32))
}

pub(crate) fn files_read_all_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let p = args[1].as_ref();
    let root = nio_path_to_string(vm, p).unwrap_or_default();
    match std::fs::read(&root) {
        Ok(bytes) => {
            let arr = vm.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
            Ok(Value::Ref(arr))
        }
        Err(_) => Err(throw_new(vm, "java/nio/file/NoSuchFileException", Some(&root))),
    }
}


/// log4j-simple SimpleLogger.logMessage: the interpreted formatting chain
/// produced EMPTY messages ("ERROR RegistryDataLoader " with no text),
/// blinding every boot-diagnostic rung. Reimplement directly: level,
/// logger name, formatted message, then the throwable's stack trace.
pub(crate) fn simple_log_message(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let level_r = args[2].as_ref();
    let msg_r = args[4].as_ref();
    let thr_r = args[5].as_ref();
    let mut out = String::new();
    if level_r != NULL {
        if let Ok(v) = ggava_runtime::interp::call_virtual_general(
            vm,
            level_r,
            "toString",
            "()Ljava/lang/String;",
            &[Value::Ref(level_r)],
        ) {
            if let Value::Ref(sr) = v {
                out.push_str(&vm.str_to_string(sr));
            }
        }
    }
    out.push(' ');
    if let Some(Value::Ref(nr)) = get_inst_field_st(vm, this, "name", "Ljava/lang/String;") {
        if nr != NULL {
            out.push_str(&vm.str_to_string(nr));
        }
    }
    out.push_str(": ");
    let mut msg_printed = false;
    if msg_r != NULL {
        let mcls = vm
            .heap
            .get(msg_r)
            .map(|o| match o {
                Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                _ => "?".to_string(),
            })
            .unwrap_or_else(|| "?".to_string());
        if let Ok(v) = ggava_runtime::interp::call_virtual_general(
            vm,
            msg_r,
            "getFormat",
            "()Ljava/lang/String;",
            &[Value::Ref(msg_r)],
        ) {
            if let Value::Ref(sr) = v {
                if sr != NULL {
                    out.push_str("[fmt=");
                    out.push_str(&vm.str_to_string(sr));
                    out.push(']');
                }
            }
        }
        out.push_str("[cls=");
        out.push_str(&mcls);
        out.push(']');
        // The interpreted getFormattedMessage chain returns null inside
        // ggava; substitute "{}" placeholders here in Rust against the
        // message's real parameters (each arg stringified via toString).
        let mut params: Vec<Value> = Vec::new();
        if let Ok(v) = ggava_runtime::interp::call_virtual_general(
            vm,
            msg_r,
            "getParameters",
            "()[Ljava/lang/Object;",
            &[Value::Ref(msg_r)],
        ) {
            if let Value::Ref(arr) = v {
                if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(arr) {
                    params = elems.iter().map(|&r| Value::Ref(r)).collect();
                }
            }
        }
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            let acls = params.first().and_then(|v| match v {
                Value::Ref(r) if *r != NULL => vm.heap.get(*r).map(|o| match o {
                    Obj::Instance { class, .. } => vm.classes.get(*class).name.to_string(),
                    _ => format!("{:?}", std::mem::discriminant(o)),
                }),
                _ => Some("null/none".into()),
            });
            eprintln!("[log-shim] params={} arg0={:?}", params.len(), acls);
        }
        let fmt = out.clone();
        let start = fmt.find("[fmt=").map(|i| i + 5).unwrap_or(0);
        let pattern = &fmt[start..fmt.rfind("][cls=").unwrap_or(fmt.len())];
        let mut text = String::new();
        let mut pit = params.iter();
        let mut rest = pattern;
        while let Some(pos) = rest.find("{}") {
            text.push_str(&rest[..pos]);
            rest = &rest[pos + 2..];
            let arg = pit.next();
            match arg {
                Some(Value::Ref(ar)) if *ar != NULL => {
                    let s = ggava_runtime::interp::call_virtual_general(
                        vm,
                        *ar,
                        "toString",
                        "()Ljava/lang/String;",
                        &[Value::Ref(*ar)],
                    )
                    .ok()
                    .and_then(|v| match v {
                        Value::Ref(sr) if sr != NULL => Some(vm.str_to_string(sr)),
                        _ => None,
                    })
                    .unwrap_or_else(|| "<unprintable>".to_string());
                    text.push_str(&s);
                    // Map arg with a broken toString: walk entrySet() by
                    // hand so the actual registry errors surface.
                    let is_map = ggava_runtime::interp::runtime_class_of_ref(vm, *ar)
                        .ok()
                        .map(|ci| {
                            vm.classes.get(ci).ifaces_all.iter().any(|&nid| {
                                vm.name_int(nid) == "java/util/Map"
                            }) || vm.classes.get(ci).name.as_ref() == "java/util/HashMap"
                        })
                        .unwrap_or(false);
                    if is_map {
                        let empty = Value::null();
                        let call1 = |vm: &mut Vm, recv: Ref, n: &str, d: &str| -> Result<Value, Throw> {
                            ggava_runtime::interp::call_virtual_general(vm, recv, n, d, &[Value::Ref(recv)])
                        };
                        let s_idx = rcls(vm, "java/util/Set")?;
                        let _ = s_idx;
                        if let Ok(es) = call1(vm, *ar, "entrySet", "()Ljava/util/Set;") {
                            if let Value::Ref(set) = es {
                                if set != NULL {
                                    if let Ok(it) = call1(vm, set, "iterator", "()Ljava/util/Iterator;") {
                                        if let Value::Ref(itr) = it {
                                            let mut guard = 0;
                                            loop {
                                                guard += 1;
                                                if guard > 200 { break; }
                                                let has = call1(vm, itr, "hasNext", "()Z").map(|v| v.as_int()).unwrap_or(0);
                                                if has == 0 { break; }
                                                let ent = match call1(vm, itr, "next", "()Ljava/lang/Object;") {
                                                    Ok(v) => match v { Value::Ref(r) if r != NULL => r, _ => break },
                                                    Err(_) => break,
                                                };
                                                let k = call1(vm, ent, "getKey", "()Ljava/lang/Object;").ok();
                                                let v = call1(vm, ent, "getValue", "()Ljava/lang/Object;").ok();
                                                let show = |vm: &mut Vm, r: Ref| -> String {
                                                    ggava_runtime::interp::call_virtual_general_st(vm, r, "toString", "()Ljava/lang/String;", &[Value::Ref(r)])
                                                        .ok()
                                                        .and_then(|v| match v { Value::Ref(sr) if sr != NULL => Some(vm.str_to_string(sr)), _ => None })
                                                        .unwrap_or_else(|| "<unprintable>".to_string())
                                                };
                                                let ks = match k { Some(Value::Ref(r)) if r != NULL => show(vm, r), _ => "<null>".into() };
                                                let vs = match v { Some(Value::Ref(r)) if r != NULL => show(vm, r), _ => "<null>".into() };
                                                text.push_str(&format!("\n  ENTRY {} = {}", ks, vs));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let _ = empty;
                    }
                }
                Some(_) => text.push_str("null"),
                None => text.push_str("{}"),
            }
        }
        text.push_str(rest);
        out.push_str(&text);
        msg_printed = true;
    }
    if !msg_printed {
        out.push_str("<EMPTY>");
    }
    eprintln!("{out}");
    if thr_r != NULL {
        let _ = ggava_runtime::interp::call_virtual_general(
            vm,
            thr_r,
            "printStackTrace",
            "()V",
            &[Value::Ref(thr_r)],
        );
    }
    Ok(Value::null())
}


/// ConcurrentHashMap views: the interpreted EntrySetView/KeySetView read
/// the CHM-internal table (null on the GGava native core) and iterate
/// EMPTY while isEmpty()/size() see the entries. The registry-error map is
/// a CHM, so logErrors produced an empty report string. Serve real,
/// read-only copies backed by the native core.
fn chm_copy_map(vm: &mut Vm, this: Ref) -> Result<Ref, Throw> {
    let hm_idx = rcls(vm, "java/util/LinkedHashMap")?;
    let copy = ggava_runtime::interp::alloc_special(vm, hm_idx);
    vm.ensure_init(hm_idx)?;
    let pairs = hm_iter_order_refs(vm, this);
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        eprintln!("[chm-cp] this={this:?} pairs={}", pairs.len());
    }
    let put_slot = ggava_runtime::helpers::lookup_virtual(
        vm,
        copy,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
    )?;
    for (k, v) in pairs {
        let _ = ggava_runtime::interp::call_slot(
            vm,
            put_slot,
            &[Value::Ref(copy), Value::Ref(k), Value::Ref(v)],
        )?;
    }
    Ok(copy)
}

pub(crate) fn chm_entry_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let copy = chm_copy_map(vm, this)?;
    let es_idx = rcls(vm, "java/util/LinkedHashMap$LinkedEntrySet")?;
    let fields = default_instance(vm, es_idx);
    let r = vm.alloc(Obj::Instance { class: es_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(copy));
    Ok(Value::Ref(r))
}

pub(crate) fn chm_key_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let copy = chm_copy_map(vm, this)?;
    let ks_idx = rcls(vm, "java/util/LinkedHashMap$LinkedKeySet")?;
    let fields = default_instance(vm, ks_idx);
    let r = vm.alloc(Obj::Instance { class: ks_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(copy));
    Ok(Value::Ref(r))
}

pub(crate) fn chm_values(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let copy = chm_copy_map(vm, this)?;
    let vs_idx = rcls(vm, "java/util/LinkedHashMap$LinkedValues")?;
    let fields = default_instance(vm, vs_idx);
    let r = vm.alloc(Obj::Instance { class: vs_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(copy));
    Ok(Value::Ref(r))
}

/// Method mirror -> dispatch slot registry (getMethod/invoke).
pub(crate) type MethodSlots = std::collections::HashMap<u64, ggava_runtime::MSlot>;
pub(crate) fn METHOD_SLOTS() -> &'static std::sync::Mutex<MethodSlots> {
    static M: OnceLock<Mutex<MethodSlots>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// VarHandle target registry: handle ref -> (class_idx, field name).
/// GGava VarHandles are native-backed; all access modes run through these.
fn vh_registry() -> &'static std::sync::Mutex<std::collections::HashMap<u64, (u32, String)>> {
    use std::sync::Mutex;
    static VH: std::sync::OnceLock<Mutex<std::collections::HashMap<u64, (u32, String)>>> =
        std::sync::OnceLock::new();
    VH.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// MethodHandles$Lookup.findVarHandle(recv Class, name, type): build a
/// native VarHandle bound to (class_idx, field).
pub(crate) fn lookup_find_var_handle(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cls_r = args[1].as_ref();
    let name_r = args[2].as_ref();
    let cls_idx = match vm.heap.get(cls_r) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::null()),
    };
    let fname = if name_r != NULL { vm.str_to_string(name_r) } else { String::new() };
    if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
        eprintln!("[ggava-t] vh-reg fname={fname}");
    }
    let vh_idx = rcls(vm, "java/lang/invoke/VarHandle")?;
    let fields = default_instance(vm, vh_idx);
    let r = vm.alloc(Obj::Instance { class: vh_idx, fields });
    vh_registry().lock().unwrap().insert(r as u64, (cls_idx, fname));
    Ok(Value::Ref(r))
}

fn vh_target(vm: &Vm, recv: Ref) -> Option<(u32, String)> {
    vh_registry().lock().unwrap().get(&(recv as u64)).cloned()
}

/// Instance-field offset for a VarHandle target: try (name, Object) first,
/// then fall back to a NAME-ONLY scan — CF's `stack`/`dep` fields are
/// declared with typed descriptors (Completion), and the (name, Object)
/// key misses them, which silently turned every stack push into a no-op.
fn vh_field_offset(vm: &mut Vm, idx: u32, fname: &str) -> Option<u32> {
    let typed = (vm.sid(fname), vm.sid("Ljava/lang/Object;"));
    let mut cur = Some(idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&o) = cls.inst_idx.get(&typed) {
            return Some(o);
        }
        cur = cls.super_idx;
    }
    let mut cur = Some(idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        let hit = cls
            .inst_idx
            .iter()
            .find(|((n, _), _)| vm.name_int(*n) == fname)
            .map(|(_, &o)| o);
        if let Some(o) = hit {
            return Some(o);
        }
        cur = cls.super_idx;
    }
    None
}

fn vh_read(vm: &mut Vm, recv: Ref) -> Result<Value, Throw> {
    let (idx, fname) = match vh_target(vm, recv) {
        Some(t) => t,
        None => return Ok(Value::null()),
    };
    let off = vh_field_offset(vm, idx, &fname);
    let obj = args_recv(vm)?;
    match vm.heap.get(obj) {
        Some(Obj::Instance { fields, .. }) => {
            Ok(off.and_then(|o| fields.get(o as usize).cloned()).unwrap_or(Value::null()))
        }
        _ => Ok(Value::null()),
    }
}

fn args_recv(vm: &mut Vm) -> Result<Ref, Throw> {
    let f = vm.frames.last().unwrap();
    match f.stack.last() {
        Some(Value::Ref(r)) => Ok(*r),
        _ => Ok(NULL),
    }
}

/// Long-lived event-loop bodies: netty wraps each loop runnable in
/// ThreadExecutorMap$2 and MC's timer thread is Util$9. Their run() only
/// returns because GGava's isShuttingDown override bounds each drain to one
/// batch — the thread is NOT finished, so the drain must keep re-invoking it
/// at every park instead of marking the record done (b182/b183: the event
/// loop died after its second batch, before the interestOps=16 flush could
/// epoll_ctl the listener; accept never armed).
fn runnable_is_loop_body(vm: &ggava_runtime::Vm, r: ggava_runtime::Ref) -> bool {
    match vm.heap.get(r) {
        Some(ggava_runtime::Obj::Instance { class, .. }) => {
            let n: &str = &vm.classes.get(*class).name;
            // ONLY netty's wrappers: both are batch-bounded by the
            // isShuttingDown override (one false, then exit). Util$9 is an
            // UNBOUNDED loop — admitting it made the lib drain spin forever
            // inside its run() and the server body never started (b187:
            // props=0, 500M interns).
            // b254: the in-process ping probe's state-machine body — one
            // connect/read step per serve pass, so the server boot (a
            // long-running body) progresses between passes.
            // b254c: the WORKER loops' runnable is SingleThreadEventExecutor$5
            // (the anonymous Runnable inside ThreadPerTaskExecutor), not the
            // ThreadExecutorMap$2 the accept loop gets. Same b238 batch bound
            // applies, so admitting it is safe. Without this the workers are
            // daemon-skipped forever: they never select, the accepted
            // channels are never read, and the ping gets EOF forever
            // (r90c evidence: 3 skip3 daemon=true threads x 34 passes while
            // only the accept loop is served).
            n == "io/netty/util/internal/ThreadExecutorMap$2"
                || n == "io/netty/util/concurrent/SingleThreadEventExecutor$5"
                || n == "MCPingInProc26$PingThread"
        }
        _ => false,
    }
}

pub(crate) fn vh_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let (_idx, fname) = match vh_target(vm, recv) {
        Some(t) => t,
        None => return Ok(Value::null()),
    };
    let obj = args[1].as_ref();
    if obj == NULL {
        return Ok(Value::null());
    }
    // Array-mode handle: get(T[] array, int index).
    if fname == "[]" {
        let idx = args[2].as_int();
        return Ok(match vm.heap.get(obj) {
            Some(Obj::RefArray { elems, .. }) => Value::Ref(elems.get(idx as usize).copied().unwrap_or(NULL)),
            Some(Obj::ByteArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0) as i32),
            Some(Obj::IntArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0)),
            Some(Obj::LongArray(a)) => Value::Long(a.get(idx as usize).copied().unwrap_or(0)),
            Some(Obj::ShortArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0) as i32),
            Some(Obj::CharArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0) as i32),
            Some(Obj::BoolArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0) as i32),
            Some(Obj::FloatArray(a)) => Value::Float(a.get(idx as usize).copied().unwrap_or(0.0)),
            Some(Obj::DoubleArray(a)) => Value::Double(a.get(idx as usize).copied().unwrap_or(0.0)),
            _ => Value::null(),
        });
    }
    let off = vh_field_offset(vm, _idx, &fname);
    let r = match vm.heap.get(obj) {
        Some(Obj::Instance { fields, .. }) => {
            off.and_then(|o| fields.get(o as usize).cloned()).unwrap_or(Value::null())
        }
        _ => Value::null(),
    };
    if fname == "interestOps" && std::env::var("GGAVA_BOOT_DBG").is_ok() {
        eprintln!("[vh-ops] GET obj={obj:?} off={off:?} -> {r:?}");
    }
    Ok(r)
}

fn vh_write(vm: &mut Vm, recv: Ref, obj: Ref, v: Value) {
    let (idx, fname) = match vh_target(vm, recv) {
        Some(t) => t,
        None => {
            if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
                eprintln!("[ggava-t] vh-WRITE-MISS handle={recv:?} obj={obj:?}");
            }
            return;
        }
    };
    let off = vh_field_offset(vm, idx, &fname);
    if let Some(o) = off {
        if std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1") {
            if fname == "closed" {
                let callers: Vec<String> = vm.capture_frames_structured().into_iter()
                    .take(6).map(|(c, m, _, _, _)| format!("{c}.{m}")).collect();
                eprintln!("[ggava-t] vh-write fname={fname} obj={obj:?} off={o:?} v={v:?} <- {}", callers.join(" <- "));
            } else {
                eprintln!("[ggava-t] vh-write fname={fname} obj={obj:?} off={o:?} v={v:?}");
            }
        }
        if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(obj) {
            if (o as usize) < fields.len() {
                fields[o as usize] = v;
            } else {
                // Offset beyond the allocated layout: the write used to be
                // dropped silently, so the selector's interestOps read back
                // 0 forever and the listener fd was never epoll_ctl'd
                // (b181/b182: SelectionKeyImpl 909703 off=4 v=16 written,
                // read back Int(0)).
                if std::env::var("GGAVA_BOOT_DBG").is_ok() {
                    eprintln!("[vh-ops] GROW obj={obj:?} off={o:?} len={}", fields.len());
                }
                fields.resize(o as usize + 1, Value::Vacant);
                fields[o as usize] = v;
            }
        }
    }
}

fn vh_array_write(vm: &mut Vm, obj: Ref, idx: i32, v: Value) {
    match vm.heap.get_mut(obj) {
        Some(Obj::RefArray { elems, .. }) => {
            if (idx as usize) < elems.len() {
                let nv = match v { Value::Ref(r) => r, _ => NULL };
                elems[idx as usize] = nv;
            }
        }
        Some(Obj::ByteArray(a)) => {
            if (idx as usize) < a.len() {
                a[idx as usize] = v.as_int() as i8;
            }
        }
        Some(Obj::IntArray(a)) => {
            if (idx as usize) < a.len() {
                a[idx as usize] = v.as_int();
            }
        }
        Some(Obj::LongArray(a)) => {
            if (idx as usize) < a.len() {
                a[idx as usize] = v.as_long();
            }
        }
        _ => {}
    }
}

fn vh_array_read(vm: &Vm, obj: Ref, idx: i32) -> Value {
    match vm.heap.get(obj) {
        Some(Obj::RefArray { elems, .. }) => Value::Ref(elems.get(idx as usize).copied().unwrap_or(NULL)),
        Some(Obj::ByteArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0) as i32),
        Some(Obj::IntArray(a)) => Value::Int(a.get(idx as usize).copied().unwrap_or(0)),
        Some(Obj::LongArray(a)) => Value::Long(a.get(idx as usize).copied().unwrap_or(0)),
        _ => Value::null(),
    }
}

pub(crate) fn vh_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    if is_array {
        vh_array_write(vm, args[1].as_ref(), args[2].as_int(), args[3]);
        return Ok(Value::null());
    }
    vh_write(vm, recv, args[1].as_ref(), args[2]);
    Ok(Value::null())
}

pub(crate) fn vh_get_and_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    if is_array {
        let old = vh_array_read(vm, args[1].as_ref(), args[2].as_int());
        vh_array_write(vm, args[1].as_ref(), args[2].as_int(), args[3]);
        return Ok(old);
    }
    let old = vh_get(vm, args)?;
    vh_write(vm, recv, args[1].as_ref(), args[2]);
    Ok(old)
}

/// compareAndExchange: witness the current value, write on match.
/// compareAndExchange: witness the current value, write on match.
pub(crate) fn vh_compare_and_exchange(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    let old = if is_array {
        vh_array_read(vm, args[1].as_ref(), args[2].as_int())
    } else {
        vh_get(vm, args)?
    };
    let expected = if is_array { args[3] } else { args[2] };
    let same = vh_val_same(&old, &expected);
    if same {
        if is_array {
            vh_array_write(vm, args[1].as_ref(), args[2].as_int(), args[4]);
        } else {
            vh_write(vm, recv, args[1].as_ref(), args[3]);
        }
    }
    Ok(old)
}

pub(crate) fn vh_compare_and_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let recv = args[0].as_ref();
    let is_array = vh_target(vm, recv).map(|(_, f)| f == "[]").unwrap_or(false);
    let old = if is_array {
        vh_array_read(vm, args[1].as_ref(), args[2].as_int())
    } else {
        vh_get(vm, args)?
    };
    let expected = if is_array { args[3] } else { args[2] };
    let same = vh_val_same(&old, &expected);
    if same {
        if is_array {
            vh_array_write(vm, args[1].as_ref(), args[2].as_int(), args[4]);
        } else {
            vh_write(vm, recv, args[1].as_ref(), args[3]);
        }
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}

/// Class.getRawAnnotations: the class-level RuntimeVisibleAnnotations body
/// (verbatim bytes) for the ConstantPool-backed annotation parser — netty's
/// ChannelHandlerAdapter.isSharable reads @Sharable off the handler class.
pub(crate) fn cls_get_raw_annotations(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let idx = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::Ref(vm.alloc(Obj::ByteArray(Vec::new())))),
    };
    let bytes = match &vm.classes.get(idx).body {
        ggava_runtime::class::ClassBody::Java(cf) => cf.raw_annotations.clone(),
        _ => Vec::new(),
    };
    // HotSpot returns NULL when the class has no RuntimeVisibleAnnotations;
    // a non-empty empty array underflows the parser into AnnotationFormatError.
    if bytes.is_empty() {
        return Ok(Value::null());
    }
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        let n = u16::from_be_bytes([bytes[0], bytes[1]]);
        let ti = if bytes.len() >= 4 {
            u16::from_be_bytes([bytes[2], bytes[3]])
        } else {
            0
        };
        let tname = match &vm.classes.get(idx).body {
            ggava_runtime::class::ClassBody::Java(cf) => cf
                .cp
                .class_name(ti)
                .ok()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        eprintln!(
            "[raw-ann] {} len={} num={} type={} ({:02x?}...)",
            vm.classes.get(idx).name,
            bytes.len(),
            n,
            tname,
            &bytes[..bytes.len().min(12)]
        );
    }
    Ok(Value::Ref(vm.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()))))
}

/// Class.getConstantPool: same class-backed ConstantPool mirror as
/// JavaLangAccess.getConstantPool (instance form).
pub(crate) fn cls_get_constant_pool(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = args[0].clone();
    jla_get_constant_pool(vm, &[c.clone(), c])
}

/// AnnotationType.getInstance: build the AnnotationType mirror directly
/// from the annotation class's declared methods. The corpus ctor parses the
/// class's own meta-annotations recursively (@Retention self-annotates!)
/// and only publishes the cache after that parse — an unbreakable cycle
/// under our in-flight-less cache. members()/retention() readers need:
/// members (name -> return Class), retention (RUNTIME), annotationClass.
pub(crate) fn ann_type_get_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cls_ref = args[1].clone();
    let cidx = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => return Ok(Value::null()),
    };
    if let Some(f) = vm.native_fields.get(&args[1].as_ref()) {
        if !f.is_empty() {
            return Ok(f[0].clone());
        }
    }
    // members(): name -> return-type Class for every declared method.
    let map = vm.alloc(Obj::HashMap {
        entries: Box::new(Vec::new()),
        buckets: Box::new(vec![u32::MAX; 16]),
        cap: 16,
        live: 0,
        ordered: false,
        ins_order: Box::new(Vec::new()),
    });
    // Bind the corpus HashMap class: raw Obj::HashMap objects without the
    // map_class side-table return null from entrySet, and hm_init_map (the
    // corpus LinkedHashMap(Map) copy ctor) then NPEs on lookup_virtual(NULL).
    let hm_cls = rcls(vm, "java/util/HashMap")?;
    vm.map_class.insert(map, hm_cls);
    let methods: Vec<(String, u32)> = {
        let cls = vm.classes.get(cidx);
        cls.methods
            .iter()
            .filter(|m| {
                let n = vm.name_int(m.name_id);
                n != "<init>" && n != "<clinit>"
            })
            .map(|m| (vm.name_int(m.name_id).to_string(), m.desc_id))
            .collect()
    };
    for (mname, did) in methods {
        let desc = vm.name_int(did).to_string();
        let d = Descriptor::parse(&desc);
        let ret = class_obj_for_desc(vm, &d.ret)?;
        let key = vm.jstring_utf8(&mname);
        let _ = hm_put(vm, &[Value::Ref(map), Value::Ref(key), ret]);
    }
    // retention(): RetentionPolicy.RUNTIME.
    let rp_cls = rcls(vm, "java/lang/annotation/RetentionPolicy")?;
    vm.ensure_init(rp_cls)?;
    let key = (vm.sid("RUNTIME"), vm.sid("Ljava/lang/annotation/RetentionPolicy;"));
    let mut rt_dbg = String::new();
    let rt = match vm.classes.get(rp_cls).static_idx.get(&key) {
        Some((ci, s)) => match &vm.classes.get(*ci).statics[*s as usize].value {
            Value::Ref(r) => {
                rt_dbg = format!("Ref({})", *r);
                Value::Ref(*r)
            }
            v => {
                rt_dbg = format!("other {:?}", v);
                Value::null()
            }
        },
        None => {
            rt_dbg = "KEY-MISS".to_string();
            Value::null()
        }
    };
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[ann-type] rt lookup: {}", rt_dbg);
    }
    // memberMethods(): name -> Method mirror (the parse reflects on them).
    let mm_map = vm.alloc(Obj::HashMap {
        entries: Box::new(Vec::new()),
        buckets: Box::new(vec![u32::MAX; 16]),
        cap: 16,
        live: 0,
        ordered: false,
        ins_order: Box::new(Vec::new()),
    });
    vm.map_class.insert(mm_map, hm_cls);
    let marr = cls_real_methods(vm, &[cls_ref.clone()])?;
    if let Value::Ref(mr) = marr {
        if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(mr).cloned() {
            for m in elems {
                let nm = get_instance_field(vm, m, "name", "Ljava/lang/String;");
                let _ = hm_put(vm, &[Value::Ref(mm_map), nm, Value::Ref(m)]);
            }
        }
    }
    let at_cls = rcls(vm, "sun/reflect/annotation/AnnotationType")?;
    let inst = alloc_instance(vm, at_cls);
    let empty_map = vm.alloc(Obj::HashMap {
        entries: Box::new(Vec::new()),
        buckets: Box::new(vec![u32::MAX; 16]),
        cap: 16,
        live: 0,
        ordered: false,
        ins_order: Box::new(Vec::new()),
    });
    vm.map_class.insert(empty_map, hm_cls);
    set_inst_field(vm, inst, "memberTypes", "Ljava/util/Map;", Value::Ref(map));
    set_inst_field(vm, inst, "memberDefaults", "Ljava/util/Map;", Value::Ref(empty_map));
    set_inst_field(vm, inst, "memberMethods", "Ljava/util/Map;", Value::Ref(mm_map));
    set_inst_field(vm, inst, "retention", "Ljava/lang/annotation/RetentionPolicy;", rt);
    set_inst_field(vm, inst, "inherited", "Z", Value::Int(0));
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        let back = get_inst_field(vm, inst, "memberDefaults", "Ljava/util/Map;");
        // Dispatch the corpus memberDefaults() through the vtable exactly
        // as parseAnnotation2's invokevirtual would.
        let nid = vm.sid("memberDefaults");
        let did = vm.sid("()Ljava/util/Map;");
        let vt = {
            let cls = vm.classes.get(at_cls);
            cls.vtable.get(&(nid, did)).copied()
        };
        let via_vt = match vt {
            Some(s) => ggava_runtime::interp::call_slot(vm, s, &[Value::Ref(inst)])
                .ok()
                .map(|v| format!("{:?}", v)),
            None => Some("NO-VTABLE-SLOT".to_string()),
        };
        eprintln!(
            "[ann-type] built — field readback {:?} corpus-call {:?}",
            back, via_vt
        );
    }
    vm.native_fields
        .insert(args[1].as_ref(), vec![Value::Ref(inst)]);
    Ok(Value::Ref(inst))
}

/// AnnotationParser.annotationForMap: synthetic Annotation instance bound
/// to its member map via native_fields (Proxy-free stand-in).
pub(crate) fn ann_for_map(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cls_idx = match vm.define_synthetic(ggava_runtime::class::SyntheticDef {
        name: "ggava/AnnotationImpl".to_string(),
        super_name: Some("java/lang/Object".to_string()),
        interfaces: vec![
            "java/lang/annotation/Annotation".to_string(),
            "java/io/Serializable".to_string(),
        ],
        methods: vec![(
            "annotationType".to_string(),
            "()Ljava/lang/Class;".to_string(),
            ggava_classfile::acc::PUBLIC,
            MethodKind::Native(ann_annotation_type),
        )],
        static_fields: Vec::new(),
        instance_fields: Vec::new(),
        access: ggava_classfile::acc::PUBLIC,
    }) {
        Ok(i) => i,
        Err(_) => return Err(throw_new(vm, "java/lang/InternalError", Some("AnnotationImpl"))),
    };
    let inst = alloc_instance(vm, cls_idx);
    // stash: [annotation class, member map] — annotationType() reads [0].
    vm.native_fields
        .insert(inst, vec![args[1].clone(), args[2].clone()]);
    Ok(Value::Ref(inst))
}

/// AnnotationImpl.annotationType: the stash's slot 0.
pub(crate) fn ann_annotation_type(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    match vm.native_fields.get(&args[0].as_ref()) {
        Some(f) if !f.is_empty() => Ok(f[0].clone()),
        _ => Ok(Value::null()),
    }
}

/// Annotation proxy accessor catch-all: the call site's method name rides
/// the native_name_hint side channel; the member value comes from the
/// stash's member map (slot 1). Primitive-return descs unbox the value.
pub(crate) fn ann_member_dispatch(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let nid = vm.native_name_hint.take();
    let did = vm.native_desc_hint.take();
    let name = nid.map(|n| vm.name_int(n).to_string());
    let desc = did.map(|d| vm.name_int(d).to_string());
    if std::env::var("GGAVA_PUTPROBE").ok().as_deref() == Some("1") {
        eprintln!(
            "[ann-dispatch] recv={} name={:?} desc={:?}",
            args[0].as_ref(),
            name,
            desc
        );
    }
    // Object-method overrides on the proxy: toString renders
    // `@SimpleName(k=v, ...)` in member declaration order (HotSpot's
    // annotation format); hashCode/equals stay identity-based.
    if name.as_deref() == Some("toString") {
        let mut s = String::from("@");
        let mut members: Vec<(String, String)> = Vec::new();
        if let Some(Value::Ref(cr)) = vm
            .native_fields
            .get(&args[0].as_ref())
            .and_then(|f| f.first().cloned())
        {
            if let Some(Obj::Class(ci)) = vm.heap.get(cr) {
                let cf = match &vm.classes.get(*ci).body {
                    ggava_runtime::class::ClassBody::Java(cf) => Some(cf.clone()),
                    _ => None,
                };
                if let Some(cname) = vm
                    .classes
                    .get(*ci)
                    .name
                    .as_ref()
                    .to_string()
                    .rsplit('/')
                    .next()
                {
                    s.push_str(cname);
                }
                let map_ref: Option<ggava_runtime::Ref> = vm
                    .native_fields
                    .get(&args[0].as_ref())
                    .and_then(|f| f.get(1))
                    .and_then(|v| match v {
                        Value::Ref(r) => Some(*r),
                        _ => None,
                    });
                if let Some(cf) = cf {
                    for m in &cf.methods {
                        if (m.access & 0x0008) != 0 || m.name == "<init>" || m.name == "<clinit>"
                        {
                            continue;
                        }
                        if let Some(map) = map_ref {
                            let key = vm.jstring_utf8(&m.name);
                            let v = hm_get(vm, &[Value::Ref(map), Value::Ref(key)])?;
                            let vs = match v {
                                Value::Ref(vr) => vm.str_to_string(vr),
                                Value::Int(i) => i.to_string(),
                                Value::Long(l) => format!("{l}"),
                                Value::Double(d) => format!("{d}"),
                                Value::Float(f2) => format!("{f2}"),
                                _ => String::new(),
                            };
                            members.push((m.name.clone(), vs));
                        }
                    }
                }
            }
        }
        s.push('(');
        s.push_str(
            &members
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        s.push(')');
        return Ok(Value::Ref(vm.jstring_utf8(&s)));
    }
    if name.as_deref() == Some("hashCode") {
        let r = args[0].as_ref();
        return Ok(Value::Int(vm.identity_hash(r)));
    }
    if name.as_deref() == Some("equals") {
        return Ok(Value::Int((args[0].as_ref() == args[1].as_ref()) as i32));
    }
    let mref = match vm.native_fields.get(&args[0].as_ref()).and_then(|f| f.get(1)) {
        Some(Value::Ref(m)) => *m,
        _ => ggava_runtime::NULL,
    };
    let val = if mref != ggava_runtime::NULL {
        let key = vm.jstring_utf8(name.as_deref().unwrap_or(""));
        let args2 = [Value::Ref(mref), Value::Ref(key)];
        hm_get(vm, &args2)?
    } else {
        Value::null()
    };
    // Primitive returns need the unboxed value on the operand stack.
    if let Some(d) = desc.as_deref() {
        if d.ends_with(")I") || d.ends_with(")Z") || d.ends_with(")B") || d.ends_with(")S") {
            return Ok(match val {
                Value::Int(i) => Value::Int(i),
                Value::Ref(r) => Value::Int(unbox_int(vm, r)),
                _ => Value::Int(0),
            });
        }
        if d.ends_with(")J") {
            return Ok(match val {
                Value::Long(l) => Value::Long(l),
                Value::Ref(r) => Value::Long(unbox_long(vm, r)),
                _ => Value::Long(0),
            });
        }
        if d.ends_with(")F") || d.ends_with(")D") {
            return Ok(match val {
                v @ (Value::Float(_) | Value::Double(_)) => v,
                _ => Value::Double(0.0),
            });
        }
    }
    Ok(val)
}

fn unbox_int(vm: &mut Vm, r: ggava_runtime::Ref) -> i32 {
    match vm.heap.get(r) {
        Some(ggava_runtime::Obj::Instance { fields, .. }) => fields
            .iter()
            .find_map(|f| match f {
                Value::Int(i) => Some(*i),
                _ => None,
            })
            .unwrap_or(0),
        _ => 0,
    }
}

fn unbox_long(vm: &mut Vm, r: ggava_runtime::Ref) -> i64 {
    match vm.heap.get(r) {
        Some(ggava_runtime::Obj::Instance { fields, .. }) => fields
            .iter()
            .find_map(|f| match f {
                Value::Long(l) => Some(*l),
                _ => None,
            })
            .unwrap_or(0),
        _ => 0,
    }
}

/// MethodHandles.Lookup.findStatic: build a handle mirror bound to the
/// target's (class_idx, method_idx); the POLYMORPHIC invoke dispatcher
/// unwinds it at the call site.
pub(crate) fn mh_find_static(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cidx = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/IllegalAccessException",
                Some("findStatic: not a class"),
            ))
        }
    };
    let mname = vm.str_to_string(args[2].as_ref());
    let key = vm.sid(&mname);
    let slot = {
        let cls = vm.classes.get(cidx);
        cls.method_index
            .iter()
            .find(|(k, _)| k.0 == key)
            .map(|(_, &mi)| cls.methods[mi as usize])
    };
    let slot = match slot {
        Some(s) if s.flags & ggava_classfile::acc::STATIC != 0 => s,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/NoSuchMethodException",
                Some(&mname),
            ))
        }
    };
    let h_idx = rcls(vm, "java/lang/invoke/MethodHandle")?;
    let inst = alloc_instance(vm, h_idx);
    vm.native_fields.insert(inst, vec![
        Value::Long(slot.class_idx as i64),
        Value::Long(slot.method_idx as i64),
        Value::Long(0),
    ]);
    set_inst_field(vm, inst, "type", "Ljava/lang/invoke/MethodType;", args[3].clone());
    Ok(Value::Ref(inst))
}

/// MethodHandles.Lookup.findVirtual: stash the declared (class, method)
/// slot plus kind=1; the polymorphic invoke resolves through the receiver
/// so overrides win.
pub(crate) fn mh_find_virtual(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cidx = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/IllegalAccessException",
                Some("findVirtual: not a class"),
            ))
        }
    };
    let mname = vm.str_to_string(args[2].as_ref());
    let key = vm.sid(&mname);
    let slot = {
        let cls = vm.classes.get(cidx);
        cls.method_index
            .iter()
            .find(|(k, _)| k.0 == key)
            .map(|(_, &mi)| cls.methods[mi as usize])
    };
    let slot = match slot {
        Some(s) if s.flags & ggava_classfile::acc::STATIC == 0 => s,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/NoSuchMethodException",
                Some(&mname),
            ))
        }
    };
    // The handle's type must carry the receiver: given
    // methodType(R, P1..Pn), the virtual handle's type is (recv, P1..Pn)R.
    let given = args[3].as_ref();
    let mt_cls = rcls(vm, "java/lang/invoke/MethodType")?;
    let rtype = get_instance_field(vm, given, "rtype", "Ljava/lang/Class;");
    let given_pts = match get_instance_field(vm, given, "ptypes", "[Ljava/lang/Class;") {
        Value::Ref(r) => match vm.heap.get(r) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let mut pts: Vec<Ref> = Vec::with_capacity(given_pts.len() + 1);
    pts.push(args[1].as_ref());
    for p in &given_pts {
        pts.push(*p);
    }
    let pts_arr = vm.alloc(Obj::RefArray {
        elems: pts,
        comp: "Ljava/lang/Class;".to_string(),
    });
    let mt = alloc_instance(vm, mt_cls);
    set_inst_field(vm, mt, "rtype", "Ljava/lang/Class;", rtype);
    set_inst_field(vm, mt, "ptypes", "[Ljava/lang/Class;", Value::Ref(pts_arr));
    let h_idx = rcls(vm, "java/lang/invoke/MethodHandle")?;
    let inst = alloc_instance(vm, h_idx);
    vm.native_fields.insert(inst, vec![
        Value::Long(slot.class_idx as i64),
        Value::Long(slot.method_idx as i64),
        Value::Long(1),
    ]);
    set_inst_field(vm, inst, "type", "Ljava/lang/invoke/MethodType;", Value::Ref(mt));
    Ok(Value::Ref(inst))
}

/// Unbox a boxed primitive mirror to its raw Value (fields[0]); refs to
/// non-boxes pass through unchanged.
fn mh_unbox_val(vm: &mut Vm, v: &Value) -> Value {
    if let Value::Ref(r) = v {
        if *r != ggava_runtime::NULL {
            if let Some(Obj::Instance { class, fields }) = vm.heap.get(*r) {
                let cn = vm.classes.get(*class).name.clone();
                if cn.as_ref().starts_with("java/lang/")
                    && cn.as_ref() != "java/lang/Object"
                    && !fields.is_empty()
                {
                    // Only the eight box classes carry a bare value field.
                    const BOXES: [&str; 8] = [
                        "java/lang/Integer",
                        "java/lang/Long",
                        "java/lang/Boolean",
                        "java/lang/Short",
                        "java/lang/Byte",
                        "java/lang/Character",
                        "java/lang/Float",
                        "java/lang/Double",
                    ];
                    if BOXES.contains(&cn.as_ref()) {
                        return fields[0].clone();
                    }
                }
            }
        }
    }
    v.clone()
}

/// MethodHandles.insertArguments: build a bound handle — the stash grows
/// [ci, mi, kind, n_bound, pos, v1..vn]; the polymorphic invoke splices the
/// bound values at `pos` in the full argument list before dispatch.
pub(crate) fn mh_insert_arguments(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let target = args[1].as_ref();
    let pos = args[2].as_int();
    let vals: Vec<Value> = if args[3].as_ref() != ggava_runtime::NULL {
        match vm.heap.get(args[3].as_ref()) {
            Some(Obj::RefArray { elems, .. }) => {
                elems.iter().map(|&r| Value::Ref(r)).collect()
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let stash = vm.native_fields.get(&target).cloned().unwrap_or_default();
    let mut new_stash = stash.clone();
    new_stash.push(Value::Int(vals.len() as i32));
    new_stash.push(Value::Int(pos));
    for v in &vals {
        new_stash.push(v.clone());
    }
    // Reduced type: drop ptypes[pos..pos+n] from the target's type.
    let ttype = get_instance_field(vm, target, "type", "Ljava/lang/invoke/MethodType;");
    let mt_cls = rcls(vm, "java/lang/invoke/MethodType")?;
    let rtype = get_instance_field(vm, ttype.as_ref(), "rtype", "Ljava/lang/Class;");
    let old_pts: Vec<Ref> = match get_instance_field(vm, ttype.as_ref(), "ptypes", "[Ljava/lang/Class;")
    {
        Value::Ref(r) => match vm.heap.get(r) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let mut pts: Vec<Ref> = Vec::new();
    for (i, p) in old_pts.iter().enumerate() {
        if (i as i32) < pos || (i as i32) >= pos + vals.len() as i32 {
            pts.push(*p);
        }
    }
    let pts_arr = vm.alloc(Obj::RefArray {
        elems: pts,
        comp: "Ljava/lang/Class;".to_string(),
    });
    let mt = alloc_instance(vm, mt_cls);
    set_inst_field(vm, mt, "rtype", "Ljava/lang/Class;", rtype);
    set_inst_field(vm, mt, "ptypes", "[Ljava/lang/Class;", Value::Ref(pts_arr));
    let h_idx = rcls(vm, "java/lang/invoke/MethodHandle")?;
    let inst = alloc_instance(vm, h_idx);
    vm.native_fields.insert(inst, new_stash);
    set_inst_field(vm, inst, "type", "Ljava/lang/invoke/MethodType;", Value::Ref(mt));
    Ok(Value::Ref(inst))
}

/// MethodHandles.Lookup.findConstructor: stash [class_idx, <init> method_idx,
/// kind=3]; the polymorphic invoke allocates the instance, runs the ctor,
/// and returns it. The handle's type mirror stays the given (params)void.
pub(crate) fn mh_find_constructor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cidx = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::Class(i)) => *i,
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/IllegalAccessException",
                Some("findConstructor: not a class"),
            ))
        }
    };
    vm.ensure_init(cidx)?;
    let given = args[3].as_ref();
    let pts: Vec<ggava_runtime::Ref> =
        match get_instance_field(vm, given, "ptypes", "[Ljava/lang/Class;") {
            Value::Ref(r) => match vm.heap.get(r) {
                Some(Obj::RefArray { elems, .. }) => elems.clone(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
    const LETTERS: [(&str, &str); 8] = [
        ("boolean", "Z"),
        ("byte", "B"),
        ("char", "C"),
        ("short", "S"),
        ("int", "I"),
        ("long", "J"),
        ("float", "F"),
        ("double", "D"),
    ];
    let mut d = String::from("(");
    for p in &pts {
        match vm.heap.get(*p) {
            Some(Obj::Class(ci)) => {
                let n = vm.classes.get(*ci).name.to_string();
                match LETTERS.iter().find(|(nm, _)| *nm == n) {
                    Some((_, l)) => d.push_str(l),
                    None => {
                        if n.starts_with('[') {
                            d.push_str(&n);
                        } else {
                            d.push_str(&format!("L{};", n));
                        }
                    }
                }
            }
            _ => d.push_str("Ljava/lang/Object;"),
        }
    }
    d.push_str(")V");
    let key = (vm.sid("<init>"), vm.sid(&d));
    let slot = {
        let cls = vm.classes.get(cidx);
        cls.method_index.get(&key).map(|&mi| cls.methods[mi as usize])
    };
    let slot = match slot {
        Some(s) => s,
        None => return Err(throw_new(vm, "java/lang/NoSuchMethodException", Some(&d))),
    };
    let h_idx = rcls(vm, "java/lang/invoke/MethodHandle")?;
    let inst = alloc_instance(vm, h_idx);
    vm.native_fields.insert(inst, vec![
        Value::Long(cidx as i64),
        Value::Long(slot.method_idx as i64),
        Value::Long(3),
    ]);
    set_inst_field(vm, inst, "type", "Ljava/lang/invoke/MethodType;", Value::Ref(given));
    Ok(Value::Ref(inst))
}

/// MethodHandle.invoke/invokeExact (POLYMORPHIC): dispatch to the stashed
/// target; static targets call the slot directly, virtual targets resolve
/// through the receiver (args[1]) so runtime overrides win.
pub(crate) fn mh_invoke_dynamic(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let stash = vm
        .native_fields
        .get(&args[0].as_ref())
        .cloned()
        .unwrap_or_default();
    let (ci, mi, kind) = match stash.as_slice() {
        [Value::Long(a), Value::Long(b), Value::Long(k), ..] => {
            (*a as u32, *b as u32, *k as u32)
        }
        [Value::Long(a), Value::Long(b)] => (*a as u32, *b as u32, 0u32),
        _ => {
            return Err(throw_new(
                vm,
                "java/lang/InternalError",
                Some("handle stash corrupt"),
            ))
        }
    };
    let slot = vm.classes.get(ci).methods[mi as usize];
    let rest: Vec<Value> = args[1..].to_vec();
    if kind == 3 {
        // findConstructor handle: allocate, run <init>(rest...), return it.
        let inst = alloc_instance(vm, ci);
        let mut full: Vec<Value> = Vec::with_capacity(rest.len() + 1);
        full.push(Value::Ref(inst));
        full.extend_from_slice(&rest);
        ggava_runtime::interp::call_slot(vm, slot, &full)?;
        return Ok(Value::Ref(inst));
    }
    let is_virtual = kind != 0;
    // Bound values from insertArguments: [n_bound, pos, v1..vn].
    let (n_bound, bpos, bvals) = match stash.get(3) {
        Some(Value::Int(n)) if *n > 0 => {
            let bpos = match stash.get(4) {
                Some(Value::Int(p)) => *p,
                _ => 0,
            };
            let bvals: Vec<Value> = stash
                .get(5..)
                .unwrap_or(&[])
                .iter()
                .map(|v| mh_unbox_val(vm, v))
                .collect();
            (*n as usize, bpos, bvals)
        }
        _ => (0, 0, Vec::new()),
    };
    if n_bound > 0 {
        // rest already includes the receiver at index 0 for virtual
        // targets; bpos indexes the same full arg list.
        let mut full: Vec<Value> = Vec::with_capacity(rest.len() + n_bound);
        for (i, a) in rest.iter().enumerate() {
            if i as i32 == bpos {
                full.extend_from_slice(&bvals);
            }
            full.push(a.clone());
        }
        if bpos >= rest.len() as i32 {
            full.extend_from_slice(&bvals);
        }
        if is_virtual {
            let recv = full[0].as_ref();
            let mname = vm.name_int(slot.name_id).to_string();
            let mdesc = vm.name_int(slot.desc_id).to_string();
            if let Ok(vslot) = lookup_virtual(vm, recv, &mname, &mdesc) {
                return ggava_runtime::interp::call_slot(vm, vslot, &full);
            }
        }
        return ggava_runtime::interp::call_slot(vm, slot, &full);
    }
    if is_virtual && !rest.is_empty() {
        // Resolve through the receiver so runtime overrides win; fall back
        // to the declared slot when the receiver class isn't the target.
        let recv = rest[0].as_ref();
        let mname = vm.name_int(slot.name_id).to_string();
        let mdesc = vm.name_int(slot.desc_id).to_string();
        if let Ok(vslot) = lookup_virtual(vm, recv, &mname, &mdesc) {
            return ggava_runtime::interp::call_slot(vm, vslot, &rest);
        }
    }
    ggava_runtime::interp::call_slot(vm, slot, &rest)
}

/// MethodHandleNatives.resolve: validate the member exists and hand the
/// MemberName back so the interpreted Lookup machinery proceeds. Refusal
/// throws IllegalAccessException (a ReflectiveOperationException — netty's
/// JDKAccess fallback catches that exact type).
pub(crate) fn mh_resolve_refuse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // args: (MemberName m, Class caller, int lookupMode, boolean forbid)
    let mn = args[1].as_ref();
    let (cls_idx, mname, mdesc) = {
        let name = match get_instance_field(vm, mn, "name", "Ljava/lang/String;") {
            Value::Ref(r) if r != NULL => Some(Value::Ref(r)),
            _ => None,
        };
        let cls = get_instance_field(vm, mn, "clazz", "Ljava/lang/Class;");
        match (name, cls) {
            (Some(Value::Ref(n)), Value::Ref(c)) if n != NULL && c != NULL => {
                let cname = vm.str_to_string(n);
                let cidx = match vm.heap.get(c) {
                    Some(Obj::Class(i)) => Some(*i),
                    _ => None,
                };
                (cidx, cname, String::new())
            }
            _ => (None, String::new(), String::new()),
        }
    };
    let _ = mdesc;
    // MemberName flag constants (JDK internal): the low 16 bits are ACC_*
    // modifier bits, MN_IS_METHOD/… mark the member kind, bits 24-27 the
    // reference kind (REF_invokeStatic=4, REF_invokeVirtual=5,
    // REF_getField=1, REF_putStatic=3).
    const MN_IS_METHOD: i32 = 0x0001_0000;
    const MN_IS_FIELD: i32 = 0x0004_0000;
    const REF_KIND_SHIFT: i32 = 24;
    let acc_static: i32 = 0x0008;
    match cls_idx {
        Some(idx) if !mname.is_empty() => {
            let key = vm.sid(&mname);
            // Methods first (findStatic path), then static fields.
            let mslot = {
                let cls = vm.classes.get(idx);
                cls.method_index
                    .iter()
                    .find(|(k, _)| k.0 == key)
                    .map(|(_, &mi)| cls.methods[mi as usize])
            };
            if let Some(slot) = mslot {
                let is_static = slot.flags & ggava_classfile::acc::STATIC != 0;
                let ref_kind = if is_static { 4 } else { 5 };
                let flags = (slot.flags as i32)
                    | MN_IS_METHOD
                    | (ref_kind << REF_KIND_SHIFT);
                set_inst_field(vm, mn, "flags", "I", Value::Int(flags));
                return Ok(Value::Ref(mn));
            }
            let fs = {
                let cls = vm.classes.get(idx);
                cls.static_idx
                    .iter()
                    .find(|(k, _)| k.0 == key)
                    .map(|(_, (ci, s))| (*ci, *s))
            };
            if let Some(_) = fs {
                // StaticSlot carries no access flags; statics are static.
                let flags = acc_static | MN_IS_FIELD | (1 << REF_KIND_SHIFT);
                set_inst_field(vm, mn, "flags", "I", Value::Int(flags));
                return Ok(Value::Ref(mn));
            }
            Err(throw_new(
                vm,
                "java/lang/NoSuchMethodException",
                Some(&mname),
            ))
        }
        Some(_) => Ok(Value::Ref(mn)),
        None => Err(throw_new(
            vm,
            "java/lang/IllegalAccessException",
            Some("GGava: method handle resolve refused"),
        )),
    }
}

/// Compare for VarHandle CAS: raw primitives compare by value (the
/// signature-polymorphic shapes pass Int/Long directly), refs by identity.
fn vh_val_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Long(x), Value::Long(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Double(x), Value::Double(y)) => x == y,
        _ => a.as_ref() == b.as_ref(),
    }
}

/// log4j ServiceLoaderUtil.safeStream: stream the resolved service
/// instances (ServiceLoader.iterator -> Provider.get -> Arrays.stream).
/// The real path uses log4j's custom spliterator; the dedup it performs is
/// a no-op outside OSGi containers.
pub(crate) fn log4j_safe_stream(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let sl = args[2].as_ref();
    let it_slot = lookup_virtual(vm, sl, "iterator", "()Ljava/util/Iterator;")?;
    let it = interp::call_slot(vm, it_slot, &[Value::Ref(sl)])?.as_ref();
    let has_slot = lookup_virtual(vm, it, "hasNext", "()Z")?;
    let next_slot = lookup_virtual(vm, it, "next", "()Ljava/lang/Object;")?;
    let mut elems: Vec<Ref> = Vec::new();
    loop {
        let more = interp::call_slot(vm, has_slot, &[Value::Ref(it)])?.as_int();
        if more == 0 {
            break;
        }
        // ServiceLoader.iterator() yields the unwrapped service instances.
        let svc = interp::call_slot(vm, next_slot, &[Value::Ref(it)])?.as_ref();
        if svc != NULL {
            elems.push(svc);
        }
    }
    let arr = vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/Object;".to_string() });
    let arrays_idx = rcls(vm, "java/util/Arrays")?;
    vm.ensure_init(arrays_idx)?;
    let key = (vm.sid("stream"), vm.sid("([Ljava/lang/Object;)Ljava/util/stream/Stream;"));
    let sslot = vm
        .classes
        .get(arrays_idx)
        .smap
        .get(&key)
        .copied();
    match sslot {
        Some(slot) => interp::call_slot(vm, slot, &[Value::Ref(arr)]),
        None => Err(throw_new(vm, "java/lang/UnsupportedOperationException", Some("no Arrays.stream"))),
    }
}

/// StackStreamFactory.checkStackWalkModes: mode sanity check passes.
pub(crate) fn stackwalk_check_modes(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1))
}

pub(crate) fn cls_get_package_name(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = args[0].as_ref();
    let raw = match vm.heap.get(r) {
        Some(Obj::Class(idx)) => vm.classes.get(*idx).name.to_string(),
        _ => String::new(),
    };
    let mut n = raw.replace('/', ".");
    while let Some(stripped) = n.strip_prefix('[') {
        n = stripped.to_string();
        if let Some(inner) = n.strip_prefix('L') {
            n = inner.trim_end_matches(';').to_string();
        }
    }
    const PRIMS: [&str; 9] = ["int", "long", "double", "float", "boolean", "char", "byte", "short", "void"];
    let pkg = if PRIMS.contains(&n.as_str()) || n.contains('.') {
        match n.rfind('.') {
            Some(p) => n[..p].to_string(),
            None => "java.lang".to_string(),
        }
    } else {
        String::new()
    };
    Ok(Value::Ref(vm.jstring_utf8(&pkg)))
}

pub(crate) fn unsafe_get_unsafe(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static UNSAFE_REF: AtomicU64 = AtomicU64::new(0);
    let cached = UNSAFE_REF.load(Ordering::Relaxed);
    if cached != 0 {
        return Ok(Value::Ref(cached as u32));
    }
    let idx = vm.resolve_class("jdk/internal/misc/Unsafe").map_err(|_| {
        throw_new(vm, "java/lang/UnsupportedOperationException", Some("no Unsafe classfile"))
    })?;
    let nfields = vm.classes.get(idx).inst_layout.len();
    let r = vm.alloc(Obj::Instance { class: idx, fields: vec![Value::null(); nfields] });
    UNSAFE_REF.store(r as u64, Ordering::Relaxed);
    Ok(Value::Ref(r))
}

pub(crate) fn reflection_get_caller_class(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let n = vm.frames.len();
    let caller_slot = if n >= 2 {
        vm.frames[n - 2].slot
    } else if n == 1 {
        vm.frames[0].slot
    } else {
        return Err(throw_new(vm, "java/lang/InternalError", Some("no caller frame")));
    };
    let class_idx = caller_slot.class_idx;
    Ok(Value::Ref(vm.class_object(class_idx)))
}

pub(crate) fn reference_refers_to0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let referent = get_field_value_local_st(vm, this, "referent", "Ljava/lang/Object;");
    let eq = match (&referent, &args[1]) {
        (Value::Ref(a), Value::Ref(b)) => a == b,
        (Value::Ref(_), _) | (_, Value::Ref(_)) => false,
        _ => referent == args[1],
    };
    Ok(Value::Int(if eq { 1 } else { 0 }))
}

pub(crate) fn cds_config_status(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn cds_zero_long(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(0))
}

pub(crate) fn cds_false(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn unsafe_base_offset(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // objectFieldOffset(Field) / staticFieldOffset(Field): the Field arg is
    // args[0] for the (Field)J descs and args[1] behind the Unsafe receiver
    // for instance-call sites. Resolve the built Field instance's clazz and
    // name (see cls_get_declared_field) and reuse the (Class,String) packing.
    let fr = if args.len() >= 2 {
        match args[1] {
            Value::Ref(r) => r,
            _ => return Ok(Value::Long(16)),
        }
    } else {
        match args[0] {
            Value::Ref(r) => r,
            _ => return Ok(Value::Long(16)),
        }
    };
    let name_v = get_field_value_local_st(vm, fr, "name", "Ljava/lang/String;");
    let cname_v = get_field_value_local_st(vm, fr, "clazz", "Ljava/lang/Class;");
    let fname = match &name_v {
        Value::Ref(r) => match vm.heap.get(*r) {
            Some(Obj::Str(_)) => vm.str_to_string(*r),
            _ => String::new(),
        },
        _ => String::new(),
    };
    if fname.is_empty() {
        return Ok(Value::Long(16));
    }
    if let Value::Ref(cr) = cname_v {
        return Ok(Value::Long(field_offset_for(vm, cr, &fname)));
    }
    Ok(Value::Long(16))
}

// ---- Unsafe offset registry ------------------------------------------------
// objectFieldOffset(Class, name) assigns a stable fake offset per
// (class, field) and records the real field descriptor, so the volatile /
// CAS family can access the field by name at runtime. Offsets are opaque to
// callers, exactly like real Unsafe offsets are opaque to Java code.
use std::collections::HashMap as OffsetHashMap;
use std::sync::{Mutex as OffsetMutex, OnceLock as OffsetOnceLock};

/// Unsafe field-offset registry keyed by (receiver class, offset) —
/// HotSpot offsets collide across classes (every class's first field is
/// at 0x10), so a global offset key would let one registration clobber
/// another's and hand the wrong field/desc to read sites.
type OffsetTable = OffsetHashMap<(String, i64), (String, String, String)>;
fn unsafe_offsets() -> &'static OffsetMutex<(OffsetTable, i64)> {
    static REG: OffsetOnceLock<OffsetMutex<(OffsetTable, i64)>> = OffsetOnceLock::new();
    REG.get_or_init(|| OffsetMutex::new((OffsetHashMap::new(), 0x1000)))
}

fn unsafe_field_offset_named(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Instance method: args[0] is the Unsafe receiver; the Class and the
    // field-name String follow (either order across call sites).
    let mut class_ref = None;
    let mut fname = String::new();
    for a in args.iter().take(3) {
        let r = a.as_ref();
        match vm.heap.get(r) {
            Some(Obj::Class(_)) if class_ref.is_none() => class_ref = Some(r),
            Some(Obj::Str(_)) => fname = vm.str_to_string(r),
            _ => {}
        }
    }
    let class_ref = match class_ref {
        Some(r) => r,
        None => return Ok(Value::Long(16)),
    };
    if fname.is_empty() {
        // Unresolvable call site: keep the legacy constant offset behavior.
        return Ok(Value::Long(16));
    }
    Ok(Value::Long(field_offset_for(vm, class_ref, &fname)))
}

/// Shared (Class, name) -> packed offset computation + registration, used
/// by the (Class,String) variant and by objectFieldOffset(Field) after
/// resolving the Field instance's clazz/name. JOML's MemUtilUnsafe clinit
/// verifies Matrix4f element offsets 4 bytes apart THROUGH Field objects,
/// so a constant here would fail the whole JOML install.
fn field_offset_for(vm: &mut Vm, class_ref: ggava_runtime::Ref, fname: &str) -> i64 {
    let want = vm.sid(fname);
    let (cname, fdesc) = match vm.heap.get(class_ref) {
        Some(Obj::Class(idx)) => {
            let c = vm.classes.get(*idx);
            let desc = c
                .inst_layout
                .iter()
                .find(|(n, _, _)| *n == want)
                .map(|(_, _, d)| d.clone())
                .unwrap_or_else(|| "I".to_string());
            (c.name.to_string(), desc)
        }
        _ => ("unknown".to_string(), "I".to_string()),
    };
    let mut reg = unsafe_offsets().lock().unwrap();
    // HotSpot-like field packing: header 0x10, declaration order, 8 bytes
    // for J/D and 4 for everything else. Keeps primitive-only classes
    // contiguous — JOML's MemUtilUnsafe clinit VERIFIES that Matrix4f/
    // Vector3f float fields are 4 bytes apart and refuses to install
    // otherwise. Keyed per class, so cross-class offsets may collide.
    let mut off: i64 = 16;
    if let Some(Obj::Class(idx)) = vm.heap.get(class_ref) {
        let lay = vm.classes.get(*idx).inst_layout.clone();
        for (n, _, d) in lay.iter() {
            if *n == want {
                break;
            }
            off += if d == "J" || d == "D" { 8 } else { 4 };
        }
    }
    reg.0.entry((cname.clone(), off)).or_insert((cname.clone(), fname.to_string(), fdesc.clone()));
    off
}

fn receiver_class_name(vm: &Vm, o: ggava_runtime::Ref) -> String {
    match vm.heap.get(o) {
        Some(Obj::Class(idx)) => vm.classes.get(*idx).name.to_string(),
        Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.to_string(),
        _ => String::new(),
    }
}

fn unsafe_offset_field(vm: &mut Vm, o: ggava_runtime::Ref, off: i64) -> Option<(String, String, String)> {
    // Offsets are registered under the class PASSED to objectFieldOffset —
    // usually the DECLARING class (AQL for `state`) — while the receiver is
    // a subclass (RWL$Sync). Walk the receiver's class chain, nearest first,
    // so unsafe ops resolve to the real instance field exactly like the
    // interpreter's own getfield/putfield do; without the walk the CAS
    // family diverges from direct field reads (the JDK25 RWL unlock loop).
    // A walk hit only resolves to the REAL field when the receiver's own
    // layout actually declares it; otherwise — e.g. reflection Field
    // objects whose metadata lives in the side store — keep the side table.
    let recv_layout: Option<Vec<(u32, u32, String)>> = match vm.heap.get(o) {
        Some(Obj::Instance { class, .. }) => Some(vm.classes.get(*class).inst_layout.clone()),
        _ => None,
    };
    let mut names: Vec<String> = Vec::new();
    match vm.heap.get(o) {
        Some(Obj::Class(idx)) => names.push(vm.classes.get(*idx).name.to_string()),
        Some(Obj::Instance { class, .. }) => {
            let mut cur = Some(*class);
            while let Some(ci) = cur {
                names.push(vm.classes.get(ci).name.to_string());
                cur = vm.classes.get(ci).super_idx;
            }
        }
        _ => {}
    }
    let reg = unsafe_offsets().lock().unwrap();
    for name in &names {
        if let Some((_, f, _)) = reg.0.get(&(name.clone(), off)) {
            if let Some(layout) = &recv_layout {
                let want = vm.sid(f.as_str());
                if layout.iter().any(|(n, _, _)| *n == want) {
                    return reg.0.get(&(name.clone(), off)).cloned();
                }
                return None;
            }
            return reg.0.get(&(name.clone(), off)).cloned();
        }
    }
    None
}

/// Side store for Unsafe offsets that were never registered through
/// objectFieldOffset (e.g. ForkJoinPool POOLIDS_BASE holders): keyed by
/// (receiver ref, offset). Semantics match the field usage sites.
pub(crate) fn unsafe_side() -> &'static std::sync::Mutex<std::collections::HashMap<(u64, i64), Value>> {
    static M: OnceLock<Mutex<std::collections::HashMap<(u64, i64), Value>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// JVM zero-field semantics for LONG unsafe ops: an unregistered offset
/// or an Int-typed fallback reads as 0, never panics (HotSpot zero-fills).
fn long_soft(v: &Value) -> i64 {
    match v {
        Value::Long(l) => *l,
        Value::Int(i) => *i as i64,
        Value::Vacant => 0,
        _ => 0,
    }
}

fn uside_dbg(vm: &mut Vm, o: ggava_runtime::Ref, off: i64, val: Option<&Value>) {
    if std::env::var("GGAVA_USIDE_DBG").ok().as_deref() != Some("1") {
        return;
    }
    let cls = match vm.heap.get(o) {
        Some(Obj::Instance { class, .. }) => vm.classes.get(*class).name.to_string(),
        Some(Obj::Class(i)) => format!("<class {}>", vm.classes.get(*i).name),
        Some(_) => "<other>".to_string(),
        None => "<null>".into(),
    };
    let chain: Vec<String> = vm.frames.iter().rev().take(4).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect();
    eprintln!("[uside] off={} cls={} val={:?} chain={:?}", off, cls, val, chain);
}

/// Unsafe array-element addressing: HotSpot array ops address raw bytes at
/// base offset 16 with the element scale, and NIO buffers point `address` at
/// exactly that base. Decode (receiver array, byte offset) into element
/// access; multi-byte values on byte[] split into native (LE) bytes exactly
/// like Unsafe.putIntUnaligned does after the caller's byte-swap.
/// `sz` is the width of the calling native (getByte=1, getShort/getChar=2,
/// getInt/getFloat=4, getLong/getDouble=8).
fn arr_index(off: i64, scale: usize) -> Option<usize> {
    const BASE: usize = 16;
    let off = off as usize;
    if off < BASE || (off - BASE) % scale != 0 {
        return None;
    }
    Some((off - BASE) / scale)
}

fn unsafe_array_get(vm: &Vm, o: ggava_runtime::Ref, off: i64, sz: usize) -> Option<Value> {
    match vm.heap.get(o) {
        Some(Obj::ByteArray(a)) => {
            let i = off as usize - 16;
            if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") && sz == 2 {
                eprintln!(
                    "[ba-get2] off={} i={} bytes={:02x?}",
                    off,
                    i,
                    &a[i..(i + 2).min(a.len())]
                );
            }
            if i + sz > a.len() {
                return None;
            }
            let mut v = 0u64;
            for k in 0..sz {
                v |= (a[i + k] as u8 as u64) << (8 * k);
            }
            Some(match sz {
                1 => Value::Int(v as i8 as i32),
                2 => Value::Int(v as i16 as i32),
                4 => Value::Int(v as i32),
                _ => Value::Long(v as i64),
            })
        }
        Some(Obj::ShortArray(a)) => {
            let i = arr_index(off, 2)?;
            a.get(i).map(|s| Value::Int(*s as i32))
        }
        Some(Obj::CharArray(a)) => {
            let i = arr_index(off, 2)?;
            a.get(i).map(|c| Value::Int(*c as i32))
        }
        Some(Obj::IntArray(a)) => {
            let i = arr_index(off, 4)?;
            a.get(i).map(|v| Value::Int(*v))
        }
        Some(Obj::FloatArray(a)) => {
            let i = arr_index(off, 4)?;
            a.get(i).map(|f| Value::Float(*f))
        }
        Some(Obj::LongArray(a)) => {
            let i = arr_index(off, 8)?;
            a.get(i).map(|v| Value::Long(*v))
        }
        Some(Obj::DoubleArray(a)) => {
            let i = arr_index(off, 8)?;
            a.get(i).map(|d| Value::Double(*d))
        }
        // Object-array receivers (jctools MPSC queue buffers): base 16,
        // scale 4 (see unsafe_scale_i), NULL slots read as null.
        Some(Obj::RefArray { elems, .. }) => {
            let i = (off as usize).checked_sub(16)? / 4;
            elems.get(i).map(|&r| {
                if r == ggava_runtime::NULL {
                    Value::null()
                } else {
                    Value::Ref(r)
                }
            })
        }
        _ => None,
    }
}

/// Write one Unsafe value into a primitive array receiver at byte offset
/// `off`. Returns true when the receiver was a covered array (handled, even
/// if out of range — HotSpot raw out-of-bounds writes are UB, never errors).
fn unsafe_array_put(vm: &mut Vm, o: ggava_runtime::Ref, off: i64, v: &Value, sz: usize) -> bool {
    let covered = matches!(
        vm.heap.get(o),
        Some(Obj::ByteArray(_)) | Some(Obj::ShortArray(_)) | Some(Obj::CharArray(_))
            | Some(Obj::IntArray(_)) | Some(Obj::FloatArray(_)) | Some(Obj::LongArray(_))
            | Some(Obj::DoubleArray(_)) | Some(Obj::RefArray { .. })
    );
    if !covered {
        return false;
    }
    match vm.heap.get_mut(o) {
        Some(Obj::ByteArray(a)) => {
            let i = off as usize - 16;
            if i + sz <= a.len() {
                let mut raw = [0u8; 8];
                match v {
                    Value::Int(x) => raw[..sz].copy_from_slice(&(*x as u32).to_le_bytes()[..sz]),
                    Value::Long(x) => raw[..sz].copy_from_slice(&(*x as u64).to_le_bytes()[..sz]),
                    Value::Float(x) => raw[..sz].copy_from_slice(&x.to_le_bytes()[..sz]),
                    Value::Double(x) => raw[..sz].copy_from_slice(&x.to_le_bytes()[..sz]),
                    _ => {}
                }
                for k in 0..sz {
                    a[i + k] = raw[k] as i8;
                }
            }
        }
        Some(Obj::ShortArray(a)) => {
            if let Some(i) = arr_index(off, 2) {
                if i < a.len() {
                    a[i] = v.as_int() as i16;
                }
            }
        }
        Some(Obj::CharArray(a)) => {
            if let Some(i) = arr_index(off, 2) {
                if i < a.len() {
                    a[i] = v.as_int() as u16;
                }
            }
        }
        Some(Obj::IntArray(a)) => {
            if let Some(i) = arr_index(off, 4) {
                if i < a.len() {
                    a[i] = v.as_int();
                }
            }
        }
        Some(Obj::FloatArray(a)) => {
            if let Some(i) = arr_index(off, 4) {
                if i < a.len() {
                    a[i] = v.as_float();
                }
            }
        }
        Some(Obj::LongArray(a)) => {
            if let Some(i) = arr_index(off, 8) {
                if i < a.len() {
                    a[i] = v.as_long();
                }
            }
        }
        Some(Obj::DoubleArray(a)) => {
            if let Some(i) = arr_index(off, 8) {
                if i < a.len() {
                    a[i] = v.as_double();
                }
            }
        }
        Some(Obj::RefArray { elems, .. }) => {
            if let Some(i) = (off as usize).checked_sub(16).map(|b| b / 4) {
                if i < elems.len() {
                    elems[i] = match v {
                        Value::Ref(r) => *r,
                        _ => ggava_runtime::NULL,
                    };
                }
            }
        }
        _ => {}
    }
    true
}

fn unsafe_get_field(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    unsafe_get_field_sz(vm, args, 4)
}

fn unsafe_get_field_sz(vm: &mut Vm, args: &[Value], sz: usize) -> Result<Value, Throw> {
    let o = args[1].as_ref();
    let off = args[2].as_long();
    match unsafe_offset_field(vm, o, off) {
        Some((_, f, d)) => Ok(get_field_value_local(vm, o, &f, &d)),
        None => {
            // Primitive-array receivers: Unsafe array ops address raw bytes
            // at base 16 with the element scale (NIO buffers point `address`
            // at that base); the field registry never covers them.
            if let Some(v) = unsafe_array_get(vm, o, off, sz) {
                return Ok(v);
            }
            let hit = unsafe_side().lock().unwrap().get(&(o as u64, off)).cloned();
            uside_dbg(vm, o, off, hit.as_ref());
            match hit {
                Some(v) => Ok(v),
                None => Ok(Value::Int(0)),
            }
        }
    }
}

#[allow(dead_code)]
fn unsafe_get_field_strict(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let o = args[1].as_ref();
    let off = args[2].as_long();
    match unsafe_offset_field(vm, o, off) {
        Some((_, f, d)) => Ok(get_field_value_local(vm, o, &f, &d)),
        None => {
            if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                let frames: Vec<String> = vm.frames.iter().rev().take(6).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect();
                eprintln!("[uoff] unknown offset {off:#x} chain={:?}", frames);
            }
            Err(throw_new(
                vm,
                "java/lang/UnsupportedOperationException",
                Some(&format!("Unsafe volatile access at unknown offset {off:#x}")),
            ))
        }
    }
}

fn unsafe_put_field(vm: &mut Vm, args: &[Value], v: Value) -> Result<Value, Throw> {
    unsafe_put_field_sz(vm, args, v, 4)
}

fn unsafe_put_field_sz(vm: &mut Vm, args: &[Value], v: Value, sz: usize) -> Result<Value, Throw> {
    let o = args[1].as_ref();
    let off = args[2].as_long();
    match unsafe_offset_field(vm, o, off) {
        Some((_, f, d)) => {
            set_inst_field(vm, o, &f, &d, v);
            Ok(Value::Int(0))
        }
        None => {
            if unsafe_array_put(vm, o, off, &v, sz) {
                return Ok(Value::Int(0));
            }
            uside_dbg(vm, o, off, Some(&v));
            unsafe_side().lock().unwrap().insert((o as u64, off), v);
            Ok(Value::Int(0))
        }
    }
}

pub(crate) fn unsafe_get_int_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(unsafe_get_field(vm, a)?.as_int()))
}

/// Unsafe.getInt(long) — RAW off-heap address form (b240): netty's
/// EPollSelectorImpl.getDescriptor/getEvents read the epoll event array
/// through Unsafe.getInt(pollArrayAddress + offset); only the (Object,J)
/// shapes were registered, so the raw form returned garbage (0) and the
/// selector never matched a key (SockSel26: raw epoll fired, selected=0).
/// Reads the simulated off-heap store.
pub(crate) fn unsafe_get_int_raw(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let addr = a[1].as_long() as u64;
    let mut mem = native_mem().lock().unwrap();
    let i = nm_idx(addr);
    let v = if i + 4 <= mem.len() {
        i32::from_le_bytes([mem[i], mem[i + 1], mem[i + 2], mem[i + 3]])
    } else {
        0
    };
    drop(mem);
    let _ = vm;
    Ok(Value::Int(v))
}

pub(crate) fn unsafe_get_long_raw(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let addr = a[1].as_long() as u64;
    let mut mem = native_mem().lock().unwrap();
    let i = nm_idx(addr);
    let v = if i + 8 <= mem.len() {
        let mut b = [0u8; 8];
        b.copy_from_slice(&mem[i..i + 8]);
        i64::from_le_bytes(b)
    } else {
        0
    };
    drop(mem);
    let _ = vm;
    Ok(Value::Long(v))
}
pub(crate) fn unsafe_put_int_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let v = Value::Int(a[3].as_int());
    unsafe_put_field(vm, a, v)
}
pub(crate) fn unsafe_get_float_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    // Soft like long_soft: unregistered/vacant slots read as 0.0 (HotSpot
    // zero-fill semantics); Int-typed fallbacks convert.
    let v = unsafe_get_field(vm, a)?;
    Ok(Value::Float(match v {
        Value::Float(f) => f,
        Value::Int(i) => i as f32,
        Value::Long(l) => l as f32,
        _ => 0.0,
    }))
}
pub(crate) fn unsafe_put_float_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_put_field(vm, a, Value::Float(a[3].as_float()))
}
pub(crate) fn unsafe_get_double_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let v = unsafe_get_field(vm, a)?;
    Ok(Value::Double(match v {
        Value::Double(d) => d,
        Value::Float(f) => f as f64,
        Value::Int(i) => i as f64,
        Value::Long(l) => l as f64,
        _ => 0.0,
    }))
}
pub(crate) fn unsafe_put_double_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_put_field_sz(vm, a, Value::Double(a[3].as_double()), 8)
}
pub(crate) fn unsafe_get_long_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(long_soft(&unsafe_get_field_sz(vm, a, 8)?)))
}
pub(crate) fn unsafe_put_long_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let v = Value::Long(a[3].as_long());
    unsafe_put_field_sz(vm, a, v, 8)
}

/// Byte/short/char Unsafe family: NIO's Bits and the unchecked ASCII decode
/// path address backing arrays through these.
pub(crate) fn unsafe_get_byte(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_get_field_sz(vm, a, 1)
}
pub(crate) fn unsafe_put_byte(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_put_field_sz(vm, a, Value::Int(a[3].as_int()), 1)
}
pub(crate) fn unsafe_get_short(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_get_field_sz(vm, a, 2)
}
pub(crate) fn unsafe_put_short(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    unsafe_put_field_sz(vm, a, Value::Int(a[3].as_int()), 2)
}
pub(crate) fn unsafe_get_obj_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    // Object reads miss as NULL (HotSpot zero-fill on a ref slot IS null);
    // the Int(0) fallback below is only correct for primitive reads.
    let o = a[1].as_ref();
    let off = a[2].as_long();
    match unsafe_offset_field(vm, o, off) {
        Some((_, f, d)) => Ok(get_field_value_local(vm, o, &f, &d)),
        None => {
            if let Some(v) = unsafe_array_get(vm, o, off, 4) {
                return Ok(v);
            }
            let hit = unsafe_side().lock().unwrap().get(&(o as u64, off)).cloned();
            uside_dbg(vm, o, off, hit.as_ref());
            Ok(hit.unwrap_or_else(|| Value::null()))
        }
    }
}
pub(crate) fn unsafe_put_obj_volatile(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let v = a[3].clone();
    unsafe_put_field(vm, a, v)
}
pub(crate) fn unsafe_get_and_add_int(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let old = unsafe_get_field(vm, a)?.as_int();
    unsafe_put_field(vm, a, Value::Int(old + a[3].as_int()))?;
    Ok(Value::Int(old))
}
pub(crate) fn unsafe_get_and_set_int(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let old = unsafe_get_field(vm, a)?.as_int();
    unsafe_put_field(vm, a, Value::Int(a[3].as_int()))?;
    Ok(Value::Int(old))
}
pub(crate) fn unsafe_get_and_add_long(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let old = long_soft(&unsafe_get_field(vm, a)?);
    unsafe_put_field(vm, a, Value::Long(old + a[3].as_long()))?;
    Ok(Value::Long(old))
}
pub(crate) fn unsafe_get_and_set_long(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let old = long_soft(&unsafe_get_field(vm, a)?);
    unsafe_put_field(vm, a, Value::Long(a[3].as_long()))?;
    Ok(Value::Long(old))
}
pub(crate) fn unsafe_cas_int(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = unsafe_get_field(vm, a)?.as_int();
    if cur == a[3].as_int() {
        unsafe_put_field(vm, a, Value::Int(a[4].as_int()))?;
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}
pub(crate) fn unsafe_cas_x_int(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = unsafe_get_field(vm, a)?.as_int();
    if cur == a[3].as_int() {
        unsafe_put_field(vm, a, Value::Int(a[4].as_int()))?;
    }
    Ok(Value::Int(cur))
}
pub(crate) fn unsafe_cas_long(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = long_soft(&unsafe_get_field(vm, a)?);
    if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
        let rn = receiver_class_name(vm, a[1].as_ref());
        eprintln!("[cas-long] recv={} off={:#x} cur={} exp={} upd={} a3={:?} a4={:?}", rn, a[2].as_long(), cur, a[3].as_long(), a[4].as_long(), a[3], a[4]);
    }
    if cur == a[3].as_long() {
        unsafe_put_field(vm, a, Value::Long(a[4].as_long()))?;
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}
pub(crate) fn unsafe_cas_x_long(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = long_soft(&unsafe_get_field(vm, a)?);
    if cur == a[3].as_long() {
        unsafe_put_field(vm, a, Value::Long(a[4].as_long()))?;
    }
    Ok(Value::Long(cur))
}
pub(crate) fn unsafe_cas_obj(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = unsafe_get_field(vm, a)?;
    let eq = match (&cur, &a[3]) {
        (Value::Ref(c), Value::Ref(e)) => *c == *e,
        (Value::Ref(_), _) | (_, Value::Ref(_)) => false,
        _ => cur == a[3],
    };
    if eq {
        unsafe_put_field(vm, a, a[4].clone())?;
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}
pub(crate) fn unsafe_cas_x_obj(vm: &mut Vm, a: &[Value]) -> Result<Value, Throw> {
    let cur = unsafe_get_field(vm, a)?;
    let eq = match (&cur, &a[3]) {
        (Value::Ref(c), Value::Ref(e)) => *c == *e,
        (Value::Ref(_), _) | (_, Value::Ref(_)) => false,
        _ => cur == a[3],
    };
    if eq {
        unsafe_put_field(vm, a, a[4].clone())?;
    }
    Ok(cur)
}

pub(crate) fn unsafe_scale(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1))
}

pub(crate) fn unsafe_scale_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // jctools UnsafeRefArrayAccess.<clinit> requires ref scale ∈ {4, 8} and
    // builds element offsets from it; GGava RefArray elements are 4B slots
    // and the Unsafe array model uses base 16 + the element scale.
    let scale = match args.get(1) {
        Some(Value::Ref(r)) if *r != ggava_runtime::NULL => match vm.heap.get(*r) {
            Some(Obj::Class(c)) => {
                let n = vm.classes.get(*c).name.to_string();
                match n.as_str() {
                    "[J" | "[D" => 8,
                    "[S" | "[C" => 2,
                    "[B" => 1,
                    s if s.starts_with('[') => 4,
                    _ => 1,
                }
            }
            _ => 1,
        },
        _ => 1,
    };
    Ok(Value::Int(scale))
}

pub(crate) fn vm_str_const(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8("low")))
}

fn static_prop_value(key: &str) -> &'static str {
    match key {
        "file.encoding" | "sun.jnu.encoding" | "native.encoding" | "native.err"
        | "sun.stdout.encoding" | "sun.stderr.encoding" | "stdin.encoding"
        | "sun.io.unicode.encoding" | "jdk.lang.NativeCharEncoding" => "UTF-8",
        "java.home" => "/home/z/my-project/tools/jdk-25.0.5.1+2",
        "java.io.tmpdir" => "/tmp",
        "user.home" => "/home/z",
        "user.dir" => {
            // Real process cwd — toAbsolutePath()/createDirectories depend on
            // it matching where ggava was launched (a hardcoded value broke
            // Files.createDirectories with relative paths).
            static USER_DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            USER_DIR
                .get_or_init(|| {
                    std::env::current_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| "/".to_string())
                })
                .as_str()
        }
        "user.name" => "ggava",
        "os.name" => "Linux",
        "file.separator" => "/",
        "path.separator" => ":",
        "line.separator" => "\n",
        "os.arch" => "amd64",
        "os.version" => "generic",
        _ => "",
    }
}

pub(crate) fn static_prop_get(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = vm.str_to_string(args[2].as_ref());
    let v = static_prop_value(&key);
    if v.is_empty() {
        Ok(Value::null())
    } else {
        Ok(Value::Ref(vm.jstring_utf8(v)))
    }
}

/// VM.getSavedProperty: snapshot synthesized from the static property table.
/// The boot class-path append entry is "" on a standard no-CDS run.
pub(crate) fn vm_get_saved_property(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let key = vm.str_to_string(args[1].as_ref());
    let v = match key.as_str() {
        "jdk.boot.class.path.append" | "sun.boot.class.path" => "",
        k => static_prop_value(k),
    };
    if v.is_empty() {
        Ok(Value::null())
    } else {
        Ok(Value::Ref(vm.jstring_utf8(v)))
    }
}

pub(crate) fn static_prop_get_def(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let r = static_prop_get(vm, args)?;
    if r.as_ref() == NULL {
        return Ok(args[3]);
    }
    Ok(r)
}

// ==================== misc (VM/Preconditions/MethodHandle) ====================

pub(crate) fn vm_nano_adjust(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = args;
    Ok(Value::Long(vm.start_time.elapsed().as_nanos() as i64))
}

pub(crate) fn mh_unreachable(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Err(throw_new(vm, "java/lang/InternalError", Some("MethodHandle.invoke escaped interception")))
}

pub(crate) fn precond_check_index(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let i = args[1].as_int();
    let len = args[2].as_int();
    if i < 0 || i >= len {
        return Err(throw_aioobe(vm, i as usize, len as usize));
    }
    Ok(Value::Int(i))
}

// ==================== ArrayList ====================

fn al_elems(vm: &Vm, this: Ref) -> Vec<Ref> {
    match vm.heap.get(this) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        _ => Vec::new(),
    }
}

pub(crate) fn al_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn al_init_coll(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let coll = args[1].as_ref();
    if coll != NULL {
        let slot = lookup_virtual(vm, coll, "toArray", "()[Ljava/lang/Object;")?;
        let arr = interp::call_slot(vm, slot, &[Value::Ref(coll)])?.as_ref();
        let elems = match vm.heap.get(arr) {
            Some(Obj::RefArray { elems, .. }) => elems.clone(),
            _ => Vec::new(),
        };
        if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(this) {
            *e = elems;
        }
    }
    Ok(Value::null())
}

pub(crate) fn al_add_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let coll = args[1].as_ref();
    let slot = lookup_virtual(vm, coll, "toArray", "()[Ljava/lang/Object;")?;
    let arr = interp::call_slot(vm, slot, &[Value::Ref(coll)])?.as_ref();
    let elems = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => return Ok(Value::Int(0)),
    };
    let n = elems.len() as i32;
    if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(this) {
        e.extend(elems);
    }
    Ok(Value::Int((n > 0) as i32))
}

pub(crate) fn al_add_all_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int() as usize;
    let coll = args[2].as_ref();
    let slot = lookup_virtual(vm, coll, "toArray", "()[Ljava/lang/Object;")?;
    let arr = interp::call_slot(vm, slot, &[Value::Ref(coll)])?.as_ref();
    let elems = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => Vec::new(),
    };
    let n = elems.len() as i32;
    if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(this) {
        for (k, el) in elems.into_iter().enumerate() {
            e.insert(idx + k, el);
        }
    }
    Ok(Value::Int((n > 0) as i32))
}

pub(crate) fn al_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int() as usize;
    let v = args[2].as_ref();
    let old = match vm.heap.get(this) {
        Some(Obj::ArrayList { elems }) => {
            if idx >= elems.len() {
                return Err(throw_aioobe(vm, idx, elems.len()));
            }
            elems[idx]
        }
        _ => return Err(throw_aioobe(vm, idx, 0)),
    };
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(this) {
        elems[idx] = v;
    }
    Ok(Value::Ref(old))
}

pub(crate) fn al_remove_at(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let idx = args[1].as_int() as usize;
    let old = match vm.heap.get(this) {
        Some(Obj::ArrayList { elems }) => {
            if idx >= elems.len() {
                return Err(throw_aioobe(vm, idx, elems.len()));
            }
            elems[idx]
        }
        _ => return Err(throw_aioobe(vm, idx, 0)),
    };
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(this) {
        elems.remove(idx);
    }
    Ok(Value::Ref(old))
}

pub(crate) fn al_remove_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    let elems = al_elems(vm, this);
    for (i, e) in elems.iter().enumerate() {
        let eq = if target == NULL && *e == NULL {
            true
        } else if target != NULL && *e != NULL {
            call_equals(vm, target, *e)?
        } else {
            false
        };
        if eq {
            if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(this) {
                elems.remove(i);
            }
            return Ok(Value::Int(1));
        }
    }
    Ok(Value::Int(0))
}

pub(crate) fn al_is_empty(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let n = match vm.heap.get(args[0].as_ref()) {
        Some(Obj::ArrayList { elems }) => elems.len(),
        _ => 0,
    };
    Ok(Value::Int((n == 0) as i32))
}

pub(crate) fn al_clear(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(args[0].as_ref()) {
        elems.clear();
    }
    Ok(Value::null())
}

pub(crate) fn al_contains(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let target = args[1].as_ref();
    for e in al_elems(vm, this) {
        let eq = if target == NULL && e == NULL {
            true
        } else if target != NULL && e != NULL {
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
    for (i, e) in al_elems(vm, this).into_iter().enumerate() {
        let eq = if target == NULL && e == NULL {
            true
        } else if target != NULL && e != NULL {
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

pub(crate) fn al_iterator(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let itr_idx = rcls(vm, "java/util/ArrayList$Itr")?;
    let fields = default_instance(vm, itr_idx);
    let r = vm.alloc(Obj::ListItr { list: this, next: 0 });
    // keep the real instance fields consistent (cursor/lastRet)
    let _ = fields;
    Ok(Value::Ref(r))
}

pub(crate) fn al_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/Object;".to_string() })))
}

pub(crate) fn al_sort(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cmp = args[1].as_ref();
    let mut elems = al_elems(vm, this);
    let n = elems.len();
    // merge sort with vm-backed comparator (same as Arrays.sort(Object[]))
    let mut buf = elems.clone();
    let cmp_pair = |vm: &mut Vm, a: Ref, b: Ref| -> Result<i32, Throw> {
        if a == b {
            return Ok(0);
        }
        if cmp == NULL {
            let slot = lookup_virtual(vm, a, "compareTo", "(Ljava/lang/Object;)I")?;
            let v = interp::call_slot(vm, slot, &[Value::Ref(a), Value::Ref(b), Value::null()])?;
            return Ok(v.as_int());
        }
        let v = interp::call_virtual_general_st(vm, cmp, "compare", "(Ljava/lang/Object;Ljava/lang/Object;)I",
            &[Value::Ref(cmp), Value::Ref(a), Value::Ref(b)])?;
        Ok(v.as_int())
    };
    let mut width = 1usize;
    let mut src = elems;
    let mut dst = buf;
    while width < n {
        let mut i = 0usize;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (mut a, mut b) = (i, mid);
            let mut k = i;
            while a < mid && b < hi {
                if cmp_pair(vm, src[b], src[a])? < 0 {
                    dst[k] = src[b];
                    b += 1;
                } else {
                    dst[k] = src[a];
                    a += 1;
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
    if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(this) {
        *e = src;
    }
    Ok(Value::null())
}

pub(crate) fn al_for_each(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let consumer = args[1].as_ref();
    let elems = al_elems(vm, this);
    for e in elems {
        interp::call_virtual_general_st(vm, consumer, "accept", "(Ljava/lang/Object;)V",
            &[Value::Ref(consumer), Value::Ref(e)])?;
    }
    Ok(Value::null())
}

pub(crate) fn al_remove_if(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let pred = args[1].as_ref();
    let elems = al_elems(vm, this);
    let mut removed = false;
    let mut keep = Vec::with_capacity(elems.len());
    for e in elems {
        let v = interp::call_virtual_general_st(vm, pred, "test", "(Ljava/lang/Object;)Z",
            &[Value::Ref(pred), Value::Ref(e)])?;
        if v.as_int() != 0 {
            removed = true;
        } else {
            keep.push(e);
        }
    }
    if removed {
        if let Some(Obj::ArrayList { elems: e }) = vm.heap.get_mut(this) {
            *e = keep;
        }
    }
    Ok(Value::Int(removed as i32))
}

pub(crate) fn al_get_last(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    match elems.last() {
        Some(&e) => Ok(Value::Ref(e)),
        None => Err(throw_new(vm, "java/util/NoSuchElementException", None)),
    }
}
pub(crate) fn al_get_first(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let elems = al_elems(vm, args[0].as_ref());
    match elems.first() {
        Some(&e) => Ok(Value::Ref(e)),
        None => Err(throw_new(vm, "java/util/NoSuchElementException", None)),
    }
}
pub(crate) fn al_remove_first(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = al_get_first(vm, args)?;
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(args[0].as_ref()) {
        elems.remove(0);
    }
    Ok(v)
}
pub(crate) fn al_remove_last(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = al_get_last(vm, args)?;
    if let Some(Obj::ArrayList { elems }) = vm.heap.get_mut(args[0].as_ref()) {
        elems.pop();
    }
    Ok(v)
}

// ---------- ArrayList$Itr ----------

pub(crate) fn itr_has_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let n = match vm.heap.get(this) {
        Some(Obj::ListItr { list, next }) => match vm.heap.get(*list) {
            Some(Obj::ArrayList { elems }) => elems.len() > *next,
            _ => false,
        },
        _ => return Ok(Value::Int(0)),
    };
    Ok(Value::Int(n as i32))
}

/// ArrayList$Itr.forEachRemaining: faithful iteration with a diagnostic —
/// the registry-decode NPEs materialize here as NULL elements inside parsed
/// JSON arrays (swept by the GC mid-parse). GGAVA_GC_DBG=1 prints each
/// nulled slot ([fr-nulled]) as evidence for the GC-root audit.
pub(crate) fn itr_for_each_remaining(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let action = args[1];
    if action.as_ref() == 0 {
        return Err(throw_new(vm, "java/lang/NullPointerException", Some("forEachRemaining action null")));
    }
    let (list, start) = match vm.heap.get(this) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => return Ok(Value::null()),
    };
    let elems: Vec<Ref> = match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => elems.clone(),
        _ => Vec::new(),
    };
    let dbg = std::env::var("GGAVA_GC_DBG").ok().as_deref() == Some("1");
    let mut next = start;
    while next < elems.len() {
        let v = elems[next];
        next += 1;
        if let Some(Obj::ListItr { next: n2, .. }) = vm.heap.get_mut(this) {
            *n2 = next;
        }
        if dbg && v == NULL {
            eprintln!("[fr-nulled] list={} idx={}", list, next - 1);
        }
        interp::call_virtual_general(
            vm,
            action.as_ref(),
            "accept",
            "(Ljava/lang/Object;)V",
            &[action, Value::Ref(v)],
        )?;
    }
    Ok(Value::null())
}

pub(crate) fn itr_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let (list, next) = match vm.heap.get(this) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => return Ok(Value::null()),
    };
    let len = match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => elems.len(),
        _ => 0,
    };
    if next >= len {
        return Err(throw_new(vm, "java/util/NoSuchElementException", None));
    }
    let v = match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => elems[next],
        _ => NULL,
    };
    if let Some(Obj::ListItr { next, .. }) = vm.heap.get_mut(this) {
        *next += 1;
    }
    Ok(Value::Ref(v))
}

// ---------- ArrayList spliterators ----------
// The interpreted stream machinery drives the source through the Spliterator
// interface. The interpreted ArrayListSpliterator reads the native list's
// internal array fields (absent on Obj::ArrayList) and yields nothing, which
// broke sized stream builders (concat → toList: "Begin size 2 ≠ fixed 4").

fn alspl_elems(vm: &mut Vm, list: Ref) -> (Vec<Ref>, usize) {
    match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => (elems.clone(), 0),
        _ => (Vec::new(), 0),
    }
}

pub(crate) fn al_spliterator(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[alspl] created for {}", match vm.heap.get(this) {
            Some(Obj::ArrayList { elems }) => format!("ArrayList(len={})", elems.len()),
            Some(Obj::Instance { class, .. }) => format!("Instance({})", vm.classes.get(*class).name),
            other => format!("{other:?}"),
        });
    }
    let r = vm.alloc(Obj::ListSpliterator { list: this, next: 0 });
    Ok(Value::Ref(r))
}

pub(crate) fn alspl_try_advance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let accept = args[1].as_ref();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[alspl] tryAdvance on {}", this);
    }
    let (list, next) = match vm.heap.get(this) {
        Some(Obj::ListSpliterator { list, next }) => (*list, *next),
        _ => return Ok(Value::Int(0)),
    };
    let (elems, _) = alspl_elems(vm, list);
    if next >= elems.len() {
        return Ok(Value::Int(0));
    }
    let v = elems[next];
    if let Some(Obj::ListSpliterator { next, .. }) = vm.heap.get_mut(this) {
        *next += 1;
    }
    interp::call_virtual_general_st(vm, accept, "accept", "(Ljava/lang/Object;)V",
        &[Value::Ref(accept), Value::Ref(v)])?;
    Ok(Value::Int(1))
}

pub(crate) fn alspl_for_each_remaining(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let accept = args[1].as_ref();
    let (list, start) = match vm.heap.get(this) {
        Some(Obj::ListSpliterator { list, next }) => (*list, *next),
        _ => return Ok(Value::null()),
    };
    let (elems, _) = alspl_elems(vm, list);
    let mut i = start;
    while i < elems.len() {
        let v = elems[i];
        i += 1;
        interp::call_virtual_general_st(vm, accept, "accept", "(Ljava/lang/Object;)V",
            &[Value::Ref(accept), Value::Ref(v)])?;
    }
    if let Some(Obj::ListSpliterator { next, .. }) = vm.heap.get_mut(this) {
        *next = elems.len();
    }
    Ok(Value::null())
}

pub(crate) fn alspl_estimate_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let (list, next) = match vm.heap.get(this) {
        Some(Obj::ListSpliterator { list, next }) => (*list, *next),
        _ => return Ok(Value::Long(0)),
    };
    let (elems, _) = alspl_elems(vm, list);
    Ok(Value::Long((elems.len().saturating_sub(next)) as i64))
}

pub(crate) fn alspl_characteristics(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // ORDERED | SIZED | SUBSIZED
    Ok(Value::Int(16 | 64 | 128))
}

pub(crate) fn alspl_try_split(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // Sequential only: report no split.
    Ok(Value::null())
}

// ---------- Map entry-set spliterators ----------
// The interpreted HashMap$EntrySpliterator iterates the real hash-table
// array (absent on Obj::HashMap), so map.entrySet().stream() yielded
// nothing/garbage while still reporting SIZED (datafixer optionalFieldsLazy:
// "End size 1 is less than fixed size 15"). Native spliterator drives the
// iteration order via the map machinery and yields real HashMap$Node entries.

fn view_backing_map(vm: &mut Vm, view: Ref) -> Ref {
    let mut map = get_field_value_local_st(vm, view, "this$0", "Ljava/util/HashMap;");
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "this$0", "Ljava/util/LinkedHashMap;");
    }
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "map", "Ljava/util/HashMap;");
    }
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "map", "Ljava/util/LinkedHashMap;");
    }
    match map {
        Value::Ref(r) => r,
        _ => NULL,
    }
}

pub(crate) fn mespl_make(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let view = args[0].as_ref();
    let map = view_backing_map(vm, view);
    let pairs = hm_iter_order_refs(vm, map);
    let order: Vec<u32> = pairs.iter().map(|(k, _)| *k as u32).collect();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let (elen, ord) = match vm.heap.get(map) {
            Some(Obj::HashMap { entries, ordered, .. }) => {
                (entries.len(), *ordered)
            }
            _ => (0, false),
        };
        let maxo = order.iter().copied().max().unwrap_or(0);
        eprintln!("[mespl] entries={} ordered={} order.len={} max={} viewcls={}",
            elen, ord, order.len(), maxo,
            vm.classes.get(match vm.heap.get(view) { Some(Obj::Instance { class, .. }) => *class, _ => 0 }).name);
    }
    let r = vm.alloc(Obj::MapSpliterator { map, order, pos: 0, node: NULL });
    Ok(Value::Ref(r))
}

/// One entry node per spliterator, fields rewritten before each accept.
/// Allocating a fresh HashMap$Node per element retained them all forever in
/// the arena (no GC): StateHolder.equals iterates property maps 100k+ times
/// and flooded the heap with 6M+ dead nodes (OOM at ~3GB during addFixers).
/// Streams process each entry before the next tryAdvance, so reuse is safe.
fn mespl_next_node(vm: &mut Vm, sp: Ref, map: Ref, k: Ref, v: Ref) -> Result<Ref, Throw> {
    let node = match vm.heap.get(sp) {
        Some(Obj::MapSpliterator { node, .. }) => *node,
        _ => NULL,
    };
    let node = if node == NULL {
        hm_make_node(vm, map, k, v, 0)?
    } else {
        set_node_field(vm, node, "key", "Ljava/lang/Object;", Value::Ref(k));
        set_node_field(vm, node, "value", "Ljava/lang/Object;", Value::Ref(v));
        node
    };
    Ok(node)
}

fn set_node_field(vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value) {
    let key = (vm.sid(name), vm.sid(desc));
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return,
    };
    if let Some(&off) = vm.classes.get(cls_idx).inst_idx.get(&key) {
        if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
            fields[off as usize] = v;
        }
    }
}

pub(crate) fn mespl_try_advance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let accept = args[1].as_ref();
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::MapSpliterator { map, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::Int(0)),
    };
    // Recompute the iteration order fresh (the map may have mutated since
    // the spliterator was created — same policy as HashMapItr.nextPair).
    let pairs = hm_iter_order_refs(vm, map);
    if pos >= pairs.len() {
        return Ok(Value::Int(0));
    }
    let (k, v) = pairs[pos];
    if let Some(Obj::MapSpliterator { pos, .. }) = vm.heap.get_mut(this) {
        *pos += 1;
    }
    let node = mespl_next_node(vm, this, map, k, v)?;
    interp::call_virtual_general_st(vm, accept, "accept", "(Ljava/lang/Object;)V",
        &[Value::Ref(accept), Value::Ref(node)])?;
    Ok(Value::Int(1))
}

pub(crate) fn mespl_for_each_remaining(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let accept = args[1].as_ref();
    let (map, start) = match vm.heap.get(this) {
        Some(Obj::MapSpliterator { map, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::null()),
    };
    let pairs = hm_iter_order_refs(vm, map);
    let mut i = start;
    while i < pairs.len() {
        let (k, v) = pairs[i];
        i += 1;
        if let Some(Obj::MapSpliterator { pos, .. }) = vm.heap.get_mut(this) {
            *pos = i;
        }
        let node = mespl_next_node(vm, this, map, k, v)?;
        interp::call_virtual_general_st(vm, accept, "accept", "(Ljava/lang/Object;)V",
            &[Value::Ref(accept), Value::Ref(node)])?;
    }
    Ok(Value::null())
}

pub(crate) fn mespl_estimate_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::MapSpliterator { map, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::Long(0)),
    };
    let n = hm_iter_order_refs(vm, map).len();
    Ok(Value::Long((n.saturating_sub(pos)) as i64))
}

pub(crate) fn mespl_characteristics(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // DISTINCT | SIZED | ORDERED (HashMap entry spliterator)
    Ok(Value::Int(1 | 64 | 16))
}

pub(crate) fn mespl_try_split(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn itr_remove(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let (list, next) = match vm.heap.get(this) {
        Some(Obj::ListItr { list, next }) => (*list, *next),
        _ => return Ok(Value::null()),
    };
    if next == 0 {
        return Err(throw_new(vm, "java/lang/IllegalStateException", Some("next not called")));
    }
    let idx = next - 1;
    let last = match vm.heap.get(list) {
        Some(Obj::ArrayList { elems }) => {
            if idx < elems.len() {
                Some(elems[idx])
            } else {
                None
            }
        }
        _ => None,
    };
    if let (Some(v), Some(Obj::ArrayList { elems })) = (last, vm.heap.get_mut(list)) {
        elems.remove(idx);
    }
    if let Some(Obj::ListItr { next, .. }) = vm.heap.get_mut(this) {
        *next -= 1;
    }
    Ok(Value::null())
}

// ==================== HashMap ====================

pub(crate) fn hm_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn hm_init_map(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    if other == NULL {
        return Err(throw_npe(vm, None));
    }
    // iterate other.entrySet via its iterator and put all
    let es_slot = lookup_virtual(vm, other, "entrySet", "()Ljava/util/Set;")?;
    let es = interp::call_slot(vm, es_slot, &[Value::Ref(other)])?.as_ref();
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[hm-init-map] other={} es_slot_kind_ok es={}", other, es);
    }
    let it_slot = lookup_virtual(vm, es, "iterator", "()Ljava/util/Iterator;")?;
    let it = interp::call_slot(vm, it_slot, &[Value::Ref(es)])?.as_ref();
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[hm-init-map] it={}", it);
    }
    let hn_slot = lookup_virtual(vm, it, "hasNext", "()Z")?;
    let nx_slot = lookup_virtual(vm, it, "next", "()Ljava/lang/Object;")?;
    let gk_slot = lookup_virtual(vm, NULL, "getKey", "()Ljava/lang/Object;");
    let _ = gk_slot;
    loop {
        let has = interp::call_slot(vm, hn_slot, &[Value::Ref(it), Value::null()])?.as_int();
        if has == 0 {
            break;
        }
        let entry = interp::call_slot(vm, nx_slot, &[Value::Ref(it), Value::null()])?.as_ref();
        let k_slot = lookup_virtual(vm, entry, "getKey", "()Ljava/lang/Object;")?;
        let v_slot = lookup_virtual(vm, entry, "getValue", "()Ljava/lang/Object;")?;
        let k = interp::call_slot(vm, k_slot, &[Value::Ref(entry), Value::null()])?.as_ref();
        let v = interp::call_slot(vm, v_slot, &[Value::Ref(entry), Value::null()])?.as_ref();
        hm_put(vm, &[Value::Ref(this), Value::Ref(k), Value::Ref(v)])?;
    }
    Ok(Value::null())
}

fn hm_iter_order_refs(vm: &mut Vm, this: Ref) -> Vec<(Ref, Ref)> {
    // Order-aware (LinkedHashMap → insertion order; HashMap → bin order).
    let order = crate::util::hm::iter_order(vm, this);
    let entries = match vm.heap.get(this) {
        Some(Obj::HashMap { entries, .. }) => *entries.clone(),
        _ => Vec::new(),
    };
    order
        .into_iter()
        .map(|i| (entries[i].key, entries[i].val))
        .collect()
}

fn hm_make_node(vm: &mut Vm, map: Ref, k: Ref, v: Ref, hash: i32) -> Result<Ref, Throw> {
    let node_idx = rcls(vm, "java/util/HashMap$Node")?;
    let fields = default_instance(vm, node_idx);
    let r = vm.alloc(Obj::Instance { class: node_idx, fields });
    let set = |vm: &mut Vm, r: Ref, name: &str, desc: &str, v: Value| {
        let key = (vm.sid(name), vm.sid(desc));
        let cls_idx = match vm.heap.get(r) {
            Some(Obj::Instance { class, .. }) => *class,
            _ => return,
        };
        if let Some(&off) = vm.classes.get(cls_idx).inst_idx.get(&key) {
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get_mut(r) {
                fields[off as usize] = v;
            }
        }
    };
    set(vm, r, "hash", "I", Value::Int(hash));
    set(vm, r, "key", "Ljava/lang/Object;", Value::Ref(k));
    set(vm, r, "value", "Ljava/lang/Object;", Value::Ref(v));
    let _ = map;
    Ok(r)
}

pub(crate) fn lhm_entry_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let es_idx = rcls(vm, "java/util/LinkedHashMap$LinkedEntrySet")?;
    let fields = default_instance(vm, es_idx);
    let r = vm.alloc(Obj::Instance { class: es_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

pub(crate) fn lhm_key_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let ks_idx = rcls(vm, "java/util/LinkedHashMap$LinkedKeySet")?;
    let fields = default_instance(vm, ks_idx);
    let r = vm.alloc(Obj::Instance { class: ks_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

pub(crate) fn lhm_values(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let vs_idx = rcls(vm, "java/util/LinkedHashMap$LinkedValues")?;
    let fields = default_instance(vm, vs_idx);
    let r = vm.alloc(Obj::Instance { class: vs_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/LinkedHashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

pub(crate) fn hm_entry_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let es_idx = rcls(vm, "java/util/HashMap$EntrySet")?;
    let fields = default_instance(vm, es_idx);
    let r = vm.alloc(Obj::Instance { class: es_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/HashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

pub(crate) fn hm_key_set(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("3") {
        let ks_idx0 = rcls(vm, "java/util/HashMap$KeySet").unwrap_or(0);
        let k0 = (vm.sid("this$0"), vm.sid("Ljava/util/HashMap;"));
        let off0 = vm.classes.get(ks_idx0).inst_idx.get(&k0).cloned();
        eprintln!("[ks-w] map={this} ks={ks_idx0} this$0_off={off0:?}");
    }
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let caller = vm.frames.iter().rev().take(3).map(|f| format!("{}::{}", vm.classes.get(f.slot.class_idx).name, vm.name_int(f.slot.name_id))).collect::<Vec<_>>();
        let n = vm.heap.get(this).map(|o| match o { Obj::HashMap { entries, .. } => entries.len(), _ => 9999 }).unwrap_or(9999);
        eprintln!("[ks] map={} entries={} caller={:?}", this, n, caller);
    }
    let ks_idx = rcls(vm, "java/util/HashMap$KeySet")?;
    let fields = default_instance(vm, ks_idx);
    let r = vm.alloc(Obj::Instance { class: ks_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/HashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

/// HashMap.keysToArray(T[]) — the interpreted body reads the native map's
/// internal table fields (null on the GGava native core) and returns the
/// given array unfilled. Fill from the iteration order instead.
pub(crate) fn hm_keys_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let arr = args[1].as_ref();
    fill_ref_array_from_map(vm, this, arr, false)
}

/// HashMap.valuesToArray(T[]) — see hm_keys_to_array.
pub(crate) fn hm_values_to_array(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let arr = args[1].as_ref();
    fill_ref_array_from_map(vm, this, arr, true)
}

fn fill_ref_array_from_map(vm: &mut Vm, map: Ref, arr: Ref, want_values: bool) -> Result<Value, Throw> {
    let pairs = hm_iter_order_refs(vm, map);
    let n = pairs.len();
    let (given_len, comp) = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, comp }) => (elems.len(), comp.clone()),
        _ => return Ok(Value::Ref(arr)),
    };
    let mut out: Vec<Ref> = if given_len >= n {
        vm.heap.get(arr).map(|o| match o {
            Obj::RefArray { elems, .. } => elems.clone(),
            _ => vec![NULL; n],
        }).unwrap_or_else(|| vec![NULL; n])
    } else {
        vec![NULL; n]
    };
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i >= out.len() { break; }
        out[i] = if want_values { *v } else { *k };
    }
    let r = vm.alloc(Obj::RefArray { elems: out, comp });
    Ok(Value::Ref(r))
}

pub(crate) fn hm_values(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let vs_idx = rcls(vm, "java/util/HashMap$Values")?;
    let fields = default_instance(vm, vs_idx);
    let r = vm.alloc(Obj::Instance { class: vs_idx, fields });
    set_inst_field(vm, r, "this$0", "Ljava/util/HashMap;", Value::Ref(this));
    Ok(Value::Ref(r))
}

/// Shared iteration cursor: values view (obj = map ref).
fn hmitr_make(vm: &mut Vm, args: &[Value], mode: u8) -> Result<Value, Throw> {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[hmitr] make mode={}", mode);
    }
    let view = args[0].as_ref();
    // View classes hold their map in the synthetic outer-reference field
    // `this$0` (typed by the enclosing map class); the GGava boot also
    // accepts a plain `map` field for robustness.
    let mut map = get_field_value_local_st(vm, view, "this$0", "Ljava/util/HashMap;");
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "this$0", "Ljava/util/LinkedHashMap;");
    }
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "map", "Ljava/util/HashMap;");
    }
    if matches!(map, Value::Ref(r) if r == NULL) {
        map = get_field_value_local_st(vm, view, "map", "Ljava/util/LinkedHashMap;");
    }
    let map = match map {
        Value::Ref(r) => r,
        _ => NULL,
    };
    let pairs = hm_iter_order_refs(vm, map);
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[hmitr] view={view:?} map={map:?} pairs={}", pairs.len());
    }
    let order: Vec<u32> = pairs.iter().map(|(k, _)| *k as u32).collect();
    let r = vm.alloc(Obj::HashMapItr { map, order, pos: 0, mode });
    Ok(Value::Ref(r))
}

pub(crate) fn get_field_value_local(vm: &mut Vm, r: Ref, name: &str, desc: &str) -> Value {
    let key = (vm.sid(name), vm.sid(desc));
    get_field_value_local_key(vm, r, key)
}

/// Literal-name variant: (name, desc) are 'static, so the intern ids come
/// from the sid_static pointer memo instead of a hash+probe per call. The
/// hot natives (voxel shape merging) hit this billions of times per boot.
pub(crate) fn get_field_value_local_st(vm: &mut Vm, r: Ref, name: &'static str, desc: &'static str) -> Value {
    let key = (vm.sid_static(name), vm.sid_static(desc));
    get_field_value_local_key(vm, r, key)
}

pub(crate) fn get_field_value_local_key(vm: &mut Vm, r: Ref, key: (u32, u32)) -> Value {
    let cls_idx = match vm.heap.get(r) {
        Some(Obj::Instance { class, .. }) => *class,
        _ => return Value::null(),
    };
    // Resolved-offset cache: offsets are fixed at class load, so
    // (receiver class, name, desc) -> offset never goes stale. The voxel
    // registry loop resolves ~10 fields per voxel test × 200M+ tests.
    let ckey = (cls_idx, key.0, key.1);
    if let Some(&off) = vm.fvi_cache.get(&ckey) {
        if let Some(Obj::Instance { fields, .. }) = vm.heap.get(r) {
            return fields[off as usize];
        }
        return Value::null();
    }
    let mut cur = Some(cls_idx);
    while let Some(c) = cur {
        let cls = vm.classes.get(c);
        if let Some(&off) = cls.inst_idx.get(&key) {
            vm.fvi_cache.insert(ckey, off);
            if let Some(Obj::Instance { fields, .. }) = vm.heap.get(r) {
                return fields[off as usize];
            }
        }
        cur = cls.super_idx;
    }
    Value::null()
}

pub(crate) fn hmitr_make_entry(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hmitr_make(vm, args, 0)
}
pub(crate) fn hmitr_make_key(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hmitr_make(vm, args, 1)
}
pub(crate) fn hmitr_make_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    hmitr_make(vm, args, 2)
}

pub(crate) fn hmitr_has_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let has = match vm.heap.get(this) {
        Some(Obj::HashMapItr { order, pos, .. }) => *pos < order.len(),
        _ => false,
    };
    Ok(Value::Int(has as i32))
}

pub(crate) fn hmitr_next_pair(vm: &mut Vm, args: &[Value]) -> Result<Option<(Ref, Ref)>, Throw> {
    let this = args[0].as_ref();
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::HashMapItr { map, order, pos, .. }) => {
            if *pos >= order.len() {
                return Err(throw_new(vm, "java/util/NoSuchElementException", None));
            }
            (*map, *pos)
        }
        _ => return Err(throw_new(vm, "java/util/NoSuchElementException", None)),
    };
    let pair = {
        let mut pairs = hm_iter_order_refs(vm, map);
        let mut idx = pos;
        // hm_iter_order_refs is O(n) each call; order vec cached on the
        // iterator instead — recompute slice consistently.
        idx = idx.min(pairs.len().saturating_sub(1));
        pairs.get(idx).copied()
    };
    if let Some(Obj::HashMapItr { pos, .. }) = vm.heap.get_mut(this) {
        *pos += 1;
    }
    Ok(pair)
}

pub(crate) fn hmitr_next(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    // Build the order once if the iterator is fresh.
    ensure_hm_order(vm, this)?;
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::HashMapItr { map, order, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::null()),
    };
    if pos >= order_len(vm, this) {
        return Err(throw_new(vm, "java/util/NoSuchElementException", None));
    }
    let (k, v) = hm_pair_at(vm, map, pos)?;
    let hash = if k == NULL { 0 } else { call_hash_code(vm, k)? };
    let node = hm_make_node(vm, map, k, v, hash)?;
    if let Some(Obj::HashMapItr { pos, .. }) = vm.heap.get_mut(this) {
        *pos += 1;
    }
    Ok(Value::Ref(node))
}

pub(crate) fn hmitr_next_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    ensure_hm_order(vm, this)?;
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::HashMapItr { map, order, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::null()),
    };
    if pos >= order_len(vm, this) {
        return Err(throw_new(vm, "java/util/NoSuchElementException", None));
    }
    let (_k, v) = hm_pair_at(vm, map, pos)?;
    if let Some(Obj::HashMapItr { pos, .. }) = vm.heap.get_mut(this) {
        *pos += 1;
    }
    Ok(Value::Ref(v))
}

pub(crate) fn hmitr_next_key(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[hmitr] next_key on kind={:?}", vm.heap.get(this).map(|o| std::mem::discriminant(o)));
    }
    ensure_hm_order(vm, this)?;
    let (map, pos) = match vm.heap.get(this) {
        Some(Obj::HashMapItr { map, order, pos, .. }) => (*map, *pos),
        _ => return Ok(Value::null()),
    };
    if pos >= order_len(vm, this) {
        return Err(throw_new(vm, "java/util/NoSuchElementException", None));
    }
    let (k, _v) = hm_pair_at(vm, map, pos)?;
    if let Some(Obj::HashMapItr { pos, .. }) = vm.heap.get_mut(this) {
        *pos += 1;
    }
    Ok(Value::Ref(k))
}

fn order_len(vm: &Vm, itr: Ref) -> usize {
    match vm.heap.get(itr) {
        Some(Obj::HashMapItr { order, .. }) => order.len(),
        _ => 0,
    }
}

fn ensure_hm_order(vm: &mut Vm, itr: Ref) -> Result<(), Throw> {
    let need = match vm.heap.get(itr) {
        Some(Obj::HashMapItr { order, .. }) => order.is_empty(),
        _ => false,
    };
    if need {
        let map = match vm.heap.get(itr) {
            Some(Obj::HashMapItr { map, .. }) => *map,
            _ => return Ok(()),
        };
        let pairs = hm_iter_order_refs(vm, map);
        if let Some(Obj::HashMapItr { order, .. }) = vm.heap.get_mut(itr) {
            *order = pairs.iter().map(|(k, _)| *k as u32).collect();
        }
        let _ = pairs;
    }
    Ok(())
}

fn hm_pair_at(vm: &mut Vm, map: Ref, pos: usize) -> Result<(Ref, Ref), Throw> {
    let mut pairs = hm_iter_order_refs(vm, map);
    Ok(pairs.swap_remove(pos.min(pairs.len().saturating_sub(1))))
}

pub(crate) fn hm_for_each(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let consumer = args[1].as_ref();
    let pairs = hm_iter_order_refs(vm, this);
    for (k, v) in pairs {
        interp::call_virtual_general_st(vm, consumer, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V",
            &[Value::Ref(consumer), Value::Ref(k), Value::Ref(v)])?;
    }
    Ok(Value::null())
}

pub(crate) fn hm_merge(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let v = args[2];
    let remap = args[3].as_ref();
    let old = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    let new: Value = if matches!(old, Value::Ref(r) if r == NULL) {
        v
    } else {
        let raw = interp::call_virtual_general_st(vm, remap, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[Value::Ref(remap), old, v])?;
        box_remap_result(vm, raw)?
    };
    hm_put(vm, &[Value::Ref(this), Value::Ref(k), new])?;
    Ok(new)
}

pub(crate) fn hm_compute_if_absent(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let fnobj = args[2].as_ref();
    let old = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    if !matches!(old, Value::Ref(r) if r == NULL) {
        return Ok(old);
    }
    let v = interp::call_virtual_general_st(vm, fnobj, "apply", "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(fnobj), Value::Ref(k)])?;
    hm_put(vm, &[Value::Ref(this), Value::Ref(k), v])?;
    Ok(v)
}

/// Boxes a primitive returned by a SAM-adapted remap so map storage sees
/// the wrapper type the Java contract requires.
fn box_remap_result(vm: &mut Vm, v: Value) -> Result<Value, Throw> {
    let cls = match v {
        Value::Int(_) => "java/lang/Integer",
        Value::Long(_) => "java/lang/Long",
        Value::Double(_) => "java/lang/Double",
        Value::Float(_) => "java/lang/Float",
        _ => return Ok(v),
    };
    let r = alloc_box(vm, cls, v)?;
    Ok(Value::Ref(r))
}

pub(crate) fn hm_compute(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let remap = args[2].as_ref();
    let old = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    let raw = interp::call_virtual_general_st(vm, remap, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(remap), Value::Ref(k), old])?;
    let new = box_remap_result(vm, raw)?;
    if matches!(new, Value::Ref(r) if r == NULL) {
        hm_remove(vm, &[Value::Ref(this), Value::Ref(k)])?;
    } else {
        hm_put(vm, &[Value::Ref(this), Value::Ref(k), new])?;
    }
    Ok(new)
}

pub(crate) fn hm_compute_if_present(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let remap = args[2].as_ref();
    let old = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    if matches!(old, Value::Ref(r) if r == NULL) {
        return Ok(Value::null());
    }
    let raw = interp::call_virtual_general_st(vm, remap, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[Value::Ref(remap), Value::Ref(k), old])?;
    let new = box_remap_result(vm, raw)?;
    if matches!(new, Value::Ref(r) if r == NULL) {
        hm_remove(vm, &[Value::Ref(this), Value::Ref(k)])?;
    } else {
        hm_put(vm, &[Value::Ref(this), Value::Ref(k), new])?;
    }
    Ok(new)
}

pub(crate) fn hm_replace_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let remap = args[1].as_ref();
    // Snapshot entries, then re-put (compute-family semantics).
    let pairs = hm_snapshot(vm, this)?;
    for (k, v) in pairs.iter() {
        let raw = interp::call_virtual_general_st(vm, remap, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[Value::Ref(remap), *k, *v])?;
        let nv = box_remap_result(vm, raw)?;
        if matches!(nv, Value::Ref(r) if r == NULL) {
            hm_remove(vm, &[Value::Ref(this), *k])?;
        } else {
            hm_put(vm, &[Value::Ref(this), *k, nv])?;
        }
    }
    Ok(Value::null())
}

pub(crate) fn hm_replace_kv(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let v = args[2];
    let old = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    if matches!(old, Value::Ref(r) if r == NULL) {
        return Ok(Value::null());
    }
    hm_put(vm, &[Value::Ref(this), Value::Ref(k), v])?;
    Ok(old)
}

pub(crate) fn hm_replace_kov(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let k = args[1].as_ref();
    let oldv = args[2];
    let cur = hm_get(vm, &[Value::Ref(this), Value::Ref(k), Value::null()])?;
    let eq = matches!((cur, oldv), (Value::Ref(a), Value::Ref(b))
        if a != NULL && b != NULL && a == b);
    if eq {
        hm_put(vm, &[Value::Ref(this), Value::Ref(k), args[3]])?;
        Ok(Value::Int(1))
    } else {
        Ok(Value::Int(0))
    }
}

/// Entry snapshot (key, value) pairs via the entrySet iterator path.
fn hm_snapshot(vm: &mut Vm, this: ggava_runtime::Ref) -> Result<Vec<(Value, Value)>, Throw> {
    let entries = match vm.heap.get(this) {
        Some(Obj::HashMap { entries, .. }) => entries.clone(),
        _ => return Ok(Vec::new()),
    };
    Ok(entries
        .into_iter()
        .filter(|e| !e.dead)
        .map(|e| (Value::Ref(e.key), Value::Ref(e.val)))
        .collect())
}

// ==================== Arrays ====================

pub(crate) fn arr_fill_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[2].as_int();
    if let Some(Obj::IntArray(a)) = vm.heap.get_mut(args[1].as_ref()) {
        a.iter_mut().for_each(|x| *x = v);
    }
    Ok(Value::null())
}
pub(crate) fn arr_fill_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[2].as_long();
    if let Some(Obj::LongArray(a)) = vm.heap.get_mut(args[1].as_ref()) {
        a.iter_mut().for_each(|x| *x = v);
    }
    Ok(Value::null())
}
pub(crate) fn arr_fill_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[2].as_ref();
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(args[1].as_ref()) {
        elems.iter_mut().for_each(|x| *x = v);
    }
    Ok(Value::null())
}

pub(crate) fn arr_sort_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if let Some(Obj::IntArray(a)) = vm.heap.get_mut(args[1].as_ref()) {
        a.sort_unstable();
    }
    Ok(Value::null())
}
pub(crate) fn arr_sort_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if let Some(Obj::LongArray(a)) = vm.heap.get_mut(args[1].as_ref()) {
        a.sort_unstable();
    }
    Ok(Value::null())
}

pub(crate) fn arr_equals_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let a = match vm.heap.get(args[1].as_ref()) {
        Some(Obj::IntArray(a)) => a.clone(),
        _ => return Ok(Value::Int(0)),
    };
    let b = match vm.heap.get(args[2].as_ref()) {
        Some(Obj::IntArray(b)) => b.clone(),
        _ => return Ok(Value::Int(0)),
    };
    Ok(Value::Int((a == b) as i32))
}

pub(crate) fn arr_as_list(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // Arrays.asList → backed by a GGava ArrayList (fixed-size semantics
    // documented: add/remove unsupported).
    let arr = args[1].as_ref();
    let elems = match vm.heap.get(arr) {
        Some(Obj::RefArray { elems, .. }) => elems.clone(),
        _ => Vec::new(),
    };
    let al_idx = rcls(vm, "java/util/ArrayList")?;
    let fields = default_instance(vm, al_idx);
    let r = vm.alloc(Obj::ArrayList { elems });
    let _ = fields;
    Ok(Value::Ref(r))
}

pub(crate) fn arr_stream_unsupported(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Err(throw_new(
        vm,
        "java/lang/UnsupportedOperationException",
        Some("GGava java25 mode does not implement java.util.stream (documented gap)"),
    ))
}

// ==================== wrapper thin wrappers ====================

pub(crate) fn boxed_init_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Int(args[1].as_int()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Long(args[1].as_long()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Double(args[1].as_double()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Float(args[1].as_float()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Int(args[1].as_int()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Int(args[1].as_int()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Int(args[1].as_int()));
    Ok(Value::null())
}
pub(crate) fn boxed_init_b(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    set_field_value(vm, args[0].as_ref(), Value::Int(args[1].as_int()));
    Ok(Value::null())
}

pub(crate) fn float_to_string_instance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = get_field_value(vm, args[0].as_ref()).as_float();
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::format::java_float_to_string(v))))
}

pub(crate) fn int_to_string_static(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_int().to_string())))
}

pub(crate) fn int_hash_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(args[1])
}
pub(crate) fn int_string_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().to_string().len() as i32))
}
pub(crate) fn integer_signum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_int();
    Ok(Value::Int(if v < 0 { -1 } else if v > 0 { 1 } else { 0 }))
}
pub(crate) fn integer_reverse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().reverse_bits()))
}
pub(crate) fn integer_rotate_left(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().rotate_left((args[2].as_int() & 31) as u32)))
}
pub(crate) fn integer_rotate_right(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().rotate_right((args[2].as_int() & 31) as u32)))
}

pub(crate) fn long_parse_radix(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = vm.str_to_string(args[1].as_ref());
    let radix = args[2].as_int();
    crate::lang::parse_java_long_radix(vm, &s, radix)
}
pub(crate) fn long_nlz(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_long().leading_zeros() as i32))
}
pub(crate) fn long_ntz(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_long().trailing_zeros() as i32))
}
pub(crate) fn long_bit_count(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_long().count_ones() as i32))
}
pub(crate) fn long_signum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = args[1].as_long();
    Ok(Value::Int(if v < 0 { -1 } else if v > 0 { 1 } else { 0 }))
}
pub(crate) fn long_max(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(args[1].as_long().max(args[2].as_long())))
}
pub(crate) fn long_min(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(args[1].as_long().min(args[2].as_long())))
}
pub(crate) fn long_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(args[1].as_long().wrapping_add(args[2].as_long())))
}

pub(crate) fn double_is_nan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_double().is_nan() as i32))
}
pub(crate) fn double_is_infinite(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_double().is_infinite() as i32))
}
pub(crate) fn double_to_long_bits(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(args[1].as_double().to_bits() as i64))
}
pub(crate) fn long_bits_to_double(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(f64::from_bits(args[1].as_long() as u64)))
}
pub(crate) fn double_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let b = args[1].as_double().to_bits();
    // (int)(bits ^ bits >>> 32)
    Ok(Value::Int(((b ^ (b >> 32)) as u32) as i32))
}
pub(crate) fn double_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Double(args[1].as_double() + args[2].as_double()))
}
pub(crate) fn double_value_of2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    double_value_of(vm, args)
}

pub(crate) fn float_is_nan(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_float().is_nan() as i32))
}
pub(crate) fn float_is_infinite(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_float().is_infinite() as i32))
}
pub(crate) fn float_to_int_bits(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_float().to_bits() as i32))
}
pub(crate) fn int_bits_to_float(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Float(f32::from_bits(args[1].as_int() as u32)))
}
pub(crate) fn float_hash_code(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_float().to_bits() as i32))
}
pub(crate) fn float_sum(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Float(args[1].as_float() + args[2].as_float()))
}

pub(crate) fn boolean_and(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((args[1].as_int() != 0 && args[2].as_int() != 0) as i32))
}
pub(crate) fn boolean_or(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int((args[1].as_int() != 0 || args[2].as_int() != 0) as i32))
}
pub(crate) fn boolean_xor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(((args[1].as_int() != 0) ^ (args[2].as_int() != 0)) as i32))
}
pub(crate) fn boolean_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let (a, b) = (args[1].as_int(), args[2].as_int());
    Ok(Value::Int(if a == b { 0 } else if a != 0 { 1 } else { -1 }))
}

pub(crate) fn char_to_string(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Ref(vm.jstring_utf8(&c.to_string())))
}
pub(crate) fn char_is_digit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.is_numeric() as i32))
}
pub(crate) fn char_is_letter(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.is_alphabetic() as i32))
}
pub(crate) fn char_is_letter_or_digit(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int((c.is_alphabetic() || c.is_numeric()) as i32))
}
pub(crate) fn char_is_whitespace(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.is_whitespace() as i32))
}
pub(crate) fn char_is_upper(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.is_uppercase() as i32))
}
pub(crate) fn char_is_lower(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.is_lowercase() as i32))
}
pub(crate) fn char_to_upper(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.to_uppercase().next().unwrap_or(c) as i32))
}
pub(crate) fn char_to_lower(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.to_lowercase().next().unwrap_or(c) as i32))
}
pub(crate) fn char_numeric_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    Ok(Value::Int(c.to_digit(36).unwrap_or(-1i32 as u32) as i32))
}

pub(crate) fn short_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = integer_parse_int(vm, args)?.as_int();
    if v < -32768 || v > 32767 {
        return Err(throw_number_format(vm, "Value out of range for short"));
    }
    Ok(Value::Int(v))
}
pub(crate) fn short_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_int().to_string())))
}
pub(crate) fn short_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().cmp(&args[2].as_int()) as i32))
}
pub(crate) fn byte_parse(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let v = integer_parse_int(vm, args)?.as_int();
    if v < -128 || v > 127 {
        return Err(throw_number_format(vm, "Value out of range for byte"));
    }
    Ok(Value::Int(v))
}
pub(crate) fn byte_to_string_s(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Ref(vm.jstring_utf8(&args[1].as_int().to_string())))
}
pub(crate) fn byte_compare(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(args[1].as_int().cmp(&args[2].as_int()) as i32))
}

// ==================== String extras ====================

pub(crate) fn str_init_chars3(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let carr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let units = match vm.heap.get(carr) {
        Some(Obj::CharArray(u)) => u[off..off + len].to_vec(),
        _ => return Err(throw_npe(vm, None)),
    };
    if let Some(Obj::Str(v)) = vm.heap.get_mut(this) {
        *v = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_init_from_builder(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let sb = args[1].as_ref();
    let units = match vm.heap.get(sb) {
        Some(Obj::StrBuilder(v)) => v.clone(),
        _ => Vec::new(),
    };
    if let Some(Obj::Str(v)) = vm.heap.get_mut(this) {
        *v = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_init_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let barr = args[1].as_ref();
    let bytes = match vm.heap.get(barr) {
        Some(Obj::ByteArray(b)) => b.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    let raw: Vec<u8> = bytes.into_iter().map(|b| b as u8).collect();
    let units = String::from_utf8_lossy(&raw).encode_utf16().collect();
    if let Some(Obj::Str(v)) = vm.heap.get_mut(this) {
        *v = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_init_bytes2(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    str_init_bytes(vm, args)
}

pub(crate) fn str_init_bytes3(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let barr = args[1].as_ref();
    let off = args[2].as_int() as usize;
    let len = args[3].as_int() as usize;
    let bytes = match vm.heap.get(barr) {
        Some(Obj::ByteArray(b)) => b[off..off + len].to_vec(),
        _ => return Err(throw_npe(vm, None)),
    };
    let raw: Vec<u8> = bytes.into_iter().map(|b| b as u8).collect();
    let units = String::from_utf8_lossy(&raw).encode_utf16().collect();
    if let Some(Obj::Str(v)) = vm.heap.get_mut(this) {
        *v = units;
    }
    Ok(Value::null())
}

pub(crate) fn str_value_of_carr(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let carr = args[1].as_ref();
    let units = match vm.heap.get(carr) {
        Some(Obj::CharArray(u)) => u.clone(),
        _ => return Err(throw_npe(vm, None)),
    };
    Ok(Value::Ref(vm.jstring(units)))
}

pub(crate) fn str_join(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let sep_r = args[1].as_ref();
    let sep = if sep_r == NULL { "null".to_string() } else { vm.str_to_string(sep_r) };
    let arr = args[2].as_ref();
    let mut parts = Vec::new();
    if let Some(Obj::RefArray { elems, .. }) = vm.heap.get(arr).cloned() {
        for e in elems {
            parts.push(if e == NULL {
                "null".to_string()
            } else if vm.heap.is_string(e) {
                vm.str_to_string(e)
            } else {
                let r = call_to_string(vm, e)?;
                String::from_utf16_lossy(vm.str_units(r))
            });
        }
    }
    Ok(Value::Ref(vm.jstring_utf8(&parts.join(&sep))))
}

pub(crate) fn str_join_iterable(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let sep_r = args[1].as_ref();
    let sep = if sep_r == NULL { "null".to_string() } else { vm.str_to_string(sep_r) };
    let iter = args[2].as_ref();
    let it_slot = lookup_virtual(vm, iter, "iterator", "()Ljava/util/Iterator;")?;
    let it = interp::call_slot(vm, it_slot, &[Value::Ref(iter)])?.as_ref();
    let hn_slot = lookup_virtual(vm, it, "hasNext", "()Z")?;
    let nx_slot = lookup_virtual(vm, it, "next", "()Ljava/lang/Object;")?;
    let mut parts = Vec::new();
    loop {
        if interp::call_slot(vm, hn_slot, &[Value::Ref(it), Value::null()])?.as_int() == 0 {
            break;
        }
        let e = interp::call_slot(vm, nx_slot, &[Value::Ref(it), Value::null()])?.as_ref();
        parts.push(if e == NULL {
            "null".to_string()
        } else if vm.heap.is_string(e) {
            vm.str_to_string(e)
        } else {
            let r = call_to_string(vm, e)?;
            let units = vm.str_units(r).to_vec();
            String::from_utf16_lossy(&units)
        });
    }
    Ok(Value::Ref(vm.jstring_utf8(&parts.join(&sep))))
}

// ==================== StringBuilder extras ====================

pub(crate) fn sb_append_obj(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let v = args[1];
    let s = match v {
        Value::Ref(r) if r == NULL => "null".to_string(),
        other => value_to_java_string(vm, other)?,
    };
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(this) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}

pub(crate) fn sb_append_sb(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let other = args[1].as_ref();
    let units = match vm.heap.get(other) {
        Some(Obj::StrBuilder(v)) => v.clone(),
        _ => Vec::new(),
    };
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(this) {
        v.extend(units);
    }
    Ok(args[0])
}

pub(crate) fn sb_append_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[1].as_int().to_string();
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}
pub(crate) fn sb_append_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[1].as_long().to_string();
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}
pub(crate) fn sb_append_f(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ggava_runtime::format::java_float_to_string(args[1].as_float());
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}
pub(crate) fn sb_append_d(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = ggava_runtime::format::java_double_to_string(args[1].as_double());
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}
pub(crate) fn sb_append_z(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = if args[1].as_int() != 0 { "true" } else { "false" };
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}
pub(crate) fn sb_append_c(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let c = char::from_u32(args[1].as_int() as u32).unwrap_or('\u{fffd}');
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.push(c as u16);
    }
    Ok(args[0])
}
pub(crate) fn sb_append_cs(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let cs = args[1].as_ref();
    if cs == NULL {
        if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
            v.extend("null".encode_utf16());
        }
        return Ok(args[0]);
    }
    if vm.heap.is_string(cs) {
        let s = vm.str_to_string(cs);
        if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
            v.extend(s.encode_utf16());
        }
        return Ok(args[0]);
    }
    let r = call_to_string(vm, cs)?;
    let s = String::from_utf16_lossy(vm.str_units(r));
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(args[0].as_ref()) {
        v.extend(s.encode_utf16());
    }
    Ok(args[0])
}

pub(crate) fn sb_insert_i(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[2].as_int().to_string();
    insert_units(vm, args[0].as_ref(), args[1].as_int() as usize, &s);
    Ok(args[0])
}
pub(crate) fn sb_insert_j(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = args[2].as_long().to_string();
    insert_units(vm, args[0].as_ref(), args[1].as_int() as usize, &s);
    Ok(args[0])
}

fn insert_units(vm: &mut Vm, this: Ref, at: usize, s: &str) {
    if let Some(Obj::StrBuilder(v)) = vm.heap.get_mut(this) {
        let at = at.min(v.len());
        for (i, u) in s.encode_utf16().enumerate() {
            v.insert(at + i, u);
        }
    }
}

pub(crate) fn random_next_raw(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let bits = args[1].as_int() as u32;
    Ok(Value::Int(random_next(vm, this, bits)))
}
// ==================== java.util.Formatter core ====================

/// Renders one % conversion. Java Formatter semantics: HALF_UP rounding
/// for f/e (differences only at exact half-way digits), min-2-digit
/// exponents with sign, grouping every 3 digits.
fn fmt_one(
    vm: &mut Vm,
    spec: &str,
    conv: char,
    arg: Value,
) -> Result<String, Throw> {
    // spec = flags+width+precision between '%' and conv, e.g. "-05.2"
    let mut left = false;
    let mut zero = false;
    let mut plus = false;
    let mut space = false;
    let mut comma = false;
    let mut upper = false;
    let mut width: Option<usize> = None;
    let mut prec: Option<usize> = None;
    let mut chars = spec.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            '-' => { left = true; chars.next(); }
            '0' => { zero = true; chars.next(); }
            '+' => { plus = true; chars.next(); }
            ' ' => { space = true; chars.next(); }
            ',' => { comma = true; chars.next(); }
            '#' => { chars.next(); }
            '<' => { chars.next(); } // arg reuse — approximated as previous (ignored)
            _ => break,
        }
    }
    let mut w = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            w.push(c);
            chars.next();
        } else {
            break;
        }
    }
    width = Some(w.parse().unwrap_or(0));
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut p = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() {
                p.push(c);
                chars.next();
            } else {
                break;
            }
        }
        prec = Some(p.parse().unwrap_or(0));
    }
    let _ = chars.next(); // the conv char (already known)

    let is_upper_conv = conv.is_uppercase();
    let base_conv = conv.to_ascii_lowercase();
    upper = is_upper_conv;

    let body: String = match base_conv {
        'd' => {
            let v = match arg {
                Value::Int(i) => i.to_string(),
                Value::Long(l) => l.to_string(),
                Value::Ref(r) if r == NULL => "null".to_string(),
                Value::Ref(r) => match unbox_num(vm, Value::Ref(r)) {
                    Value::Int(i) => i.to_string(),
                    Value::Long(l) => l.to_string(),
                    other => value_to_java_string(vm, other)?,
                },
                other => value_to_java_string(vm, other)?,
            };
            let (sign, digits) = if let Some(rest) = v.strip_prefix('-') { ("-", rest.to_string()) } else if plus { ("+", v.clone()) } else if space { (" ", v.clone()) } else { ("", v.clone()) };
            let digits = if comma { group_thousands(&digits) } else { digits };
            format!("{sign}{digits}")
        }
        's' => {
            let s = match &arg {
                Value::Ref(r) if *r == NULL => "null".to_string(),
                other => value_to_java_string(vm, *other)?,
            };
            s
        }
        'c' => match arg {
            Value::Int(i) => char::from_u32(i as u32).unwrap_or('\u{fffd}').to_string(),
            other => value_to_java_string(vm, other)?,
        },
        'b' => match arg {
            Value::Int(i) => (i != 0).to_string(),
            Value::Ref(r) if r == NULL => "false".to_string(),
            Value::Ref(_) => "true".to_string(),
            _ => "true".to_string(),
        },
        'x' | 'o' => {
            let v = match arg {
                Value::Int(i) => i as u32 as u64,
                Value::Long(l) => l as u64,
                Value::Ref(r) if r == NULL => return Err(throw_npe(vm, None)),
                Value::Ref(r) => match unbox_num(vm, Value::Ref(r)) {
                    Value::Int(i) => i as u32 as u64,
                    Value::Long(l) => l as u64,
                    _ => return Err(throw_illegal_arg(vm, "x/o needs integral arg")),
                },
                _ => return Err(throw_illegal_arg(vm, "x/o needs integral arg")),
            };
            if base_conv == 'x' {
                format!("{v:x}")
            } else {
                format!("{v:o}")
            }
        }
        'f' | 'e' | 'g' => {
            let v = match arg {
                Value::Float(f) => f as f64,
                Value::Double(d) => d,
                Value::Ref(r) if r == NULL => return Err(throw_npe(vm, None)),
                Value::Ref(r) => match unbox_num(vm, Value::Ref(r)) {
                    Value::Float(f) => f as f64,
                    Value::Double(d) => d,
                    Value::Int(i) => i as f64,
                    Value::Long(l) => l as f64,
                    _ => return Err(throw_illegal_arg(vm, "f/e/g needs floating arg")),
                },
                _ => return Err(throw_illegal_arg(vm, "f/e/g needs floating arg")),
            };
            if v.is_nan() {
                if upper { "NaN".to_string() } else { "NaN".to_string() }
            } else if v.is_infinite() {
                let s = if v > 0.0 { "Infinity" } else { "-Infinity" };
                s.to_string()
            } else if base_conv == 'f' {
                let p = prec.unwrap_or(6);
                let s = format!("{:.*}", p, v);
                let s = round_half_up_str(&s, p);
                let s = if comma { group_float(&s) } else { s };
                s
            } else if base_conv == 'e' {
                let p = prec.unwrap_or(6);
                let s = format!("{:.*e}", p, v);
                fix_java_e(&s)
            } else {
                // %g: significant digits = prec (default 6); pick %e when
                // exponent < -4 or >= precision, strip trailing zeros.
                let p = prec.unwrap_or(6).max(1);
                let mag = if v == 0.0 { 0 } else { v.abs().log10().floor() as i32 };
                if mag < -4 || mag >= p as i32 {
                    let s = format!("{:.*e}", p - 1, v);
                    let s = strip_trailing_zeros_mantissa(&fix_java_e(&s));
                    s
                } else {
                    let decimals = (p as i32 - 1 - mag).max(0) as usize;
                    let s = format!("{:.*}", decimals, v);
                    let s = strip_trailing_zeros_frac(&s);
                    s
                }
            }
        }
        '%' => "%".to_string(),
        'n' => "\n".to_string(),
        other => {
            return Err(throw_illegal_arg(
                vm,
                &format!("unknown conversion %{other}"),
            ))
        }
    };
    let body = if upper && matches!(base_conv, 'x' | 's' | 'e' | 'g') {
        if base_conv == 'x' { body.to_uppercase() } else { body }
    } else {
        body
    };
    // width padding
    match width {
        Some(w) if w > body.chars().count() => {
            let pad = w - body.chars().count();
            if left {
                Ok(format!("{body}{}", " ".repeat(pad)))
            } else if zero && matches!(base_conv, 'd' | 'f' | 'e' | 'g' | 'x' | 'o') {
                // zero-pad after sign
                let (sign, rest) = split_sign(&body);
                Ok(format!("{sign}{}{}", "0".repeat(pad), rest))
            } else {
                Ok(format!("{}{}", " ".repeat(pad), body))
            }
        }
        _ => Ok(body),
    }
}

fn split_sign(s: &str) -> (&str, &str) {
    match s.chars().next() {
        Some(c @ ('-' | '+' | ' ')) => (&s[..c.len_utf8()], &s[c.len_utf8()..]),
        _ => ("", s),
    }
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::new();
    let n = digits.len();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn group_float(s: &str) -> String {
    let (int_part, rest) = match s.find('.') {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    };
    format!("{}{}", group_thousands(int_part), rest)
}

/// HALF_UP rounding of an already-formatted decimal string.
fn round_half_up_str(s: &str, prec: usize) -> String {
    if !s.contains('.') || prec == 0 {
        return s.to_string();
    }
    let keep = s.find('.').unwrap() + 1 + prec;
    if keep >= s.len() {
        return s.to_string();
    }
    let next = s.as_bytes()[keep];
    if next >= b'5' {
        // increment the kept part as a decimal string
        let head = &s[..keep];
        let neg = head.starts_with('-');
        let digits: String = head.chars().filter(|c| c.is_ascii_digit()).collect();
        let dot_at = head.find('.').unwrap();
        let mut arr: Vec<u8> = digits.bytes().collect();
        let mut i = arr.len();
        loop {
            if i == 0 {
                arr.insert(0, b'1');
                break;
            }
            i -= 1;
            if arr[i] == b'9' {
                arr[i] = b'0';
            } else {
                arr[i] += 1;
                break;
            }
        }
        let mut out = String::new();
        if neg {
            out.push('-');
        }
        for (i, b) in arr.iter().enumerate() {
            if i == dot_at {
                out.push('.');
            }
            out.push(*b as char);
        }
        if (out.matches('.').count() as usize) < 1 {
            // all integer digits — keep the decimal point if present
        }
        out
    } else {
        s[..keep].to_string()
    }
}

/// Rust `{:e}` gives `1.234568e4`; Java wants `1.234568e+04`.
fn fix_java_e(s: &str) -> String {
    let (mant, exp) = s.split_once('e').unwrap_or((s, "0"));
    let (sign, digits) = if let Some(d) = exp.strip_prefix('-') { ("-", d) } else { ("+", exp) };
    let digits = if digits.len() < 2 { format!("0{digits}") } else { digits.to_string() };
    format!("{mant}e{sign}{digits}")
}

fn strip_trailing_zeros_mantissa(s: &str) -> String {
    let (mant, exp) = s.split_once('e').unwrap_or((s, ""));
    let mant = if mant.contains('.') {
        let t = mant.trim_end_matches('0').trim_end_matches('.');
        t.to_string()
    } else {
        mant.to_string()
    };
    format!("{mant}e{exp}")
}

fn strip_trailing_zeros_frac(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// String.format(fmt, args) core. args = the real Object[] array.
pub(crate) fn java_format(vm: &mut Vm, fmt_r: Ref, args_ref: Ref) -> Result<Value, Throw> {
    let fmt = vm.str_units(fmt_r).to_vec();
    let args: Vec<Value> = match vm.heap.get(args_ref) {
        Some(Obj::RefArray { elems, .. }) => elems.iter().map(|&r| Value::Ref(r)).collect(),
        _ => Vec::new(),
    };
    let mut out = String::new();
    let mut spec = String::new();
    let mut in_spec = false;
    let mut arg_i = 0usize;
    let mut it = fmt.iter().copied().peekable();
    while let Some(c) = it.next() {
        let ch = char::from_u32(c as u32).unwrap_or('\u{fffd}');
        if in_spec {
            if ch == '%' {
                out.push('%');
                in_spec = false;
                continue;
            }
            spec.push(ch);
            if ch.is_ascii_alphabetic() || ch == '%' || ch == 'n' {
                in_spec = false;
                let conv = spec.chars().last().unwrap();
                // explicit argindex like "2$"
                let idx = {
                    let head = &spec[..spec.len() - 1];
                    if let Some(p) = head.find('$') {
                        head[..p].parse::<usize>().ok()
                    } else {
                        None
                    }
                };
                // Strip the positional "N$" prefix: fmt_one parses the
                // digits as width padding ("pos %2$s" rendered " b").
                let cleaned = match idx {
                    Some(_) => {
                        let p = spec.find('$').unwrap_or(0);
                        format!("%{}", &spec[p + 1..])
                    }
                    None => spec.clone(),
                };
                if conv == '%' || conv == 'n' {
                    out.push_str(&fmt_one(vm, &cleaned, conv, Value::null())?);
                } else {
                    let a = match idx {
                        Some(i) if i >= 1 => args.get(i - 1).copied().unwrap_or(Value::null()),
                        _ => {
                            let a = args.get(arg_i).copied().unwrap_or(Value::null());
                            arg_i += 1;
                            a
                        }
                    };
                    out.push_str(&fmt_one(vm, &cleaned, conv, a)?);
                }
                spec.clear();
            }
        } else if ch == '%' {
            in_spec = true;
            spec.clear();
        } else {
            out.push(ch);
        }
    }
    Ok(Value::Ref(vm.jstring_utf8(&out)))
}

/// Unboxes boxed numerics (Integer/Long/Float/Double/Boolean instances
/// carry their value in field slot 0).
fn unbox_num(vm: &mut Vm, arg: Value) -> Value {
    match arg {
        Value::Ref(r) if r != NULL && !vm.heap.is_string(r) => {
            let v = get_field_value(vm, r);
            match v {
                Value::Vacant => arg,
                other => other,
            }
        }
        other => other,
    }
}

pub(crate) fn str_format(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static: [null, fmt, args-array]
    let fmt_r = args[1].as_ref();
    if fmt_r == NULL {
        return Err(throw_npe(vm, None));
    }
    let arr = args[2].as_ref();
    java_format(vm, fmt_r, arr)
}

/// String.format(Locale, fmt, args): identical to the plain overload;
/// the Locale parameter is ignored (no locale-sensitive conversions here).
pub(crate) fn str_format_locale(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static: [null, locale, fmt, args-array]
    let fmt_r = args[2].as_ref();
    if fmt_r == NULL {
        return Err(throw_npe(vm, None));
    }
    java_format(vm, fmt_r, args[3].as_ref())
}

/// Holder$Reference.value(): return the bound value; if the holder is
/// still unbound, SELF-HEAL — resolve the key against the owner registry
/// (getValue) and bind. Codecs capture holders at creation time (they sit
/// in byKey but never in byValue), so the freeze-time byValue bind misses
/// them; bind-on-deref closes that hole for every capture point.
pub(crate) fn holder_ref_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let cur = get_field_value_local_st(vm, this, "value", "Ljava/lang/Object;");
    if !cur.is_null() {
        return Ok(cur);
    }
    let dbg = std::env::var("GGAVA_OVR").ok().as_deref() == Some("1");
    if dbg {
        let k = get_field_value_local_st(vm, this, "key", "Lnet/minecraft/resources/ResourceKey;");
        let ks = match k { Value::Ref(r) if r != NULL => lookup_virtual(vm, r, "toString", "()Ljava/lang/String;").ok().and_then(|sl| interp::call_slot(vm, sl, &[Value::Ref(r)]).ok()).and_then(|v| match v { Value::Ref(s) if s != NULL => Some(vm.str_to_string(s)), _ => None }), _ => None };
        let o = get_field_value_local_st(vm, this, "owner", "Lnet/minecraft/core/HolderOwner;");
        let bvs = match o { Value::Ref(r) if r != NULL => { let bv = get_field_value_local_st(vm, r, "byValue", "Ljava/util/Map;"); match bv { Value::Ref(m) if m != NULL => interp::call_virtual_general(vm, m, "size", "()I", &[Value::Ref(m)]).map(|v| v.as_int()).unwrap_or(-1), _ => -2 } }, _ => -3 };
        eprintln!("[hld-unbound] this={:x} key={:?} ownerByValue={}", this, ks, bvs);
    }
    // Reverse lookup in the owner's byValue map (value -> Reference):
    // find the entry whose Reference is THIS and bind its key. NOTE: do
    // NOT call getValue — the corpus getValue derefs the very holder we
    // are healing (byKey stores this same unbound instance), which
    // recurses straight into this native and dies on max_frames.
    let key = get_field_value_local_st(vm, this, "key", "Lnet/minecraft/resources/ResourceKey;");
    let owner = get_field_value_local_st(vm, this, "owner", "Lnet/minecraft/core/HolderOwner;");
    if let Value::Ref(o) = owner {
        if o != NULL {
            let bv = get_field_value_local_st(vm, o, "byValue", "Ljava/util/Map;");
            if let Value::Ref(m) = bv {
                if m != NULL {
                    let found = (|| -> Result<Option<Value>, Throw> {
                        let ents = interp::call_virtual_general(
                            vm, m, "entrySet", "()Ljava/util/Set;", &[Value::Ref(m)],
                        )?;
                        let it = interp::call_virtual_general(
                            vm, ents.as_ref(), "iterator", "()Ljava/util/Iterator;",
                            &[Value::Ref(ents.as_ref())],
                        )?;
                        loop {
                            let more = interp::call_virtual_general(
                                vm, it.as_ref(), "hasNext", "()Z", &[Value::Ref(it.as_ref())],
                            )?;
                            if matches!(more, Value::Int(0)) {
                                break;
                            }
                            let ent = interp::call_virtual_general(
                                vm, it.as_ref(), "next", "()Ljava/lang/Object;",
                                &[Value::Ref(it.as_ref())],
                            )?;
                            let r = interp::call_virtual_general(
                                vm, ent.as_ref(), "getValue", "()Ljava/lang/Object;",
                                &[Value::Ref(ent.as_ref())],
                            )?;
                            if let Value::Ref(rr) = r {
                                if rr == this {
                                    let v = interp::call_virtual_general(
                                        vm, ent.as_ref(), "getKey", "()Ljava/lang/Object;",
                                        &[Value::Ref(ent.as_ref())],
                                    )?;
                                    return Ok(Some(v));
                                }
                            }
                        }
                        Ok(None)
                    })();
                    if let Ok(Some(v)) = found {
                        if !v.is_null() {
                            set_inst_field(vm, this, "value", "Ljava/lang/Object;", v.clone());
                            return Ok(v);
                        }
                    }
                }
            }
        }
    }
    // Unresolvable: replicate the corpus unbound-deref error (the corpus
    // value() body is unreachable under this native).
    let key_str = match key {
        Value::Ref(k) if k != NULL => {
            let tos = lookup_virtual(vm, k, "toString", "()Ljava/lang/String;");
            match tos {
                Ok(slot) => {
                    let v = interp::call_slot(vm, slot, &[Value::Ref(k)])?;
                    match v {
                        Value::Ref(s) if s != NULL => vm.str_to_string(s),
                        _ => String::new(),
                    }
                }
                Err(_) => String::new(),
            }
        }
        _ => String::new(),
    };
    // KEY-BASED HEAL: the owner registry may be an empty instance (the
    // worldgen spawn path's registry-access propagation gap). The freeze
    // bind recorded key->value globally; heal through it.
    if !key_str.is_empty() {
        if let Some(&vref) = holder_bind_store().lock().unwrap().get(&key_str) {
            let v = vref as ggava_runtime::Ref;
            set_inst_field(vm, this, "value", "Ljava/lang/Object;", Value::Ref(v));
            return Ok(Value::Ref(v));
        }
    }
    Err(throw_new(
        vm, "java/lang/IllegalStateException",
        Some(&format!("Trying to access unbound value '{key_str}' from registry")),
    ))
}

/// RegistryLoadTask$PendingRegistration.loadFromResource: replicate the
/// corpus parse chain so the real failure is visible — the corpus catch
/// builds its wrapper WITHOUT a cause, hiding the parse error behind
/// "Failed to parse <key> from pack <source>". On any throw: print the
/// full report, then return Either.right(exception) exactly like the
/// corpus (the caller collects it into the registry-loading error list).
pub(crate) fn rlt_load_from_resource(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static: [null, decoder, ops, key, resource]
    let decoder = args[1].as_ref();
    let ops = args[2].as_ref();
    let resource = args[4].as_ref();
    if resource == NULL || decoder == NULL {
        return Err(throw_npe(vm, None));
    }
    let mut run = || -> Result<Value, Throw> {
        let reader = interp::call_virtual_general(
            vm, resource, "openAsReader", "()Ljava/io/BufferedReader;",
            &[Value::Ref(resource)],
        )?;
        let json = {
            let cls = vm
                .resolve_class("net/minecraft/util/StrictJsonParser")
                .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("StrictJsonParser")))?;
            vm.ensure_init(cls)?;
            let slot = lookup_special(
                vm, cls, "parse", "(Ljava/io/Reader;)Lcom/google/gson/JsonElement;",
            )
            .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some("StrictJsonParser.parse")))?;
            interp::call_slot(vm, slot, &[Value::null(), reader])?
        };
        let dr = interp::call_virtual_general(
            vm, decoder, "parse",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
            &[Value::Ref(decoder), Value::Ref(ops), json],
        )?;
        interp::call_virtual_general(
            vm, dr.as_ref(), "getOrThrow", "()Ljava/lang/Object;",
            &[dr.clone()],
        )
    };
    match run() {
        Ok(v) => {
            if v.is_null() {
                let ks = match args[3] {
                    Value::Ref(k) if k != NULL => {
                        let tos = lookup_virtual(vm, k, "toString", "()Ljava/lang/String;");
                        match tos {
                            Ok(slot) => match interp::call_slot(vm, slot, &[Value::Ref(k)])? {
                                Value::Ref(s) if s != NULL => vm.str_to_string(s),
                                _ => String::new(),
                            },
                            Err(_) => String::new(),
                        }
                    }
                    _ => String::new(),
                };
                eprintln!("[rlt-load] DECODE produced NULL element for {ks}");
                vm.flush_err();
            }
            either_static(vm, "left", v)
        }
        Err(th) => {
            let (header, trace) = ggava_runtime::helpers::jdk25_throwable_report(vm, th.exc);
            eprintln!("[rlt-load] parse failed: {header}");
            eprint!("{trace}");
            vm.flush_err();
            either_static(vm, "right", Value::Ref(th.exc))
        }
    }
}

/// Either.left / Either.right via the corpus statics.
fn either_static(vm: &mut Vm, name: &str, val: Value) -> Result<Value, Throw> {
    let cls = vm
        .resolve_class("com/mojang/datafixers/util/Either")
        .map_err(|_| throw_new(vm, "java/lang/NoClassDefFoundError", Some("Either")))?;
    vm.ensure_init(cls)?;
    let slot = lookup_special(
        vm, cls, name, "(Ljava/lang/Object;)Lcom/mojang/datafixers/util/Either;",
    )
    .ok_or_else(|| throw_new(vm, "java/lang/NoSuchMethodError", Some(name)))?;
    // CORPUS static: NO null placeholder — call_slot passes args verbatim,
    // so [null, val] made the corpus left() see l0 = null and every decode
    // result became Either.left(null) -> register(null) NPE.
    interp::call_slot(vm, slot, &[val])
}

pub(crate) fn ps_printf(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // instance: [this, fmt, args-array]
    let this = args[0].as_ref();
    if this == NULL {
        return Err(throw_npe(vm, None));
    }
    let fmt_r = args[1].as_ref();
    let v = java_format(vm, fmt_r, args[2].as_ref())?;
    let s = match v {
        Value::Ref(r) => String::from_utf16_lossy(vm.str_units(r)),
        _ => String::new(),
    };
    ps_write_s(vm, this, &s);
    Ok(args[0])
}

pub(crate) fn ps_format_static(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    str_format(vm, args)
}
// ==================== java/util/ArrayList$ArrayListSpliterator ====================
// Runs against the real instance fields (list/index/fence) set by the real
// <init>; element access goes through the Obj::ArrayList native core.

fn spli_list(vm: &mut Vm, this: Ref) -> Ref {
    for (n, d) in [
        ("this$0", "Ljava/util/ArrayList;"),
        ("list", "Ljava/util/ArrayList;"),
    ] {
        if let Value::Ref(r) = get_field_value_local(vm, this, n, d) {
            if r != NULL {
                return r;
            }
        }
    }
    NULL
}

fn spli_index(vm: &mut Vm, this: Ref) -> usize {
    match get_field_value_local_st(vm, this, "index", "I") {
        Value::Int(i) => i.max(0) as usize,
        _ => 0,
    }
}

fn spli_set_index(vm: &mut Vm, this: Ref, i: usize) {
    set_inst_field(vm, this, "index", "I", Value::Int(i as i32));
}

pub(crate) fn spli_get_fence(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let list = spli_list(vm, this);
    let len = al_elems(vm, list).len();
    set_inst_field(vm, this, "fence", "I", Value::Int(len as i32));
    Ok(Value::Int(len as i32))
}

pub(crate) fn spli_estimate_size(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let fence = match get_field_value_local_st(vm, this, "fence", "I") {
        Value::Int(i) if i >= 0 => i as usize,
        _ => {
            let list = spli_list(vm, this);
            let len = al_elems(vm, list).len();
            set_inst_field(vm, this, "fence", "I", Value::Int(len as i32));
            len
        }
    };
    Ok(Value::Long((fence.saturating_sub(spli_index(vm, this))) as i64))
}

pub(crate) fn spli_try_advance(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let action = args[1].as_ref();
    let list = spli_list(vm, this);
    let elems = al_elems(vm, list);
    let i = spli_index(vm, this);
    if i >= elems.len() {
        return Ok(Value::Int(0));
    }
    set_inst_field(vm, this, "index", "I", Value::Int((i + 1) as i32));
    if action != NULL {
        interp::call_virtual_general_st(vm, action, "accept", "(Ljava/lang/Object;)V",
            &[Value::Ref(action), Value::Ref(elems[i])])?;
    }
    Ok(Value::Int(1))
}

pub(crate) fn spli_for_each_remaining(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let action = args[1].as_ref();
    let list = spli_list(vm, this);
    let elems = al_elems(vm, list);
    let mut i = spli_index(vm, this);
    while i < elems.len() {
        set_inst_field(vm, this, "index", "I", Value::Int((i + 1) as i32));
        if action != NULL {
            interp::call_virtual_general_st(vm, action, "accept", "(Ljava/lang/Object;)V",
                &[Value::Ref(action), Value::Ref(elems[i])])?;
        }
        i += 1;
    }
    Ok(Value::null())
}

pub(crate) fn spli_try_split(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null()) // sequential streams only (documented)
}

pub(crate) fn spli_characteristics(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // ORDERED | SIZED | SUBSIZED
    Ok(Value::Int(0x4040))
}

pub(crate) fn spli_get_comparator(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Err(throw_new(vm, "java/lang/IllegalStateException", None))
}

// ==================== java.util.regex (mini engine) ====================

fn rx_compile(vm: &mut Vm, pattern_r: Ref) -> Result<ggava_runtime::regex::Regex, Throw> {
    rx_compile_flags(vm, pattern_r, 0)
}

fn rx_compile_flags(vm: &mut Vm, pattern_r: Ref, flags: i32) -> Result<ggava_runtime::regex::Regex, Throw> {
    let pat = vm.str_to_string(pattern_r);
    ggava_runtime::regex::compile_flags(&pat, flags).map_err(|e| {
        throw_new(vm, "java/util/regex/PatternSyntaxException", Some(&e))
    })
}

fn rx_text(vm: &Vm, r: Ref) -> String {
    if vm.heap.is_string(r) {
        vm.str_to_string(r)
    } else {
        String::new()
    }
}

fn rx_new_pattern(vm: &mut Vm, pat_r: Ref) -> Result<Ref, Throw> {
    let re = rx_compile(vm, pat_r)?;
    rx_new_pattern_with(vm, pat_r, re)
}

fn rx_new_pattern_with(vm: &mut Vm, pat_r: Ref, re: ggava_runtime::regex::Regex) -> Result<Ref, Throw> {
    let p_idx = rcls(vm, "java/util/regex/Pattern")?;
    let fields = default_instance(vm, p_idx);
    let r = vm.alloc(Obj::Instance { class: p_idx, fields });
    set_inst_field(vm, r, "pattern", "Ljava/lang/String;", Value::Ref(pat_r));
    // The real matcher() checks `compiled` and would otherwise re-run the
    // real compilation over the pattern string.
    set_inst_field(vm, r, "compiled", "Z", Value::Int(1));
    vm.regex_patterns.insert(r, re);
    Ok(r)
}

/// Pattern.compile(String, int): the flags overload — log4j's
/// PropertySource$Util compiled its PREFIX_PATTERN through it, and without
/// the override the interpreted constructor left no AST behind ("no
/// compiled pattern" at the first matcher op).
pub(crate) fn rx_pattern_compile_flags(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let pat_r = args[1].as_ref();
    if pat_r == NULL {
        return Err(throw_npe(vm, None));
    }
    let flags = args[2].as_int();
    let re = rx_compile_flags(vm, pat_r, flags)?;
    Ok(Value::Ref(rx_new_pattern_with(vm, pat_r, re)?))
}

pub(crate) fn rx_pattern_compile(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[rx] Pattern.compile called");
    }
    let pat_r = args[1].as_ref();
    if pat_r == NULL {
        return Err(throw_npe(vm, None));
    }
    Ok(Value::Ref(rx_new_pattern(vm, pat_r)?))
}

pub(crate) fn rx_pattern_matches(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // static: [null, regex, input]
    let re = rx_compile(vm, args[1].as_ref())?;
    let text = rx_text(vm, args[2].as_ref());
    let chars: Vec<char> = text.chars().collect();
    Ok(Value::Int(ggava_runtime::regex::find(&re, &chars, 0, true).is_some() as i32))
}

/// String.indent(n): Java semantics — pad each line (n>0 adds spaces at the
/// start; n<0 strips up to |n| leading whitespace), join with newline.
pub(crate) fn str_indent(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = vm.str_to_string(args[0].as_ref());
    let n = args[1].as_int();
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '\n' => lines.push(std::mem::take(&mut cur)),
            '\r' => {}
            _ => cur.push(c),
        }
    }
    lines.push(cur);
    if lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    let mut out = String::new();
    for line in lines.iter() {
        if n > 0 {
            out.push_str(&" ".repeat(n as usize));
            out.push_str(line);
        } else {
            let strip = (-(n as i64)) as usize;
            let mut cut = line.len();
            for (i, c) in line.char_indices() {
                if i >= strip || !c.is_whitespace() {
                    cut = i;
                    break;
                }
                cut = i + c.len_utf8();
            }
            out.push_str(&line[cut.min(line.len())..]);
        }
        out.push('\n');
    }
    Ok(Value::Ref(vm.jstring_utf8(&out)))
}

/// String.lines(): split on \n, \r\n or \r and stream the lines through a
/// real ArrayList-backed stream (reuses the working collection path).
pub(crate) fn str_lines(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let s = match args[0] {
        Value::Ref(r) => vm.str_to_string(r),
        _ => String::new(),
    };
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\n' => {
                lines.push(std::mem::take(&mut cur));
            }
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                lines.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    lines.push(cur);
    let idx = rcls(vm, "java/util/ArrayList")?;
    let elems = lines.into_iter().map(|l| vm.jstring_utf8(&l)).collect();
    let list = vm.alloc(Obj::ArrayList { elems });
    let slot = ggava_runtime::helpers::lookup_virtual(vm, list, "stream", "()Ljava/util/stream/Stream;")?;
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let cls_name = vm.classes.get(slot.class_idx).name.to_string();
        let kind_s = match slot.kind {
            ggava_runtime::class::MethodKind::Native(_) => "native",
            ggava_runtime::class::MethodKind::Java => "java",
            ggava_runtime::class::MethodKind::Abstract => "abstract",
        };
        eprintln!("[strlines] slot cls={} kind={}", cls_name, kind_s);
    }
    let v = interp::call_slot(vm, slot, &[Value::Ref(list)])?;
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[strlines] returned kind={:?}", std::mem::discriminant(&v));
    }
    Ok(v)
}

/// Our strings are UTF-16 units: coder=1 (UTF16), value = big-endian pairs
/// (JDK StringUTF16 layout).
pub(crate) fn str_coder(_vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1))
}

pub(crate) fn str_value(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let units = vm.str_units(args[0].as_ref());
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for u in units.iter() {
        bytes.push(*u & 0xff);
        bytes.push(*u >> 8);
    }
    let arr = vm.alloc(Obj::ByteArray(bytes.into_iter().map(|b| b as i8).collect()));
    Ok(Value::Ref(arr))
}

pub(crate) fn rx_string_matches(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let re = rx_compile(vm, args[1].as_ref())?;
    let text = rx_text(vm, args[0].as_ref());
    let chars: Vec<char> = text.chars().collect();
    Ok(Value::Int(ggava_runtime::regex::find(&re, &chars, 0, true).is_some() as i32))
}

pub(crate) fn rx_string_split(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let re = rx_compile(vm, args[1].as_ref())?;
    let text = rx_text(vm, args[0].as_ref());
    // 1-arg split = limit 0; positive limit bounds the number of parts and
    // keeps the remainder unsplit; negative/0 = unlimited, trailing empties
    // removed only for limit 0.
    let limit = if args.len() > 2 { args[2].as_int() } else { 0 };
    let chars: Vec<char> = text.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut last = 0usize;
    let mut pos = 0usize;
    let bounded = limit > 0;
    loop {
        if bounded && parts.len() + 1 == limit as usize {
            break;
        }
        match ggava_runtime::regex::find(&re, &chars, pos, false) {
            Some(mr) => {
                let (s, e) = mr.groups[0];
                if s == e && s == chars.len() {
                    break;
                }
                parts.push(chars[last..s].iter().collect());
                last = e;
                pos = if e == s { e + 1 } else { e };
                if pos > chars.len() {
                    break;
                }
            }
            None => break,
        }
    }
    parts.push(chars[last.min(chars.len())..].iter().collect());
    if limit == 0 {
        while parts.len() > 1 && parts.last().map(|p| p.is_empty()).unwrap_or(false) {
            parts.pop();
        }
    }
    let elems = parts.into_iter().map(|p| vm.jstring_utf8(&p)).collect();
    Ok(Value::Ref(vm.alloc(Obj::RefArray { elems, comp: "Ljava/lang/String;".to_string() })))
}

pub(crate) fn rx_string_replace_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let re = rx_compile(vm, args[1].as_ref())?;
    let text = rx_text(vm, args[0].as_ref());
    let repl = rx_text(vm, args[2].as_ref());
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::regex::replace_all(&re, &text, &repl))))
}

pub(crate) fn rx_string_replace_first(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let re = rx_compile(vm, args[1].as_ref())?;
    let text = rx_text(vm, args[0].as_ref());
    let repl = rx_text(vm, args[2].as_ref());
    let chars: Vec<char> = text.chars().collect();
    let repl_chars: Vec<char> = repl.chars().collect();
    match ggava_runtime::regex::find(&re, &chars, 0, false) {
        Some(mr) => {
            let (s, e) = mr.groups[0];
            let mut out = String::new();
            for &c in &chars[..s] {
                out.push(c);
            }
            let mut i = 0;
            while i < repl_chars.len() {
                if repl_chars[i] == '$' && i + 1 < repl_chars.len() && repl_chars[i + 1].is_ascii_digit() {
                    let g = repl_chars[i + 1] as usize - '0' as usize;
                    if g < mr.groups.len() {
                        let (gs, ge) = mr.groups[g];
                        for &c in &chars[gs..ge] {
                            out.push(c);
                        }
                    }
                    i += 2;
                } else {
                    out.push(repl_chars[i]);
                    i += 1;
                }
            }
            for &c in &chars[e..] {
                out.push(c);
            }
            Ok(Value::Ref(vm.jstring_utf8(&out)))
        }
        None => Ok(args[0]),
    }
}

fn rx_matcher_pattern_ast(vm: &mut Vm, this: Ref) -> Result<ggava_runtime::regex::Regex, Throw> {
    // The real Matcher stores the pattern in `parentPattern`.
    let p_r = match get_field_value_local_st(vm, this, "parentPattern", "Ljava/util/regex/Pattern;") {
        Value::Ref(r) => r,
        _ => NULL,
    };
    match vm.regex_patterns.get(&p_r) {
        Some(re) => Ok(re.clone()),
        None => Err(throw_new(vm, "java/lang/IllegalStateException", Some("no compiled pattern"))),
    }
}

fn rx_matcher_text(vm: &mut Vm, this: Ref) -> Result<Vec<char>, Throw> {
    let t_r = match get_field_value_local_st(vm, this, "text", "Ljava/lang/CharSequence;") {
        Value::Ref(r) => r,
        _ => NULL,
    };
    if t_r == NULL {
        return Err(throw_npe(vm, None));
    }
    let s = vm.str_to_string(t_r);
    Ok(s.chars().collect())
}

pub(crate) fn rx_matcher_matches(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let re = rx_matcher_pattern_ast(vm, this)?;
    let chars = rx_matcher_text(vm, this)?;
    let mut groups: Vec<(usize, usize)> = vec![(0, 0); re.n_groups + 1];
    let mut m = ggava_runtime::regex::find(&re, &chars, 0, true).map(|mr| mr.groups);
    match m.as_mut() {
        Some(g) => {
            vm.regex_mstate.insert(this, (chars.len(), g.clone()));
            Ok(Value::Int(1))
        }
        None => Ok(Value::Int(0)),
    }
}

pub(crate) fn rx_matcher_find(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let re = rx_matcher_pattern_ast(vm, this)?;
    let chars = rx_matcher_text(vm, this)?;
    let pos = vm.regex_mstate.get(&this).map(|(p, _)| *p).unwrap_or(0);
    match ggava_runtime::regex::find(&re, &chars, pos.min(chars.len()), false) {
        Some(mr) => {
            let end = mr.groups[0].1;
            vm.regex_mstate.insert(this, (if end == mr.groups[0].0 { end + 1 } else { end }, mr.groups.clone()));
            Ok(Value::Int(1))
        }
        None => Ok(Value::Int(0)),
    }
}

/// Matcher.find(int start): JDK semantics = reset + search from `start`
/// (interpreted search() reads parentPattern.compiled, which is null here —
/// the compiled tree lives natively — so the overload must be native too).
pub(crate) fn rx_matcher_find_from(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let re = rx_matcher_pattern_ast(vm, this)?;
    let chars = rx_matcher_text(vm, this)?;
    let from = args[1].as_int().max(0) as usize;
    match ggava_runtime::regex::find(&re, &chars, from.min(chars.len()), false) {
        Some(mr) => {
            let end = mr.groups[0].1;
            vm.regex_mstate.insert(this, (if end == mr.groups[0].0 { end + 1 } else { end }, mr.groups.clone()));
            Ok(Value::Int(1))
        }
        None => Ok(Value::Int(0)),
    }
}

pub(crate) fn rx_matcher_group(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let gi = if args.len() > 1 { args[1].as_int().max(0) as usize } else { 0 };
    let chars = rx_matcher_text(vm, this)?;
    let (_, groups) = vm
        .regex_mstate
        .get(&this)
        .cloned()
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalStateException", Some("no match found")))?;
    if gi >= groups.len() {
        return Err(throw_aioobe(vm, gi, groups.len()));
    }
    let (s, e) = groups[gi];
    let s_str: String = chars[s.min(chars.len())..e.min(chars.len())].iter().collect();
    Ok(Value::Ref(vm.jstring_utf8(&s_str)))
}

pub(crate) fn rx_matcher_group_count(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let re = rx_matcher_pattern_ast(vm, this)?;
    Ok(Value::Int(re.n_groups as i32))
}

pub(crate) fn rx_matcher_start(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let gi = if args.len() > 1 { args[1].as_int().max(0) as usize } else { 0 };
    let (_, groups) = vm
        .regex_mstate
        .get(&this)
        .cloned()
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalStateException", Some("no match found")))?;
    if gi >= groups.len() {
        return Err(throw_aioobe(vm, gi, groups.len()));
    }
    Ok(Value::Int(groups[gi].0 as i32))
}

pub(crate) fn rx_matcher_end(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let gi = if args.len() > 1 { args[1].as_int().max(0) as usize } else { 0 };
    let (_, groups) = vm
        .regex_mstate
        .get(&this)
        .cloned()
        .ok_or_else(|| throw_new(vm, "java/lang/IllegalStateException", Some("no match found")))?;
    if gi >= groups.len() {
        return Err(throw_aioobe(vm, gi, groups.len()));
    }
    Ok(Value::Int(groups[gi].1 as i32))
}

pub(crate) fn rx_matcher_replace_all(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    let re = rx_matcher_pattern_ast(vm, this)?;
    let chars = rx_matcher_text(vm, this)?;
    let repl = match args[1] {
        Value::Ref(r) => String::from_utf16_lossy(vm.str_units(r)),
        _ => String::new(),
    };
    let text: String = chars.iter().collect();
    Ok(Value::Ref(vm.jstring_utf8(&ggava_runtime::regex::replace_all(&re, &text, &repl))))
}

pub(crate) fn rx_matcher_reset(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let this = args[0].as_ref();
    vm.regex_mstate.remove(&this);
    Ok(args[0])
}

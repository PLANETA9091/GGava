//! GGava execution engine: classfile loading, heap, dispatch tables, and
//! the bytecode interpreter. See `docs/DESIGN.md` for the architecture.

pub mod class;
pub mod classpath;
pub mod error;
pub mod format;
pub mod gc;
pub mod heap;
pub mod helpers;
pub mod interp;
pub mod regex;
pub mod quick;
pub mod throw;
pub mod value;
pub mod vm;

pub use class::{Classes, MSlot, MethodKind, RuntimeClass, SyntheticDef};
pub use quick::QuickMethod;
pub use classpath::{jar_main_class, Classpath};
pub use error::VmError;
pub use heap::{HashEntry, Heap, Obj, NULL};
pub use throw::Throw;
pub use value::{Descriptor, Value};
pub use vm::{Frame, Vm};

/// The underlying classfile parser crate (re-exported for benches).
pub use ggava_classfile;

/// Parses a classfile from bytes (bench/utility wrapper over the parser).
pub fn parse_class(bytes: &[u8]) -> Result<ggava_classfile::ClassFile, VmError> {
    ggava_classfile::parse(bytes).map_err(|e| VmError::ClassFormat(e.to_string()))
}

/// High-level convenience: runs `main(String[])` of `main_class`, returns
/// (exit code, captured stdout) with stdout flushed. Used by the CLI and
/// the differential test harness.
pub fn run_main(
    vm: &mut Vm,
    main_class: &str,
    args: &[String],
) -> Result<i32, VmError> {
    vm.args = args.to_vec();
    let class_idx = vm.resolve_class(main_class)?;
    // Java resolves and checks main() before initializing the class, so a
    // missing main must win over <clinit> side effects.
    let key = (vm.sid("main"), vm.sid("([Ljava/lang/String;)V"));
    let slot = {
        let cls = vm.classes.get(class_idx);
        cls.smap.get(&key).copied().ok_or(VmError::Unsupported(format!(
            "Main method not found in class {} (expected `public static void main(String[])`)",
            main_class.replace('/', ".")
        )))?
    };
    vm.ensure_init(class_idx).map_err(|t| {
        let (header, trace) = helpers::jdk25_throwable_report(vm, t.exc);
        VmError::Unsupported(format!("uncaught exception in <clinit>: {header}\n{trace}"))
    })?;
    if !slot.is_public() || !slot.is_static() {
        return Err(VmError::Unsupported(format!(
            "Main method of {} is not public static",
            main_class.replace('/', ".")
        )));
    }
    let args_copy = vm.args.clone();
    let arg_refs: Vec<Ref> = args_copy.iter().map(|a| vm.jstring_utf8(a)).collect();
    let arr = vm.alloc(Obj::RefArray {
        elems: arg_refs,
        comp: "Ljava/lang/String;".to_string(),
    });
    let r = interp::call_slot(vm, slot, &[Value::Ref(arr), Value::null()]);
    vm.flush_out();
    vm.flush_err();
    match r {
        Ok(_) => Ok(vm.exit_code.unwrap_or(0)),
        Err(t) => {
            // Uncaught Java exception: Java-style report, exit code 1.
            if vm.jdk_dir.is_some() {
                let (header, trace) = helpers::jdk25_throwable_report(vm, t.exc);
                eprintln!("Exception in thread \"main\" {header}");
                eprint!("{trace}");
            } else {
                let header = helpers::throwable_to_string(vm, t.exc);
                let trace = helpers::throwable_trace(vm, t.exc);
                eprintln!("Exception in thread \"main\" {header}");
                eprint!("{trace}");
            }
            vm.flush_err();
            Ok(1)
        }
    }
}

pub use value::Ref;

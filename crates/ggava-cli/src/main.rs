// GGava CLI: runs a main class over the interpreted VM.
use ggava_runtime::interp;
use ggava_runtime::{ClassState, Obj, Value, Vm};
use std::path::PathBuf;

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let last = ggava_runtime::vm::LAST_DISPATCH.with(|c| c.borrow().clone());
        eprintln!("panicked at {} [last dispatch: {}]", info.location().map(|l| l.to_string()).unwrap_or_default(), last);
        default_hook(info);
    }));
    let mut jdk: Option<String> = None;
    let mut cp: Vec<String> = Vec::new();
    let mut main_class = String::new();
    let mut app_args: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--jdk" => jdk = it.next(),
            "-cp" | "--cp" | "-classpath" => {
                if let Some(v) = it.next() {
                    cp.push(v);
                }
            }
            "--help" | "-h" => {
                eprintln!("usage: ggava --jdk <classes-dir> -cp <dir> <MainClass> [args...]");
                eprintln!("env: GGAVA_PROF=1 (dispatch windows), GGAVA_PROF_TIME=1 (samples)");
                std::process::exit(0);
            }
            other => {
                if main_class.is_empty() {
                    main_class = other.to_string();
                } else {
                    app_args.push(other.to_string());
                }
            }
        }
    }
    if main_class.is_empty() {
        eprintln!("ggava: no main class given (try --help)");
        std::process::exit(2);
    }

    let mut vm = Vm::new();
    if let Some(j) = &jdk {
        vm.classpaths.push(PathBuf::from(j));
    }
    for c in &cp {
        for part in c.split(':') {
            if !part.is_empty() {
                vm.classpaths.push(PathBuf::from(part));
            }
        }
    }
    ggava_stdlib::install(&mut vm);

    // stdout/stderr streams (identity-checked by the PrintStream natives)
    let ps = match vm.load_class("java/io/PrintStream") {
        Ok(c) => c,
        Err(e) => fatal(&format!("cannot load PrintStream: {}", e)),
    };
    let out = vm.alloc_instance(ps);
    let err = vm.alloc_instance(ps);
    vm.stdout_ref = Some(out);
    vm.stderr_ref = Some(err);

    // prefill System statics and skip its heavy <clinit>
    let sys = match vm.load_class("java/lang/System") {
        Ok(c) => c,
        Err(e) => fatal(&format!("cannot load System: {}", e)),
    };
    if let Some(os) = vm.static_slot_of(sys, "out", "Ljava/io/PrintStream;") {
        vm.classes[sys as usize].statics[os as usize] = Value::Ref(out);
    }
    if let Some(es) = vm.static_slot_of(sys, "err", "Ljava/io/PrintStream;") {
        vm.classes[sys as usize].statics[es as usize] = Value::Ref(err);
    }
    vm.classes[sys as usize].state = ClassState::Initialized;

    // main args: String[]
    let string_cid = match vm.load_class("java/lang/String") {
        Ok(c) => c,
        Err(e) => fatal(&format!("cannot load String: {}", e)),
    };
    let mut elems = Vec::with_capacity(app_args.len());
    for a in &app_args {
        elems.push(Value::Ref(vm.new_java_string(a)));
    }
    let arr = vm.heap.alloc(Obj::RefArray { elems, elem_class: Some(string_cid) });

    let main_cid = match vm.load_class(&main_class.replace('.', "/")) {
        Ok(c) => c,
        Err(e) => fatal(&format!("Error: Could not find or load main class {}: {}", main_class, e)),
    };
    let nid = vm.intern("main");
    let did = vm.intern("([Ljava/lang/String;)V");
    let target = match vm.classes[main_cid as usize].vtable.get(&(nid, did)).copied() {
        Some(t) => t,
        None => fatal(&format!("Error: Main method not found in class {}", main_class)),
    };

    let result = interp::call_static_idx(&mut vm, target.0, target.1, vec![Value::Ref(arr)]);
    if std::env::var("GGAVA_STATS").is_ok() {
        let vmhwm = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| s.lines().find(|l| l.starts_with("VmHWM")).map(|l| l.split_whitespace().nth(1).unwrap_or("?").to_string()))
            .unwrap_or_else(|| "?".into());
        eprintln!(
            "[ggava] dispatches={} classes={} heap-objects={} peak-rss-kb={}",
            vm.dispatch_count,
            vm.classes.len(),
            vm.heap.slots.len(),
            vmhwm
        );
    }
    if let Err(t) = result {
        print_exception(&mut vm, t.exc);
        std::process::exit(1);
    }
    if let Some(code) = vm.exit_code {
        std::process::exit(code);
    }
}

fn fatal(msg: &str) -> ! {
    eprintln!("{}", msg);
    std::process::exit(1);
}

fn print_exception(vm: &mut Vm, exc: u32) {
    let cid = interp::class_of(vm, exc).unwrap_or(0);
    let dotted = vm.classes[cid as usize].name.replace('/', ".");
    let msg = vm
        .get_inst_field(exc, cid, "detailMessage", "Ljava/lang/String;")
        .as_ref()
        .and_then(|m| vm.string_of(m));
    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
        eprintln!("[exc-print] cid={} msg={:?}", cid, msg);
    }
    eprintln!("Exception in thread \"main\" {}{}", dotted, msg.map(|m| format!(": {}", m)).unwrap_or_default());
    if let Some(frames) = vm.stacktraces.get(&exc).cloned() {
        for (fc, fnid) in frames.iter() {
            let cname = vm.classes[*fc as usize].name.clone();
            let mname = vm.strings[*fnid as usize].clone();
            eprintln!("\tat {}.{}", cname.replace('/', "."), mname);
        }
    }
}

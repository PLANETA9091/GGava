//! `ggava` — the Java runtime launcher.
//!
//! Usage mirrors `java`:
//!   ggava [-cp / -classpath <path>] [-jar <jar>] <mainclass> [args...]
//!   ggava [-cp <path>] -jar <jar> [args...]

use ggava_runtime::{jar_main_class, run_main, Classpath, VmError};

fn usage() -> ! {
    eprintln!("Usage: ggava [options] <mainclass> [args...]");
    eprintln!("       ggava [options] -jar <jarfile> [args...]");
    eprintln!("Options: -cp / -classpath <dirs and jar files, ':'-separated>");
    std::process::exit(2);
}

/// jemalloc global allocator — see the note in Cargo.toml.
#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc(mimalloc::MiMalloc);

/// Allocation profiler: every 1GB of malloc'd bytes, print a backtrace of
/// the current allocation (the Rust-side live-set hog exposes its site).
/// GGAVA_ALLOC_TRACE=1 gates it.
struct CountingAlloc(mimalloc::MiMalloc);

unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let p = self.0.alloc(layout);
        mirror_alloc(layout.size() as i64);
        ggava_runtime::size_bucket_add(layout.size(), layout.size() as i64);
        if layout.size() >= (1 << 25) && std::env::var("GGAVA_HUGE_DBG").ok().as_deref() == Some("1") {
            eprintln!("[huge-alloc] {}MB:\n{}", layout.size() >> 20,
                std::backtrace::Backtrace::force_capture());
        }
        if ALLOC_TRACE_ON.load(std::sync::atomic::Ordering::Relaxed) {
            ALLOC_BYTES.fetch_add(layout.size() as u64, std::sync::atomic::Ordering::Relaxed);
            let gb = ALLOC_BYTES.load(std::sync::atomic::Ordering::Relaxed) / (1 << 30);
            if gb > LAST_GB.load(std::sync::atomic::Ordering::Relaxed) {
                LAST_GB.store(gb, std::sync::atomic::Ordering::Relaxed);
                eprintln!("[alloc-site] outstanding crossed {}GB:\n{}", gb,
                    std::backtrace::Backtrace::force_capture());
            }
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        mirror_alloc(-(layout.size() as i64));
        ggava_runtime::size_bucket_add(layout.size(), -(layout.size() as i64));
        ALLOC_BYTES.fetch_sub(layout.size() as u64, std::sync::atomic::Ordering::Relaxed);
        self.0.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        mirror_alloc(new_size as i64 - layout.size() as i64);
        ggava_runtime::size_bucket_add(layout.size(), -(layout.size() as i64));
        ggava_runtime::size_bucket_add(new_size, new_size as i64);
        if new_size >= (1 << 26) && layout.size() < new_size
            && std::env::var("GGAVA_HUGE_DBG").ok().as_deref() == Some("1")
        {
            // Every realloc into >=64MB territory (not just the first
            // crossing): the burst whale grows by continuation, so the
            // crossing-only print missed its owner.
            eprintln!("[huge-realloc] {}B -> {}MB:\n{}", layout.size(), new_size >> 20,
                std::backtrace::Backtrace::force_capture());
        }
        ALLOC_BYTES.fetch_add(new_size as u64, std::sync::atomic::Ordering::Relaxed);
        ALLOC_BYTES.fetch_sub(layout.size() as u64, std::sync::atomic::Ordering::Relaxed);
        self.0.realloc(ptr, layout, new_size)
    }
    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        let p = self.0.alloc_zeroed(layout);
        // Zeroed allocations (vec![0; N]) previously bypassed every
        // counter — ~1GB of the grind's shape-machinery words were
        // invisible to RT_ALLOC_BYTES and the size buckets.
        mirror_alloc(layout.size() as i64);
        ggava_runtime::size_bucket_add(layout.size(), layout.size() as i64);
        if layout.size() >= (1 << 25)
            && std::env::var("GGAVA_HUGE_DBG").ok().as_deref() == Some("1")
        {
            eprintln!("[huge-zeroed] {}MB:\n{}", layout.size() >> 20,
                std::backtrace::Backtrace::force_capture());
        }
        if ALLOC_TRACE_ON.load(std::sync::atomic::Ordering::Relaxed) {
            ALLOC_BYTES.fetch_add(layout.size() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        p
    }
}

static ALLOC_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_GB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ALLOC_TRACE_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Mirror outstanding bytes into the runtime static so the Vm::sid
// diagnostics can report live-allocation pressure next to RSS.
fn mirror_alloc(delta: i64) {
    use std::sync::atomic::Ordering;
    if delta >= 0 {
        ggava_runtime::RT_ALLOC_BYTES.fetch_add(delta as u64, Ordering::Relaxed);
    } else {
        ggava_runtime::RT_ALLOC_BYTES.fetch_sub((-delta) as u64, Ordering::Relaxed);
    }
}

/// mimalloc's segment collector: releases freed pages back to the OS.
/// The registry-grind phases allocate/free millions of transient buffers
/// through paths that never touch Vm::alloc (so the heap's own trim gate
/// never fires); without a periodic collect, the allocator retains every
/// freed segment and RSS tracked the churn high-water (+26MB/s), not the
/// ~900MB live set. malloc_trim covers any glibc arena remnants.
extern "C" {
    fn mi_collect(force: bool);
    fn malloc_trim(pad: usize) -> i32;
}

fn spawn_alloc_watchdog() {
    std::thread::Builder::new()
        .name("alloc-watchdog".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            unsafe {
                mi_collect(true);
                malloc_trim(0);
            }
        })
        .expect("watchdog spawn");
}

fn main() {
    spawn_alloc_watchdog();
    if std::env::var("GGAVA_ALLOC_TRACE").ok().as_deref() == Some("1") {
        ALLOC_TRACE_ON.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut classpath_spec = String::new();
    let mut jar: Option<String> = None;
    let mut main_class: Option<String> = None;
    let mut program_args: Vec<String> = Vec::new();
    // Java 25 mode: run against real java.base classfiles + native shell.
    let mut jdk_dir: Option<String> = None;

    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        if (a == "-cp" || a == "-classpath") && i + 1 < argv.len() {
            classpath_spec = argv[i + 1].clone();
            i += 2;
        } else if a == "--cp" && i + 1 < argv.len() {
            classpath_spec = argv[i + 1].clone();
            i += 2;
        } else if (a == "--jdk" || a == "-jdk") && i + 1 < argv.len() {
            jdk_dir = Some(argv[i + 1].clone());
            i += 2;
        } else if a == "-jar" && i + 1 < argv.len() {
            jar = Some(argv[i + 1].clone());
            i += 2;
        } else if a == "--version" || a == "-version" {
            println!("GGava 0.1.0 (Rust runtime)");
            std::process::exit(0);
        } else if !a.starts_with('-') {
            main_class = Some(a.clone());
            program_args = argv[i + 1..].to_vec();
            break;
        } else {
            eprintln!("ggava: unrecognized option {a}");
            usage();
        }
    }

    let main_class = match (jar, main_class) {
        (Some(path), _) => {
            if classpath_spec.is_empty() {
                classpath_spec = path.clone();
            } else {
                classpath_spec = format!("{}:{}", path, classpath_spec);
            }
            jar_main_class(&path).unwrap_or_else(|| {
                eprintln!("ggava: no main manifest attribute in {path}");
                std::process::exit(1);
            })
        }
        (None, Some(c)) => c.replace('.', "/"),
        (None, None) => usage(),
    };

    let cp = if classpath_spec.is_empty() {
        Classpath::empty()
    } else {
        match Classpath::from_string(&classpath_spec) {
            Ok(cp) => cp,
            Err(e) => {
                eprintln!("ggava: {e}");
                std::process::exit(1);
            }
        }
    };

    let _ = cp;
    let code = execute(&classpath_spec, &main_class, &program_args, jdk_dir.as_deref());
    std::process::exit(code);
}

/// Boots the VM (with the native java.* surface) and runs main().
fn execute(cp_spec: &str, main_class: &str, args: &[String], jdk_dir: Option<&str>) -> i32 {
    let result = boot_and_run(cp_spec, main_class, args, jdk_dir);
    match result {
        Ok(code) => code,
        Err(VmError::NoClassDefFound(name)) => {
            eprintln!(
                "Error: Could not find or load main class {}\nCaused by: java.lang.NoClassDefFoundError: {}",
                main_class.replace('/', "."),
                name.replace('/', ".")
            );
            1
        }
        Err(e) => {
            eprintln!("ggava: {e}");
            1
        }
    }
}

fn boot_and_run(spec: &str, main_class: &str, args: &[String], jdk_dir: Option<&str>) -> Result<i32, VmError> {
    // Deep interpreted recursion (MC's SecureRandom/provider/config chains)
    // blows the default 8MB main-thread stack with a silent SIGSEGV — run
    // the whole VM on a 1GB-stack worker thread instead.
    // GGAVA_BOOT_DBG=1 turns on the loud worker diagnostics (they must stay
    // OFF by default: stderr is byte-compared against HotSpot in batteries).
    let dbg = std::env::var("GGAVA_BOOT_DBG").ok().as_deref() == Some("1");
    let spec = spec.to_string();
    let main_class = main_class.to_string();
    let args = args.to_vec();
    let jdk_dir = jdk_dir.map(|s| s.to_string());
    let jd_for_closure = jdk_dir.clone();
    let spawned = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn({
            let spec = spec.clone();
            let main_class = main_class.clone();
            let args = args.clone();
            move || {
                if dbg {
                    eprintln!("[ggava] worker entered main={}", main_class);
                }
                let r = boot_and_run_inner(&spec, &main_class, &args, jd_for_closure.as_deref());
                if dbg {
                    eprintln!("[ggava] worker leaving: {:?}", r.as_ref().map(|c| c.to_string()).map_err(|e| e.to_string()));
                }
                r
            }
        });
    let h = match spawned {
        Ok(h) => h,
        Err(e) => {
            if dbg {
                eprintln!("[ggava] worker spawn FAILED: {e} — falling back to main thread");
            }
            return boot_and_run_inner(&spec, &main_class, &args, jdk_dir.as_deref());
        }
    };
    let r = h.join().unwrap_or_else(|panic| {
        if dbg {
            eprintln!("[ggava] worker PANICKED: {panic:?}");
        }
        Ok(1)
    });
    if dbg {
        eprintln!("[ggava] joined exit={:?}", r.as_ref().map_err(|e| e.to_string()));
    }
    r
}

fn boot_and_run_inner(spec: &str, main_class: &str, args: &[String], jdk_dir: Option<&str>) -> Result<i32, VmError> {
    let cp = if spec.is_empty() {
        Classpath::empty()
    } else {
        Classpath::from_string(spec)?
    };
    let mut vm = match jdk_dir {
        Some(dir) => ggava_stdlib::install_jdk25(cp, std::path::Path::new(dir))?,
        None => ggava_stdlib::install(cp)?,
    };
    run_main(&mut vm, main_class, args)
}

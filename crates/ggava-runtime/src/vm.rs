//! The GGava virtual machine: class loading/linking, resolution caches,
//! heap, output streams, and the entry points used by the CLI and tests.

use crate::classpath::{Classpath, CpEntry as CpEntryKind};
use crate::class::{Classes, InitState, MSlot, MethodKind, RuntimeClass, Sid, StaticSlot, SyntheticDef, ClassBody};
use crate::error::VmError;
use crate::heap::{utf16_to_utf8, Heap, Obj, NULL};
use crate::value::Ref;
use crate::interp;
use crate::throw::Throw;
use crate::value::{Descriptor, Value};
use ggava_classfile::{ClassFile, Code};
use std::collections::HashMap;
use std::rc::Rc;

/// String interner: maps names/descriptors to dense ids for fast table
/// lookups (vtable keys etc.).
pub struct Interner {
    map: HashMap<Rc<str>, Sid>,
    strings: Vec<Rc<str>>,
}

impl Interner {
    pub fn new() -> Interner {
        Interner { map: HashMap::new(), strings: Vec::new() }
    }

    pub fn intern(&mut self, s: &str) -> Sid {
        if let Some(&id) = self.map.get(s) {
            return id;
        }
        let rc: Rc<str> = Rc::from(s);
        let id = self.strings.len() as Sid;
        self.strings.push(rc.clone());
        self.map.insert(rc, id);
        id
    }

    pub fn lookup(&self, s: &str) -> Option<Sid> {
        self.map.get(s).copied()
    }

    pub fn get(&self, id: Sid) -> Rc<str> {
        self.strings[id as usize].clone()
    }

    pub fn get_ref(&self, id: Sid) -> &str {
        &self.strings[id as usize]
    }
}

pub struct Frame {
    /// Method slot (defining class).
    pub slot: MSlot,
    /// Quickened IR of the executing method.
    pub quick: Rc<crate::quick::QuickMethod>,
    /// Instruction index in the quickened stream.
    pub pc: usize,
    /// Original bytecode pc of the current instruction (exception ranges).
    pub ex_bc_pc: u16,
    pub stack: Vec<Value>,
    pub locals: Vec<Value>,
    /// SAM-adaptation boxing: when a lambda whose impl returns a primitive
    /// is invoked through an Object/boxed-returning SAM and the impl call
    /// did NOT inline, the return value is boxed here at frame-pop
    /// (0 = no boxing; otherwise the primitive desc char like b'I').
    pub ret_box: u8,
}

static ITABLE_PROBE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// FxHash-style multiply-xor hasher: the sid/vtable/fvi caches are hit
/// billions of times per boot (the voxel-shape registry loop alone makes
/// 2.15B sid calls), so SipHash's ~20ns per lookup is a measurable cost.
#[derive(Default, Clone, Copy)]
pub struct FxBuild;

pub struct FxHasher {
    hash: u64,
}

const FX_SEED: u64 = 0x517c_c1b7_2722_0a95;

impl FxHasher {
    #[inline(always)]
    fn mix(&mut self, v: u64) {
        self.hash = (self.hash ^ v).wrapping_mul(FX_SEED);
    }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.mix(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
}

impl std::hash::BuildHasher for FxBuild {
    type Hasher = FxHasher;
    fn build_hasher(&self) -> FxHasher {
        FxHasher { hash: 0 }
    }
}

pub type FxMap<K, V> = HashMap<K, V, FxBuild>;

/// Multiply-xor hash over string bytes (same constant as FxHasher) — used
/// by the sid fast table so a 2-8 char name costs a handful of multiplies.
#[inline]
pub fn fxhash_str(b: &[u8]) -> u64 {
    let mut h = 0u64;
    for &byte in b {
        h = (h.rotate_left(5) ^ byte as u64).wrapping_mul(FX_SEED);
    }
    h
}

pub struct Vm {
    pub classes: Classes,
    pub heap: Heap,
    pub intern: Interner,
    pub classpath: Classpath,
    pub init_states: Vec<InitState>,
    pub frames: Vec<Frame>,
    /// Interned Java strings (String.intern + ldc dedup), keyed by UTF-16.
    pub str_table: HashMap<Vec<u16>, Ref>,
    /// Command-line args for main(String[]).
    pub args: Vec<String>,
    /// max_frames cap → StackOverflowError beyond this.
    pub max_frames: usize,
    /// Side-store for interpreted field access on native-backed objects
    /// (e.g. Obj::HashMap standing in for ConcurrentHashMap): ref -> fields.
    pub native_fields: HashMap<u32, Vec<Value>>,
    // Side channel for catch-all synthetic dispatches (annotation proxy
    // accessors): the call site's method name/desc ids, set by the native
    // dispatcher right before invoking a Native MSlot, consumed via take().
    pub native_name_hint: Option<u32>,
    pub native_desc_hint: Option<u32>,
    /// Pending exit requested by System.exit.
    pub exit_code: Option<i32>,
    /// stdout buffer (flushed on newline + exit).
    pub out: Vec<u8>,
    /// When true (in-process test runs), output accumulates in `out`
    /// instead of being written to the real stdout.
    pub hold_output: bool,
    /// stderr buffer.
    pub err: Vec<u8>,
    /// Nano-time at VM start (for System.nanoTime monotonic base).
    pub start_time: std::time::Instant,
    /// Identity-hash salt per object (slab index → hash) — stable because
    /// objects never move.
    pub id_hashes: HashMap<Ref, i32>,
    /// java.lang.Class mirror objects per runtime class index.
    pub class_objs: HashMap<u32, Ref>,
    /// Integer.valueOf cache (-128..127) — Java-mandated identity boxes.
    pub int_cache: Vec<Ref>,
    /// Long.valueOf cache (-128..127).
    pub long_cache: Vec<Ref>,
    /// Character.valueOf cache (0..127).
    pub char_cache: Vec<Ref>,
    /// Static value of java.lang.System.out (set by stdlib install).
    pub stdout_ref: Ref,
    pub stderr_ref: Ref,
    /// Java 25 mode: directory of real classfiles (java.base) for lazy
    /// loading; None = synthetic-stdlib mode.
    pub jdk_dir: Option<std::path::PathBuf>,
    /// Native overrides for real classfiles:
    /// class name → ((method name, desc) → native kind).
    pub native_overrides:
        HashMap<String, HashMap<(String, String), MethodKind>>,
    /// STRONG native overrides: (class, name, desc) → native kind. Unlike
    /// native_overrides (consulted only on vtable miss), strong entries WIN
    /// over any classfile body — for methods whose interpreted body must
    /// never run under the cooperative VM (netty 4.2
    /// SingleThreadEventExecutor$5.run: its suspend-or-shutdown dance CASes
    /// state 4→ST_SHUTTING_DOWN after every batch pass, then the finally's
    /// confirmShutdown advances to ST_SHUTDOWN and offerTask rejects every
    /// later execute()).
    pub strong_overrides: HashMap<(String, String, String), MethodKind>,
    /// Fast pre-filter for strong_overrides: (name, desc) pairs — virtual
    /// dispatch walks the receiver's class chain only for these names, so
    /// hot-path methods pay nothing.
    pub strong_names: std::collections::HashSet<(String, String)>,
    /// Values backing IntStreams built by the jsonops_get_int_stream native;
    /// the IntPipeline.toArray/sum natives read them by receiver ref.
    /// Keyed by ref — entries may go stale after GC ref reuse (values are
    /// consumed immediately after decode, so staleness is harmless there).
    pub int_stream_vals: HashMap<Ref, Vec<i32>>,
    /// Which file descriptor each PrintStream instance writes to
    /// (1 = stdout, 2 = stderr); set by the java25 boot.
    pub print_streams: HashMap<Ref, u32>,
    /// java25 mode: the main thread instance (Thread.currentThread()).
    pub boot_thread: Ref,
    /// java25 mode: backing Random for Math.random().
    pub math_random_state: Ref,
    /// Total allocated objects (for the report's allocation-rate stats).
    pub alloc_count: u64,
    /// Mark-sweep GC trigger: run a collection every N allocations
    /// (GGAVA_GC_INTERVAL; 0 = never).
    pub gc_interval: u64,
    /// Recycled frames (avoids a Vec alloc per Java call in hot code).
    pub frame_pool: Vec<Frame>,
    /// One NativeIface instance per interface name.
    pub native_ifaces: HashMap<String, Ref>,
    /// java25 regex: compiled AST per real Pattern instance.
    pub regex_patterns: HashMap<Ref, crate::regex::Regex>,
    /// ThreadLocal values keyed by the TL ref (the side store must live on
    /// the Vm so the GC roots both the keys and the stored refs; a static
    /// map let the sweep collect stored NativeBuffer[] arrays mid-use).
    pub tl_side: HashMap<u64, Value>,
    /// MC ResourceKey intern map: (registryName, identifier) content → key
    /// obj. Skips guava's MapMaker churn in the bootstrap.
    pub rk_intern: HashMap<(String, String), u32>,
    pub rk_dbg_n: u32,
    /// Real String ctors compact ASCII to LATIN1: the per-string coder as
    /// written by the real constructor path (default 1 = UTF16).
    pub str_coders: HashMap<Ref, i32>,
    /// Some ctors write value before coder — defer the rebuild until both
    /// fields are seen.
    pub str_pending_value: HashMap<Ref, Vec<u8>>,
    /// Synthesized String.value byte arrays, cached per string. Every real
    /// bytecode getfield of `value` allocates otherwise — on long boots
    /// (registry/pack loading) that is millions of heap arrays with no GC
    /// to reclaim them. Invalidated by rebuild_str_units.
    pub str_value_cache: HashMap<Ref, Ref>,
    /// Declared runtime class for StrBuilder objects (StringBuffer vs
    /// StringBuilder — covariant overrides dispatch differently).
    pub strb_class: HashMap<Ref, u32>,
    /// Declared runtime class for native map objects (CHM vs HashMap).
    pub map_class: HashMap<Ref, u32>,
    /// Native primitive-stream state: stream object -> backing array ref.
    pub streams: HashMap<Ref, Ref>,
    /// Run-to-completion thread records: thread object -> (runnable, done).
    /// (runnable, started, done) per thread object.
    pub thread_recs: HashMap<Ref, (Ref, bool, bool)>,
    /// Thread records whose body is CURRENTLY on the interpreter stack (the
    /// drain executes bodies inline; a parked body must not be re-run from
    /// scratch by a nested drain — b176/177 double initServer came from
    /// exactly that re-entry).
    pub running_bodies: std::collections::HashSet<Ref>,
    /// The current thread object (created lazily for main).
    pub current_thread: Ref,
    /// CountDownLatch counters (the JDK keeps them in an inner AQS).
    pub latch_counts: HashMap<Ref, i64>,
    /// java25 regex: Matcher search position + last match groups.
    pub regex_mstate: HashMap<Ref, (usize, Vec<(usize, usize)>)>,
    /// Fast sid table: content hash -> interned Sid (verified on hit).
    /// Every interpreter dispatch resolves names through sid(); the
    /// interner's Rc-keyed SipHash table is too slow for 2B+ calls.
    pub sid_fast: FxMap<u64, Sid>,
    /// Resolved instance-field offsets: (receiver class, name, desc) ->
    /// offset into the fields vec. Offsets are fixed at class load, so a
    /// negative-free positive cache is always valid.
    pub fvi_cache: FxMap<(u32, Sid, Sid), u32>,
    /// Resolved virtual-dispatch slots: (receiver class, name, desc) ->
    /// MSlot. vtable/itable resolution is deterministic per class, so the
    /// cache is always valid.
    pub vcall_cache: FxMap<(u32, Sid, Sid), MSlot>,
    /// Per-method unbox plans (interp::UnboxPlan): one entry per method
    /// that an interpreted call ever reaches — kills the per-call
    /// Descriptor::parse + args-vec clone in unbox_prim_args.
    pub unbox_cache: HashMap<(u32, u32), std::rc::Rc<crate::interp::UnboxPlan>>,
    /// Is this class one of the 8 primitive box classes? Cached per class
    /// index (the unbox path consulted it per boxed arg with a String
    /// alloc per check).
    pub box_classes: HashMap<u32, bool>,
    /// Rooted dispatch arguments for the duration of a native call —
    /// makes the GC trigger at native entry as safe as the between-
    /// instructions trigger (the interpreter pops args off the frame
    /// stack into temporaries before a native runs; without this rooting
    /// a GC at native entry could sweep an old arg object).
    pub dispatch_args: Vec<Value>,
    /// Extra GC roots maintained by stdlib side-stores that hold heap refs
    /// outside any interpreted structure (native-backed queues etc.). The
    /// mark phase seeds from this; the stores keep it in sync.
    pub extra_gc_roots: Vec<Value>,
    /// Watchpoint counter: putfield stores of empty strings.
    pub pf_empty_count: u32,
    /// Refs held only in Rust locals across allocation-performing calls
    /// (e.g. the partially-built Gson element graph during a JSON parse).
    /// The mark phase seeds from this; entries are popped when the object
    /// is stored into its parent or the scope ends.
    pub rust_roots: Vec<Ref>,
}

impl Vm {
    pub fn new(classpath: Classpath) -> Result<Vm, VmError> {
        let mut vm = Vm {
            classes: Classes::new(),
            heap: Heap::new(),
            intern: Interner::new(),
            classpath,
            init_states: Vec::new(),
            frames: Vec::new(),
            str_table: HashMap::new(),
            args: Vec::new(),
            max_frames: 32768,
            native_name_hint: None,
            native_desc_hint: None,
            native_fields: HashMap::new(),
            exit_code: None,
            out: Vec::with_capacity(8192),
            hold_output: false,
            err: Vec::with_capacity(1024),
            start_time: std::time::Instant::now(),
            id_hashes: HashMap::new(),
            class_objs: HashMap::new(),
            int_cache: vec![0; 256],
            long_cache: vec![0; 256],
            char_cache: vec![0; 128],
            stdout_ref: NULL,
            stderr_ref: NULL,
            jdk_dir: None,
            native_overrides: HashMap::new(),
            strong_overrides: HashMap::new(),
            strong_names: std::collections::HashSet::new(),
            int_stream_vals: HashMap::new(),
            print_streams: HashMap::new(),
            boot_thread: NULL,
            math_random_state: NULL,
            alloc_count: 0,
            gc_interval: std::env::var("GGAVA_GC_INTERVAL")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(4_000_000),
            frame_pool: Vec::with_capacity(64),
            native_ifaces: HashMap::new(),
            regex_patterns: HashMap::new(),
            tl_side: HashMap::new(),
            rk_intern: HashMap::new(),
            rk_dbg_n: 0,
            str_coders: HashMap::new(),
            str_pending_value: HashMap::new(),
            str_value_cache: HashMap::new(),
            strb_class: HashMap::new(),
            map_class: HashMap::new(),
            streams: HashMap::new(),
            thread_recs: HashMap::new(),
            running_bodies: std::collections::HashSet::new(),
            current_thread: 0,
            latch_counts: HashMap::new(),
            regex_mstate: HashMap::new(),
            sid_fast: HashMap::with_hasher(FxBuild),
            fvi_cache: HashMap::with_hasher(FxBuild),
            vcall_cache: HashMap::with_hasher(FxBuild),
            unbox_cache: HashMap::new(),
            box_classes: HashMap::new(),
            dispatch_args: Vec::with_capacity(16),
            extra_gc_roots: Vec::with_capacity(16),
            rust_roots: Vec::with_capacity(32),
            pf_empty_count: 0,
        };
        // Pre-intern the always-present names.
        vm.intern.intern("java/lang/Object");
        Ok(vm)
    }

    // ---------- heap census ----------

    /// One-shot heap census (GGAVA_HEAP_CENSUS): per-class whales, per-variant
    /// totals, storm-chain referrers/roots — all restricted to LIVE slots
    /// (the heap free list is subtracted, since freed slots keep stale Obj
    /// content until reused and would otherwise inflate every number).
    pub fn heap_census(&self) {
        let free_set: std::collections::HashSet<u32> =
            self.heap.free.iter().copied().collect();
        let mut per_class: std::collections::HashMap<u32, (u64, u64)> =
            std::collections::HashMap::new();
        let (mut inst_n, mut inst_bytes) = (0u64, 0u64);
        let (mut str_n, mut str_bytes) = (0u64, 0u64);
        let (mut al_n, mut al_bytes) = (0u64, 0u64);
        let (mut ra_n, mut ra_bytes) = (0u64, 0u64);
        let (mut hm_n, mut hm_entries) = (0u64, 0u64);
        let mut prim_bytes = [0u64; 8];
        let mut prim_n = [0u64; 8];
        let mut other_n = 0u64;
        let mut dead_n = 0u64;
        let vsz = std::mem::size_of::<Value>() as u64;
        // Storm-class set for the referrer/root scans.
        let mut fae_set: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let mut referrers: std::collections::HashMap<String, u64> =
            std::collections::HashMap::new();
        let mut held = 0u64;
        #[allow(clippy::too_many_arguments)]
        let count_slot = |slot: &Obj,
                          fae_set: &mut std::collections::HashSet<u32>,
                          referrers: &mut std::collections::HashMap<String, u64>,
                          held: &mut u64,
                          per_class: &mut std::collections::HashMap<u32, (u64, u64)>,
                          inst_n: &mut u64,
                          inst_bytes: &mut u64,
                          str_n: &mut u64,
                          str_bytes: &mut u64,
                          al_n: &mut u64,
                          al_bytes: &mut u64,
                          ra_n: &mut u64,
                          ra_bytes: &mut u64,
                          hm_n: &mut u64,
                          hm_entries: &mut u64,
                          prim_n: &mut [u64; 8],
                          prim_bytes: &mut [u64; 8],
                          other_n: &mut u64,
                          vsz: u64,
                          self_v: &Self| {
            let mut storm_refs = 0u64;
            let mut kind = &"";
            match slot {
                Obj::Instance { class, fields, .. } => {
                    let e = per_class.entry(*class).or_insert((0, 0));
                    e.0 += 1;
                    e.1 += fields.capacity() as u64 * vsz + 24;
                    *inst_n += 1;
                    *inst_bytes += fields.capacity() as u64 * vsz + 24;
                    let n: &str = self_v.classes.get(*class).name.as_ref();
                    if n == "sun/nio/fs/UnixException"
                        || n == "java/nio/file/FileAlreadyExistsException"
                    {
                        fae_set.insert(*class);
                    }
                    for f in fields.iter() {
                        if let Value::Ref(r) = f {
                            if *r != 0 {
                                if let Some(Obj::Instance { class: rc, .. }) =
                                    self_v.heap.get(*r)
                                {
                                    if fae_set.contains(rc) {
                                        storm_refs += 1;
                                    }
                                }
                            }
                        }
                    }
                    if storm_refs > 0 {
                        *referrers
                            .entry(format!("inst:{}", self_v.classes.get(*class).name))
                            .or_insert(0) += storm_refs;
                        *held += storm_refs;
                    }
                }
                Obj::Str(u) | Obj::StrBuilder(u) => {
                    *str_n += 1;
                    *str_bytes += u.capacity() as u64 * 2 + 24;
                    kind = &"str";
                }
                Obj::ArrayList { elems } => {
                    *al_n += 1;
                    *al_bytes += elems.capacity() as u64 * vsz + 24;
                    for f in elems.iter() {
                        if *f != 0 {
                            if let Some(Obj::Instance { class: rc, .. }) = self_v.heap.get(*f) {
                                if fae_set.contains(rc) {
                                    storm_refs += 1;
                                }
                            }
                        }
                    }
                    if storm_refs > 0 {
                        *referrers.entry("arraylist".to_string()).or_insert(0) += storm_refs;
                        *held += storm_refs;
                    }
                }
                Obj::RefArray { elems, .. } => {
                    *ra_n += 1;
                    *ra_bytes += elems.capacity() as u64 * 4 + 24;
                    for f in elems.iter() {
                        if *f != 0 {
                            if let Some(Obj::Instance { class: rc, .. }) = self_v.heap.get(*f) {
                                if fae_set.contains(rc) {
                                    storm_refs += 1;
                                }
                            }
                        }
                    }
                    if storm_refs > 0 {
                        *referrers.entry("refarray".to_string()).or_insert(0) += storm_refs;
                        *held += storm_refs;
                    }
                }
                Obj::HashMap { entries, .. } => {
                    *hm_n += 1;
                    *hm_entries += entries.len() as u64;
                    for e in entries.iter() {
                        for r in [e.key, e.val] {
                            if r != 0 {
                                if let Some(Obj::Instance { class: rc, .. }) = self_v.heap.get(r) {
                                    if fae_set.contains(rc) {
                                        storm_refs += 1;
                                    }
                                }
                            }
                        }
                    }
                    if storm_refs > 0 {
                        *referrers.entry("hashmap".to_string()).or_insert(0) += storm_refs;
                        *held += storm_refs;
                    }
                }
                Obj::BoolArray(a) => { prim_n[0] += 1; prim_bytes[0] += a.capacity() as u64 + 24; }
                Obj::ByteArray(a) => { prim_n[1] += 1; prim_bytes[1] += a.capacity() as u64 + 24; }
                Obj::ShortArray(a) => { prim_n[2] += 1; prim_bytes[2] += a.capacity() as u64 * 2 + 24; }
                Obj::CharArray(a) => { prim_n[3] += 1; prim_bytes[3] += a.capacity() as u64 * 2 + 24; }
                Obj::IntArray(a) => { prim_n[4] += 1; prim_bytes[4] += a.capacity() as u64 * 4 + 24; }
                Obj::LongArray(a) => { prim_n[5] += 1; prim_bytes[5] += a.capacity() as u64 * 8 + 24; }
                Obj::FloatArray(a) => { prim_n[6] += 1; prim_bytes[6] += a.capacity() as u64 * 4 + 24; }
                Obj::DoubleArray(a) => { prim_n[7] += 1; prim_bytes[7] += a.capacity() as u64 * 8 + 24; }
                _ => { *other_n += 1; kind = &"other";
                    // iterator order arrays + lambda captures can also hold
                    // storm refs; probe conservatively.
                    let probe: Vec<u32> = match slot {
                        Obj::HashMapItr { order, .. } | Obj::MapSpliterator { order, .. } => {
                            order.clone()
                        }
                        // Lambdas capture primitives too (Int/Long/Float/
                        // Double); keep only the ref captures. (b90/b93/b94
                        // died here: as_ref() on an Int(6) capture.)
                        Obj::Lambda { captured, .. } => {
                            captured
                                .iter()
                                .filter_map(|v| match v {
                                    Value::Ref(r) if *r != 0 => Some(*r),
                                    _ => None,
                                })
                                .collect()
                        }
                        _ => Vec::new(),
                    };
                    for r in &probe {
                        if *r != 0 {
                            if let Some(Obj::Instance { class: rc, .. }) = self_v.heap.get(*r) {
                                if fae_set.contains(rc) {
                                    storm_refs += 1;
                                }
                            }
                        }
                    }
                    if storm_refs > 0 {
                        *referrers.entry(format!("other:{}", kind)).or_insert(0) += storm_refs;
                        *held += storm_refs;
                    }
                }
            }
        }
        ;
        for (idx, slot) in self.heap.slab.iter().enumerate() {
            let Some(block) = slot else { continue };
            if free_set.contains(&(idx as u32)) {
                dead_n += 1;
                continue;
            }
            count_slot(
                block.as_ref(),
                &mut fae_set,
                &mut referrers,
                &mut held,
                &mut per_class,
                &mut inst_n,
                &mut inst_bytes,
                &mut str_n,
                &mut str_bytes,
                &mut al_n,
                &mut al_bytes,
                &mut ra_n,
                &mut ra_bytes,
                &mut hm_n,
                &mut hm_entries,
                &mut prim_n,
                &mut prim_bytes,
                &mut other_n,
                vsz,
                self,
            );
        }
        eprintln!("[census] Value=16B live_slots={} free_slots={} (dead skipped) inst={} {:.1}MB str={} {:.1}MB al={} {:.1}MB refarr={} {:.1}MB hm={} entries={} other={}",
            self.heap.slab.len() - dead_n as usize, dead_n,
            inst_n, inst_bytes as f64 / 1048576.0,
            str_n, str_bytes as f64 / 1048576.0,
            al_n, al_bytes as f64 / 1048576.0,
            ra_n, ra_bytes as f64 / 1048576.0,
            hm_n, hm_entries, other_n);
        let pl = ["bool", "byte", "short", "char", "int", "long", "float", "double"];
        for i in 0..8 {
            if prim_n[i] > 0 {
                eprintln!("[census-arr] {} n={} {:.1}MB", pl[i], prim_n[i], prim_bytes[i] as f64 / 1048576.0);
            }
        }
        let mut rows: Vec<(u64, u64, String)> = per_class
            .iter()
            .map(|(&ci, &(n, b))| (b, n, self.classes.get(ci).name.to_string()))
            .collect();
        rows.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        eprintln!("[census-top-bytes]");
        for r in rows.iter().take(16) {
            eprintln!("  {:>9.1}MB n={:<9} {}", r.0 as f64 / 1048576.0, r.1, r.2);
        }
        rows.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        eprintln!("[census-top-count]");
        for r in rows.iter().take(16) {
            eprintln!("  n={:<9} {:.1}MB {}", r.1, r.0 as f64 / 1048576.0, r.2);
        }
        if !fae_set.is_empty() {
            eprintln!("[census-fae] total-in-containers={} referrers:", held);
            let mut rr: Vec<(u64, &String)> = referrers.iter().map(|(k, v)| (*v, k)).collect();
            rr.sort_unstable_by(|a, b| b.0.cmp(&a.0));
            for (v, k) in rr.iter().take(10) {
                eprintln!("  refs={:<8} {}", v, k);
            }
            for c in self.classes.list.iter() {
                for (si, s) in c.statics.iter().enumerate() {
                    if let Value::Ref(r) = s.value {
                        if r != 0 {
                            if let Some(Obj::Instance { class: rc, .. }) = self.heap.get(r) {
                                if fae_set.contains(rc) {
                                    eprintln!("[census-fae-root] STATIC {}.static[{}]", c.name, si);
                                }
                            }
                        }
                    }
                }
            }
            for (fi, f) in self.frames.iter().enumerate() {
                for (li, v) in f.stack.iter().enumerate() {
                    if let Value::Ref(r) = v {
                        if *r != 0 {
                            if let Some(Obj::Instance { class: rc, .. }) = self.heap.get(*r) {
                                if fae_set.contains(rc) {
                                    let cls = self.classes.get(f.slot.class_idx).name.clone();
                                    eprintln!("[census-fae-root] FRAME[{}] {}.stack[{}]", fi, cls, li);
                                }
                            }
                        }
                    }
                }
            }
            for (ri, r) in self.rust_roots.iter().enumerate() {
                if let Some(Obj::Instance { class: rc, .. }) = self.heap.get(*r) {
                    if fae_set.contains(rc) {
                        eprintln!("[census-fae-root] RUST_ROOT[{}]", ri);
                    }
                }
            }
            // Age histogram for the storm set: everything within the 2M-alloc
            // pin window = churn from an ongoing burst (innocent); a spread
            // across old ages = a rooted leak (census v3 names the table).
            let now = self.heap.alloc_total;
            let mut age_b = [0u64; 8]; // <2M, <4M, <8M, <16M, <32M, <64M, <128M, older
            for (idx, slot) in self.heap.slab.iter().enumerate() {
                let Some(o) = slot.as_deref() else { continue };
                if let Obj::Instance { class, .. } = o {
                    if fae_set.contains(class) {
                        let age = now.saturating_sub(self.heap.seqs[idx]);
                        let b = match age {
                            0..=2_097_151 => 0,
                            _ if age < 4_194_304 => 1,
                            _ if age < 8_388_608 => 2,
                            _ if age < 16_777_216 => 3,
                            _ if age < 33_554_432 => 4,
                            _ if age < 67_108_864 => 5,
                            _ if age < 134_217_728 => 6,
                            _ => 7,
                        };
                        age_b[b] += 1;
                    }
                }
            }
            eprintln!(
                "[census-fae-age] <2M={} <4M={} <8M={} <16M={} <32M={} <64M={} <128M={} old={}",
                age_b[0], age_b[1], age_b[2], age_b[3], age_b[4], age_b[5], age_b[6], age_b[7]
            );
        }
    }

    // ---------- interning ----------

    pub fn sid(&mut self, s: &str) -> Sid {
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NSID: AtomicU64 = AtomicU64::new(0);
            let n = NSID.fetch_add(1, Ordering::Relaxed) + 1;
            // Heap-scan diagnostics: the full slab census costs seconds; run it
            // only under GGAVA_SID_TRACE, else just count.
            if n % 500_000_000 == 0 {
                if std::env::var("GGAVA_SID_TRACE").ok().as_deref() != Some("1") {
                    eprintln!("[sid] n={}", n);
                } else {
                let rss = std::fs::read_to_string("/proc/self/status")
                    .ok()
                    .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.split_whitespace().nth(1).unwrap_or("?").to_string()))
                    .unwrap_or_default();
                let outstanding = crate::RT_ALLOC_BYTES.load(std::sync::atomic::Ordering::Relaxed);
                // Sum the runtime-side categories so the whale is named:
                // instance field buffers, array payloads, IR + classfile
                // bodies (fresh, not the stale GC-time values), out/err.
                let (mut inst_buf, mut arr_buf, mut ir_sum, mut body_sum, mut caches_sum) =
                    (0u64, 0u64, 0u64, 0u64, 0u64);
                let mut variant_counts = [0u64; 11];
                for slot in self.heap.slab.iter().flatten().map(|b| &**b) {
                    match slot {
                        Obj::Instance { fields, .. } => inst_buf += fields.capacity() as u64 * std::mem::size_of::<Value>() as u64,
                        Obj::RefArray { elems, comp } => arr_buf += (elems.capacity() * 4 + comp.capacity()) as u64,
                        Obj::Str(u) | Obj::StrBuilder(u) => arr_buf += u.capacity() as u64 * 2,
                        Obj::ArrayList { elems } => arr_buf += elems.capacity() as u64 * 4,
                        Obj::IntArray(a) => arr_buf += a.capacity() as u64 * 4,
                        Obj::LongArray(a) => arr_buf += a.capacity() as u64 * 8,
                        Obj::BoolArray(a) => arr_buf += a.capacity() as u64,
                        Obj::ByteArray(a) => arr_buf += a.capacity() as u64,
                        Obj::ShortArray(a) => arr_buf += a.capacity() as u64 * 2,
                        Obj::CharArray(a) => arr_buf += a.capacity() as u64 * 2,
                        Obj::FloatArray(a) => arr_buf += a.capacity() as u64 * 4,
                        Obj::DoubleArray(a) => arr_buf += a.capacity() as u64 * 8,
                        Obj::HashMap { entries, buckets, ins_order, .. } => {
                            arr_buf += (entries.capacity() * std::mem::size_of::<crate::heap::HashEntry>()
                                + buckets.capacity() * 4 + ins_order.capacity() * 4) as u64
                        }
                        Obj::HashMapItr { order, .. } | Obj::MapSpliterator { order, .. } => arr_buf += order.capacity() as u64 * 4,
                        Obj::Lambda { captured, impl_slot, ifname, .. } => {
                            arr_buf += captured.capacity() as u64 * std::mem::size_of::<Value>() as u64
                                + std::mem::size_of::<crate::class::MSlot>() as u64
                                + ifname.len() as u64;
                        }
                        Obj::RecordMethod { comps, .. } => arr_buf += comps.capacity() as u64 * 8,
                        other => {
                            // Per-variant census: instances/arrays are summed
                            // above; everything else counted by kind.
                            let k = match other {
                                Obj::Instance { .. } => 0,
                                Obj::Str(_) | Obj::StrBuilder(_) => 1,
                                Obj::HashMap { .. } => 2,
                                Obj::ArrayList { .. } => 3,
                                Obj::Lambda { .. } => 4,
                                Obj::RefArray { .. } | Obj::BoolArray(_) | Obj::ByteArray(_)
                                | Obj::ShortArray(_) | Obj::CharArray(_) | Obj::IntArray(_)
                                | Obj::LongArray(_) | Obj::FloatArray(_) | Obj::DoubleArray(_) => 5,
                                Obj::HashMapItr { .. } | Obj::ListItr { .. } | Obj::ListSpliterator { .. }
                                | Obj::MapSpliterator { .. } => 6,
                                Obj::Comparator { .. } => 7,
                                _ => 8,
                            };
                            variant_counts[k] += 1;
                        }
                    }
                    let k = match slot {
                        Obj::Instance { .. } => 0,
                        Obj::Lambda { .. } => 1,
                        Obj::Str(_) => 2,
                        Obj::HashMap { .. } => 3,
                        Obj::ArrayList { .. } => 4,
                        Obj::Class(_) => 5,
                        _ => 6,
                    };
                    variant_counts[k] += 1;
                }
                eprintln!("[sid-var] inst={} lambda={} str={} hashmap={} arraylist={} class={} other={} (detailed by inner arm: {:?})",
                    variant_counts[0], variant_counts[1], variant_counts[2], variant_counts[3],
                    variant_counts[4], variant_counts[5], variant_counts[6], variant_counts);
                for c in self.classes.list.iter() {
                    // Deep classfile content: the constant pool's boxed
                    // entries (Rc<str> names, descs, attributes) are the
                    // metaspace analogue — measure them, not just the shell.
                    if let crate::class::ClassBody::Java(cf) = &c.body {
                        body_sum += cf.cp.deep_bytes() as u64
                            + c.methods.capacity() as u64 * std::mem::size_of::<crate::class::MSlot>() as u64
                            + (c.vtable.capacity() + c.itable.capacity() + c.method_index.capacity()
                                + c.inst_idx.capacity() + c.static_idx.capacity() + c.smap.capacity()
                                + c.ifaces_all.capacity()) as u64 * 48;
                    }
                    for m in c.quick.iter().flatten() {
                        ir_sum += (m.insns.capacity() * std::mem::size_of::<crate::quick::Insn>()
                            + m.consts.capacity() * 16
                            + m.caches.borrow().capacity() * std::mem::size_of::<crate::quick::Cache>()
                            + m.bc_to_insn.capacity() * 4) as u64;
                    }
                }
                eprintln!("[sid] n={} interned={} rss_kb={} out_mb={} inst_buf_mb={} arr_buf_mb={} ir_mb={} cp_mb={} slab_len={} slab_cap={} live={} free={} fpending={} pools_mb={} marks_len={} seqs_cap={} regex_pat={}",
                    n, self.intern.strings.len(), rss, outstanding >> 20,
                    inst_buf >> 20, arr_buf >> 20, ir_sum >> 20, body_sum >> 20,
                    self.heap.slab.len(), self.heap.slab.capacity(), self.heap.live,
                    self.heap.free.len(), self.heap.free_pending.len(),
                    self.heap.pooled_bytes() >> 20, self.heap.marks.capacity(),
                    self.heap.seqs.capacity(), self.regex_patterns.len());
                let cm = crate::interp::CUR_METHOD.with(|c| c.get());
                let cmn = if (cm.0 as usize) < self.classes.list.len()
                    && (cm.1 as usize) < self.classes.get(cm.0).methods.len()
                {
                    let m = &self.classes.get(cm.0).methods[cm.1 as usize];
                    format!(
                        "{}::{} qpc={}",
                        self.classes.get(cm.0).name,
                        self.name_int(m.name_id),
                        cm.2
                    )
                } else {
                    "?".to_string()
                };
                eprintln!("[sid-cur] {}", cmn);
                let sb = crate::size_buckets_snapshot();
                let labels: [(usize, &str); 10] = [(6, "<64B"), (8, "<256B"), (10, "<1K"), (12, "<4K"), (14, "<16K"), (16, "<64K"), (18, "<256K"), (20, "<1M"), (24, "<16M"), (31, "huge")];
                let mut parts = Vec::new();
                let mut prev = 0;
                for (idx, name) in labels.iter() {
                    let mut sum = 0u64;
                    for b in prev..=*idx { sum += sb[b]; }
                    if sum > (1 << 20) { parts.push(format!("{}:{}MB", name, sum >> 20)); }
                    prev = *idx + 1;
                }
                eprintln!("[sid-sz] {}", parts.join(" "));
                eprintln!("[sid-bt] {}", std::backtrace::Backtrace::force_capture());
                }
            }
        }
        self.sid_inner(s)
    }

    fn sid_inner(&mut self, s: &str) -> Sid {
        // Fast table: one multiply-xor hash over the bytes, verify the
        // interned content on hit (64-bit collisions are handled by the
        // fall-through — the slow path is still correct).
        let h = fxhash_str(s.as_bytes());
        if let Some(&id) = self.sid_fast.get(&h) {
            if &*self.intern.get(id) == s {
                return id;
            }
        }
        let id = self.intern.intern(s);
        self.sid_fast.insert(h, id);
        id
    }

    /// Sid lookup for `&'static str` names (literals in the natives).
    /// Pointer-keyed memo: a 'static literal's address is stable for the
    /// whole process, so (ptr,len) uniquely identifies the content and the
    /// hash+probe of sid_inner can be skipped. Sound ONLY for 'static —
    /// heap strings can reuse freed buffers. The hot native dispatch paths
    /// (call_virtual_general, field-key builders) route through here.
    pub fn sid_static(&mut self, s: &'static str) -> Sid {
        thread_local! {
            static SID_MEMO: std::cell::RefCell<[(usize, u32, u32); 16]> =
                const { std::cell::RefCell::new([(0, 0, 0); 16]) };
        }
        if s.len() >= 96 {
            return self.sid_inner(s);
        }
        let sp = s.as_ptr() as usize;
        let sl = s.len() as u32;
        let slot = sp.wrapping_mul(0x9E3779B97F4A7C15usize) % 16;
        let (hit, sid) = SID_MEMO.with(|m| {
            let m = m.borrow();
            let e = m[slot];
            (e.0 == sp && e.1 == sl, e.2)
        });
        if hit {
            return sid;
        }
        let id = self.sid_inner(s);
        SID_MEMO.with(|m| m.borrow_mut()[slot] = (sp, sl, id));
        id
    }

    pub fn name(&self, id: Sid) -> Rc<str> {
        self.intern.get(id)
    }

    // ---------- heap helpers ----------

    pub fn alloc(&mut self, obj: Obj) -> Ref {
        self.alloc_count += 1;
        self.heap.alloc(obj)
    }

    /// Creates a Java String object (not interned).
    pub fn jstring(&mut self, utf16: Vec<u16>) -> Ref {
        self.alloc(Obj::Str(utf16))
    }

    pub fn jstring_utf8(&mut self, s: &str) -> Ref {
        self.jstring(s.encode_utf16().collect())
    }

    /// Interned Java String (ldc + String.intern).
    pub fn intern_string(&mut self, utf16: Vec<u16>) -> Ref {
        if let Some(&r) = self.str_table.get(&utf16) {
            // Defensive: the mark phase pins interned strings, so a live
            // entry is always valid — but if a slot ever dies (a bug or a
            // future change), re-create instead of handing out a stale ref
            // (stale interning refs read as empty/garbage strings: the
            // registry load's "axevanilla" keys).
            if self.heap.slab.get(r as usize).map(|s| s.is_some()) == Some(true) {
                return r;
            }
            self.str_table.remove(&utf16);
        }
        let r = self.jstring(utf16.clone());
        self.str_table.insert(utf16, r);
        r
    }

    /// String content of a heap ref (must be Obj::Str).
    pub fn str_units(&self, r: Ref) -> &[u16] {
        match self.heap.as_string(r) {
            Some(u) => u,
            None => panic!(
                "str_units on non-String ref r={} obj={:?}\n{}",
                r,
                self.heap.get(r).map(|o| std::mem::discriminant(o)),
                std::backtrace::Backtrace::force_capture()
            ),
        }
    }

    pub fn str_to_string(&self, r: Ref) -> String {
        String::from_utf16_lossy(self.str_units(r))
    }

    pub fn write_out(&mut self, units: &[u16]) {
        self.out.extend_from_slice(&utf16_to_utf8(units));
        if let Some(&b'\n') = self.out.last() {
            self.flush_out();
        }
    }

    pub fn flush_out(&mut self) {
        use std::io::Write;
        if self.hold_output {
            return; // in-process runs keep the buffer for the caller to read
        }
        if !self.out.is_empty() {
            let mut so = std::io::stdout();
            let _ = so.write_all(&self.out);
            let _ = so.flush();
            self.out.clear();
        }
    }

    pub fn write_err(&mut self, units: &[u16]) {
        self.err.extend_from_slice(&utf16_to_utf8(units));
        if let Some(&b'\n') = self.err.last() {
            self.flush_err();
        }
    }

    pub fn flush_err(&mut self) {
        use std::io::Write;
        if self.hold_output {
            return;
        }
        if !self.err.is_empty() {
            let mut se = std::io::stderr();
            let _ = se.write_all(&self.err);
            let _ = se.flush();
            self.err.clear();
        }
    }

    /// java.lang.Class mirror for a runtime class (created once).
    pub fn class_object(&mut self, class_idx: u32) -> Ref {
        if let Some(&r) = self.class_objs.get(&class_idx) {
            return r;
        }
        let r = self.alloc(Obj::Class(class_idx));
        self.class_objs.insert(class_idx, r);
        r
    }

    /// Java's identity hashCode: stable per object for the process.
    pub fn identity_hash(&mut self, r: Ref) -> i32 {
        if r == NULL {
            return 0;
        }
        if let Some(&h) = self.id_hashes.get(&r) {
            return h;
        }
        // Deterministic pseudo-random from slab slot: stable (objects never
        // move), well-distributed enough for HashMap bucketing.
        let mut x = (r as u64).wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(0xA0761D6478BD642F);
        x ^= x >> 29;
        x = x.wrapping_mul(0xBF58476D1CE4E5B9);
        x ^= x >> 32;
        let h = (x & 0x7FFF_FFFF) as i32;
        self.id_hashes.insert(r, h);
        h
    }

    // ---------- class loading ----------

    /// Resolves a class by internal name, loading + linking if needed.
    /// Does NOT run `<clinit>` (see `ensure_init`).
    pub fn resolve_class(&mut self, name: &str) -> Result<u32, VmError> {
        if name.starts_with("ggava/") && std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
            eprintln!("[dbg] resolve_class({name})\n{}", std::backtrace::Backtrace::force_capture());
        }
        if let Some(idx) = self.classes.find(name) {
            return Ok(idx);
        }
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NCL: AtomicU64 = AtomicU64::new(0);
            let n = NCL.fetch_add(1, Ordering::Relaxed) + 1;
            if n % 500 == 0
                && std::env::var("GGAVA_CLSTAT").ok().as_deref() == Some("1")
            {
                let rss = std::fs::read_to_string("/proc/self/status")
                    .ok()
                    .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.split_whitespace().nth(1).unwrap_or("?").to_string()))
                    .unwrap_or_default();
                eprintln!("[clsload] n={} newest={} rss_kb={}", n, name, rss);
            }
        }
        // Array pseudo-class?
        if name.starts_with('[') {
            return self.define_array_class(name.to_string());
        }
        // Primitive pseudo-classes (int.class, Integer.TYPE, condy
        // primitiveClass): minimal synthetic markers.
        if matches!(
            name,
            "int" | "long" | "double" | "float" | "boolean" | "char" | "byte" | "short" | "void"
        ) {
            return self.define_primitive_class(name.to_string());
        }
        // Primitive class literals compile to CONSTANT_Class with the single
        // letter (short.class → "S"); materialize the TYPE mirror.
        if matches!(name, "Z" | "B" | "C" | "S" | "I" | "J" | "F" | "D" | "V") {
            return self.define_primitive_class(name.to_string());
        }
        // Regular class: application classpath first, then the real JDK
        // classfile directory (java25 mode).
        let bytes = self
            .classpath
            .load(name)
            .or_else(|| {
                self.jdk_dir
                    .as_ref()
                    .and_then(|d| std::fs::read(d.join(format!("{name}.class"))).ok())
            })
            .ok_or_else(|| VmError::NoClassDefFound(name.to_string()))?;
        let cf = ggava_classfile::parse(&bytes)?;
        self.define_java_class(cf)
    }

    fn define_primitive_class(&mut self, name: String) -> Result<u32, VmError> {
        let cls = RuntimeClass {
            name: Rc::from(name.as_str()),
            name_id: self.intern.intern(&name),
            super_name: None,
            super_idx: None,
            iface_names: Vec::new(),
            iface_idx: Vec::new(),
            access: ggava_classfile::acc::PUBLIC
                | ggava_classfile::acc::FINAL
                | ggava_classfile::acc::ABSTRACT,
            body: ClassBody::Synthetic,
            methods: Vec::new(),
            quick: Vec::new(),
            method_index: HashMap::new(),
            vtable: HashMap::new(),
            smap: HashMap::new(),
            itable: HashMap::new(),
            ifaces_all: Vec::new(),
            statics: Vec::new(),
            static_idx: HashMap::new(),
            inst_layout: Vec::new(),
            inst_idx: HashMap::new(),
        };
        let idx = self.classes.insert(cls);
        self.init_states.push(InitState::NotInit);
        Ok(idx)
    }

    fn define_array_class(&mut self, name: String) -> Result<u32, VmError> {
        // Component is everything after the first '['.
        let comp = name[1..].to_string();
        let mut cls = RuntimeClass {
            name: Rc::from(name.as_str()),
            name_id: self.intern.intern(&name),
            super_name: Some(Rc::from("java/lang/Object")),
            super_idx: Some(self.resolve_class("java/lang/Object")?),
            iface_names: vec![
                Rc::from("java/lang/Cloneable"),
                Rc::from("java/io/Serializable"),
            ],
            iface_idx: vec![
                self.resolve_class("java/lang/Cloneable")?,
                self.resolve_class("java/io/Serializable")?,
            ],
            access: ggava_classfile::acc::PUBLIC | ggava_classfile::acc::FINAL,
            body: ClassBody::Synthetic,
            methods: Vec::new(),
            quick: Vec::new(),
            method_index: HashMap::new(),
            vtable: HashMap::new(),
            smap: HashMap::new(),
            itable: HashMap::new(),
            ifaces_all: Vec::new(),
            statics: Vec::new(),
            static_idx: HashMap::new(),
            inst_layout: Vec::new(),
            inst_idx: HashMap::new(),
        };
        // Merge parent tables (Object's clone/hashCode etc.).
        Self::merge_parent_tables(&mut cls, self);
        cls.ifaces_all = vec![
            self.intern.intern("java/lang/Cloneable"),
            self.intern.intern("java/io/Serializable"),
        ];
        let idx = self.classes.insert(cls);
        self.init_states.push(InitState::NotInit);
        Ok(idx)
    }

    /// Loads + links a parsed classfile.
    pub fn define_java_class(&mut self, cf: ClassFile) -> Result<u32, VmError> {
        let name = cf.this_class.clone();
        if let Some(idx) = self.classes.find(&name) {
            return Ok(idx); // already defined
        }
        // Load super + interfaces first.
        let super_idx = match &cf.super_class {
            Some(s) => Some(self.resolve_class(s)?),
            None => None,
        };
        let mut iface_idx = Vec::with_capacity(cf.interfaces.len());
        for i in &cf.interfaces {
            iface_idx.push(self.resolve_class(i)?);
        }

        let mut cls = RuntimeClass {
            name: Rc::from(name.as_str()),
            name_id: self.intern.intern(&name),
            super_name: cf.super_class.clone().map(|s| Rc::from(s.as_str())),
            super_idx,
            iface_names: cf.interfaces.iter().map(|s| Rc::from(s.as_str())).collect(),
            iface_idx,
            access: cf.access,
            body: ClassBody::Java(Rc::new(cf)),
            methods: Vec::new(),
            quick: Vec::new(),
            method_index: HashMap::new(),
            vtable: HashMap::new(),
            smap: HashMap::new(),
            itable: HashMap::new(),
            ifaces_all: Vec::new(),
            statics: Vec::new(),
            static_idx: HashMap::new(),
            inst_layout: Vec::new(),
            inst_idx: HashMap::new(),
        };

        // Extract methods + codes.
        let cf_ref = match &cls.body {
            ClassBody::Java(f) => f.clone(),
            _ => unreachable!(),
        };
        for (mi, m) in cf_ref.methods.iter().enumerate() {
            // Methods without Code: abstract, or real JDK natives. The
            // override table decides which natives GGava implements; the
            // rest stay Abstract — dispatch reports them with their name.
            let kind = if m.code.is_none() {
                MethodKind::Abstract
            } else {
                MethodKind::Java
            };
            let slot = MSlot {
                class_idx: u32::MAX, // patched after insert
                method_idx: mi as u32,
                flags: m.access,
                name_id: self.intern.intern(&m.name),
                desc_id: self.intern.intern(&m.desc),
                kind,
            };
            let q = if std::env::var("GGAVA_NO_QUICK").is_ok() {
                // Kill switch: run everything interpreted. Used to bisect
                // the registry-load corruption (quick-compiled codec
                // pipeline code clobbers neighboring heap objects).
                None
            } else {
                match &m.code {
                    Some(code) => match crate::quick::decode(slot, code, &cf_ref) {
                        crate::quick::DecodeOutcome::Ok(q) => Some(q),
                        crate::quick::DecodeOutcome::Err(e) => {
                            return Err(VmError::ClassFormat(format!("{}: {}", name, e)))
                        }
                    },
                    None => None,
                }
            };
            cls.quick.push(q);
            cls.methods.push(slot);
            let (nid, did) = (self.intern.intern(&m.name), self.intern.intern(&m.desc));
            cls.method_index.insert((nid, did), mi as u32);
        }
        // Java 25 mode: replace selected real methods with natives (their
        // classfiles still provide structure, statics and instance layout).
        if let Some(ov) = self.native_overrides.get(&name) {
            let cf_methods = &cf_ref.methods;
            for mi in 0..cls.methods.len() {
                let key = (cf_methods[mi].name.clone(), cf_methods[mi].desc.clone());
                if let Some(&nk) = ov.get(&key) {
                    cls.methods[mi].kind = nk;
                    // Keep the quickened IR: native dispatch never reads it,
                    // but corpus-body fallbacks (a native re-dispatching the
                    // original bytecode via kind=Java) need it (interp.rs
                    // panics on quick=None for a Java-kind slot).
                }
            }
            if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                eprintln!("[ovr] {} applied {} of {}", name, ov.len(), cf_ref.methods.len());
            }
        } else if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1")
            && name.contains("HashMap$")
        {
            eprintln!("[ovr] {} NO OVERRIDE ENTRY", name);
        }
        // Patch defining-class indices after insertion.
        let my_idx_preview = self.classes.list.len() as u32;
        for slot in &mut cls.methods {
            slot.class_idx = my_idx_preview;
        }

        // Merge parent dispatch tables FIRST so own fields register on top
        // with correct layout offsets (superclass fields come first).
        Self::merge_parent_tables(&mut cls, self);

        // Statics with defaults; ConstantValue for numeric/string finals.
        let cf2 = match &cls.body {
            ClassBody::Java(f) => f.clone(),
            _ => unreachable!(),
        };
        for f in &cf2.fields {
            if f.access & ggava_classfile::acc::STATIC != 0 {
                let value = match &f.constant_value {
                    Some(ggava_classfile::ConstValue::String(s)) => {
                        Value::Ref(self.intern_string(s.encode_utf16().collect()))
                    }
                    Some(cv) => crate::class::const_to_value(cv),
                    None => Value::zero(&f.desc),
                };
                let (nid, did) = (self.intern.intern(&f.name), self.intern.intern(&f.desc));
                let sidx = cls.statics.len() as u32;
                cls.statics.push(StaticSlot { name_id: nid, desc_id: did, desc: f.desc.clone(), value });
                cls.static_idx.insert((nid, did), (self.classes.list.len() as u32, sidx));
            } else {
                let (nid, did) = (self.intern.intern(&f.name), self.intern.intern(&f.desc));
                let off = cls.inst_layout.len() as u32;
                cls.inst_layout.push((nid, did, f.desc.clone()));
                cls.inst_idx.insert((nid, did), off);
            }
        }
        // Compute the transitive interface closure in topological order
        // (super-interfaces before sub-interfaces).
        cls.ifaces_all = self.iface_closure_topo(&cls.iface_idx);
        Self::overlay_own_methods(&mut cls, self);
        Self::build_itable(&mut cls, self);

        let idx = self.classes.insert(cls);
        self.init_states.push(InitState::NotInit);
        Ok(idx)
    }

    /// Defines a GGava-native (synthetic) class from stdlib.
    pub fn define_synthetic(&mut self, def: SyntheticDef) -> Result<u32, VmError> {
        if let Some(idx) = self.classes.find(&def.name) {
            return Ok(idx);
        }
        let super_idx = match &def.super_name {
            Some(s) => Some(self.resolve_class(s)?),
            None => None,
        };
        let mut iface_idx = Vec::new();
        for i in &def.interfaces {
            iface_idx.push(self.resolve_class(i)?);
        }
        let mut cls = RuntimeClass {
            name: Rc::from(def.name.as_str()),
            name_id: self.intern.intern(&def.name),
            super_name: def.super_name.clone().map(|s| Rc::from(s.as_str())),
            super_idx,
            iface_names: def.interfaces.iter().map(|s| Rc::from(s.as_str())).collect(),
            iface_idx,
            access: def.access,
            body: ClassBody::Synthetic,
            methods: Vec::new(),
            quick: Vec::new(),
            method_index: HashMap::new(),
            vtable: HashMap::new(),
            smap: HashMap::new(),
            itable: HashMap::new(),
            ifaces_all: Vec::new(),
            statics: Vec::new(),
            static_idx: HashMap::new(),
            inst_layout: Vec::new(),
            inst_idx: HashMap::new(),
        };
        for (mi, (mname, mdesc, flags, kind)) in def.methods.into_iter().enumerate() {
            let did = self.intern.intern(&mdesc);
            let nid = self.intern.intern(&mname);
            let slot = MSlot {
                class_idx: self.classes.list.len() as u32,
                method_idx: mi as u32,
                flags,
                name_id: nid,
                desc_id: did,
                kind,
            };
            cls.methods.push(slot);
            cls.quick.push(None);
            cls.method_index.insert((nid, did), mi as u32);
        }
        Self::merge_parent_tables(&mut cls, self);
        for (fname, fdesc) in def.static_fields {
            let (nid, did) = (self.intern.intern(&fname), self.intern.intern(&fdesc));
            let sidx = cls.statics.len() as u32;
            cls.statics.push(StaticSlot { name_id: nid, desc_id: did, desc: fdesc.clone(), value: Value::zero(&fdesc) });
            cls.static_idx.insert((nid, did), (self.classes.list.len() as u32, sidx));
        }
        for (fname, fdesc) in def.instance_fields {
            let (nid, did) = (self.intern.intern(&fname), self.intern.intern(&fdesc));
            let off = cls.inst_layout.len() as u32;
            cls.inst_layout.push((nid, did, fdesc.clone()));
            cls.inst_idx.insert((nid, did), off);
        }
        cls.ifaces_all = self.iface_closure_topo(&cls.iface_idx);
        Self::overlay_own_methods(&mut cls, self);
        Self::build_itable(&mut cls, self);
        let idx = self.classes.insert(cls);
        self.init_states.push(InitState::NotInit);
        Ok(idx)
    }

    fn merge_parent_tables(cls: &mut RuntimeClass, vm: &Vm) {
        if let Some(si) = cls.super_idx {
            let parent = vm.classes.get(si);
            cls.vtable = parent.vtable.clone();
            cls.smap = parent.smap.clone();
            cls.itable = parent.itable.clone();
            // Field layouts start with the superclass fields; own fields are
            // appended by the caller after this merge.
            cls.inst_layout = parent.inst_layout.clone();
            cls.inst_idx = parent.inst_idx.clone();
            cls.static_idx = parent.static_idx.clone();
            // Note: statics themselves are per-class (not inherited values),
            // but static_idx entries from the parent let subclass refs
            // resolve to the declaring class.
        }
    }

    fn overlay_own_methods(cls: &mut RuntimeClass, _vm: &Vm) {
        // Rebuild dispatch entries from method_index (name/desc ids are keys).
        let entries: Vec<((Sid, Sid), u32)> = cls.method_index.iter().map(|(k, v)| (*k, *v)).collect();
        for ((nid, did), mi) in entries {
            let slot = cls.methods[mi as usize];
            let is_static = slot.flags & ggava_classfile::acc::STATIC != 0;
            if is_static {
                cls.smap.insert((nid, did), slot);
            } else {
                // Private methods too: JDK 11+ nestmates invoke private
                // members via invokevirtual inside the nest.
                cls.vtable.insert((nid, did), slot);
            }
        }
    }

    fn iface_closure_topo(&self, direct: &[u32]) -> Vec<Sid> {
        let mut out = Vec::new();
        let mut visited = vec![];
        fn visit(vm: &Vm, idx: u32, out: &mut Vec<Sid>, visited: &mut Vec<u32>) {
            if visited.contains(&idx) {
                return;
            }
            visited.push(idx);
            let c = vm.classes.get(idx);
            for &sup in &c.iface_idx {
                visit(vm, sup, out, visited);
            }
            out.push(c.name_id);
        }
        for &i in direct {
            visit(self, i, &mut out, &mut visited);
        }
        out
    }

    fn build_itable(cls: &mut RuntimeClass, vm: &Vm) {
        // For each interface in topological order...
        let ifaces = cls.ifaces_all.clone();
        for iface_name_id in ifaces {
            let iface_idx = match vm.classes.find(vm.intern.get_ref(iface_name_id)) {
                Some(i) => i,
                None => continue,
            };
            let iface = vm.classes.get(iface_idx);
            // For each method declared by the interface...
            let decls: Vec<((Sid, Sid), u32)> = iface.method_index.iter().map(|(k, v)| (*k, *v)).collect();
            for ((nid, did), _mi) in decls {
                let iface_slot = iface.methods[_mi as usize];
                if iface_slot.is_static() {
                    continue;
                }
                // 1) Concrete implementation in this class (or its supers)?
                let impl_slot = cls.vtable.get(&(nid, did)).copied();
                let chosen = match impl_slot {
                    Some(s) if s.kind != MethodKind::Abstract => Some(s),
                    _ => {
                        // 2) Default method declared by this interface?
                        if iface_slot.kind != MethodKind::Abstract {
                            Some(iface_slot)
                        } else {
                            None
                        }
                    }
                };
                if let Some(s) = chosen {
                    // Inherited interface default methods live in the class
                    // vtable too: invokevirtual on an inherited default
                    // (e.g. Kind1.group via RecordCodecBuilder$Instance)
                    // resolves through the class method table on the JVM.
                    cls.vtable.entry((nid, did)).or_insert(s);
                    if std::env::var("GGAVA_ITABLE").ok().as_deref() == Some("1") {
                        if ITABLE_PROBE.load(std::sync::atomic::Ordering::Relaxed) < 40 {
                            ITABLE_PROBE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let kind_s = match s.kind { crate::class::MethodKind::Native(_) => "native", crate::class::MethodKind::Java => "java", crate::class::MethodKind::Abstract => "abstract" };
                            eprintln!("[itable] {} :: {}.{} = {}", cls.name, vm.name_int(nid), vm.name_int(did), kind_s);
                        }
                        eprintln!("[itable] {}.{} kind={:?}", vm.name_int(nid), vm.name_int(did), match s.kind { crate::class::MethodKind::Native(_) => "native", crate::class::MethodKind::Java => "java", crate::class::MethodKind::Abstract => "abstract" });
                    }
                    cls.itable.insert((iface_name_id, nid, did), s);
                }
            }
        }
    }

    /// True if the class at `start_idx` is a subtype of `target` (class or
    /// interface), resolving the interface name-id closure via the interner.
    pub fn subtype_of(&self, start_idx: u32, target: u32) -> bool {
        if start_idx == target {
            return true;
        }
        let mut cur = Some(start_idx);
        while let Some(ci) = cur {
            if ci == target {
                return true;
            }
            let c = self.classes.get(ci);
            for &nid in &c.ifaces_all {
                let name = self.intern.get_ref(nid);
                if let Some(idx) = self.classes.find(name) {
                    if idx == target {
                        return true;
                    }
                }
            }
            cur = c.super_idx;
        }
        false
    }

    // ---------- initialization ----------

    /// Runs `<clinit>` exactly once per class, superclass first.
    pub fn ensure_init(&mut self, class_idx: u32) -> Result<(), Throw> {
        match self.init_states[class_idx as usize] {
            InitState::Done | InitState::InProgress => return Ok(()),
            // JLS 12.4.2: a class whose clinit failed is erroneous; every
            // later attempt fails with NoClassDefFoundError.
            InitState::Erroneous => {
                if std::env::var("GGAVA_CL_DBG").ok().as_deref() == Some("1") {
                    eprintln!(
                        "[clinit-erroneous] {} (later init attempt)",
                        self.classes.get(class_idx).name
                    );
                }
                return Err(crate::helpers::throw_new(
                    self,
                    "java/lang/NoClassDefFoundError",
                    Some("erroneous class init"),
                ));
            }
            InitState::NotInit => {}
        }
        self.init_states[class_idx as usize] = InitState::InProgress;
        // Superclass first.
        if let Some(si) = self.classes.get(class_idx).super_idx {
            self.ensure_init(si)?;
        }
        let clinit_key = (self.sid("<clinit>"), self.sid("()V"));
        let slot = self.classes.get(class_idx).method_index.get(&clinit_key).map(|&mi| {
            self.classes.get(class_idx).methods[mi as usize]
        });
        // Slow-clinit watchdog: a clinit stuck >8s prints its class name —
        // identifies the shape-grind clinit (OOM root cause hunt, r46).
        let t0 = std::time::Instant::now();
        let dbg_cls: std::rc::Rc<str> = self.classes.get(class_idx).name.clone();
        struct ClinitWatch(std::time::Instant, std::rc::Rc<str>);
        impl Drop for ClinitWatch {
            fn drop(&mut self) {
                let el = self.0.elapsed().as_secs_f64();
                if el > 8.0 {
                    eprintln!("[slow-clinit] {} took {:.1}s", self.1, el);
                }
            }
        }
        let _watch = ClinitWatch(t0, dbg_cls);
        match slot {
            Some(slot) => {
                let r = interp::call_slot(self, slot, &[]);
                if r.is_err() {
                    self.init_states[class_idx as usize] = InitState::Erroneous;
                    if std::env::var("GGAVA_DBG").ok().as_deref() == Some("1") {
                        let cause = match &r {
                            Err(t) => {
                                let mut cur = Some(self.heap.get(t.exc).map(|o| match o {
                                    Obj::Instance { class, .. } => *class,
                                    _ => u32::MAX,
                                }).unwrap_or(u32::MAX));
                                let mut names = Vec::new();
                                for _ in 0..8 {
                                    match cur {
                                        Some(c) if c != u32::MAX => {
                                            let cls = self.classes.get(c);
                                            names.push(cls.name.to_string());
                                            cur = cls.super_idx;
                                        }
                                        _ => break,
                                    }
                                }
                                let msg = {
                                    let dm = crate::helpers::get_instance_field(self, t.exc, "detailMessage", "Ljava/lang/String;");
                                    if dm.is_null() { String::new() } else { crate::helpers::ref_to_rust_string(self, dm.as_ref()) }
                                };
                                format!("{} ({:?})", names.join("->"), msg)
                            }
                            Ok(_) => String::new(),
                        };
                        eprintln!("[clinit-err] {} caused by {}", self.classes.get(class_idx).name, cause);
                    }
                } else {
                    self.init_states[class_idx as usize] = InitState::Done;
                }
                match r {
                    Ok(_) => Ok(()),
                    Err(t) => {
                        // JLS 12.4.2: a clinit failure that is not an Error
                        // is wrapped in ExceptionInInitializerError.
                        let is_error = match self.heap.get(t.exc) {
                            Some(Obj::Instance { class, .. }) => {
                                let mut cur = Some(*class);
                                let mut found = false;
                                for _ in 0..32 {
                                    match cur {
                                        Some(c) => {
                                            let cls = self.classes.get(c);
                                            if &*cls.name == "java/lang/Error" {
                                                found = true;
                                                break;
                                            }
                                            cur = cls.super_idx;
                                        }
                                        None => break,
                                    }
                                }
                                found
                            }
                            _ => true,
                        };
                        if is_error {
                            return Err(t);
                        }
                        if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("2") {
                            eprintln!("[eiie-cause] {}::{}\n{}", self.classes.get(class_idx).name, std::backtrace::Backtrace::force_capture(), "");
                        }
                        if std::env::var("GGAVA_NPE_DBG").ok().as_deref() == Some("1") {
                            let ccls = match self.heap.get(t.exc) {
                                Some(Obj::Instance { class, .. }) => self.classes.get(*class).name.to_string(),
                                _ => "?".into(),
                            };
                            let msg = match self.heap.get(t.exc) {
                                Some(Obj::Instance { class, .. }) => {
                                    let cidx = *class;
                                    let dkey = (self.sid("detailMessage"), self.sid("Ljava/lang/String;"));
                                    let mut off: Option<u32> = None;
                                    let mut cur = Some(cidx);
                                    while let Some(c) = cur {
                                        let cls = self.classes.get(c);
                                        if let Some(&o) = cls.inst_idx.get(&dkey) {
                                            off = Some(o);
                                            break;
                                        }
                                        cur = cls.super_idx;
                                    }
                                    match off.and_then(|o| match self.heap.get(t.exc) {
                                        Some(Obj::Instance { fields, .. }) => fields.get(o as usize).cloned(),
                                        _ => None,
                                    }) {
                                        Some(Value::Ref(r)) if r != 0 => self.str_to_string(r),
                                        _ => String::new(),
                                    }
                                }
                                _ => String::new(),
                            };
                            eprintln!("[eiie] clinit of {} failed: {} msg={:?} ({:?})", self.classes.get(class_idx).name, ccls, msg, t.exc);
                        }
                        let eiie_idx = match self.resolve_class("java/lang/ExceptionInInitializerError") {
                            Ok(i) => i,
                            Err(_) => return Err(crate::helpers::throw_new(self, "java/lang/NoClassDefFoundError", Some("java/lang/ExceptionInInitializerError"))),
                        };
                        self.ensure_init(eiie_idx)?;
                        let inst = crate::helpers::alloc_instance(self, eiie_idx);
                        let ctor_key = (self.sid("<init>"), self.sid("(Ljava/lang/Throwable;)V"));
                        let ctor = self.classes.get(eiie_idx).method_index.get(&ctor_key).map(|&mi| self.classes.get(eiie_idx).methods[mi as usize]);
                        if let Some(ctor) = ctor {
                            interp::call_slot(self, ctor, &[Value::Ref(inst), Value::Ref(t.exc)])?;
                        }
                        Err(Throw { exc: inst })
                    }
                }
            }
            None => {
                self.init_states[class_idx as usize] = InitState::Done;
                Ok(())
            }
        }
    }

    // ---------- stack trace support ----------

    /// Structured frames for Throwable.fillInStackTrace:
    /// (dotted class, method, file, line, class index).
    pub fn capture_frames_structured(&self) -> Vec<(String, String, String, i32, u32)> {
        let mut out = Vec::new();
        for f in self.frames.iter().rev() {
            let cls = self.classes.get(f.slot.class_idx);
            let mi = f.slot.method_idx as usize;
            let dotted = cls.name.replace('/', ".");
            let mname = match &cls.body {
                ClassBody::Java(cf) => cf.methods[mi].name.clone(),
                ClassBody::Synthetic => "<native>".to_string(),
            };
            // HotSpot filters exception-constructor frames out of captured
            // traces; match that observable behavior.
            if mname == "<init>" && self.is_throwable_family(f.slot.class_idx) {
                continue;
            }
            let file = match &cls.body {
                ClassBody::Java(cf) => {
                    cf.source_file.clone().unwrap_or_else(|| "UnknownSource".to_string())
                }
                ClassBody::Synthetic => "Native".to_string(),
            };
            let mut ln: Option<i32> = None;
            for (pc, l) in &f.quick.line_numbers {
                if (*pc as usize) <= f.ex_bc_pc as usize {
                    ln = Some(*l as i32);
                }
            }
            out.push((dotted, mname, file, ln.unwrap_or(-1), f.slot.class_idx));
        }
        out
    }

    /// True when the class chain reaches java/lang/Throwable.
    fn is_throwable_family(&self, mut idx: u32) -> bool {
        let mut hops = 0;
        while hops < 64 {
            let cls = self.classes.get(idx);
            if cls.name.as_ref() == "java/lang/Throwable" {
                return true;
            }
            match cls.super_idx {
                Some(s) => idx = s,
                None => return false,
            }
            hops += 1;
        }
        false
    }

    /// Renders the Java call stack (for exceptions) as lines like
    /// `  at pkg/Foo.bar(Foo.java:12)`.
    pub fn java_stack_trace(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for f in self.frames.iter().rev() {
            let cls = self.classes.get(f.slot.class_idx);
            let mi = f.slot.method_idx as usize;
            let mname = match &cls.body {
                ClassBody::Java(cf) => cf.methods[mi].name.clone(),
                ClassBody::Synthetic => "<native>".to_string(),
            };
            let src_name = match &cls.body {
                ClassBody::Java(cf) => {
                    cf.source_file.clone().unwrap_or_else(|| "UnknownSource".to_string())
                }
                ClassBody::Synthetic => "Native".to_string(),
            };
            let mut ln = None;
            for (pc, l) in &f.quick.line_numbers {
                if (*pc as usize) <= f.ex_bc_pc as usize {
                    ln = Some(*l);
                }
            }
            let line = match ln {
                Some(l) => format!(
                    "  at {}.{}({}:{}):{}",
                    cls.name.replace('/', "."),
                    mname,
                    src_name,
                    l,
                    f.ex_bc_pc
                ),
                None => format!(
                    "  at {}.{}({})",
                    cls.name.replace('/', "."),
                    mname,
                    src_name
                ),
            };
            lines.push(line);
        }
        lines
    }

    /// Runtime pieces used by benchmarks (kept public for criterion benches).
    pub fn frame_depth(&self) -> usize {
        self.frames.len()
    }

    /// Non-cloning name view of an interned id (for error messages).
    pub fn name_int(&self, id: Sid) -> &str {
        self.intern.get_ref(id)
    }
}

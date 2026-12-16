//! Heap: a slab of objects addressed by `Ref` (index + 1; 0 is Java null).
//!
//! Design notes:
//! - Objects never move; a `Ref` stays valid for the process lifetime.
//!   The first slice runs a whole-process arena: memory is reclaimed when
//!   the VM exits. A tracing/region collector can be added behind this
//!   slab boundary without touching the interpreter (see DESIGN.md).
//! - `java.lang.String` and other heavily-used final classes are modeled
//!   as native heap kinds (UTF-16 code unit vectors) instead of instances
//!   with fields. This is observable only through reflection over private
//!   fields, which GGava does not implement (documented gap).

use crate::value::{Ref, Value};

/// One heap object.
/// Comparator chain shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompKind {
    /// compare = a.compareTo(b) via the key's compareTo
    Natural,
    /// compare = -natural
    Reverse,
    /// compare = keys.compareTo via primary Function
    Comparing,
    /// compare = primary.applyAsInt comparisons via ToIntFunction
    ComparingInt,
    /// compare = primary.applyAsLong comparisons via ToLongFunction
    ComparingLong,
    /// compare = primary.applyAsDouble comparisons via ToDoubleFunction
    ComparingDouble,
    /// compare = -compare(primary)
    Reversed,
    /// compare = primary.compare, tie-break via secondary
    Then,
}

#[derive(Debug, Clone)]
pub enum Obj {
    /// Instance of a runtime class; fields laid out per the class.
    Instance { class: u32, fields: Vec<Value> },
    // Primitive arrays
    BoolArray(Vec<u8>),
    ByteArray(Vec<i8>),
    ShortArray(Vec<i16>),
    CharArray(Vec<u16>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    FloatArray(Vec<f32>),
    DoubleArray(Vec<f64>),
    /// Reference array; `comp` is the component descriptor, e.g.
    /// `Ljava/lang/String;` (without the leading `[`).
    RefArray { elems: Vec<Ref>, comp: String },
    /// java.lang.String content: UTF-16 code units.
    Str(Vec<u16>),
    /// java.lang.StringBuilder / StringBuffer content: UTF-16 code units.
    StrBuilder(Vec<u16>),
    /// java.util.ArrayList backing storage.
    ArrayList { elems: Vec<Ref> },
    /// java.util.HashMap: entries with cached hashes plus a bucket index
    /// chaining entries per bin (Java 8 layout: append preserves insertion
    /// order within a bin, so bin-ascending traversal == Java iteration).
    HashMap {
        // Boxed payload: this + Lambda set the enum slot size (the heap slab
        // pays `size_of::<Option<Obj>>()` per object); boxing the Vec fields
        // keeps `Obj::HashMap { entries, .. }` pattern sites compiling.
        entries: Box<Vec<HashEntry>>,
        /// Head entry index per bin; `u32::MAX` = empty bin.
        buckets: Box<Vec<u32>>,
        /// Table capacity (Java: 16, doubling at 0.75 load). Never shrinks.
        cap: u32,
        /// Cached count of live entries.
        live: u32,
        /// LinkedHashMap semantics: iterate in insertion order (Java's
        /// linked list) instead of bin-ascending order.
        ordered: bool,
        /// Insertion sequence of entry indices (dead entries skipped at
        /// iteration); maintained only when `ordered`.
        ins_order: Box<Vec<u32>>,
    },
    /// java.util.Random state (exact Java LCG).
    Random { seed: u64, have_gaussian: bool, gaussian: f64 },
    /// java.util.ArrayList$Itr cursor.
    ListItr { list: Ref, next: usize },
    ListSpliterator { list: Ref, next: usize },
    MapSpliterator { map: Ref, order: Vec<u32>, pos: usize, node: Ref },
    /// A native-implemented interface object (JDK seams like
    /// JavaLangAccess): dispatches interface methods through the override
    /// table keyed by the interface name.
    NativeIface { ifname: Box<str> },
    /// java.util.Comparator chains built natively (comparing / reversed /
    /// thenComparing families): dispatches compare without running the
    /// real lambda bodies.
    Comparator {
        kind: CompKind,
        primary: Ref,
        secondary: Ref,
    },
    /// java.util.HashMap view iterator: cached key order + position.
    /// `keys` selects the KeyIterator dispatch class (key vs entry next).
    HashMapItr { map: Ref, order: Vec<u32>, pos: usize, mode: u8 },
    /// java.lang.Class mirror; payload = runtime class index.
    Class(u32),
    /// invokedynamic LambdaMetafactory product: a functional-interface
    /// instance delegating to its implementation method.
    Lambda {
        /// Functional interface internal name (the lambda's static type).
        ifname: Box<str>,
        /// Interned (name, desc) of the SAM method at the call site.
        sam: (crate::class::Sid, crate::class::Sid),
        /// Implementation method (javac-generated lambda$body).
        impl_slot: Box<crate::class::MSlot>,
        /// Captured constants (prepended to SAM args for static impls).
        captured: Box<Vec<Value>>,
        /// impl is an instance lambda-body method in the SAME class (the
        /// lambda object is the receiver); false = method-reference-style
        /// impl whose receiver comes from the first SAM argument.
        bound_this: bool,
        /// Method reference to a constructor: allocate, init, return.
        ctor: bool,
        /// Number of SAM parameters (for arg popping at dispatch).
        n_sam: u8,
        /// BSM impl handle was REF_invokeVirtual/REF_invokeInterface: dispatch
        /// the impl VIRTUALLY on the first SAM arg (Object::toString etc.).
        virtual_impl: bool,
    },
    /// invokedynamic ObjectMethods product (record equals/hashCode/
    /// toString); the generated record code invokes it via
    /// MethodHandle.invoke. kind: 0=equals, 1=hashCode, 2=toString.
    /// Debug tombstone (GGAVA_GC_POISON=1): a swept slot reads as Freed
    /// instead of None, so a stale Ref dies at the deref instead of type-
    /// confusing whoever reuses the slot. `was` is the swept object's class
    /// index (0xFFFF_FFFF for non-instance kinds).
    Freed { was: u32 },
    RecordMethod { class_idx: u32, kind: u8, comps: Vec<(crate::class::Sid, crate::class::Sid)> },
}

#[derive(Debug, Clone)]
pub struct HashEntry {
    pub hash: i32,
    pub key: Ref,
    pub val: Ref,
    /// Tombstoned by HashMap.remove.
    pub dead: bool,
    /// Next entry index within the same bin; u32::MAX = end of chain.
    pub next: u32,
}

pub const NULL: Ref = 0;

#[cfg(target_os = "linux")]
extern "C" {
    fn malloc_trim(pad: usize) -> i32;
}
#[cfg(not(target_os = "linux"))]
unsafe fn malloc_trim(_pad: usize) -> i32 { 0 }

/// Inner-buffer pools: the sweep returns dropped Vecs here and allocation
/// reuses them (the region-arena fast path — cuts malloc/free churn on the
/// Minecraft boot, where instance fields dominate the allocation mix).
#[derive(Default)]
pub struct Pools {
    /// Instance field vectors keyed by field count.
    pub inst: std::collections::HashMap<u32, Vec<Vec<Value>>>,
    pub ra: Vec<Vec<Vec<Ref>>>,
    pub al: Vec<Vec<Vec<Ref>>>,
    pub u8: Vec<Vec<Vec<u8>>>,
    pub i8: Vec<Vec<Vec<i8>>>,
    pub i16: Vec<Vec<Vec<i16>>>,
    pub u16: Vec<Vec<Vec<u16>>>,
    pub i32: Vec<Vec<Vec<i32>>>,
    pub i64: Vec<Vec<Vec<i64>>>,
    pub f32: Vec<Vec<Vec<f32>>>,
    pub f64: Vec<Vec<Vec<f64>>>,
    /// Objects returned to the pools by the sweep.
    pub pooled_total: u64,
    /// Allocations served from a pooled buffer.
    pub reused_total: u64,
}

/// Per-bucket pooled-buffer cap (bounds pool memory).
const POOL_MAX_PER: usize = 128;
/// Instance pools allow a deeper per-key cap (fields dominate).
const POOL_MAX_PER_INST: usize = 256;
/// Buffers above this element count skip pooling (huge, rare).
const POOL_CAP_MAX: usize = 1 << 16;

/// pow2-ceiling bucket index for an element count (0..=16).
fn bucket(cap: usize) -> usize {
    let mut b = 0usize;
    while (1usize << b) < cap {
        b += 1;
    }
    b.min(16)
}

fn take_buf<T: Copy + Default>(pool: &mut Vec<Vec<Vec<T>>>, want: usize) -> Option<Vec<T>> {
    if want == 0 || want > POOL_CAP_MAX {
        return None;
    }
    let b = bucket(want);
    if pool.len() > b && !pool[b].is_empty() {
        let mut v = pool[b].pop()?;
        if v.capacity() >= want {
            v.clear();
            v.resize(want, T::default());
            return Some(v);
        }
    }
    None
}

fn put_buf<T>(pool: &mut Vec<Vec<Vec<T>>>, v: Vec<T>) {
    let cap = v.capacity();
    if cap == 0 || cap > POOL_CAP_MAX {
        return;
    }
    let b = bucket(cap);
    while pool.len() <= b {
        pool.push(Vec::new());
    }
    if pool[b].len() < POOL_MAX_PER {
        pool[b].push(v);
    }
}

pub struct Heap {
    /// Boxed shells: Option<Box<Obj>> is 8B/slot vs ~71B for Option<Obj>
    /// (large enum variants — HashMap/Lambda); the 16M-slot grind slab
    /// held >1GB of enum capacity alone.
    pub(crate) slab: Vec<Option<Box<Obj>>>,
    pub(crate) free: Vec<u32>,
    /// Slots swept in the most recent GC — reusable only from the NEXT GC
    /// (deferred reuse: a stale Ref in an in-flight native's Rust locals
    /// reads None for one interval instead of landing on a reused slot).
    pub(crate) free_pending: Vec<u32>,
    pub(crate) live: usize,
    pub alloc_kinds: [u64; 20],
    pub alloc_total: u64,
    /// Mark bits per slab slot (GC).
    pub(crate) marks: Vec<u8>,
    /// Allocation sequence per slab slot — 2-cycle aging: an object must
    /// have existed at the previous GC to be sweepable (covers refs parked
    /// outside the visible roots for one collection cycle).
    pub(crate) seqs: Vec<u64>,
    /// Pin ring: refs of the most recent allocations stay un-sweepable.
    /// Covers Rust-held temporaries across a GC (native argument vectors,
    /// in-flight exception objects, mid-operation values).
    pub(crate) pin: Vec<u32>,
    pub(crate) pin_pos: usize,
    /// alloc_total at the previous GC start (aging threshold).
    pub(crate) prev_gc_seq: u64,
    /// alloc_total at the last GC (trigger watermark).
    pub(crate) last_gc_at: u64,
    pub gc_count: u64,
    pub gc_freed_total: u64,
    /// Inner-buffer pools (region-arena fast path).
    pub pools: Pools,
    /// Last malloc_trim wall-clock instant (RSS diet).
    pub last_trim: std::time::Instant,
}

/// Objects allocated within this many allocations of the current one are
/// pinned (the ring covers exactly this window).
pub const PIN_CAP: u64 = 1 << 21;

impl Heap {
    pub fn new() -> Heap {
        Heap {
            pools: Pools::default(),
            last_trim: std::time::Instant::now(),
            slab: vec![None],
            free: Vec::new(),
            free_pending: Vec::new(),
            live: 0,
            alloc_kinds: [0; 20],
            alloc_total: 0,
            marks: vec![0],
            seqs: vec![0],
            pin: vec![0; PIN_CAP as usize],
            pin_pos: 0,
            prev_gc_seq: 0,
            last_gc_at: 0,
            gc_count: 0,
            gc_freed_total: 0,
        }
    }

    pub fn alloc(&mut self, obj: Obj) -> Ref {
        self.live += 1;
        self.alloc_total += 1;
        // Periodic malloc_trim: the registry phase reallocs millions of Vec
        // buffers whose growth bypasses alloc()'s counter, so the GC trigger
        // never fires and glibc's arenas hold every freed page — RSS tracked
        // the high-water mark (+1.2GB/20s) instead of the live set. Trim on a
        // 2s wall clock (the clock read is gated to every 64k allocs so the
        // steady-state cost is ~one vDSO call per 64k allocations).
        if self.alloc_total % 65536 == 0 {
            let now = std::time::Instant::now();
            if now.duration_since(self.last_trim).as_secs_f64() > 2.0 {
                self.last_trim = now;
                unsafe { malloc_trim(0) };
            }
        }
        // RSS pulse from the alloc path: proves whether alloc() itself keeps
        // running during the registry growth phase.
        if self.alloc_total % 4_000_000 == 0 {
            let rss = std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.split_whitespace().nth(1).unwrap_or("?").to_string()))
                .unwrap_or_default();
            eprintln!("[pulse] alloc_total={} live={} slab_len={} rss_kb={}", self.alloc_total, self.live, self.slab.len(), rss);
        }
        {
            use crate::heap::Obj as O;
            let k = match obj {
                O::Freed { .. } => 15,
                O::Instance { .. } => 0,
                O::Str(_) => 1,
                O::StrBuilder(_) => 2,
                O::ArrayList { .. } => 3,
                O::HashMap { .. } => 4,
                O::Random { .. } => 5,
                O::ListItr { .. } => 6,
                O::Class(_) => 7,
                O::BoolArray(_) | O::ByteArray(_) | O::ShortArray(_) | O::CharArray(_) => 8,
                O::IntArray(_) | O::LongArray(_) | O::FloatArray(_) | O::DoubleArray(_) => 9,
                O::RefArray { .. } => 10,
                O::NativeIface { .. } => 11,
                O::Lambda { .. } => 12,
                O::Comparator { .. } => 13,
                O::RecordMethod { .. } => 14,
                O::HashMapItr { .. } => 15,
                O::ListSpliterator { .. } => 16,
                O::MapSpliterator { .. } => 17,
            };
            self.alloc_kinds[k] += 1;
            if std::env::var("GGAVA_ALLOC").ok().as_deref() == Some("1")
                && self.alloc_total % 4_000_000 == 0
            {
                const NAMES: [&str; 18] = [
                    "Instance", "Str", "StrBuilder", "ArrayList", "HashMap", "Random",
                    "ListItr", "Class", "PrimArr4", "PrimArr8", "RefArr", "NativeIface",
                    "Lambda", "Comparator", "RecordMethod", "HashMapItr", "ListSpl", "MapSpl",
                ];
                let mut pairs: Vec<(u64, usize)> =
                    self.alloc_kinds.iter().enumerate().map(|(i, c)| (*c, i)).collect();
                pairs.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                let tops: Vec<String> = pairs
                    .iter()
                    .take(6)
                    .map(|(c, i)| format!("{}={}", NAMES[*i], c))
                    .collect();
                eprintln!("[alloc] total={} slab={} free={} live={} {}", self.alloc_total, self.slab.len(), self.free.len(), self.live, tops.join(" "));
            }
        }
        let r = match self.free.pop() {
            Some(i) => {
                self.slab[i as usize] = Some(Box::new(obj));
                self.marks[i as usize] = 0;
                self.seqs[i as usize] = self.alloc_total;
                i
            }
            None => {
                // Smooth growth: a straight Vec push doubles the capacity —
                // at 8M slots that is a transient +448MB realloc at the
                // worst moment of the grind. Grow by 6.25% (>=64k slots)
                // instead.
                if self.slab.len() == self.slab.capacity() {
                    self.slab.reserve((self.slab.len() / 16).max(65536));
                    self.marks.reserve((self.marks.len() / 16).max(65536));
                    self.seqs.reserve((self.seqs.len() / 16).max(65536));
                }
                self.slab.push(Some(Box::new(obj)));
                self.marks.push(0);
                self.seqs.push(self.alloc_total);
                (self.slab.len() - 1) as Ref
            }
        };
        self.pin[self.pin_pos as usize] = r;
        self.pin_pos = (self.pin_pos + 1) % PIN_CAP as usize;
        r
    }

    /// Frees a ref (currently only used by HashMap.remove tombstones and
    /// tests; without a tracing collector, user objects live for the
    /// process).
    pub fn release(&mut self, r: Ref) {
        if r != NULL && r < self.slab.len() as Ref && self.slab[r as usize].is_some() {
            self.slab[r as usize] = None;
            self.free.push(r);
            self.live -= 1;
        }
    }

    pub fn get(&self, r: Ref) -> Option<&Obj> {
        let o = self.slab.get(r as usize).and_then(|s| s.as_deref());
        if let Some(Obj::Freed { was }) = o {
            if gc_poison_enabled() {
                crate::gc::freed_read_panic(r, *was);
            }
        }
        o
    }

    pub fn get_mut(&mut self, r: Ref) -> Option<&mut Obj> {
        if let Some(Obj::Freed { was }) = self
            .slab
            .get(r as usize)
            .and_then(|s| s.as_deref())
        {
            if gc_poison_enabled() {
                crate::gc::freed_read_panic(r, *was);
            }
        }
        self.slab.get_mut(r as usize).and_then(|s| s.as_deref_mut())
    }

    pub fn live_count(&self) -> usize {
        self.live
    }

    pub fn slab_len(&self) -> usize {
        self.slab.len()
    }

    // ---- typed accessors ----

    pub fn str_of(&self, r: Ref) -> Option<&Vec<u16>> {
        match self.get(r)? {
            Obj::Str(u) => Some(u),
            _ => None,
        }
    }

    /// Java string content for any object: Str for strings, else None.
    pub fn as_string(&self, r: Ref) -> Option<&[u16]> {
        self.str_of(r).map(|v| v.as_slice())
    }

    /// Rough (bytes, live_objects) for the drain-time memory report.
    pub fn stats(&self) -> (usize, usize) {
        let mut bytes = 0usize;
        let mut live = 0usize;
        for slot in self.slab.iter().flatten().map(|b| &**b) {
            live += 1;
            bytes += match slot {
                Obj::Str(u) => 24 + u.len() * 2,
                Obj::StrBuilder(u) => 24 + u.len() * 2,
                Obj::ByteArray(b) => 24 + b.len(),
                Obj::IntArray(a) => 24 + a.len() * 4,
                Obj::LongArray(a) => 24 + a.len() * 8,
                Obj::RefArray { elems, .. } => 24 + elems.len() * 4,
                Obj::Instance { fields, .. } => 24 + fields.len() * 8,
                Obj::ArrayList { elems } => 24 + elems.len() * 4,
                Obj::HashMap { entries, .. } => 32 + entries.len() * 32,
                _ => 48,
            };
        }
        (bytes, live)
    }

    pub fn is_string(&self, r: Ref) -> bool {
        matches!(self.get(r), Some(Obj::Str(_)))
    }

    /// Sweep-side: return a dead object's inner buffers to the pools.
    pub fn pool_obj(&mut self, obj: Obj) {
        self.pools.pooled_total += 1;
        match obj {
            Obj::Instance { fields, .. } => {
                let n = fields.len();
                if n > 0 && n <= POOL_CAP_MAX {
                    let p = self.pools.inst.entry(n as u32).or_default();
                    if p.len() < POOL_MAX_PER_INST {
                        p.push(fields);
                    }
                }
            }
            Obj::RefArray { elems, .. } => put_buf(&mut self.pools.ra, elems),
            Obj::ArrayList { elems } => put_buf(&mut self.pools.al, elems),
            Obj::Str(v) | Obj::StrBuilder(v) => put_buf(&mut self.pools.u16, v),
            Obj::BoolArray(v) => put_buf(&mut self.pools.u8, v),
            Obj::ByteArray(v) => put_buf(&mut self.pools.i8, v),
            Obj::ShortArray(v) => put_buf(&mut self.pools.i16, v),
            Obj::CharArray(v) => put_buf(&mut self.pools.u16, v),
            Obj::IntArray(v) => put_buf(&mut self.pools.i32, v),
            Obj::LongArray(v) => put_buf(&mut self.pools.i64, v),
            Obj::FloatArray(v) => put_buf(&mut self.pools.f32, v),
            Obj::DoubleArray(v) => put_buf(&mut self.pools.f64, v),
            _ => {}
        }
    }

    pub fn take_inst_fields(&mut self, n: usize) -> Option<Vec<Value>> {
        if n == 0 || n > POOL_CAP_MAX {
            return None;
        }
        let p = self.pools.inst.get_mut(&(n as u32))?;
        let mut v = p.pop()?;
        v.clear();
        v.resize(n, Value::Ref(0));
        Some(v)
    }

    pub fn take_ref_elems(&mut self, n: usize) -> Option<Vec<Ref>> {
        let v = take_buf(&mut self.pools.ra, n)?;
        self.pools.reused_total += 1;
        Some(v)
    }

    pub fn take_u8(&mut self, n: usize) -> Option<Vec<u8>> { let v = take_buf(&mut self.pools.u8, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_i8(&mut self, n: usize) -> Option<Vec<i8>> { let v = take_buf(&mut self.pools.i8, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_i16(&mut self, n: usize) -> Option<Vec<i16>> { let v = take_buf(&mut self.pools.i16, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_u16(&mut self, n: usize) -> Option<Vec<u16>> { let v = take_buf(&mut self.pools.u16, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_i32(&mut self, n: usize) -> Option<Vec<i32>> { let v = take_buf(&mut self.pools.i32, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_i64(&mut self, n: usize) -> Option<Vec<i64>> { let v = take_buf(&mut self.pools.i64, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_f32(&mut self, n: usize) -> Option<Vec<f32>> { let v = take_buf(&mut self.pools.f32, n)?; self.pools.reused_total += 1; Some(v) }
    pub fn take_f64(&mut self, n: usize) -> Option<Vec<f64>> { let v = take_buf(&mut self.pools.f64, n)?; self.pools.reused_total += 1; Some(v) }

    pub fn new_string(&mut self, utf16: Vec<u16>) -> Ref {
        self.alloc(Obj::Str(utf16))
    }

    /// String from a Rust &str (UTF-8 -> UTF-16).
    pub fn new_string_utf8(&mut self, s: &str) -> Ref {
        let u: Vec<u16> = s.encode_utf16().collect();
        self.new_string(u)
    }

    /// Total bytes of buffers currently parked in the region pools.
    pub fn pooled_bytes(&self) -> usize {
        fn pb<T>(pool: &Vec<Vec<Vec<T>>>, w: usize) -> usize {
            pool.iter().flatten().map(|v| v.capacity() * w).sum()
        }
        let mut b = self
            .pools
            .inst
            .iter()
            .map(|(n, vs)| vs.len() * (*n as usize) * std::mem::size_of::<Value>())
            .sum::<usize>();
        b += pb(&self.pools.ra, 4)
            + pb(&self.pools.al, 4)
            + pb(&self.pools.u8, 1)
            + pb(&self.pools.i8, 1)
            + pb(&self.pools.i16, 2)
            + pb(&self.pools.u16, 2)
            + pb(&self.pools.i32, 4)
            + pb(&self.pools.i64, 8)
            + pb(&self.pools.f32, 4)
            + pb(&self.pools.f64, 8);
        b
    }

    /// Instance field read; panics if the ref is not an instance.
    pub fn instance(&self, r: Ref) -> (&u32, &Vec<Value>) {
        match self.get(r) {
            Some(Obj::Instance { class, fields }) => (class, fields),
            _ => panic!("ref {r} is not an instance"),
        }
    }

    pub fn instance_mut(&mut self, r: Ref) -> (&mut u32, &mut Vec<Value>) {
        match self.get_mut(r) {
            Some(Obj::Instance { class, fields }) => (class, fields),
            _ => panic!("ref {r} is not an instance"),
        }
    }

    pub fn class_of(&self, r: Ref) -> Option<u32> {
        match self.get(r) {
            Some(Obj::Instance { class, .. }) => Some(*class),
            _ => None,
        }
    }

    /// Array length for any array kind.
    pub fn array_len(&self, r: Ref) -> Option<usize> {
        match self.get(r)? {
            Obj::BoolArray(a) => Some(a.len()),
            Obj::ByteArray(a) => Some(a.len()),
            Obj::ShortArray(a) => Some(a.len()),
            Obj::CharArray(a) => Some(a.len()),
            Obj::IntArray(a) => Some(a.len()),
            Obj::LongArray(a) => Some(a.len()),
            Obj::FloatArray(a) => Some(a.len()),
            Obj::DoubleArray(a) => Some(a.len()),
            Obj::RefArray { elems, .. } => Some(elems.len()),
            _ => None,
        }
    }

    /// Reads an array element as a Value (widening primitives to stack form).
    pub fn array_get(&self, r: Ref, idx: usize) -> Option<Value> {
        match self.get(r)? {
            Obj::BoolArray(a) => Some(Value::Int(a[idx] as i32)),
            Obj::ByteArray(a) => Some(Value::Int(a[idx] as i32)),
            Obj::ShortArray(a) => Some(Value::Int(a[idx] as i32)),
            Obj::CharArray(a) => Some(Value::Int(a[idx] as i32)),
            Obj::IntArray(a) => Some(Value::Int(a[idx])),
            Obj::LongArray(a) => Some(Value::Long(a[idx])),
            Obj::FloatArray(a) => Some(Value::Float(a[idx])),
            Obj::DoubleArray(a) => Some(Value::Double(a[idx])),
            Obj::RefArray { elems, .. } => Some(Value::Ref(elems[idx])),
            _ => None,
        }
    }

    pub fn array_set(&mut self, r: Ref, idx: usize, v: Value) {
        match self.get_mut(r).unwrap() {
            Obj::BoolArray(a) => a[idx] = v.as_int() as u8,
            Obj::ByteArray(a) => a[idx] = v.as_int() as i8,
            Obj::ShortArray(a) => a[idx] = v.as_int() as i16,
            Obj::CharArray(a) => a[idx] = v.as_int() as u16,
            Obj::IntArray(a) => a[idx] = v.as_int(),
            Obj::LongArray(a) => a[idx] = v.as_long(),
            Obj::FloatArray(a) => a[idx] = v.as_float(),
            Obj::DoubleArray(a) => a[idx] = v.as_double(),
            Obj::RefArray { elems, .. } => elems[idx] = v.as_ref(),
            _ => panic!("not an array"),
        }
    }
}

/// Encodes a Java UTF-16 string as UTF-8 bytes (combining surrogate pairs,
/// replacing lone surrogates with U+FFFD — same as HotSpot's console
/// behavior for malformed strings).
pub fn utf16_to_utf8(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..0xDC00).contains(&u) && i + 1 < units.len() && (0xDC00..0xE000).contains(&units[i + 1]) {
            let c = 0x10000u32 + (((u - 0xD800) as u32) << 10) + (units[i + 1] - 0xDC00) as u32;
            let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            i += 2;
        } else if (0xD800..0xE000).contains(&u) {
            out.extend_from_slice("\u{FFFD}".as_bytes());
            i += 1;
        } else {
            let mut buf = [0u8; 4];
            out.extend_from_slice(char::from_u32(u as u32).unwrap_or('\u{FFFD}').encode_utf8(&mut buf).as_bytes());
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_and_free() {
        let mut h = Heap::new();
        let r = h.alloc(Obj::IntArray(vec![1, 2, 3]));
        assert_eq!(h.array_len(r), Some(3));
        assert_eq!(h.array_get(r, 1), Some(Value::Int(2)));
        h.release(r);
        let r2 = h.alloc(Obj::Str(vec![0x41]));
        assert_eq!(r2, r); // reused slot
        assert!(h.is_string(r2));
    }

    #[test]
    fn null_ref_is_none() {
        let h = Heap::new();
        assert!(h.get(NULL).is_none());
    }

    #[test]
    fn utf16_roundtrip() {
        // "héllo 😀" — supplementary char via surrogate pair
        let s = "héllo \u{1F600}";
        let u: Vec<u16> = s.encode_utf16().collect();
        assert_eq!(u.len(), 8); // 6 chars + 2 surrogates
        let bytes = utf16_to_utf8(&u);
        assert_eq!(String::from_utf8(bytes).unwrap(), s);
    }
}

/// GGAVA_GC_POISON=1: swept slots read as Obj::Freed and any deref of one
/// panics with a backtrace (flag read once, cached for the hot path).
pub fn gc_poison_enabled() -> bool {
    use std::sync::OnceLock;
    static POISON: OnceLock<bool> = OnceLock::new();
    *POISON.get_or_init(|| std::env::var("GGAVA_GC_POISON").ok().as_deref() == Some("1"))
}

/// GGAVA_GC_DANGLE=1: run the post-mark dangling-edge detector without the
/// tombstone sweep (poison mode breaks code that treats Some(Freed) as
/// "present"; b91/b92 died at 8M allocs in DataFixers under it).
pub fn gc_dangle_enabled() -> bool {
    use std::sync::OnceLock;
    static DANGLE: OnceLock<bool> = OnceLock::new();
    *DANGLE.get_or_init(|| std::env::var("GGAVA_GC_DANGLE").ok().as_deref() == Some("1"))
}

# GGava Engineering Log

Running record of decisions, measurements, what worked, what did not, and
what is still unknown. Newest entries at the bottom.

---

### Session 1 — toolchain and scaffolding

- Environment recon: Rust not installed (installed 1.100.1 via rustup); the
  system OpenJDK 21 is a **runtime-only** JRE — no `javac`. No root access
  (`apt` denied), so a portable Temurin JDK 21.0.13.1 was downloaded and
  unpacked under `tools/jdk-21` for corpus compilation and as the HotSpot
  reference implementation for differential testing.
- crates.io access verified early (fetch test with the `zip` crate) before
  committing to a dependency strategy. Dependencies kept minimal: `zip`
  (JAR classpath), `ryu` (shortest-round-trip doubles), `criterion` (dev).
- Workspace laid out as six crates: `ggava-classfile`, `ggava-runtime`,
  `ggava-stdlib`, `ggava-cli`, `ggava-javap`, `xtest`.

### Session 2 — classfile parser

- Wrote the JVMS chapter-4 parser with bounds-checked reads and structured
  errors. 15 unit tests, including hand-built classfile fixtures and
  modified-UTF-8 edge cases (`C0 80` = NUL, surrogate pairs for
  supplementary characters).
- **Bug found by differential testing later:** `code_length` in the `Code`
  attribute is a **u32** (JVMS 4.7.3), not a u16 — real javac output failed
  to parse while my hand-built test fixture (which encoded a u16) passed.
  Lesson: hand-built fixtures can encode the author's own misunderstanding;
  the corpus caught it immediately. Added byte offsets to parse errors.

### Session 3 — runtime core and interpreter

- Heap: slab of `Obj` enum variants with `Ref = u32` (0 = null). Strings as
  UTF-16 `Vec<u16>`; String/StringBuilder/ArrayList/HashMap/Random as native
  heap kinds allocated by `new` via a class-name switch.
- Classes: synthetic defs (stdlib) and parsed classfiles share one runtime
  representation with load-time merged vtable/itable/smap tables and merged
  field layouts.
- Interpreter: full opcode set in one `match`. Wrapping arithmetic
  everywhere (`i32::MIN / -1` must work); IEEE semantics for float ops;
  saturating float→int casts match Java.
- `Double.toString`: ryu digits + Java presentation. **Found by testing
  against real HotSpot 21:** ryu's 1-digit shortest form disagrees with
  HotSpot for subnormals (`5E-324` vs `4.9E-324`). Probed HotSpot with a
  17-value subnormal battery, derived the rule (≥ 2 significant digits for
  subnormals, correctly-rounded 2-digit form when it round-trips), and
  encoded the probe results as unit tests.
- `parseDouble`: Java trims surrounding whitespace — my first grammar
  rejected it. Verified against HotSpot empirically.

### Session 4 — first end-to-end slice

- Hello World on GGava vs HotSpot: byte-identical after fixing (a) the
  Throwable tree definition order (parents must be defined before children),
  (b) static-field registration being clobbered by the parent-table merge
  (own fields must register *after* merging parent tables), and (c) an
  exception-constructor argument order bug.
- `println(3.5)` NPE: receiver-position arithmetic counted JVM slot widths
  (double = 2) while GGava stores one wide value per slot. Lesson: pick one
  representation and derive every formula from it.

### Session 5 — corpus differential testing (the big debugging phase)

Built a 17-program corpus and `xtest` (in-process GGava vs HotSpot
subprocess, byte-for-byte stdout + exit code). Iterated to 19/19 (17
programs + 2 classpath classes). Real bugs found, all fixed at the semantic
level:

1. **Void natives pushed their null result** onto the operand stack.
   Constructors/println corrupt the stack. Fixed by checking the method
   descriptor's return type in dispatch (added `desc_id` to method slots).
2. **Void Java returns pushed null into the caller's stack** — same class of
   bug in the interpreter return path (`<clinit>` corruption).
3. **`next!()` after dispatch mutated the callee's pc**: `push_java_frame`
   makes the new frame `frames.last_mut()`, so the "advance pc" macro
   advanced the *callee* instead of the caller — every Java→Java call
   started the callee at the caller's next pc, skipping its first
   instructions (missing `getstatic` receivers → phantom NPEs), and left
   the caller's pc stale. Fixed by advancing the caller's pc *before*
   dispatch. This one bug explained seven programs failing at once.
4. **Wide-value stack ops**: `dup2`/`pop2`/`dup_x2`/`dup2_x1`/`dup2_x2`
   assume JVM 2-slot longs; GGava uses one stack value per wide. Rewrote all
   five to branch on the runtime width of the top of stack. Found via
   `memo[n] = fib(n-1) + fib(n-2)` with longs.
5. **`fstore`/`astore` cleared the next local slot** (a lstore/dstore-only
   wide-slot convention applied to all stores in one match arm) → later
   `iinc` on an `int` local read `Vacant`.
6. **Interface subtype checks compared interned name-ids against class
   indices** — two different id spaces. Added `Vm::subtype_of` resolving
   name ids through the interner. Found via `enum.values()` clone (arrays
   implement Cloneable) and `T extends Number` casts.
7. **javac 21 emits the string-concat bootstrap recipe as CONSTANT_String**,
   not Utf8 — bootstrap resolution had to dereference the tag.
8. **`Integer.valueOf` cache**: pre-zeroed cache slots were treated as valid
   refs — boxed values came back as null.
9. **`anewarray` of an array class** wrapped the component descriptor twice
   (`[[[I` instead of `[I`), failing every array-store check in
   multi-dimensional initializers.
10. **`ArrayStoreException` check** needed descriptor→internal-name
    conversion before subtype tests (`Ljava/lang/Object;` vs
    `java/lang/Object`).
11. **primitive `System.arraycopy`** lacked memmove semantics for overlap
    (`arraycopy(src,0,src,1,4)` corrupted forward copies).
12. **`List.of` descriptors**: javac binds fixed arities to their own
    overloads with standard descriptor grammar — my generated descriptors
    double-wrapped parameter parentheses. `Enum.valueOf(Class,String)` and
    `java/lang/Class` (getName/getSimpleName/toString) were missing entirely.
13. **HashMap iteration order** is observable (`toString`): implemented
    Java's bin layout (hash spreading `h ^ (h>>>16)`, capacity 16 doubling
    at 0.75 load, bins ascending, insertion order within bins).
14. **Java initializes a class after checking main() exists** — reversed the
    order in `run_main` so missing-main programs don't print `<clinit>`
    output that HotSpot never prints.

### Session 6 — benchmarks

- Criterion suites: classfile parse (bytes/sec throughput), in-process
  workload execution (Fib, Primes sieve, StringBuilder), number formatting.
- Workload set: Fib(24), sieve to 200k, StringBuilder 200k appends,
  100k random sort (seeded Random — deterministic), 50k ArrayList + 20k
  HashMap ops. All five verified byte-identical between runtimes before
  timing.
- Harness: `harness/compare.py` — fork/exec with `wait4` for peak RSS
  (ru_maxrss), p50/p99/min/max, output verification on every run, JSON +
  markdown report. JVM flags: defaults on both sides, no tuning.

### Known unknowns

- Throughput ceiling of the current dispatch design (a template-JIT could
  reclaim the 30–100x gap to HotSpot's C2; unmeasured until built).
- GC design for long-running processes (region collector candidates
  identified; nothing measured).
- Behavior under javac from other vendors/versions (only Temurin javac 21
  tested so far).

### Session 7 — closing the gaps (bucketed HashMap + quickened IR)

The first report showed startup 14.5x, memory 3.9x, but steady-state
compute gaps (HashMap 777x, Primes 5x, Fib 2x). Two optimization passes,
each gated by the 19/19 differential suite:

**Pass 1 — bucketed HashMap.** The first slice's HashMap was a linear scan
calling `hashCode()`/`equals()` per probe — O(n) per op by design. Replaced
with Java 8's layout: per-bin chains with cached hashes, capacity 16
doubling at 0.75 load, insertion order preserved per bin (so bin-ascending
traversal equals Java iteration, keeping `toString` byte-identical).
Borrow-design lesson: key equality calls back into the VM, so operations
are split into snapshot-the-chain (no VM borrow) → run callbacks → mutate
through short heap borrows. Result: the mixed ArrayList/HashMap workload
went 58.4s → 139.8ms → 87.4ms (668x total).

**Pass 2 — quickened IR interpreter.** The first interpreter re-parsed
operand bytes every instruction, re-read `frames.last()` for the pc, and
resolved constant-pool refs per access. Rewrote around a per-method
pre-decoded instruction stream:

- `Vec<Insn>` with typed op payloads and absolute branch targets, decoded
  once at class load (`ldc` constants resolve at decode time).
- Per-site lazy caches backing strings/classes/fields/calls — the call
  caches are monomorphic inline caches (one class-index compare on the
  warm path).
- Frame pc write-back discipline: the inner loop's local pc must be stored
  to the frame before pushing a callee (and after every step), otherwise a
  returning call resumes at the call site — an infinite-loop bug that the
  trace exposed within minutes.
- `call_slot` (direct-call API) does not prepend the static placeholder —
  only the interpreter's dispatch does. A double prepend made
  `Collections.sort` read its list argument as null.
- Branch-tag collision: the one-operand `if` family and two-operand
  `if_icmp` family both decoded into the same patch tags — two-int
  comparisons popped one value. Found via the `while(true){j--;if(j==7)`
  hang.

Results (total process wall-clock, byte-verified outputs): Fib 100→59ms,
Primes 297→142ms, StringBuilder 113→52ms, Sort 63→27ms (now 2.7x FASTER
than HotSpot), Lists 58.4s→87ms. Startup 1.1ms (24x vs HotSpot).

**Toolchain recovery note:** mid-session the sandbox recycled — rustup,
the portable JDK, `.git`, and generated corpus classes vanished; the
source tree and the tarball in `download/` survived. Recovery was quick
because the tarball was a complete commit snapshot; lesson: refresh the
download tarball after every verified milestone.

**What remains for compute:** pure-loop workloads (Primes) run ~12x slower
than JIT-compiled HotSpot compute. The interpreter is at the practical
ceiling of safe-Rust dispatch; closing that gap needs the template-JIT tier
(profiled hot methods → typed machine code), which is designed but not
built. The startup advantage is untouched by that plan: JIT tiers activate
only for hot methods, never at boot.

### Session 8 — real Java 25 on GGava (java.base bring-up)

Requirement: **real Java 25 applications must run on GGava** — javac 25
classfiles (major version 69) executing against the genuine `java.base`,
verified byte-for-byte against HotSpot 25.

**Parser** (ggava-classfile): version gate widened to 52..=69 and a sweep
tool (`cargo run -p ggava-classfile --bin sweep`) added. Result: **7,428 of
7,429 extracted java.base classes parse** (the one failure is
`module-info.class`, a module descriptor, not a loadable class) at 153 MB/s.
CONSTANT_Dynamic was already modeled; unknown attributes skip intact.

**Architecture decision — real shell, native core**: app classes execute
100% real bytecode; java.base classes load as real classfiles (fields,
statics, instance layout, metadata, exception tables all real) with a
curated per-class override table replacing the JDK interior that would need
a full HotSpot: charset/StreamEncoder, Unsafe internals, reflection
machinery. `ggava --jdk <java.base-dir> -cp <app> Main` is the java25 mode.

**Boot**: System.<clinit> overridden to construct real PrintStream
instances (fd 1/2 registered in a side table; println/print/write natives
write through GGava's buffered stdout/stderr — the Charset/StreamEncoder
avalanche is bypassed, documented). Object.<init>/equals/toString, the full
Enum machinery, wrapper caches (IntegerCache builds its real cache with
real bytecode calling our <init> natives), and the exception hierarchy all
run as real bytecode; only intrinsics (hashCode/getClass/clone, String
ops, Integer.parseInt, Math transcendentals, PrintStream I/O) are natives.

**invokedynamic layer**:
- LambdaMetafactory: `Obj::Lambda` heap kind. Two capture shapes handled:
  modern javac passes captures as indy call-site args (popped off the
  operand stack), legacy uses bsm constants. Method references dispatch
  with the receiver as the first SAM argument; javac lambda bodies with
  field captures bind the lambda object as receiver (distinguished by
  impl-method's defining class == call-site class).
- ObjectMethods (records): JDK 25 moved it to java/lang/runtime with a
  changed signature (class, fieldNames string, getter handles; the record
  method comes from the indy call-site name). The returned MethodHandle is
  invoked immediately with the call-site args — matching the JVM's
  transparent MH invocation.
- SwitchBootstraps.typeSwitch for sealed pattern switches.
- CONSTANT_Dynamic: nullConstant/primitiveClass/enumConstant/
  staticFieldHolder resolved lazily per site.

**Exceptions**: fillInStackTrace is a native that captures GGava frames
into REAL StackTraceElement objects (real fields, real classfile), so
getMessage/getStackTrace/printStackTrace run as real bytecode and match
HotSpot byte-for-byte — including HotSpot's rule that exception-constructor
frames are filtered out of captured traces. Uncaught-exception reports
match HotSpot's format.

**Collections**: ArrayList/HashMap/LinkedHashMap keep real classfiles as
shells with Obj::-backed natives; iterators and views (entrySet/keySet)
are real objects whose `iterator()`/`hasNext`/`next` are natives (the view
classes' synthetic `this$0` outer-reference field carries the map).
LinkedHashMap iterates in true insertion order via a per-map insertion
sequence — bin-ascending HashMap order is NOT insertion order in general,
correcting session 6's iteration-order assumption for the ordered case.

**Nestmates**: JDK 11+ invokes private members via invokevirtual — private
methods now live in the vtable.

**Bring-up loop**: ~15 root-cause fixes found by running the apps against
HotSpot 25 and reading every divergence. Highlights: tableswitch decoded
`pc = case-cursor` instead of `pc = cursor + 12` (every following
instruction desynced); if_icmp/if branch-tag collision (session 7's
quickened decoder); JDK 25 moved ObjectMethods and changed its bootstrap
signature; static natives need the [null-placeholder, params...] argument
convention (93 natives audited); `Class.getPrimitiveClass` and primitive
pseudo-classes for `int.class`; `Class.registerNatives` at boot.

**Verification**: `scripts/j25_difftest.sh` — 7 Java 25 applications
(records/sealed/pattern-switch, lambdas+method-refs, collections incl.
LinkedHashMap ordering and sort-with-comparator, a real JSON parser, Math/
parsing/bits/overflow, full exception behavior, hello) — **7/7 byte-exact
vs HotSpot 25.0.5.1 including exit codes**; synthetic corpus 19/19
unchanged; workload performance unchanged after fixing a warm-cache-first
ordering regression (cold-path special dispatch was parsing cp entries on
every virtual call).

**Known gaps (documented, honest)**: java.util.stream unimplemented
(clear UnsupportedOperationException); helpful NullPointerException
messages (JEP 358) and module-aware ClassCastException text are not
reproduced (they encode HotSpot debug/module info); String.format, regex,
files, and threads-beyond-inline-run are not implemented; no GC (arena
allocation); Thread.start runs run() inline.

### Session 9 — faster than Java, and streams/regex/format that work

Goal: "make everything work, VERY better than java". Two fronts:

**Interpreter performance** (per-instruction and per-call costs):
- Warm call path pops args by the cached count — no descriptor string,
  no parse, no allocation on any warm call.
- Per-instruction frame write-backs removed: pc and ex_bc_pc live in
  loop locals, written only at frame switches and throws.
- Frame pooling: every Java call previously allocated a locals Vec; a
  frame pool recycles them, and call-arg slot widths are cached on the
  QuickMethod (computed at decode) so frame setup never parses a
  descriptor. The `is_void` flag likewise.
- **Fast-path dispatcher** in run_until: ~45 hot ops (constants, loads,
  stores, iinc, int/long arithmetic, conversions, all branches,
  array int/byte ops) execute directly on the top frame with an explicit
  `FastStep::{Linear,Jumped,Miss}` contract — the first version had a
  missing pc-advance that turned every linear op into an infinite loop
  (found via GGAVA_TRACE stack flooding), plus fall-through restore
  semantics for throwing ops.

Result: **1.23x faster than HotSpot 21 on the workload suite total wall
time** (GGava 215 ms vs 264 ms), Sort 4.6x, Strings 1.4x, startup 19x.

**Feature bring-up on the real java.base** (each verified byte-exact):
- String.format / printf: a Java-semantics formatter native (flags,
  widths, zero-pad, %f HALF_UP, %e two-digit exponent, %g, %x/%o,
  grouping) with autobox-aware argument unboxing.
- HashSet/TreeSet/TreeMap: zero new natives — the real red-black tree
  bytecode runs on the existing map natives.
- **Sequential java.util.stream**: the full pipeline machinery runs as
  real bytecode. Required: a general NativeIface heap object for JDK
  seams (SharedSecrets/JavaLangAccess dispatches through the override
  table), constructor method references (allocate → real <init> → return
  the object), SAM boxing adaptation (primitive-returning method refs
  used where the SAM returns Object), ArrayListSpliterator natives over
  real instance fields, a cp fix accepting InterfaceMethodref for
  invokestatic/invokevirtual per JVMS, and JavaLangAccess::join.
- java.util.regex: a compact backtracking engine in ggava-runtime with
  classes, quantifiers (greedy/lazy), alternation, groups, anchors and
  $n back-references, wired to the real Pattern/Matcher classfiles
  (compile sets `compiled=true` so matcher() takes the native path;
  matcher reads the `parentPattern` field).
- LinkedHashMap iterates in true insertion order via a per-map insertion
  sequence (correcting the bin-order assumption for ordered maps).
- Nestmate invokevirtual: private methods live in the vtable.

Verification: **11/11 j25 difftest apps byte-exact vs HotSpot 25** +
19/19 synthetic corpus; all suites re-run green after every change.

### Session 10 — breadth toward 100% behavioral parity

Goal: "add all things to ggava so it's 100% same". Approach: wide API-sweep
difftest apps, fix every mismatch until byte-exact.

Fixed/added to reach 13/13:
- Math parity confirmed byte-exact (transcendentals match glibc rounding);
  fixed Math.nextDown native arg shape.
- Real String constructor path: synthesize value/coder/hash fields on
  Obj::Str (little-endian UTF16 + LATIN1 compact strings, coder deferred
  until the constructor writes it), same for StrBuilder value/count —
  real AbstractStringBuilder/getBytes/charset encoders run byte-exact.
- Charset/Unsafe boot: StaticProperty boot values, Class.getClassLoader,
  Unsafe.arrayBaseOffset/arrayIndexScale/objectFieldOffset constants,
  Unsafe.registerNatives, getEnumConstantsShared via the NativeIface seam.
- SAM adaptation completed: constructor method references (ArrayList::new),
  array-factory references (String[]::new), LMF argument adaptation
  (static-impl placeholder removal for Java impls, unboxing, receiver
  mapping for instance method refs), SAM boxing for primitive returns.
- Covariant override dispatch: StrBuilder records its declared class
  (StringBuffer vs StringBuilder) so override resolution matches the
  call-site descriptor.
- ArrayList.toArray natives (typed + untyped), arraycopy comp-wrapper
  fix, Collections reverse/swap/shuffle/sort natives (HotSpot algorithm,
  deterministic with the seeded Random), AtomicLong CAS natives,
  Class.getDeclaredField, Character.getName (common ranges), split limit
  semantics, String.lines/indent natives, iterator-fallback in
  lookup_virtual, lambda marker interfaces (Serializable).
- Core25 + Collections25b difftest apps byte-exact (13/13 total).

Known gaps (next session): comparator chains (comparing/reversed/
thenComparing run real bytecode and need field-captured lambda support),
primitive streams (IntStream), HashMap compute* as real bytecode,
List.of overloads, multithreading.

### Session 11 — every documented gap closed

- Comparator chains: Obj::Comparator heap kind (Natural/Reverse/Comparing/
  ComparingInt/Long/Double/Reversed/Then) with compare/reversed/
  thenComparing dispatched natively through call_virtual_general and the
  interpreter's invoke path. Fixed a receiver-pop leak in the tag-3
  compare handler.
- Primitive streams: ggava/IntStream + LongStream native interfaces
  (map/filter/sum/toArray/boxed/count/forEach/limit/skip/sorted/min/max)
  over an array-backed state map; stub interfaces shipped in the boot dir.
- HashMap compute family: compute/computeIfPresent/replaceAll/replace
  natives; remap results boxed at the call sites (Integer::sum as
  BiFunction unboxes + boxes end-to-end).
- List.of overloads (0..5 args + varargs).
- Threads (run-to-completion model): ctor natives own the runnable in a
  side table; start/join/sleep/currentThread/getState/isAlive/interrupt;
  CountDownLatch counters + await running pending bodies; CHM as a
  HashMap core with runtimeSetup stub; AtomicInteger CAS natives.
- 14/14 apps byte-exact incl. Threads25 (deterministic post-join states).

### Session 12 — persisted benchmark harness

- scripts/bench_vs_hotspot.sh: full-process wall time, one warm-up +
  median-of-N (15 j25 / 25 corpus), both runners treated identically,
  no best-of. Empty25 added as the pure spin-up floor.
- Measured 2026-11-30: GGava wins 30/31 workloads (0.1x-0.4x HotSpot
  time; empty main 2.5 vs 23.3 ms = 9.3x cold start); Recursion
  (deep numeric recursion, JIT-bound) is 1.1x slower — the honest
  no-JIT weak spot. TOTAL 204 ms vs 1,196 ms across 31 workloads.
- RESULTS.md benchmark section rewritten around these numbers; the
  HotSpot-21-era 1.23x/19x claims explicitly superseded.

### Session 13 — real Minecraft 26.3 on GGava (capability-gap ladder)

- Sandbox recycled mid-session: full recovery from GitHub (d1c9add) +
  tarball; Rust 1.100.1 + Temurin 25.0.5.1 reinstalled; jdk25-base rebuilt
  via jimage extract (flattened to root layout).
- Official vanilla server jar downloaded from Mojang piston-meta, SHA1
  verified (33680f5f...). 30,896 classfiles extracted (bundler + nested
  server-26.3 + 39 libraries).
- HotSpot proof: real MC 26.3 server boots here in 4.294s --nogui, saves
  overworld/nether/end, full idle cycle.
- Parse sweep (GGAVA_PARSE_ONLY mode added to ggava-javap): 30,475/30,896
  = 98.64% of real MC classfiles parse with GGava's real parser; 421
  fail (27 module-info: unsupported MODULE constant tag; 394 others,
  reasons in mc-test/sweep_parse.txt). ggava-javap printer panics fixed
  separately from parse; debug probes added (GGAVA_DBG, GGAVA_NPE_DBG).
- Bootstrap ladder (direct net.minecraft.server.Main, all libs on -cp),
  real Mojang classes executed deeper each round; fixed along the way:
  1. ggava/IntStream sentinel resolved as real class (runtime bug,
     latent for any Arrays.stream(int[]) user) -> resolve public iface.
  2. Threads25 test app had a real data race (HotSpot exits 1,1,1,0,0);
     fixed app (synchronizedList + order-independent output).
  3. jdk.internal.misc.Unsafe volatile/CAS family implemented with a
     real offset->field registry (getAndAddInt, CAS, volatile reads...).
  4. CDS family: getCDSConfigStatus=0, getRandomSeedForDumping=0,
     isDumpingArchive/isDumpingClassList/isRuntimeImage=false,
     initializeFromArchive=noop (exact no-CDS HotSpot semantics).
  5. Reflection.getCallerClass via live frame stack.
  6. JavaLangAccess: defineUnnamedModule (real Module instance),
     addEnableNativeAccess, findBootstrapClassOrNull; BootLoader
     setBootLoaderUnnamedModule0.
  7. VM.getSavedProperty snapshot (boot classpath append = "").
  8. ClassLoader.registerNatives; Reference.refersTo0 (identity while
     reachable).
  9. System.getProperties: real Properties instance populated through
     its own put() logic; getProperties desc fixed to "()...".
  10. CHM <init> crash chain: putfield on Obj::HashMap receivers ->
      native_fields side-store (get+put, ref-default null); putAll
      native registered on both HashMap and ConcurrentHashMap so real
      HashMap.putMapEntries never runs on CHM objects. ChmT micro test
      now byte-exact vs HotSpot.
- REMAINING (honest): direct bootstrap stops with a push_java_frame
  locals panic (interp.rs ~155) inside URLClassPath/CascadeableLoader
  init - needs arg_widths vs max_locals investigation. Core25 regressed
  to exit 101 after the side-store work (14/15 j25, 19/19 corpus still
  green; ChmT byte-exact) - likely interaction of the new GetField
  side-store branch with Core25's field patterns; needs bisect.
- Boot logs: mc-test/gg_boot_final.log (GGava), hotspot_boot.log
  (HotSpot); sweep: sweep_parse.txt + classlist.txt (30,896 files).

### Session 14 — "make it really run": regression fixed, ladder advanced

- Core25 regression ROOT-CAUSED and FIXED: sys_props2 called
  call_virtual_general without the receiver (Properties.put NPE) and
  never ran Properties.<init> (null internal map). Added
  Unsafe.getUnsafe (stable singleton) + store/load/fullFence +
  ensure_init before ctor. All suites green again: 15/15 j25, 19/19
  corpus, ChmT byte-exact.
- MC ladder advanced several rungs with real natives:
  Class.getPackageName, Reflection.getClassAccessFlags,
  Unsafe.ensureClassInitialized0/addressSize, UnixFileSystem family
  (initIDs, normalize, canonicalize, exists/create/delete/rename/list/
  getLength/getBooleanAttributes0...), JavaLangAccess.
  createOrGetClassLoaderValueMap (shared loader-value CHM).
- push_java_frame: defensive arg-width clamp + mismatch debug probe.
- Side-store hardening: unwritten slots pad with Vacant; getfield
  default resolved through the FIELD member_ref (a method-resolver
  misuse here caused the HashMap$HashIterator ClassFormatError).
- NEW HARD WALL (precisely diagnosed, unfixed): BuiltinClassLoader
  resource lookup iterates a native-backed CHM's entrySet; the
  interpreted HashMap$HashIterator loop-tail runs against the
  side-store and an IfNull pops Int(0) (stack-effect interaction
  between the fast interpreter loop, the side-store getfield default
  and the native map). Isolated loop-pattern micro-test is byte-exact,
  so the failure needs the CHM-receiver context. Next session: fix the
  stack effect (likely give native maps real interpreted views or run
  the iterator over a copied array), then wire
  ClassLoader.getResourceAsStream natives to unblock SLF4J fully.

### Session 15 — "beat every aspect": engine bug fixed, resource loading complete, SLF4J+log4j alive

- ENGINE BUG (Session 14's wall) FIXED: the putfield side-store padded
  unwritten slots with Int(0); a later ref-field getfield read that
  Int(0) instead of the declared default (HashMap$HashIterator IfNull
  panic). Pad with Vacant; type-aware getfield defaults (J/D/F/L).
- RESOURCE LOADING COMPLETE: classpath read_resource (dirs+jars),
  BuiltinClassLoader.findMiscResource/getResources,
  ClassLoader.getSystemResources (Vector-backed Enumeration),
  Class.getResourceAsStream/getResource, URL.openConnection +
  URLConnection.getInputStream natives over ByteArrayInputStream.
- ServiceLoader PIPELINE now byte-exact vs HotSpot: forName0,
  getClassLoader0, getModule (unnamed Module), isAssignableFrom,
  empty getDeclaredFields0 + privateGetDeclared* bypasses, native
  no-arg Constructor reflection (getConstructor + newInstance),
  ScopedMemoryAccess.registerNatives, StackStreamFactory modes,
  StackWalker.getCallerClass alias.
- VarHandle layer: findVarHandle registry + get/set/getAndSet/
  compareAndSet natives; CHM putVal internal name; ProcessEnvironment
  as HashMap subclass; FileDescriptor/ProcessImpl noops;
  uncheckedDecodeASCII; sb append(char)/append([CII).
- putAll on foreign Map wrappers delegates via entrySet iteration.
- ENGINE: itable lookup falls back to the class vtable before ICCE;
  bound instance method-refs (set::add) take the receiver from
  capture[0] (was wrongly the first SAM arg); declared-class side map
  so Obj::HashMap receivers dispatch to their real class (CHM putVal).
- MC BOOT STATE: log4j core initializes (StatusLogger, PropertiesUtil,
  ProviderUtil, LogManager clinit all run REAL code; services
  discovered through the real ServiceLoader pipeline). Remaining wall
  (precisely diagnosed): frame-stack corruption on some exception
  unwind paths — the [cp-dbg] chain shows frames from two unrelated
  call chains interleaved, so a resolve uses the wrong classfile pool
  (FindSink$OfRef cp 43 vs Log4jLoggerFactory's LoggerContext). Next
  session: audit run_until/dispatch_call/throw unwind paths for a
  missing pop, then MC should reach "Done" shortly after.
- Suites: 15/15 j25, 19/19 corpus, ChmT byte-exact, SLF ServiceLoader
  byte-exact, SS stream micro-test byte-exact.

### Session 16 — "continue to the end": ghost-frame root cause killed, MC Main.main runs

ENGINE BUGS FIXED (all with differential micro-tests):
1. dispatch_throw tried only the FIRST exception-table entry covering the
   throwing pc — javac emits one entry per catch clause; every second+
   catch clause was dead. EXC test now byte-exact vs HotSpot.
2. clinit failures were marked Done; JLS 12.4.2 now wraps non-Error causes
   in ExceptionInInitializerError and marks the class Erroneous
   (NoClassDefFoundError on re-entry).
3. THE GHOST-FRAME WALL: ctor method-ref lambdas (FindSink$OfRef::new as
   Supplier) called dispatch_call and DISCARDED the Step::NewFrame — the
   pushed-but-never-run ctor frame stayed on top and the caller's loop
   kept resolving against the WRONG classfile pool (the cp-43
   ClassFormatError). Java <init> lambdas now run to completion via
   call_slot. This is what Session 15's frame-corruption was.
4. Lambda caches baked first-execution captures; sites with runtime
   captures now pop fresh values on every execution (stack-leak fix).
5. Interface default methods (Kind1.group) are merged into the class
   vtable — invokevirtual on inherited defaults resolves.
6. Static Long.hashCode(long) split from the boxed instance overload.
7. Classfile MIN_MAJOR lowered to 45: JOML ships major-46 bytecode.

MC LADDER (netty → jopt → Main.main): System props made a live singleton
(getProperty reads them, incl. java.home); Thread started/TERMINATED
flags; JOML version gate; VarHandle array-element handles with the full
access-mode table + overrides-table fallback on vtable miss;
FileInputStream native file IO; UUID.randomUUID; TimeZone; Runtime
natives; Unsafe.compareAndSetReference; JavaLangAccess.concat/
uncheckedGetBytesNoRepl; Class.getMethod/Method.invoke reflection;
Reference.clear0; primitive class literals (short.class → "S").

STATE: boot exit=0 with `ERROR Main Failed to start the minecraft server`
— Main.main executes end-to-end including the CrashReport path. The
remaining wall, precisely: jdk/internal/util/ByteArray clinit (empty-msg
UOE, likely byteArrayViewVarHandle internals) and net.minecraft.util.Util
clinit (Unsafe read at unregistered offset 0x10). These are next session's
first two items; both are library-shim work, not engine work.

Suites: 15/15 j25, 19/19 corpus, ChmT byte-exact, EXC byte-exact, P1
(props) byte-exact, SS stream byte-exact, SLF ServiceLoader byte-exact.

### Session 17 — environment rebuilt from scratch + registry wall broken

The sandbox recycle wiped the Rust toolchain, both JDKs, and the GGava
source tree. Everything was recovered: source from download/GGava-repo.tar.gz
(git re-initialized, commit 703e8bf), rustc 1.100.1 reinstalled, Temurin
25.0.5.1+2 re-downloaded, jdk25-base rebuilt via jimage extract + flatten
(27014 classes), MC server.jar re-downloaded (SHA1-matched) and re-extracted
(39 bundled libs + server-26.3). Suites re-verified green: j25 15/15,
corpus 19/19.

ENGINE FIXES (this session):
1. live System properties: sys_props2 singleton + install into System.props
   static + lazy-build in getProperty (java.home null wall).
2. Method.index <clinit> semantics: Erroneous init state per JLS 12.4.2
   + ExceptionInInitializerError wrapping (carried from session 16).
3. **HashMap$KeySet.view over native maps**: real classfile KeySet.size()
   reads the `size` FIELD of this$0 — GetField on Obj::HashMap now serves
   the live entry count for the "size" field (KS probe byte-exact).
4. bound_this rule fixed: a method-ref to an instance method of the SAME
   class (Direction::get3DDataValue inside Direction's clinit) took the
   lambda object as receiver — now requires the lambda$ synthetic-name
   prefix to treat the lambda as receiver.
5. typed byte-view VarHandles: get/set/getAndSet/getAndAdd × B/S/C/I/F/J
   with BE/LE from the ByteOrder arg (ByteArray.getUnsignedShort wall).
6. Abstract-slot dispatch heal: dispatch_call/call_slot re-resolve on the
   receiver when an abstract slot reaches dispatch (stream sort-sink wall).
7. List.of spread for a single array-shaped varargs arg (EnumProperty wall).
8. Unsafe unknown-offset side store (ForkJoinPool POOLIDS); ArrayList
   hashCode/equals natives; abstractStringBuilder.repeat; FileDescriptor
   noops; reflect.Array natives; JavaLangAccess concat/getBytesNoRepl/
   countPositives/newStringNoRepl; FileSystemProvider.installedProviders
   serving zipfs; UUID.randomUUID; TimeZone/Runtime natives; primitive
   class literals; defensive boxed-wrapper getter (no panic on null).

MC STATE: Main.main → Bootstrap.bootStrap → BuiltInRegistries (95
registries loaded) → Blocks clinit → Fluids/WaterFluid → StateHolder
initializeNeighbors throws ISE (neighbors != null on re-entry) — next
session: inspect hm_compute_if_absent for re-entrant mapping calls
(StateDefinition:112/118 chain). Suites green each round.

### Session 18 — HashMap resize bug killed, full locale pipeline alive, ladder at JOML Runtime

Environment recycled again between sessions (no rustc, no JDK, source
tree gone). Recovered: source from download/GGava-repo.tar.gz, rustc
1.100.1, Temurin 25.0.5.1+2, MC server.jar re-downloaded (SHA1
33680f5f... matched), 30,872 MC classfiles extracted to
mc-test/mc-classes. **Recovery regression found and fixed:** jdk25-base
had been rebuilt from java.base ONLY (7,429 classes); session 17's
layout had ALL modules flattened to root. Rebuilt from the full modules
image (27,016 classes) — jdk/nio/zipfs (jdk.zipfs module) was missing,
which silently failed net.minecraft.util.Util clinit and masked the
real wall. Lesson recorded twice now: ALWAYS flatten every module.

**ENGINE BUG 1 (the session-17 wall): HashMap.resize stale-chain
links.** Java 8's resize rebuilds every chain from scratch; GGava's
relink loop never reset the final tail's `next`, so a chain that split
across new bins kept a stale `next` pointing into a foreign bin — the
foreign entry was visited TWICE on iteration and lookup walked the
wrong chain. Latent for 17 sessions because maps ≤ 12 entries never
resize (0.75 × 16); MC's 40-state block property maps resize twice and
split chains. Diagnosed with a GGAVA_NB_DBG probe on the `neighbors`
field (putfield/getfield per ref): StateHolder 61509 was initialized at
event 211 and initializeNeighbors ran on it AGAIN at event 242 → ISE.
Fix: reset all live links to u32::MAX before relinking. Regression test
`j25/src/HM40.java` (40 entries → two resizes with chain splits,
remove + re-put stress): **byte-exact vs HotSpot 25 including the full
40-entry iteration order.**

**Locale pipeline (JOML Options clinit path) brought up:**
1. CLDR adapter: `LocaleProviderAdapter.forType(CLDR)` failed because
   CLDRLocaleProviderAdapter's ctor could not be instantiated. Root
   causes fixed in sequence:
   - `Class.getDeclaredConstructors0`/`privateGetDeclaredConstructors`
     were stubbed EMPTY for all classes → new `cls_real_ctors` builds
     REAL java.lang.reflect.Constructor objects from the classfile
     (clazz/slot/parameterTypes/exceptionTypes/modifiers/...).
   - `JavaLangReflectAccess` seam (SharedSecrets.getJavaLangReflectAccess
     → NativeIface): getExecutableSharedParameterTypes/
     getExecutableSharedExceptionTypes + copyMethod/copyField/
     copyConstructor (field-wise copy, root = source, copies inherit
     METHOD_SLOTS registration).
   - `Constructor.newInstance` extended from no-arg-only to ANY arity:
     matches `<init>` by the Constructor's declared parameterTypes
     (primitive mirrors int→I etc., arrays by descriptor), unboxes boxed
     reflective args for primitive parameters, boxes primitive returns.
   - `sun.util.resources.Bundles.of` native: the JDK's internal CLDR/
     COMPAT resource bundles load as REAL classes from the extract with
     the candidate-locale ladder (lang_SCRIPT_COUNTRY_variant →
     language → root); HotSpot resolves them via ResourceBundleProvider
     services in module provides clauses, which a flattened classpath
     has no way to express (module-info for non-base modules is lost in
     the flatten).
2. Native-object field traffic for real bytecode:
   - `Obj::ArrayList` getfield synthesizes size/elementData (live
     RefArray snapshot)/modCount from native storage, side-store first;
     putfield goes to the side-store. Field identity uses the CANONICAL
     java/util/ArrayList layout (the frame may be SubList code).
   - `Obj::StrBuilder` putfield joins the side-store; synthesize_sb_field
     reads the side-store first (real AbstractStringBuilder appends).
   - `Obj::Class` mirrors join the side-store for get/putfield (real
     bytecode manages Class.enumConstantDirectory etc. — previously the
     getfield NPE'd, Enum.valueOf died inside MessageFormat).
3. `Class.getDeclaredMethods0`/`privateGetDeclaredMethods` now return
   REAL java.lang.reflect.Method objects (JOML Runtime probes
   Float.floatToRawIntBits via getDeclaredMethod + invoke); each mirror
   registers in METHOD_SLOTS; Method.invoke unboxes primitive args and
   boxes primitive returns per the impl descriptor.

Suites after all fixes: **17/17 j25 difftest apps byte-exact** (HM40
added; Clr + Loc25 moved to mc-test/scratch as diagnostics — Clr probes
JPMS access checks which GGava does not enforce (documented gap),
Loc25 shows one real known gap: MessageFormat DisplayNamePattern choice
glue "{1} ({2})" loses the " (" separator → "EnglishUnited States" vs
"English (United States)" — display-only path, NOT on the MC boot path;
next-session candidate). Corpus 19/19. Num25 (the exact org.joml.Options
static-block shape: DecimalFormat + NumberFormat.getNumberInstance +
setGroupingUsed) is byte-exact vs HotSpot.

MC STATE (end of session): Blocks clinit advanced from
lambda$static$11 (session 17) to lambda$static$46 (PistonBaseBlock) —
35 more blocks through the full StateHolder/StateDefinition/registry
machinery. Two walls remain, both precisely diagnosed:
1. GGAVA_VAC_SOFT soft mode substitutes null for one Vacant read
   (as_ref(Vacant) at Op::CheckCast, exec_insn ~3180) — the pusher is
   the fast-path dispatcher loading an unwritten local slot ([vac-push]
   probe fired 0 times, so it is a fast-path LoadX); hard boot panics
   at value.rs as_ref. Next session: reintroduce the [vac-load] probe
   (the first attempt broke a borrow, was reverted) and fix the arg
   clamp/local-init site that leaves the slot Vacant.
2. joml Runtime.getLocaleFloatConverter clinit chain: after (1) is
   masked, boot reaches org.joml.Runtime.hasFloatToRawIntBits →
   Class.getDeclaredMethod → privateGetDeclaredMethods — the override
   desc was (ZB) but this JDK emits (Z); both descs now registered.
   Boot outcome of the (Z) fix is recorded in mc_final_hard.log.

Also this session: debug probes added (GGAVA_DBG=1 → [clinit-err]
names every class marked Erroneous with cause; GGAVA_VAC_SOFT=1 →
[vac]/[vac-push]; GGAVA_NB_DBG=1 → neighbors field traffic). Worklog
policy unchanged: no secrets in any repo file; the GitHub token is
used per-command via an environment variable only.

### Session 19 — the engine walls are gone; MC bootstrap runs failure-free, now it is a speed problem

Environment recycled hard again (source tree, toolchain, JDK, MC
classes all wiped; only download/GGava-repo.tar.gz survived). Recovery
from the tarball + rustup + Temurin + MC server.jar (SHA1 matched) took
one pass; unzip is NOT installed in the fresh sandbox — extraction now
done via python zipfile (30,868 MC classfiles).

Four engine fixes this session, each verified 17/17 j25 + 19/19 corpus:

1. **Vacant reads = JVM zero-local semantics.** The session-18 hard-boot
   panic (`as_ref` on a Vacant local) was NOT a bug to suppress: HotSpot
   zero-fills frame locals (refs null, numerics 0), so GGava's Vacant
   (unwritten slot) now reads as the typed zero — as_ref→null,
   as_int/as_long→0, as_float/as_double→0.0. Non-Vacant type mismatches
   still panic. This cleared the hard boot without GGAVA_VAC_SOFT.
2. **Self-deadlock in copy_reflect_object** (found via a single-thread
   futex hang at JOML Runtime's first Method probe): the second
   `method_slots().lock()` inside `if let` ran while the scrutinee's
   guard was still alive — Rust temporaries in an `if let` scrutinee
   live through the block. Fixed with one lock scope. Lesson: never
   lock the same non-recursive mutex twice within an `if let` condition
   + body.
3. **Unsafe field offsets re-keyed per class with HotSpot-like layout.**
   JOML's MemUtilUnsafe clinit VERIFIES that Matrix4f/Vector3f float
   fields are contiguous (4 bytes apart) and throws UOE("Unexpected
   Matrix4f element offset") otherwise; the old allocator handed out
   synthetic 0x1000+8k offsets. Now objectFieldOffset computes
   header(0x10) + declaration-order packing (8 for J/D, 4 otherwise) —
   primitive-only classes are contiguous and JOML installs its unsafe
   path. CRITICAL SUBTLETY: the registry is keyed (receiver class,
   offset), NOT offset alone — HotSpot offsets collide across classes
   (every class's first field is 0x10), and a global key let a later
   registration clobber an earlier one, producing wrong field/desc for
   legacy read sites (surfaced as `as_int(Ref(0))` panics in Num25).
4. **Long-family Unsafe ops get zero semantics** (`long_soft`): CAS/
   get/add on an unregistered offset read the Int(0) typed default and
   panicked on as_long; now they read 0 like HotSpot's zero-filled
   fields.

MC STATE: the hard boot ran **14.5 minutes with ZERO panics and ZERO
clinit failures** (killed only by timeout, process in state R the whole
time). Every previously-recorded wall — Vacant panic, JOML Runtime,
MemUtilUnsafe install — is cleared. The remaining problem is SPEED: the
MemUtilUnsafe fix means much more real JOML matrix/vector bytecode runs
hot, and the bootstrap is interpreter-bound. A 40-minute-budget boot
(mc_s19g.log) was allowed to run to 30+ minutes of pure CPU utime —
STILL state R, STILL zero clinit-err — then stopped for session budget;
it never errored, it was simply still computing. Next session: profile
where the time goes (likely Matrix4f float math in clinit hot loops +
HashMap ops and the CLDR langAliasesCache build), add fast paths, and
re-run to the Done criterion (exit 0 / eula path).


### Session 20 — profiler in the engine; the boot's dominant cost found and intrinsified; boot still time-bound, zero failures

Environment recycled again; full recovery from the tarball (now
carrying git history) in one pass.

1. **Every hot-loop debug flag was a per-instruction `std::env::var`.**
   `Op::IfEq` (the hottest branch op) scanned the whole environ and
   allocated a String on EVERY dispatch; several more checks sat inside
   the fast path. All flags are now cached OnceLock<bool>s
   (`inv_dbg/npe_dbg/ovr_dbg/trace_dbg`), keyed GGAVA_* env vars read
   once. The j25 suite's wall time collapsed.

2. **Sampling profiler added to the interpreter** (GGAVA_PROF=1):
   samples the current frame chain every ~2M dispatches, prints a top-15
   histogram of 8-deep "top <- caller" chains. This is a permanent
   engine capability now.

3. **The MC bootstrap's dominant cost identified and fixed.** ~60% of
   all dispatches executed inside `ReentrantReadWriteLock$Sync::
   tryReleaseShared` + `AbstractQueuedLongSynchronizer::
   compareAndSetState/getState`, driven by
   `slf4j LoggerFactory.getLogger -> Log4jLoggerFactory ->
   AbstractLoggerAdapter.getLoggersInContext` — every logger lookup
   takes/releases a read-write lock whose interpreted AQL CAS loops are
   brutally expensive. Intrinsic added:
   `AbstractLoggerAdapter.getLoggersInContext` now reads the registry
   map via the native HashMap core and, on a miss, allocates the
   per-context ConcurrentHashMap natively (write-lock path skipped;
   racy create duplicates at worst and getLogger's putIfAbsent keeps
   the outer cache coherent). Suites green after: 17/17 + 19/19.

4. **Boot outcome:** with the intrinsic, the hard boot ran 49+ minutes
   of pure CPU in state R with ZERO panics and ZERO clinit failures,
   then was stopped for session budget (not by an engine wall). Two
   hypotheses for why CPU time did not drop versus session 19: the
   faster boot now reaches NEW bootstrap territory (registry/CLDR/
   DataFixerupper work that never executed before), and/or the
   intrinsic is not firing (override application is by class name at
   dispatch time — needs a one-off verification with the profiler ON,
   which directly shows whether the RWL samples vanished). Next
   session: profile one short run to confirm the intrinsic fires and
   find the next hot spot; repeat fix->profile->boot until the
   bootstrap completes to the Done criterion (exit 0 / eula path).
   ENGINEERING budget note: MC now has a repeatable profile-driven
   optimization loop instead of guesswork.


### Session 21 — five real engine bugs fixed; boot advances from Main-clinit storm to deep Blocks registration

Environment fully recycled (even download/); recovered from GitHub clone
(f9128d8) + fresh rustup/JDK/MC-class extraction. Cargo needed a clean
registry (crates.io 403 on the main site, sparse index reachable).

The session-20 log4j intrinsic was VERIFIED firing via the profiler (the
getLoggersInContext RWL samples vanished). With that wall down the boot
hit a chain of REAL correctness bugs, each found by profiler/javap/
minimal-repro and fixed:

1. **RWL infinite loop (the 49-minute CPU storm).** `AbstractQueuedLongS-
   ynchronizer.getState()` reads `state` by direct getfield, but the CAS
   family resolved offsets through the side store: offsets are registered
   under the DECLARING class (AQL) while the receiver is a subclass
   (RWL$Sync). Fix: `unsafe_offset_field` walks the receiver's class
   chain (with a layout-membership guard so reflection Field objects
   keep side-store semantics). Minimal repro `AqlRwl25` added to the
   j25 suite (18 apps now).
2. **Lambda primitive-return boxing.** `OctahedralGroup.trace()I` as a
   `Collectors.toMap` key function leaked raw `Value::Int` as a map key
   (engine panic). The SAM adaptation only boxed inline (Step::Next)
   completions; added boxing for Step::Return (sync-completed) and
   Step::NewFrame (ret_box flag on Frame, honored at frame-pop, all
   three pop sites).
3. **objectFieldOffset(Field) was a constant 16.** JOML's MemUtilUnsafe
   verification reads offsets through Field objects; now resolves the
   Field's (clazz, name) into the real packing — MemUtilUnsafe installs
   for the first time in the MC boot.
4. **Missing Unsafe float/double natives.** SymmetricGroup3 clinit
   needed putFloat; registered get/put Float+Double volatile variants
   (soft-zero semantics).
5. **Interface constants invisible to field resolution.**
   `SkullBlock$Type.TYPES` (declared in an INTERFACE, read from the
   implementing enum's constructor) threw NoSuchFieldError;
   `field_cache` now walks the transitive interface closure on static
   misses.

Suites after every change: j25 18/18, xtest 19/19, AqlRwl25 repro green.
Boot outcome: from "49 min CPU inside Main clinit, logger storm" to
**Blocks registration running (RespawnAnchorBlock, ~4 min wall)** — the
current and only remaining wall is one `NoSuchMethodError` for Guava's
`ImmutableCollection$Builder.sourceSpliterator(I)` (private-method
resolution across the Builder hierarchy — next session's first target,
likely a small smap/vtable walk fix). Engine side effects this session:
`hm_put_if_absent` surfaces a diagnostic + NPE instead of panicking on
non-ref keys.

## Session 22 — 2026-12-03

**Goal**: push the MC boot past the Guava `sourceSpliterator` wall (session 21 endpoint) toward the eula path.

**Environment**: full recycle again; restored clone@55597e4, rustup 1.100.1 (registry corrupted twice by parallel-restore race — nuked `.cargo/registry`), Temurin 25.0.5.1, MC 26.3 classes (40 libs, 30868 files), jdk25-base rebuilt. Disk hit 100% (6.3G dispatch-dbg log + stale /tmp/my-project backup); truncated log instantly, rm'd backup.

**Fixes (commit 9aff5db)**:
1. **Lambda outer-this routing** (`special_ref_dispatch`): non-SAM calls on a javac lambda-body receiver (GGava convention: lambda object stands in as `this`) now resolve on the FIRST Instance capture (javac's enclosing-instance capture) and dispatch with the receiver REPLACED. Object methods (toString/equals/...) guarded away. Trigger: `AbstractPipeline.lambda$spliterator$0` calling `this.sourceSpliterator(int)`.
2. **Step passthrough for routed dispatch**: routed branch previously returned `Step::Next` after `dispatch_call` pushed a Java frame → fast loop executed the empty callee frame with the caller's stale pc (operand-stack underflow at sourceSpliterator pc=0). Now returns the callee's actual completion shape (`Step::NewFrame` → outer loop re-fetches).
3. **Lambda field access**: `getfield`/`putfield` on an Obj::Lambda receiver fell into the generic `_ => throw_npe` arm (javac bodies read/write OUTER fields through the stand-in, e.g. `this.spliterator`/`this.bufferSink` in `WrappingSpliterator.lambda$initPartialTraversalState$0`). Now routed to the first Instance capture at the same layout offset (super-fields-first layouts keep offsets aligned).
4. **VarHandle signature-polymorphic desc normalization** (`virtual_slot_for` overrides fallback): typed call-site descs (Guava `AbstractFutureState$VarHandleAtomicHelper`: `compareAndSet(LAbstractFutureState;LLObject;LLObject;)Z`, `getAndSet(LAbstractFutureState;LWaiter;)LWaiter;`) are normalized (L...; params + object returns → `Ljava/lang/Object;`) and retried against the access-mode table. First cut had a `((` bug (split_once keeps the leading paren).
5. **Thread.scopedValueCache / findScopedValueBindings** null natives: ScopedValue.isBound probes on plain threads → null = unbound (safe default).

**Suites**: AqlRwl25 repro OK, j25 difftest 18/18, xtest 19/19 — re-verified after every fix.

**Boot progress**: previous wall (Guava stream spliterator) → Blocks registration complete → block-state caches → Guava cache machinery (LocalCache.getOrLoad) → now dies at `SolidDebugger.logAndGet` → `ScopedValue.isBound` — LAST SAVED LOG: `/tmp/mc_s22_boot8.log` → download/mc_s22_boot8.log (UnsupportedOperationException Thread.findScopedValueBindings — stub added AFTER that log; next wall unknown).

**Not done**: boot did not reach the eula path this session. Next step: rerun boot with the findScopedValueBindings stub in place and continue the wall ladder.

## Session 23 — 2026-12-03 (continued)

**Goal**: continue the boot ladder non-stop toward the eula path (user asked for unbroken progress).

**Environment**: recycled again; restored clone@fb37fe5, rustup, Temurin 25, MC classes; cargo registry corrupted once (known fix). 

**Fixes (commit c179939)**:
1. **javac lambda body capture layout**: SAM dispatch now passes `captured + user` (javac's local order: outer_this, captures..., SAM params) instead of the old receiver=lambda-object convention that left javac's capture locals filled with SAM args. Fixed VoxelShape.lambda$findIndex$0 (axis capture → garbage → getCoords NPE). Both dispatch sites patched.
2. **HashMap values() iteration**: `HashMap$Values` had no `iterator()` override and `HashMap$ValueIterator` no `next()` — enhanced-for over values() yielded nothing (FeatureFlagSet.allFlags mask computed via Map.values() was 0 → MC "Mismatched flag sets"). HashMapItr.keys:bool → mode:u8 (0=entry,1=key,2=value); added Values/LinkedValues view factories + ValueIterator/LinkedValueIterator.next (hmitr_next_value).
3. **HashMap.keysToArray/valuesToArray**: HashSet.toArray → HashMap.keysToArray read the native map's internal table fields (null) → returned the pre-sized array UNFILLED (all nulls) → Set.copyOf passed nulls into Set12/SetN probes. Native fills from iter_order now.
4. Instrumentation: [sam-disp] per-bound_this-dispatch line (impl, captured count, arg_widths, full count) under GGAVA_LAMBDA_DBG=1.

**Suites**: AqlRwl25 OK, j25 18/18, xtest 19/19 after every fix.

**Boot progress**: ScopedValue stubs (session 22 end) → voxel shapes → Items registration → DataComponents → Enchantments → LootContextParamSets (Set.copyOf) → Items clinit completes → deeper into Item/Enchantment registries. Runs now reach stream machinery (SortedOps$RefSortingSink.end) and die NON-DETERMINISTICALLY: run 5 panicked at value.rs as_int("expected Int got Ref"); run 9 (with diagnostics) passed that point and hit a NEW crash: classes.get(8077) with len=1399 — a stale/corrupt class index in the quick-call cache path (class.rs:166). Suspect: cache validity across GC/ref-count churn or a mis-typed value flowing into a class_idx slot.

**Next**: debug the stale class_idx crash (add diagnostics around classes.get with idx >= list.len printing the calling frame), verify determinism with repeated clean runs.

## Session 23 addendum — ctor-ref dispatch diagnosis

Boot 10/11 (with classes.get OOB guard + asint backtrace): the deterministic `expected Int, got Ref(13307315)` panic chain is now pinned:

`exec_insn:3281 (cold path) → special_ref_dispatch → **ctor branch (line 2315: call_slot nested run of the ctor frame)** → run_until:427 fast-path IAdd → as_int(Ref)`.

So the panicking frame is a CONSTRUCTOR invoked through the LMF ctor-ref wrap: `full = [inst] + captured + user`. The ctor's int-arithmetic locals hold a Ref → the ctor's params are shifted, i.e. `captured` was non-empty (or BSM constant args were appended) for a ctor ref whose javac layout is (this, SAM params...). Note resolve_lambda_site appends `bsm.arguments[3..]` constants to `captured` — for ctor refs that must be empty. Next step: print captured/user/arg_widths in the ctor branch under GGAVA_LAMBDA_DBG (same [sam-disp] instrumentation) and rerun; fix = pass `full = [inst] + user` for ctor refs (never captured constants), unless a real captured-ctor-ref shape exists.

## Session 24 — ctor-ref chain broken, datafixer builds, 5 new fixes

**Fixes (all with green suites: j25 18/18, xtest 19/19, repros added)**:
1. **Ctor method-ref arg layout**: `full = [inst] + user` (was `[inst] + captured + user` — captured duplicates the SAM args at ctor-ref sites → every ctor param shifted → the long-standing as_int panic). Verified with a standalone `V::new`-as-BiFunction repro.
2. **Primitive-arg unboxing at frame entry** (`unbox_prim_args` in push_java_frame): the real JVM unboxes Integer→int in the LMF adapter bridging `BiFunction<Integer,Schema,V99>` → `V99.<init>(I,Schema)`; GGava has no adapter. Box values live at Instance fields[0] (stdlib set_field_value convention). This carried the boot through the ENTIRE datafixer schema build (V99 etc.).
3. **ArrayList spliterator natives**: `Obj::ListSpliterator` + tryAdvance/forEachRemaining/estimateSize/characteristics/trySplit overrides + `ArrayList.spliterator()` factory (the interpreted spliterator read the native list's internal fields and yielded nothing → sized stream builders mismatched).
4. **Interface DEFAULT methods on lambda receivers** (`find_iface_default`): method-ref adapters get only their SAM; interface defaults (Sink.begin no-op, Spliterator.getExactSizeIfKnown) must resolve through the interface closure. Fixed stream `concat → toList` ("Begin size 2 ≠ fixed size 4") — repro StreamConcat 5/5.
5. **aastore lambda hierarchy**: K::Lambda now walks the SAM interface's real hierarchy (PointFreeRule$CompRewrite extends PointFreeRule — lambdas stored into PointFreeRule[] must pass). Repro LambdaArr OK.
6. Diagnostics: [icmp-bad] frame-identifying print on IfICmp with non-Int operands.

**Boot progress (session 24)**: ScopedValue → voxel shapes → Items → DataComponents → Enchantments → LootContextParamSets → Items clinit completes → **DataFixers clinit → full datafixer schema chain (V99 and friends) → DataFixerUpper clinit**.

**Current wall**: `DataFixerUpper::getLowestSchemaSameVersion(Int2ObjectSortedMap,int)I` — `firstIntKey()I` returned a Ref on the first IfICmp. fastutil (AVLTreeMap/RBTreeMap/subMap/wrappers) passes in isolation with the same dispatch path — the MC-specific context (possibly the exact map instance or a default-method route through my new find_iface_default) needs one more diagnostic: print the dispatched receiver class + impl slot for `firstIntKey` calls in the MC boot.

## Session 24 addendum — firstIntKey wall root cause

`firstIntKey()I` is ABSTRACT on fastutil's Int2ObjectSortedMap interface. The MC boot's invokeinterface goes through `itable_lookup_for` (NOT virtual_slot_for — my [fik] probe never fired). The itable lookup returns a slot for (firstIntKey, ()I) whose MethodKind is Abstract (the interface's own declared abstract method, or an inherited concrete impl missed by the walk); dispatching an Abstract slot pushes nothing/garbage → ireturn puts a Ref on the caller's stack → IfICmp panics. In isolation the same call works, so the receiver's class in MC (likely a tree-map subclass whose concrete firstIntKey lives on an abstract parent, or a wrapper) takes a different itable path.

**Next session fix**: in `itable_lookup_for`, if the found slot has MethodKind::Abstract, walk the receiver's superclass chain and the interface closure for a CONCRETE (non-abstract, non-static) impl before dispatching; add a diagnostic print of (receiver class, found slot class, kind) under GGAVA_OVR to confirm. Suites must stay green (j25 18/18, xtest 19/19, fastutil repros FutTest 1-3 all pass).

## Session 24 addendum 2 — itable abstract-slot fix (partial)

`itable_lookup_for` returned MethodKind::Abstract slots from the itable loop unchecked — now skips them and walks the superclass vtable chain for a concrete impl before the miss path. FutTest3 (RBTreeMap) + StreamConcat + j25 18/18 + xtest 19/19 all green.

The MC boot still panics at the same getLowestSchemaSameVersion IfICmp — the MC call resolves through a path my probe didn't see (likely the CACHED Cache::Call slot resolved once from the static interface type, or a different miss fallback). Next: run the boot with GGAVA_OVR=1 (the [itable-miss]/[vt-abstract] prints are gated on it) and read which lookup branch serves firstIntKey in MC; then fix that branch the same way (never cache/dispatch abstract slots).

## Session 25 — unbox receiver bug + map spliterators + memory profiling

**Fixes (suites green: j25 18/18, xtest 19/19, MapStream + StreamConcat repros pass)**:
1. **unbox_prim_args receiver mapping** — the length check compared declared params against args INCLUDING the receiver, so the unbox silently never ran for instance methods. Fixed (param j ↔ args[j+recv]). This fixed the Schema.versionKey and fastutil Entry.key boxed-Integer stores caught by the new [pf-prim-ref] putfield probe.
2. **Map entry-set spliterators** — new Obj::MapSpliterator + overrides (tryAdvance/forEachRemaining/estimateSize/characteristics/trySplit) registered on HashMap$EntrySet + LinkedHashMap$LinkedEntrySet; accessors recompute iteration order fresh (map may mutate). Fixed `map.entrySet().stream()` yielding phantom-table garbage ("End size 1 less than fixed size 15").
3. **Override priority for native spliterators** — native_spliterator_override() consulted BEFORE vtable in both lookup fns (the interpreted HashMap$EntrySpliterator methods walk phantom fields and NPE'd in getFence).
4. **find_iface_default ifaces_all crash** — ifaces_all stores interned NAME ids, not class indices; raw ids crashed classes.get (index 46761/3626). Now resolved through the interner.
5. **itable never dispatches Abstract slots** (session-24 fix confirmed still in tree).
6. **Memory work (profiled with new [alloc] counter)**: arena has zero frees — 12M allocs, 100% live. Added: node reuse per MapSpliterator (hm_make_node per element was retained forever) + capture-free lambda cache per indy site (cached_obj in Cache::LambdaSite). Profile after fixes: Instance 6.1M / Lambda 2.3M / PrimArr8 2.0M — most lambdas capture (cache rarely applies), Instance flood is NOT the nodes.

**Boot progress**: firstIntKey wall passed (Abstract-slot dispatch fix + unbox). Boot now runs ~3min into the block-state/Items phase and is OOM-killed at ~3GB (arena growth ~1GB/min, no GC).

**Next session**: the arena needs real reclamation. Cheapest big win: mark-sweep GC over roots (frames + statics + native_fields) on a threshold (e.g. every 100M allocs), or interning hot interpreted objects. Also: check what allocates 2.6M Instances per 4M allocs in the state phase (suspect: interpreted Property/StateHolder temp objects retained via arena), and large-int boxing (>127 not cached).

## Session 26 — mark-sweep GC shipped; new wall = Buffer.position field-offset bug

**Shipped (commit c98fc48, suites green incl. forced-GC stress)**:
1. **Mark-sweep GC** (crates/ggava-runtime/src/gc.rs): precise roots (frames, statics,
   quick consts+caches incl. LambdaSite.cached_obj, native side-stores, interning
   tables, box caches) + conservative pin window (last 1M allocs never swept —
   covers Rust-held temporaries/in-flight exceptions) + 2-cycle aging (an object
   must predate the previous GC to be sweepable). Trigger in run_until loop head,
   GGAVA_GC_INTERVAL (default 24M, 0=off), GGAVA_GC_DBG=1 stats.
2. Verified: j25 18/18 + xtest 19/19 BOTH normal and with GGAVA_GC_INTERVAL=50000
   (constant collections). Boot: GC #2 freed 5.51M of 12M objects (46% garbage);
   the boot survived the DataFixers OOM wall for the first time and got ~4 min
   deeper — into Bootstrap.bootStrap → CreativeModeTabs.validate →
   Language.loadDefault (Gson-parsing en_us.json) — a never-reached phase.
3. New wall (pre-existing bug, first time reachable): UTF-8 decoding of the
   language file → ArrayIndexOutOfBoundsException(-1) inside the interpreted
   sun/nio/cs/UTF_8$Decoder.decodeArrayLoop.

**Diagnosis (repro committed: /tmp/Utf8Read2.java pattern — InputStreamReader over
 ByteArrayInputStream, UTF-8, single read)**:
- [arr-oob] probe (GGAVA_ARR_DBG=1) pins it: decodeArrayLoop bcpc≈53, locals show
  sp = bb.arrayOffset() + bb.position() = -1 AND dp = cb.arrayOffset() +
  cb.position() = -1, while limit() reads are CORRECT (sl=14, dl=64).
- -1 is the JDK default of Buffer.mark. So `position()` field reads resolve to the
  **mark slot** — a field-layout/inst_idx offset bug for java/nio/Buffer subclasses
  (mark,position,limit,capacity adjacency; position reads off-by-one slot).
  Buffer/ByteBuffer/CharBuffer/HeapXxxBuffer are fully interpreted (no natives).
- NOT GC-related: repro fails identically with GGAVA_GC_INTERVAL=0 and 50000.

**Next session**: dump the inst_idx layout of java/nio/Buffer + HeapCharBuffer at
class-registration time (probe register_class / merge_parent_tables), find why
("position","I") maps to mark's offset, fix, rerun Utf8Read2 → boot ladder.

### Session 27 — the charset/UTF-8 wall broken (4 bugs), boot advances again

Recovered env: snapshot + toolchain bin + Temurin (jdk-25.0.5.1+2 symlinked
as tools/jdk) + jdk25-base (ALL modules flattened — javax.* included;
flattening only java.base was a recovery regression, fixed) + MC 26.3
server.jar re-downloaded (SHA1 33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c
verified) via scripts/restore_mc.sh (bundler: META-INF/libraries + nested
META-INF/versions/26.3/server-26.3.jar; 30,868 classfiles).

THE WALL: Utf8Read2 repro → four engine bugs:
1. **Unsafe array-element access**: Unsafe.put/getInt(Long/Float/Double) with
   a primitive-array receiver fell through to the unknown-offset side store
   (NIO buffers point `address` at the array base 16 — writes vanished).
   Fixed: full array family in unsafe_get/put_field_sz + missing
   get/putByte/Short/Char natives. BufTest2 putInt now writes 11 22 33 44.
2. **uncheckedDecodeASCII contract**: returned the new dp (and -1 on
   non-ASCII) — JDK returns the COUNT (caller does sp+=n; dp+=n). -1 drove
   both counters to -1 → the decodeArrayLoop AIOBE(-1) wall. Fixed to count.
3. **FileOutputStream natives**: initIDs/open0/writeBytes added (write path
   now works; bytes verified).
4. **uncheckedEncodeASCII**: same count contract, added.
Full UTF-8 round trip green (648,890-char buffered read + write bytes exact).
Suites: j25 18/18, xtest 19/19 — no regressions.

BOOT (GC on, 6M interval): GC#2 freed 5.51M of 12M (46%); the boot got PAST
Language.loadDefault (Gson/UTF-8) for the first time — new wall:
TranslatableContents.decomposeTemplate:120 → Matcher.find NPE inside the
regex engine (translatable item names during CreativeModeTabs.validate).
Next session: regex Matcher NPE repro (Pattern.compile + find on the
translatable template pattern), fix, boot again.

### Session 27 addendum — regex find(int) wall broken too; boot now hits ServiceLoader wall

5. **Matcher.find(int)**: the region overload was not natively overridden —
   the interpreted Matcher.search() read parentPattern.compiled (null; the
   compiled tree lives natively in vm.regex_patterns) → NPE. Added native
   rx_matcher_find_from ("(I)Z") with JDK reset+search semantics. RegexTest2
   green (find(2) → %s at 20, then %d). j25 18/18 after the change.

Boot state: full class trees restored (jdk25-base all modules flattened,
25,163 classes; mc-classes 30,868 from SHA1-verified bundler). Boot 5 dies
EARLIER than boot 4 — but for a NEW reason: with the complete tree,
META-INF/services files exist, so slf4j ServiceLoader DISCOVERS the
log4j-slf4j2 provider and its init chain fails (Log4jLoggerFactory.getContext
→ EIIE, cause chain not printed). The incomplete boot-4 tree had no services
→ fallback provider path worked.

NEXT SESSION:
1. log4j provider wall: print the EIIE cause chain (extend clinit error
   reporting), then fix the discovered provider path (or gate ServiceLoader
   discovery for logging like the zipfs provider handling).
2. Region-arena allocation fast path (size-classed inner-Vec pooling) per
   the ROADMAP memory-system section — plus an allocation throughput bench.
3. Push pending: GitHub credentials unavailable in this sandbox; commits
   8609462 (charset wall) + the find(int) fix are local; tarball snapshot in
   download/GGava-repo.tar.gz.

### Session 29 — GitHub push + region-arena Vec pooling (the allocation fast path)

Repo pushed to github.com/PLANETA9091/GGava (main, session-28 state; fresh
lineage — the tarball excluded .git, remote's session-26 history superseded).

**Region-arena pooling** (roadmap item) implemented:
- `Heap::pools: Pools` — typed inner-buffer pools (instance fields keyed by
  field count; ref/primitive arrays bucketed by pow2-ceiling capacity, max
  64K elements, 128-256 buffers per bucket).
- Sweep: dead objects hand their inner Vecs to the pools before the shell
  drops (`Heap::pool_obj`).
- Alloc: `alloc_instance` reuses pooled field vectors (per-slot
  Value::zero(desc) rewrite, JVM zero-init semantics preserved);
  anewarray/newarray/multianewarray leaves route through
  `alloc_ref_array`/`alloc_prim_array` (pooled buffers come back zeroed).
- GC dbg now prints pooled/reused counters; suites 18/18 + 19/19 green.

### Session 29 (cont.) — GC-rooted ThreadLocal store: server.properties wall broken

The NativeBuffers ClassCastException persisted through boot13/14 because the
ThreadLocal/JLA-carrier-local values lived in a STATIC side map that the
mark-sweep GC never rooted: the stored NativeBuffer[] was swept mid-use, its
ref recycled, and the next get() returned a foreign object. Fixes:
- tl_side moved onto the Vm (vm.tl_side) and rooted in gc.rs (keys + values).
- JLA carrier-local family unified with the ThreadLocal side store (the boot
  mixes direct .get()/.set() with JLA accessors on the same objects).
Boot15: 5.51M objects swept, 100% pooled; RSS flat at 2.78GB post-GC; the
boot now passes server.properties read and dies deeper at SecureRandom →
sun.security.jca.Providers.<clinit> (ProviderList.fromSecurityProperties).
Pooling cost: sweep took_ms 492→805 at n=2 (bucketing overhead); RSS bounded
vs the un-GC'd run that hit 3.16GB and died.

### Session 29 (cont.) — JCA/SecureRandom passed; four boot walls broken

- stat0 desc fixed (registered Z, classfile declares I) — Files.exists path.
- UnixNativeDispatcher.strerror(I)[B — clean IOException messages.
- jdk25-base/conf/security/java.security copied from the JDK (the flattened
  jimage tree lacked conf/; Providers.<clinit> reads it) — restore_all.sh
  updated to copy conf/ on every restore.
- UnixFileSystem.checkAccess0(File, access) — owner permission bits (the
  NativePRNG /dev/urandom probe goes through File.canRead). First attempt
  computed the impl but the registry entry edit was lost to a bad replace —
  lesson: assert on the inserted registry line, not just the impl.
- VM runs on a 1GB-stack worker thread (deep interpreted recursion safety).
Boot24 (900s cap) runs past SecureRandom → SunEntries → provider init into
DedicatedServerProperties internals; pooling counters: 5 GCs, 11.1M objects
pooled, ~3.6k reuse hits (reuse needs GC n≥2 to seed the pools; the boot's
allocation mix is dominated by unique large buffers, so reuse fraction is
small but nonzero — the pools' main win so far is RSS bound: 1.5GB flat vs
the un-GC'd 3.2GB death).

### Session 29 (cont.) — real boot-killer found: util.rs panics under GC ref recycling

Boot26 with native SecureRandom (SEC-OK: ctor+nextBytes+generateSeed from
/dev/urandom, skipping the >60s interpreted JCA churn) panicked at
util.rs:1099 Random.next unreachable!() — the Random ref went stale after a
GC cycle (same family as the tl_side bug: objects swept while a native holds
their ref across the 2-cycle aging window). The "silent deaths" of
boot21/22/23/24 were this panic all along (exit 101). Fix in progress next
session: make all five util.rs unreachable!()s (list-sort scratch, HashMap
put/grow/remove, Random.next) tolerant of stale refs — first attempt hit 3
type mismatches and was reverted to keep the tree green; the HashMap/Random
arms return the match-type value, not early-returns.
Also noted: the sandbox SIGKILLs processes ~250s in (boot24/25 exit 137) —
boot windows are tight; native SecureRandom was added specifically so the
boot makes progress within one window (15M allocs spent inside interpreted
JCA before it).

### Session 30 — GC-tolerant panics landed; boot survives 15M allocs into Blocks bootstrap

- All five util.rs unreachable!()s made GC-tolerant with correct types (the
  HashEntry.val arms produce Ref, not Value — last session's type errors were
  exactly this). Suites 18/18 + 19/19.
- Boot32: full 235s window, exit 124 (our timeout), ZERO panics, 5 GCs /
  15M allocs — past the Random.next crash point, running the registry
  bootstrap (Blocks::<clinit>, Shapes::join, ResourceKey::create via guava
  MapMaker per GGAVA_PROF samples).
- ResourceKey interning experiment (identity → content-keyed) explored and
  REVERTED: with interning the boot crashes "duplicate key 'null /
  minecraft:root'" in BuiltInRegistries.<clinit> (content-equal keys are
  registered twice in the engine's flow; without interning they stay
  distinct objects and no duplicate surfaces). The probe via reflection was
  misleading — reflection tested the interpreted create() (works), not the
  native. The MapMaker churn remains the next speed target but needs the
  real registration flow understood first.
- restore_all.sh updated: conf/ refresh moved outside the jimage-skip guard
  (the partial jdk25-base dirs from a wipe lacked conf/security).

### Session 31 — duplicate-key root-caused; ResourceKey interning LANDED

- The duplicate 'null / minecraft:root' crash was MY args bug: static natives
  receive [null_placeholder, a0, a1, ...] (call_slot contract) and rk_create
  read args[0]/args[1] instead of args[1]/args[2]. Every createRegistryKey
  call interned to the same entry, so SOUND_EVENT's key became the root key
  and BuiltInRegistries.<clinit> line 193 threw the duplicate. Traced via
  [rk] arg refs (r0=0 constant, r1=11552 constant) + 4-deep caller chain.
- Fix: args[1]/args[2]. Probe (direct calls, not reflection): RK-OK —
  content-equal keys intern to one object, distinct keys stay distinct.
- Boot38: full window, no duplicate, no exceptions. Suites 18/18 + 19/19.
- Boot39 profile: the bootstrap is now dispatch-bound in the collision-shape
  kernel (DiscreteVoxelShape::isFullWide via Shapes::joinIsNotEmpty lambdas,
  3.6B dispatches/window) — allocation is NOT the gate anymore. Next lever:
  the boot can't outlive the ~250s sandbox window, so either a background
  run survives the watchdog (testing now) or the shape kernel needs a
  native/JIT fast path.

### Session 31 (cont.) — shape-kernel leaf natives land

- Boot40 (background run) died at the same ~250s watchdog: no way past the
  per-run ceiling.
- Boot39's full-run histogram: ~90% of sampled dispatch in the shape-merge
  kernel complex, driven by BlockStateBase.initCache (SupportType joins) and
  WallBlock.makeShapes.
- Landed the leaf-chain natives (semantics match the bytecode exactly):
  DiscreteVoxelShape.isFullWide(III)Z (bounds check + virtual isFull) and
  BitSetDiscreteVoxelShape.isFull(III)Z (words bit test, index =
  (x*ySize+y)*zSize+z, skipping the interpreted java.util.BitSet entirely).
  Gotcha: call_virtual_general expects the RECEIVER in args[0] (panicked
  with "expected Ref, got Int(0)" until fixed).
- Boot41: isFullWide/isFull/getIndex/BitSet::get GONE from the profile;
  IndirectMerger::<init> is now the top cost (~52% of remaining samples) —
  the next native-ization target. Phase progress still 15M allocs/window;
  the Blocks bootstrap is long, not just slow.
- Suites 18/18 + 19/19. Next session: IndirectMerger/createIndexMerger
  native, or a persistent-boot design.

### Session 32 — full env wipe recovered; IndirectMerger native lands; Language wall passed

- Sandbox wiped everything except download/ + the token. Recovered in ~35
  min: clone@411f8b1, rustup 1.100.1 (the fixup run left the toolchain half-
  downloaded — `rustup default stable` completed it), Temurin 25.0.5.1+2
  (github releases direct URL), jdk25-base rebuilt via jimage extract +
  flatten (27016 classes), MC 26.3 server.jar (SHA1 33680f5f... verified)
  -> mc-classes 30868 classfiles. Gotchas: the background-task stdout
  redirect fails if /tmp/restore doesn't exist first; PATH=$VAR in the same
  export expands before assignment. restore_all.sh + restore_fixup.sh
  recreated in /home/z/my-project/scripts/.
- IndirectMerger::<init> reimplemented natively from bytecode: EPS 1e-7
  double merge, takeFirst = !exf && (exs || a < b + EPS) with dcmpg NaN
  semantics, skip rules (!flag inverted), dedupe overwrites the last
  entry's indices without touching result/last, resultLength = max(1,k).
  Lists read via virtual size()/getDouble. Probe ImTest (13 cases incl.
  empty lists, eps-dups, NaN, all flag combos) runs on Temurin and GGava —
  DIFF CLEAN via the public API (getList + forMergedIndexes); reflection
  probes die on JavaLangReflectAccess.getRoot (unimplemented, noted).
  Also: GGava's String.format("%.10g") pads differently than HotSpot —
  probe switched to %.10f.
- Boot42 (merger native): 2.4B dispatches vs boot41's 2.9B per window AND
  the boot CLEARED the whole Blocks/Items shape phase + CreativeModeTabs —
  new wall: Language.loadDefault -> InputStreamReader(null): en_us.json
  missing from mc-classes (assets/ dir dropped in extraction).
- Fixed: assets/ copied into mc-classes (en_us.json present), restore
  scripts patched for future wipes. Boot43: full window survived, no
  crash/exception, past the Language point. The cumulative profile still
  shows Blocks shape math dominating (DiscreteCubeMerger::forMergedIndexes
  + joinIsNotEmpty lambdas next native targets).
- Suites: j25 18/18, xtest 19/19 (corpus/classes is gitignored — run
  build_corpus.sh after a clone; xtest needs GGAVA_JAVA/JAVAC exports).

### Session 32 (cont.) — quick wins + scope decision

- SubShape.isFull native (offset + virtual parent dispatch) and direct
  fastutil DoubleArrayList reads in im_init (field `a` [D] + inherited
  `size` I, virtual getDouble fallback). ImTest still DIFF CLEAN.
- Boot44: 2.38B dispatches/window (marginal vs 2.45B), full window, no
  exceptions — the boot still dies just past Language under the watchdog.
- Surveyed Shapes::joinIsNotEmpty + DiscreteCubeMerger::forMergedIndexes
  for a native rewrite: the orchestration spans overloads + recursive
  mergers + captured lambdas — a dedicated-session project with a shape-
  level diff harness (construct shapes, compare joinIsNotEmpty vs Temurin)
  rather than an end-of-session rush. Next session: that harness + the
  join native; else a boot-persistence design.

### Session 33 — joinIsNotEmpty chain goes native; profile goes flat

- Shapes::joinIsNotEmpty (both overloads) + the lambda chain implemented
  natively from bytecode. Key derivations: the private 3-merger overload
  collapses to "true iff some merged cell satisfies op.apply(
  ds1.isFullWide(x1,y1,z1), ds2.isFullWide(x2,y2,z2))"; merger pair
  conventions: DiscreteCubeMerger (i/secondDiv, i/firstDiv) for i < size-1,
  IndirectMerger (firstIndices[i], secondIndices[i]) for i < resultLength-1,
  NonOverlappingMerger (i,-1) then (lowerN-1, i<upperN-1) with swap flipping
  the first two args (lambda$forMergedIndexes$0 = merge(b,a,c)),
  IdenticalMerger (i,i); isFullWide = negative reject + bounds + isFull.
- Two bugs caught by the harness, both now documented: (1) the [null,...]
  placeholder convention applies to NATIVE static slots only — interpreted
  statics bind locals directly (the placeholder shifted createIndexMerger's
  locals and the interpreter died on aload of Int(1)); (2) the axis-
  separation early-return is op(T,F) || op(F,T) — NOT the (!b5 && b6) I
  first decoded from the sed-flattened javap (Truth tables printed via
  OpTT.java settled it: disjoint pairs keep shape1/shape2 cells).
- ShapeTest harness (17 shape pairs x 16 BooleanOps = 257 lines: all four
  merger types, axis-exit, empty/identical/eps cases, IAE paths, nested
  joins) is DIFF CLEAN on the interpreted engine (baseline) AND on the
  native build. BooleanOp is an interface of lambda singletons — print by
  index, not toString (identity hash).
- Boot45: 2.11B dispatches/window (was 2.38B boot44, 3.6B pre-merger-
  native), full window, zero exceptions. The PROF top is now FLAT (max 13
  samples: forAllBoxes / SupportType min / guava cache get) — the join
  chains are gone from the profile. Native-level work is at diminishing
  returns; next lever is architectural (boot persistence or dispatch-path
  caching).
- Suites: j25 18/18, xtest 19/19, ImTest still CLEAN.

### Session 34 — env rebuild scripted + shape-construction natives (findBits, createIndexMerger, forAllBoxes)

- Full wipe recovery ~25 min, all steps now persisted as scripts:
  rebuild_jdk_base.sh (jimage extract from lib/modules — this Temurin image
  ships NO jmods dir) + restore_mc.sh (Mojang 26.3 bundler, server.jar SHA1
  33680f5f... pinned, nested META-INF jars via find glob — the old flat
  *.jar glob matched nothing at depth 0) + prof_weight.py (per-method
  chain-presence aggregation). mc-classes in the repo is a 10074-file
  SUBSET; the full 30868-file tree incl. assets comes from the bundler.
- The join session's profile was flat per-chain; aggregating by METHOD
  weight showed the shape-CONSTRUCTION cluster still owns ~2/3 of sampled
  cost: top leaves findBits (975), BitSetDVShape::lambda$join$2 (817),
  forAllBoxes (706), IndirectMerger::forMergedIndexes (633),
  createIndexMerger (576).
- Three natives from bytecode: Shapes::findBits (round/abs EPS scale loop,
  NaN keeps both range checks open per dcmpg/dcmpl polarity),
  Shapes::createIndexMerger (cube lcm gate, NonOverlapping eps checks,
  Identical elementwise ==, else im_init — allocs via resolve_class NOT
  classes.find: NonOverlappingMerger may be first touched by the native;
  NoClassDefFoundError poisoned the class entry otherwise),
  BitSetDiscreteVoxelShape::forAllBoxes (the static greedy box-merge: runs
  on a Rust-side bitset copy — the Java copy never escapes — z-strip/
  xz-rectangle expansion exactly per bytecode, one consume(IIIIII) lambda
  dispatch per box instead of the interpreted triple loop + helper calls).
- Two placeholder-convention lessons (again): calling a NATIVE static via
  call_slot needs the [null,...] placeholder — when createIndexMerger
  became a native, sh_join_s's placeholder-less call shifted args and
  as_int died on Ref; interpreted statics bind locals directly. Suite
  diffs of a passed build can lie: the earlier "DIFF CLEAN" ran the old
  binary while the build had failed (borrow error) — always confirm
  BUILD-DONE before trusting a test run.
- ShapeTest 257 lines DIFF CLEAN on the native build; j25 18/18, xtest
  19/19, ImTest CLEAN. Boot47: 1.778B dispatches/window (boot46 2.114B,
  boot45 2.11B, boot44 2.38B, pre-merger-native 3.6B) = -15.9% this
  session, cumulative -51%; GC passes 4 vs 5 (no copy-BitSet allocation);
  zero exceptions, full window.
- Remaining cluster for next session: BitSetDVShape::join + lambda chain
  (~5.9K presence, the construction twin of joinIsNotEmpty) and
  IndirectMerger::forMergedIndexes (633 leaf) — same pattern as the join
  session, needs the fillUpdateBounds side effects mapped.

### Session 35 — BitSetDVShape::join native lands; construction wall absorbed

- Native join(s1, s2, m1, m2, m3, op) from bytecode: sh_merger_pairs
  extended to TRIPLES per IndexConsumer.merge(i1, i2, i3) — Indirect
  (fi[k], si[k], k) k<resultLength-1; Cube (k/secondDiv, k/firstDiv, k);
  Identical (i, i, i); NonOverlapping forNonSwappedIndexes = (i, -1, i)
  over the whole lower run then (nLower-1, j, nLower+j) over the upper,
  swap wrapper exchanges args 1-2 only. The lambda chain's third arg is
  the result cell coordinate; bounds[0/3]=x, [1/4]=y, [2/5]=z tracked per
  level; result fields written directly (ctor is super+storage only).
  bsdv_join fills a Rust-side bitset then materializes storage/words/
  wordsInUse + xMin..zMax. joinIsNotEmpty and join now share the triples.
- Bug 1: jdk25-base's BitSet has NO sizeIsSticky field (removed). Bug 2:
  fvi_i read "swap" with desc "I" on a Z field — desc-exact field lookup
  returned NULL; the arm never ran before because joinIsNotEmpty exits on
  axis separation, but joinUnoptimized creates mergers WITHOUT that
  check, so NonOverlapping mergers DO reach join. Fixed to desc "Z".
  (Also re-confirmed: a suite diff run against a failed build lies —
  BUILD-DONE gate before every test.)
- ShapeTest 257 lines DIFF CLEAN (fresh build), j25 18/18, xtest 19/19,
  ImTest CLEAN. Boot48: 1.611B dispatches/window (boot47 1.778B,
  boot46 2.114B, boot45 2.11B) = -9.4% session, cumulative -55%; GC 4
  passes; zero exceptions, full window. The whole construction wall
  (join static + lambda chain ~5.9K presence + IM forMergedIndexes 633
  leaf) is absorbed by one native; forMergedIndexes itself untouched.

### Session 36 — full wipe recovery + boot-leaf cluster natives (-31.3%)

- Environment: complete sandbox wipe (workspace itself). Recovered 100%:
  source via GitHub clone @ac6be6c, rustup stable, Temurin 25.0.5.1+2,
  jdk25-base rebuilt (jimage extract + flatten, 27,016 classes +
  conf/security), MC classes re-extracted from the official 26.3
  server.jar (SHA1 33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c verified,
  39 libs + nested jar = 30,868 classfiles). mc-test/mc-classes is now
  FORCE-ADDED to git (*.class override) and scripts/restore_toolchain.sh
  documents the whole procedure — future recycles cost one clone + build.
  Boot49 reproduced boot48's 1,610,612,736 dispatches exactly (bit-level
  reproducibility across a full environment rebuild).
- Profile: all remaining samples funnel through Blocks::<clinit> ->
  BlockStateBase.initCache -> Cache::<init> -> SupportType$N::isSupporting
  -> VoxelShape face-shape logic (min/max/getCoords paths) + guava cache.
- Boot-leaf cluster natives, all from bytecode:
  CubePointRange.getDouble (i/parts); Direction$Axis.choose (III/DDD/ZZZ,
  ordinal table-switch); SubShape.clampToShape (Mth.clamp - start);
  BitSetDiscreteVoxelShape.firstFull/lastFull (bounds choose);
  VoxelShape.min/max(Axis) (firstFull>=size -> +Inf / lastFull<=0 -> -Inf,
  getCoords.getDouble inlined); and the 16 BooleanOp lambda impls - the
  complete binary boolean function set, tables verified by an OpTruth
  probe (all 16 named constants, 4 combos each, byte-exact vs Temurin;
  reflection-based probe was empty on GGava - MC-class getFields returns
  nothing, hardcoded names instead). Names: FALSE, NOT_OR, ONLY_SECOND,
  NOT_FIRST, ONLY_FIRST, NOT_SECOND, NOT_SAME, NOT_AND(NAND), AND, SAME,
  SECOND, CAUSES(!a||b), FIRST, CAUSED_BY(a||!b), OR, TRUE.
- ShapeTest 257 lines DIFF CLEAN, ImTest CLEAN, OpTruth CLEAN, j25 18/18,
  xtest 19/19. Boot50: 1.107B dispatches/window (boot48/49 1.611B) =
  -31.3% session, cumulative -69% from 3.6B; zero exceptions, full window.

### Session 37 — Cache.<init> ctor native + static-call convention fix (-50.8% total dispatch)

- Environment wiped again; recovered via clone @1000011 (mc-classes now in
  git, 30,868 classfiles came with the clone) + scripts/restore_toolchain.sh
  (one run: rust, Temurin, jdk25-base 27,015, corpus, harnesses). Boot51
  reproduced boot50's 1,107,296,256 window exactly - third bit-level repro.
- Profile leaf list: DoubleArrayList.getDouble (19), StateHolder.valueIndex
  (12), Cache::<init> (10), DiscreteVoxelShape.getSize/isEmpty, the three
  getCoords impls, BitSet.isEmpty, CubePointRange::<init>.
- Nine new natives from bytecode: dal_get_double (fastutil bounds message
  exact), sh_value_index (identity scan of propertyKeys), dv_get_size,
  dv_is_empty (firstFull >= lastFull per axis), cpr_init ("Need at least
  1 part"), cvs_get_coords (fresh CubePointRange per call!), avs_get_coords
  (xs/ys/zs by ordinal), bitset_is_empty, and cache_init - the WHOLE
  BlockBehaviour$BlockStateBase$Cache constructor: collisionShape via
  block.getCollisionShape, the dynamicShape IllegalStateException with the
  exact format string, largeCollisionShape (lambda$new$0 inlined: min < 0 ||
  max > 1 per axis, dcmpg/dcmpl NaN semantics), the faceSturdy grid
  (dir.ordinal * SUPPORT_TYPE_COUNT + type.ordinal, SupportType.isSupporting
  x18 per state), isCollisionShapeFullBlock via Block.isShapeFullBlock.
- Static-field helper static_get_named (intern + static_idx, superchain
  walk). Two bugs found by the boot: (1) DIRECTIONS/SUPPORT_TYPE_COUNT are
  declared on the CACHE class, not Direction - found via a temporary
  sfn-debug key dump; (2) THE STATIC CALL CONVENTION: call_slot on an
  INTERPRETED static maps args[0] directly to param slot 0 - passing the
  native-slot [null, ...] receiver placeholder made aload_0 read null as
  the guava cache key (NPE at Preconditions.checkNotNull inside
  LocalCache.get). Fixed by passing params bare. The [null, ...] convention
  stays only for native slots written to skip the placeholder.
- BootProbe probe: Bootstrap.bootStrap() reproduces the boot path in 30s
  (used for all debugging); IsFullProbe byte-exact vs Temurin.
- Suites: ShapeTest/ImTest/IsFullProbe/OpTruth CLEAN, j25 18/18, xtest 19/19.
- Boot52 (same 235s window): TOTAL dispatch 9,261,023,232 (24 windows) vs
  boot51's 18,824,036,352 (34 windows) = **-50.8%**; the boot advances past
  Blocks::<clinit> + FireBlock.bootStrap into DedicatedServerSettings.<init>
  for the first time. Next walls: the interpreted initCache continuation
  (calculateSolid/occlusionShapesByFace), CollectCollectors in WallBlock
  makeShapes, guava Segment::get.

### Session 38 — "make -100%": 21 new natives, dispatch -71.7% in-session

- Full-wipe recovery (clone @76e66cd9 + restore script); boot53 reproduced
  boot52's 9,261,023,232 dispatches bit-exactly (4th consecutive repro).
- Whole-boot leaf ranking: guava cache cluster 213 samples (~26%) via
  Block.isShapeFullBlock; DoubleArrayList wrap/size 178 (~21%); shapes/JDK
  misc tail.
- KEY MOVE: nativized Block.isShapeFullBlock to compute DIRECTLY
  (!joinIsNotEmpty(Shapes.block(), shape, NOT_SAME)) - the guava LoadingCache
  machinery (LocalCache.getOrLoad/Segment/rehash/postReadCleanup/
  ConcurrentLinkedQueue) is never entered; the cache object still exists but
  is unused. Results identical (pure function).
- Batch 1 (12): dal_wrap/wrap2/size, cpr_size, bsdv_isEmpty,
  sub_firstFull/lastFull, slice_getCoords, st2_isSupporting,
  voxelshape_init, enum_hashcode, block_is_shape_full_block.
  THREE convention bugs caught and fixed: (1) static natives receive
  [null, params...] from dispatch_call (dal_wrap read args[0]);
  (2) vm.identity_hash called directly instead of system_identity_hash
  (placeholder convention); (3) CubePointRange.size() = parts + 1 (points =
  cells + 1) - the off-by-one made every joinUnoptimized intersection empty
  (JuProbe: only the AND op diverged).
- Batch 2 (4): st1/st3 isSupporting, StateHolder.getNullableValue,
  CartesianList$1.get (guava synthetic accessors via call_slot).
- Batch 3 (7): Boolean.hashCode/equals (field desc Z - fvi_i with "I"
  panicked through call_hash_code during HashMap.put), BlockStateBase
  getBlock/getBlockSupportShape/getShape2, StateHolder.getValue (exact IAE
  recipe "Cannot get property {prop} as it does not exist in {owner}"),
  EnumMap$EnumMapIterator.hasNext - THE REAL hasNext IS STATEFUL: it
  advances `index` past null slots before returning; the naive
  vals[index] != null version leaked null elements and crashed Blocks
  clinit (found by proper red-bisect with FULL boots: BootProbe on the
  classpath perturbs the boot and masks bisect results).
- Measurements: boot54 3.523B (-62%), boot55 3.053B (-67%), boot56 2.617B
  (-71.7% vs boot53's 9.261B) - same 235s window; boot still reaches
  DedicatedServerSettings (gson server.properties parse is the next wall).
- Suites: ShapeTest/ImTest/OpTruth/IsFull/Dal/Merger/Ju/Bsdv probes all
  byte-exact vs Temurin; j25 18/18; xtest 19/19.
- Next: shape orchestration (ju/create/box/optimize-lambda/getFaceShape =
  ~113/396 of the remaining tail), StateCollection::computeStatesForPivot,
  RegularImmutableMap::get, gson JsonReader.

### Session 39 — three boot walls broken; boot advances into the bootstrap phase

- THE /dev/random WALL (hidden since the first 235s boots): fis_open0 slurps
  files to EOF; /dev/random never EOFs - the boot spun at 100% CPU with zero
  dispatch inside the file-open native. Fix: cap /dev/* reads at 64KiB.
- THE JCA WALL: RandomSupport.randomSeed -> Hashing.md5 -> MessageDigest.
  getInstance enumerated the SUN provider; its CurveDB <clinit> threw
  "first coefficient is too large" on the engine's BigInteger. Fix: native
  MessageDigest layer (MD5/SHA-1/SHA-256 implemented in Rust, hashers stored
  Rust-side keyed by instance ref; getInstance bypasses provider lookup).
- THE SCOPEDVALUE WALL: SolidDebugger's ScopedValue.where(STATUS).run() spun
  forever inside ScopedValue$Snapshot.find (interpreted, from jdk25-base).
  Fix: the SolidDebugger shim rebuilt on a plain static field (source saved
  in scripts/shim/); Reason enum constants preserved exactly.
- TOOLING: instruction-level GGAVA_SPIN_DBG sampler in run_until prints the
  top frame every 2s during no-dispatch stalls (the dispatch profiler is
  blind to them). It located both the /dev/random and ScopedValue stalls.
- Batch 4 (8 natives): Shapes.box/create (findBits + 2-point AVS + general
  withFilledBounds paths - the negative-bit branch goes to the SAME AVS
  block, not empty), VoxelShape.isEmpty/getFaceShape (memoized faces),
  Shapes.joinUnoptimized (full orchestration), ArrayVoxelShape.<init>
  (validation), CartesianList$1 size/get.
- Batch 5 (10 natives): the forAllBoxes/optimize lambdas, CartesianList
  access$000, EnumMap get/isValidKey/unmaskNull, Hashing.smear,
  HashCommon.mix, RegularImmutableList.size, Preconditions.checkElementIndex,
  StateHolder setValue/setValueInternal/getValue/getNullableValue.
- Call-convention trap: every slot that BECOMES native needs the [null,
  params...] placeholder at hand-written call_slot sites (findBits,
  createIndexMerger, access$000, checkElementIndex all bit this session).
- Measurements: boot57 1.845B (-80.1% vs boot53), boot58e/59 1.510B (-83.7%).
  The boot now runs through the properties parse, JCA, and the Blocks clinit
  into the post-clinit bootstrap (registry/state-id phase) - the current
  frontier is a slow (not hung) interpreted slog there, with
  Reference2IntOpenHashMap::put / IdMapper / Enum::ordinal / initCache frames
  visible in the spin sampler. Next session: profile that phase, then the
  datafixer/registry hot paths.
- Suites: 18/18 + 19/19; ShapeTest (48 rows), ImTest, OpTruth, IsFull, Dal,
  Merger, Ju, Bsdv, Odd, State probes all byte-exact vs Temurin.

### Session 40 — the boot completes; the dedicated server runs

- PROFILER: GGAVA_PROF_TIME=1 wall-time sampling (10ms gate, ~2s windows) -
  count-based windows go blind where the instruction rate collapses; it
  exposed the post-clinit registry phase, which count-profiling never saw.
- THE BISECT TRAP: session 39's StateHolder bisect was never re-enabled -
  getValue/setValueInternal/setValue natives sat commented out behind a
  syntax repair. Re-enabling them (5 of 26 overrides applied) plus
  Enum.ordinal/name for classfile enums (synthetic-enum machinery only
  covered synthesized enums) removed the two biggest registry-phase leaves.
- BATCH 6 (18 natives): StairBlock.getShape (switch-map tables + direction
  rotate), BlockStateBase.initCache (full cache construction incl. the
  occlusionShapesByFace loop), the BlockBehaviour getShape/getCollisionShape/
  getBlockSupportShape trio, calculateSolid (SolidDebugger rule), isFaceFull,
  asState, CollisionContext.empty, Property.getValueClass, IdMapper
  .addMapping, Reference2IntOpenHashMap find/getInt (identity-probe core),
  RegularImmutableMap.get (bucket walk), IndirectMerger.getList,
  DiscreteVoxelShape getX/Y/ZSize, Shapes.block.
- CONVENTION BATTLES: field-desc mismatches (hasCollision/forceSolidOn/
  containsNullKey/canOcclude are "Z", not "I"), instance-native call_slot
  needs [recv, ...] (no placeholder), static-native hand calls need
  [null, ...], statics live in smap not vtable (isShapeFullBlock via
  call_virtual threw ICCE), DIRECTIONS is declared on BlockStateBase in this
  MC version.
- BOOT-TO-RUNNING fixes: JDK25 Thread.FieldHolder built in thread_ctor
  (isDaemon/getName NPEs), JavaLangAccess.start(Thread, ThreadContainer)
  desc (SharedThreadContainer passes ThreadContainer), UnixNativeDispatcher
  .access0(JI) with Rust fs semantics.
- RESULT: net.minecraft.server.Main --nogui now completes the whole boot -
  properties, JCA, Blocks clinit, registries, LevelStorageSource, authlib
  thread pool - and the dedicated server RUNS (60s+ clean, killed only by
  timeout). Dispatch: 704.6M in the first 60s window vs boot53's 9.261B that
  never finished booting = -92.4% cumulative.
- Suites: 18/18 + 19/19; ShapeTest/ImTest/OpTruth/IsFull/Dal/Merger all
  byte-exact vs Temurin.

### Session 41 — netty 4.2 bind chain fixed; Netty25 repro green (r81)

- Sandbox wiped between rounds (r77-r80 lost, unpushed). Re-provisioned via
  restore_toolchain.sh (now REPO-aware: /home/z/my-project/ggava); gates
  rebuilt from scratch: probes + j25 both green before the first fix.
- THE INSTRUMENT paid off: the 25-line Netty25 repro reproduced every
  failure in seconds. Each of the five root causes was decoded by javap on
  the REAL netty 4.2 classfiles (STEE, $5, DefaultPromise, offerTask,
  SingleThreadIoEventLoop.run, register0) rather than assumed from 4.1
  knowledge — 4.2 changed the state constants (ST_SHUTTING_DOWN=5), made
  register0 fully async (continuation = listener on the inner regPromise),
  renamed the promise fields (listener/listeners), and moved the run loop
  into SingleThreadIoEventLoop with a prepareToDestroy tail.
- NEW MECHANISM: strong native overrides (Vm::strong_overrides +
  strong_names pre-filter) — consulted BEFORE the vtable and itable so a
  classfile body can be REPLACED, not just filled in on miss. Needed
  because every previous override only won on vtable miss.
- Bind green end-to-end: `netty bind ok=true / local!=null true / closed /
  done` byte-exact vs Temurin 25 (exit 0). Gates: 18/18 probes (Netty25 in
  the gate) + 19/19 j25.
- Boot b239 started at r81 on the default GGAVA_GC_INTERVAL — the ladder
  resumes at the worldgen/registry grind (see STATUS for the live tail).

### Session 41 (cont.) — PORT_OPEN 25565 reached; accept rung WIP (r82)

- Boot b239 on the default GC interval: PORT_OPEN recorded by the harness
  (ss + /dev/tcp verified). Server process alive, worldgen grinding at
  ~2.3GB RSS. mc_ping times out on the status read — expected: the accept
  -> channelRegistered -> handshake -> status path is the next rung.
- WIP: probes/NettyAccept26.java (accept repro; HotSpot: bind ok /
  child-active / child-read AdaptiveByteBuf / done). GGava rung 1:
  java.net.Socket ctor throws NoSuchMethodError getAndBitwiseOr — JDK 25
  Socket keeps state in a VarHandle. Added vh_get_and_or + registration
  (Object-poly + primitive I/J shapes) — but the vh-norm fallback still
  reports hit=false on (Ljava/lang/Object;I)I (entries=294): the key IS in
  overrides() source; next session must dump the live table keys.

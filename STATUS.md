# GGava status

A Rust implementation of a Java-compatible runtime. It runs **existing,
unmodified** Java programs: real JDK 25 classes are loaded from an extracted
`jimage` corpus, interpreted bytecode-by-bytecode through a direct
pre-decoded interpreter, with a native bootstrap surface (Object, Class,
String, System, PrintStream, Throwable, Math bits, Unsafe accessors,
reflection array natives, Enum/EnumMap/EnumSet internals, StringJoiner).

**Correctness standard:** differential testing against Temurin JDK 25.
Every probe's stdout must be byte-exact against HotSpot on the same input.

## Current state (this session)

**Difftest battery: 17 / 17 PASS** (Temurin 25.0.5.1 as golden):

Arrays1, Boxing, Collections1, ControlFlow, Enums, Exceptions, Generics1,
HelloWorld, Inheritance, Integration, Lambdas, MathOps, Records, Statics,
Streams, Strings, TryResources.

The probes cover: arrays incl. 2D/covariance/copyOf; autoboxing and the
Integer cache identity contract; ArrayList/HashSet/ArrayDeque/Map
semantics; control flow and switches; enums (values/valueOf/ordinal/
compareTo/abstract-method enums/switch incl. switch-expressions); checked
exceptions, try/catch/finally ordering, multi-catch, rethrow; generics and
reflection-based `Arrays.copyOf`; inheritance and virtual dispatch;
JSON-string-building integration; lambdas (static/instance refs, captured
locals, function composition via `andThen`/`compose`, comparators);
long/double/float math incl. overflow and NaN handling; records (toString/
equals/hashCode via the real `ObjectMethods` bootstrap path); static init
order; the stream pipeline (map/filter/collect/joining/max); `String`
APIs incl. locale-dependent casing; and try-with-resources with suppressed
exceptions.

Benchmark: see [BENCHMARK.md](BENCHMARK.md) — measured, best-of-5 wall
times. Startup 5 ms vs HotSpot's 22 ms; pure-interpreter throughput is
~25x slower than the JIT (honest, expected); output byte-exact.

## VM bugs found and fixed on the way to 17/17

- `dispatch_throw` returned from the run loop on finding a handler, silently
  abandoning nested frames; now `ThrowRoute::{Resumed,Escalate}` and the
  loop continues (the single biggest correctness fix).
- `dup_x1`/`dup_x2`/`dup2_x1`/`dup2_x2` popped one value short, leaving
  stale stack entries; `dup2`/`dup2_x1`/`dup2_x2`/`pop2` were not
  category-2 aware (long/double occupy two JVM slots). All rewritten.
- `baload`/`bastore` serve both byte[] and boolean[]; the array-op matcher
  only accepted exact pairs, so `boolean[] {true,false}` threw a bogus
  `ArrayStoreException`.
- Exceptions from `invoke`/`getfield`/`athrow`/`new` arms bypassed
  exception-table dispatch (`?`-propagation); every throw site now routes
  through `dispatch_throw`.
- `getClass()` allocated a fresh Class mirror per call, breaking identity
  comparisons (`self.getClass() != other.getClass()`); mirrors are now
  cached per class.
- `GetStatic`/`PutStatic` resolved the slot via the super chain but indexed
  the *declared* class's statics (panic when empty); they now carry the
  owning class.
- Lambda interface extraction used `rfind('L')` (breaks names containing
  'L'); proper descriptor parsing now.
- Lambda dispatch lacked LambdaMetafactory's boxing adaptation: args are
  unboxed to the impl's raw descriptor, returns boxed per the SAM's return
  type (not the indy factory's).
- `make_lambda_class` created synthetic entries for *all* interface methods,
  so default methods (`andThen`, `compose`) were hijacked into the lambda
  body; only abstract (SAM) methods route through the lambda now, defaults
  execute their real bodies. SAMs are collected transitively (e.g.
  `BinaryOperator.apply` lives in `BiFunction`), and lambda classes
  implement `Serializable` for javac's `(C & Serializable)` bridges.
- `record` bootstrap: `ObjectMethods` arg0 was double-resolved through
  `cp_class_name` (empty names); toString used the full nested name instead
  of the simple name; field-name arg is a `String` constant, not Utf8.
- `record_fields_equal` used reference identity for primitive fields.
- `MultiNewArr` popped dimension counts in reverse order.
- `System.arraycopy` forward-copied overlapping regions (ArrayList.add
  corruption); now memmove semantics.
- `Enum.valueOf`, `EnumMap.getKeyUniverse`, `EnumSet.getUniverse`,
  `Array.newArray/getLength`, `Class.getComponentType/getClassLoader`,
  `StaticProperty.getProperty` (2- and 3-arg) implemented as natives.
- `StringJoiner.toString` routes through `SharedSecrets`/`JavaLangAccess`
  (not populated); implemented directly over the joiner's fields.
- `ensure_init` now initializes superclasses first (JVMS §5.5).
- Natives are invoked exactly once (a duplicate call on the None path was
  removed); void `invokedynamic` advances pc.

## Not done yet (honest)

- No JIT: every method is interpreted (throughput gap is real).
- No GC (allocating heap, bounded workloads only), no threads, no JNI
  native-library loading, no Jar/URLClassLoader — the roadmap phases
  toward running Minecraft are not started **on this branch**.
- Class loader scans the corpus directory linearly; fine for probes, not
  for large apps.

## Note on the `legacy` branch

Earlier sessions of this project had pushed a much larger state: a
Minecraft dedicated-server boot path that reached "-92.4% dispatch" vs the
HotSpot baseline. That lineage was lost locally in a sandbox recycle; this
`main` is a clean rebuild re-validated at 17/17 byte-exact. The old tip is
preserved unchanged on the `legacy` branch (commit 69c6f4dc) for reference.

## Layout

- `crates/classfile` — JVM class file parser (major version 69 / JDK 25)
- `crates/ggava-runtime` — heap, loader, decoder, interpreter, indy
- `crates/ggava-stdlib` — native bootstrap surface
- `crates/ggava-cli` — `ggava --jdk <corpus-dir> -cp <dir> <Main>`
- `mc-test/` — the 17 probe sources; `scripts/j25_difftest.sh` runs them
- `bench/` + `scripts/bench.sh` — measured benchmark, writes BENCHMARK.md

## Environment

- `GGAVA_TRACE=1` per-instruction dispatch logging (used for panic reports)
- `GGAVA_DBG=1` call/throw traces; `GGAVA_PF=1` putfield trace;
  `GGAVA_HEAP=1` allocation trace; `GGAVA_STATS=1` dispatch/class/heap/RSS
  counters; `GGAVA_PROF=1` / `GGAVA_PROF_TIME=1` dispatch profiler windows

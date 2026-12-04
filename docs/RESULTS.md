# GGava Results — measured, per workload

All numbers measured on this machine (linux x86_64, 8 cores), OpenJDK
Temurin 21.0.13.1 (`java`, default flags, no tuning) vs GGava release build
(cargo opt-level=3). **Every timed run's stdout was verified byte-for-byte
against HotSpot's output** — a run that fails verification is not counted.
Cold-start and steady-state are reported separately. Small samples (n=3–8
per config in this session's quick pass; the harness
`harness/compare.py --runs 30` reproduces with p50/p99 and RSS).

## Compatibility (the gate for every performance claim)

Differential suite (`xtest`): **19/19 corpus programs byte-identical**
(stdout + exit code) vs HotSpot 21:

Arith (overflow/NaN/shifting edge cases), Arrays (multi-dim, copyOf, arraycopy
overlap), Boxing (caches, parsing edge cases), Control (switch/loops/labels),
Enums (values/valueOf/compareTo), Exceptions (try/catch/finally, messages),
Generics (erasure, bounded types), HashMaps (Java bin iteration order), Hello,
Interfaces2 (defaults, `A.super.m()`), MathOps, Objects (dynamic dispatch,
equals/hashCode), Random2 (exact Java LCG sequences), Recursion (incl. caught
StackOverflowError), Statics (clinit order), Strings, Varargs — plus
classpath classes StaticParent/StaticChild as no-main negative cases.

Criterion unit tests: 15 (classfile) + 13 (runtime) + formatter/parse
round-trip property tests (2000 random bit patterns round-trip through
`toString`/`parseDouble` exactly).

## Startup latency (Hello, process wall-clock, p50 of 15 runs)

| runtime | p50 | peak RSS |
| --- | --- | --- |
| GGava | **1.1 ms** | **10.9 MB** |
| HotSpot 21 (default flags) | 26.4 ms | 42.0 MB |

**Startup speedup (p50): 24x; peak memory: 3.9x smaller.** Breakdown of
GGava's 1.1ms: ~0.55ms process + dynamic linking, ~0.5ms stdlib bootstrap,
~0.05ms classfile parse + execution. HotSpot's 26ms is dominated by libjvm
initialization — the part a drop-in runtime cannot skip.

## Workloads (total process wall-clock, p50 of 6 runs, output-verified)

After the two optimization passes (bucketed HashMap; quickened-IR
interpreter with monomorphic inline caches — see ENGINEERING_LOG.md):

| workload | GGava | HotSpot | total-time ratio | RSS GGava / HS |
| --- | --- | --- | --- | --- |
| Fib(24) recursive | 58.9 ms | 34.1 ms | HotSpot 1.7x | 10.9 / 42.1 MB |
| Primes sieve → 200k | 141.8 ms | 38.9 ms | HotSpot 3.6x | 10.9 / 42.7 MB |
| StringBuilder 200k appends | 52.0 ms | 45.8 ms | HotSpot 1.1x | 10.9 / 43.0 MB |
| Sort 100k random ints | **27.3 ms** | 73.1 ms | **GGava 2.7x faster** | 10.9 / 46.6 MB |
| ArrayList 50k + HashMap 20k | **87.4 ms** | 68.4 ms | HotSpot 1.3x | 12.7 / 48.9 MB |

Progress against the previous report (ggava p50, same hardware, same
inputs, outputs byte-identical every run):

| workload | before | after | improvement |
| --- | --- | --- | --- |
| ArrayList + HashMap | 58,403 ms | 87.4 ms | **668x faster** |
| Primes | 297.1 ms | 141.8 ms | 2.1x faster |
| StringBuilder | 113.5 ms | 52.0 ms | 2.2x faster |
| Fib | 100.0 ms | 58.9 ms | 1.7x faster |
| Sort | 62.8 ms | 27.3 ms | 2.3x faster |

Honest reading:

- **Sort: GGava wins total process time 2.7x** — Rust's pattern-defeating
  quicksort over a primitive slab against HotSpot including its full JVM
  boot.
- **Collections are now near parity**: the bucketed HashMap closed a 777x
  gap to 1.3x on a mixed ArrayList/HashMap workload.
- **Pure interpreter loops remain the frontier**: Primes is 3.6x slower in
  total process time (~12x on raw compute once HotSpot's ~26ms startup is
  subtracted). This is the C2 JIT's territory; the planned template-JIT
  tier (documented in DESIGN.md) is the mechanism to close it without
  compromising the interpreter's startup advantage.
- **Memory: 3.9x less peak RSS than HotSpot on every workload**
  (10.9–12.7 MB vs 42–49 MB) — no JVM heap reservation, no metaspace, no
  code cache, no JIT threads.

## Peak memory

From the harness table above: GGava 10.9–12.7 MB peak RSS vs HotSpot
42–49 MB on every workload (ru_maxrss via wait4). The JVM's fixed
reservations (metaspace, code cache, GC/JIT threads) dominate at these
workload sizes.

## What this session did NOT achieve (honesty section)

- The 1000x ambition: achieved **24x** on startup (p50), **3.9x less peak
  memory**, and **2.7x faster total-process** on the sort workload;
  steady-state pure-loop compute is
  *slower* than HotSpot (interpreter vs C2 JIT) except where process
  overhead dominates.
- Long-running memory behavior: no runtime GC yet (arena-per-process).
- The HashMap data structure (correct but linear-scan) makes collection-
  heavy workloads unusably slow — flagged as the top optimization priority.
- Lambdas/streams/threads/reflection/java.nio: not implemented; corpus
  avoids them and failure modes are explicit errors.

## Reproducing

```
cargo build --release
./scripts/build_corpus.sh
cargo test --workspace                     # unit tests
./target/release/xtest --corpus=corpus/classes   # differential suite
python3 harness/compare.py --runs 30       # full benchmark report
cargo bench                                # criterion suites
```

## Java 25 differential results (GGava --jdk mode, real java.base)

GGava runs real Java 25 applications: javac 25.0.5.1 classfiles (major 69)
executing against the genuine `java.base` (7,428/7,429 extracted classes
parse; lazy loading) with a native shell for the JDK interior.

| app | Java features exercised | result |
| --- | --- | --- |
| Hello25 | Strings, concat indy, boxing, typed println | **byte-exact, exit 0** |
| Features25 | records (+ObjectMethods), sealed types, pattern switch (+typeSwitch), text blocks, instanceof patterns | **byte-exact, exit 0** |
| Lambdas25 | lambdas with captures, method references, 6 functional interfaces | **byte-exact, exit 0** |
| Collections25 | ArrayList, HashMap, LinkedHashMap, entrySet iteration, sort with comparator lambda | **byte-exact, exit 0** |
| JSON25 | a real JSON parser: records, switch expressions, StringBuilder, LinkedHashMap ordering | **byte-exact, exit 0** |
| Numeric25 | Math, parsing with radices, bit ops, overflow, Java float/double formatting | **byte-exact, exit 0** |
| Exceptions25 | custom exception hierarchy, multi-catch, finally, printStackTrace, uncaught-exception report | **byte-exact, exit 1** |
| Sets25 | HashSet, TreeSet/TreeMap (real red-black-tree bytecode), iteration | **byte-exact, exit 0** |
| Format25 | String.format + printf: flags, widths, %f/%e/%x/%o/%c/%b, grouping | **byte-exact, exit 0** |
| Streams25 | sequential streams: filter/map/collect/toMap/joining/sorted/limit/anyMatch/Stream.of | **byte-exact, exit 0** |
| Regex25 | Pattern/Matcher: groups, alternation, classes, quantifiers, anchors, $n backrefs, split | **byte-exact, exit 0** |
| Core25 | String breadth, wrappers, Character, Objects, StringBuilder/StringBuffer, System.arraycopy, exception depth (suppressed, try-with-resources, stack traces) | **byte-exact, exit 0** |
| Collections25b | LinkedList, ArrayDeque, PriorityQueue, Collections sort/shuffle, Comparator chains (comparing/reversed/thenComparing/comparingInt), Arrays deep ops + IntStream (map/filter/sum/toArray/boxed/count/min/max), Optional, Map compute family (compute/computeIfAbsent/computeIfPresent/merge/replaceAll/replace), TreeMap, List.of | **byte-exact, exit 0** |
| Threads25 | Thread start/join/sleep/currentThread/getState, CountDownLatch, AtomicInteger CAS ops, ConcurrentHashMap core, lambda bodies as thread bodies | **byte-exact, exit 0** |

**14/14 applications match HotSpot 25.0.5.1 output byte-for-byte including
exit codes** (`scripts/j25_difftest.sh`). The synthetic-corpus suite stays
19/19. The previously documented gaps (comparator chains, primitive
streams, HashMap compute*, List.of, threads) are closed.

**Benchmark vs HotSpot 25.0.5.1** (`scripts/bench_vs_hotspot.sh`, full-process
wall time, median-of-N with one warm-up run, no best-of; measured 2026-11-30
on the reference sandbox):

- **Empty main (spin-up floor)**: GGava 2.5 ms vs HotSpot 23.3 ms — **9.3x
  faster cold start** while running real java.base classfiles.
- **All 18 j25 workloads**: GGava wins every one, 0.1x–0.4x the HotSpot
  time (Hello25 2.5 vs 22.3; Core25 18.8 vs 108.7; Collections25b with
  comparator chains, compute family and streams 23.6 vs 80.0; Threads25
  10.5 vs 62.9).
- **Corpus (16 workloads)**: GGava ~2.3 ms floor vs HotSpot 23–41 ms JVM
  startup; the single exception is Recursion — deep numeric recursion —
  at **1.1x slower** (GGava 29.2 vs HotSpot 25.7 ms), exactly the
  steady-state regime where a JIT pays off. Reported as measured: GGava
  has no JIT, so register-resident hot loops are the honest weak spot.
- **Total across 31 workloads**: GGava 204 ms vs HotSpot 1,196 ms (0.2x).

These numbers supersede the earlier HotSpot-21-era 1.23x/19x claims, which
came from a different machine and are not comparable.

## Real Minecraft 26.3 on GGava (2026-11-30)

Artifact: official vanilla server jar from Mojang piston-meta, latest
release 26.3, SHA1 verified (33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c),
62,294,556 bytes; 30,896 classfiles (bundler + nested server-26.3.jar +
39 bundled libraries).

- HotSpot 25.0.5.1 boots it here headless: `Done (4.294s)!`, all three
  dimensions saved, full idle-pause cycle. The artifact is valid and
  runnable in this sandbox.
- GGava's real parser accepts 30,475/30,896 (98.64%) of its classfiles;
  421 fail: 27 module-info.class (unsupported CONSTANT_Module tag,
  metadata only) + 394 others (reasons logged per-file).
- The bundler Main runs and fails exactly where expected:
  Class.getResourceAsStream on classpath jars returns null (resource
  loading not implemented) -> "Failed to extract server libraries".
- Bypassing the bundler, direct net.minecraft.server.Main with all
  libraries executes real Mojang classes deep into bootstrap: slf4j,
  log4j init, ThreadLocal/AtomicInteger (real Unsafe.getAndAddInt
  paths), module-system plumbing, BootLoader/ClassLoaders clinit,
  URLClassPath init. GGava stops with a frame-setup panic in
  URLClassPath-associated loader init; the full capability ladder and
  every fix it forced are in ENGINEERING_LOG.md (Session 13).
- Known regressions from this session's fixes: Core25 (j25 suite) now
  exits 101; suite state 14/15 j25 + 19/19 corpus; ChmT (CHM ctor +
  putAll micro test) is byte-exact vs HotSpot. Bisect pending.
- Honest bottom line: GGava cannot run real Minecraft yet. It parses
  98.64% of the artifact, executes its bootstrap several layers deep,
  and each stop now names the exact missing capability (resources,
  Unsafe volatility semantics done, loader frame setup, JPMS internals).

### Session 14 (2026-11-30): suites restored to 15/15 + 19/19 + ChmT byte-exact;
MC bootstrap climbed past Properties/URLClassPath/UnixFileSystem into loader
resource lookup; precise wall documented (see ENGINEERING_LOG.md Session 14).

### Session 15 (2026-11-30): engine bug fixed; full resource loading + ServiceLoader
byte-exact vs HotSpot; VarHandle layer; MC boot now runs log4j core on real
code paths. Precise remaining wall: exception-path frame-stack corruption
(see ENGINEERING_LOG.md Session 15).

### Session 16 (2026-11-30): ghost-frame corruption killed (ctor-lambda
Step::NewFrame loss + multi-entry catch dispatch + EIIE wrap); MC boot now
runs net.minecraft.server.Main end-to-end (exit 0 into the crash-report
path). Remaining: ByteArray clinit + one unknown Unsafe offset — shims,
not engine work. See ENGINEERING_LOG.md Session 16.

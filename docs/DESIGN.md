# GGava Design Notes

This document explains the major architectural choices in GGava, the
alternatives considered, and the trade-offs accepted. Decisions are grounded
in measurements wherever one was taken; the engineering log records how each
decision evolved.

## Goal restated

Run existing Java programs unmodified — compatibility is defined by
*behavior* (same observable output, exceptions, side effects as HotSpot) —
and be substantially faster than HotSpot on workloads where latency and
memory footprint dominate: short-lived processes, CLIs, serverless-style
invocations. The 1000x ambition is a direction; measured results live in
`docs/RESULTS.md`.

## Architecture: bytecode interpreter first

**Decision:** execution is a stack-machine bytecode interpreter over
javac-produced classfiles, dispatching on a **quickened IR**: bytecode is
decoded once per method into a typed instruction stream (`Vec<Insn>`) with
absolute branch targets, decode-time constant resolution, and per-site lazy
caches — including monomorphic inline caches for calls and fields (one
class-index guard compare on the warm path).

**Why not AOT/JIT first:** AOT (compile Java bytecode to native) can reach
HotSpot-class throughput, but it cannot be built before the semantics are
right — you cannot verify a compiler against a runtime that does not exist.
The interpreter is the fastest route to a *verifiable compatibility oracle*:
every fix is checked against HotSpot byte-for-byte. The interpreter also
gives GGava its headline advantage: no JIT warm-up, no compiler threads, no
profiling machinery. `Hello` starts ~100x faster than HotSpot precisely
because there is nothing to warm up.

**Planned evolution (documented, not yet built):** tiered execution —
per-method profiling counters feeding a template-JIT for hot methods, with
the quickened interpreter as the fallback. Measured position: pure
interpreter loops run ~12x slower than C2-JIT compute, while total-process
times on mixed workloads are already at 0.8–2.7x of HotSpot. A JIT replaces
hot methods, not the VM boot path, so the startup advantage survives.

## Memory model: slab heap, stable references

**Decision:** all objects live in a slab (`Vec<Option<Obj>>`) addressed by
`Ref = u32` (0 = Java null). Objects never move.

**Why:**
- `Ref` is a thin, copyable handle — stack values are 16 bytes, no `Rc`
  refcount traffic on the hot path.
- A slab makes a future tracing/region collector a *local* change: the
  collector walks the slab and rewrites refs or reclaims slots, the
  interpreter is untouched.
- Objects never moving makes identity hash codes trivially stable.

**Trade-off accepted:** the first slice is a whole-process arena — no
runtime GC. For short-lived processes (the startup-dominated workloads this
project targets) this is actually optimal: zero collection pauses, and the
OS reclaims everything at exit. For long-running processes this is a
documented gap; the slab boundary is the reclaim point for a region or
tracing collector.

## java.* classes: synthetic classes with native bodies

**Decision:** the supported `java.*` surface (Object, String, StringBuilder,
boxed types, Math, System, PrintStream, Throwable tree, Enum, Number,
ArrayList, HashMap, Random, Arrays, Objects, Class) is defined as
Rust-constructed class metadata whose methods are native functions.

**Why:** running a real `java.lang` implementation (e.g. OpenJDK's classes)
on the interpreter would require the full reflection, classloading and JIT
ecosystem first. Synthetic classes participate in the *same* dispatch
machinery as javac-compiled classes: they have vtables, itables, field
layouts, `<clinit>` — so corpus classes extend/implement them exactly as
they would real ones (e.g. corpus classes implementing `Comparable` dispatch
through the itable).

**Strings** are UTF-16 code-unit vectors (`Vec<u16>`), not UTF-8 — this is
the compatibility-critical choice: `charAt`, `length`, `hashCode`
(`31*h + c` over UTF-16 units), `compareTo` and the modified-UTF-8 constant
pool encoding all operate on code units exactly like the spec.

**Number formatting** (`Double.toString`/`Float.toString`) uses ryu for the
shortest round-trip digits plus HotSpot-verified re-rendering: decimal form
inside [1e-3, 1e7), scientific `d.dddEn` outside, at least two significant
digits for subnormals (`Double.MIN_VALUE` → `4.9E-324`, exactly as HotSpot
21 prints it). This was differential-tested against HotSpot 21, including a
17-value subnormal battery.

## Dispatch: tables built at load time

At class definition, GGava builds:
- `vtable`: (name id, desc id) → method slot, merged from the superclass so
  `invokevirtual` is one hash lookup on the receiver's class.
- `smap`: static method resolution, merged likewise.
- `itable`: (interface, name, desc) → slot, including default methods,
  built in topological order over the transitive interface closure.
- merged field layouts: superclass fields first, so offsets are identical
  across a hierarchy (getfield caches the offset per constant-pool slot).

Method/descriptor strings are interned to `Sid` u32s at load; constant-pool
entries resolve lazily into a per-class cache (`CpResolved`), so an
`invokevirtual` in a hot loop costs one array index, one hash lookup, and a
stack pop — no string traffic.

## invokedynamic

javac 21 emits `invokedynamic` for string concatenation. GGava implements
`StringConcatFactory.makeConcatWithConstants` / `makeConcat` directly:
the recipe (with `\u0001` dynamic and `\u0002` static slots) and bootstrap
constants resolve once into the cp cache; execution pops the arguments and
builds the string with `String.valueOf` semantics per parameter type.
`LambdaMetafactory` is a documented gap: it throws
`BootstrapMethodError` with a clear message rather than failing silently.

## Exception semantics

Java's fillInStackTrace-at-construction behavior is reproduced: every
Throwable constructor captures the interpreter stack (`at Class.method(File:line)`
lines from LineNumberTable) into a hidden field at construction time,
matching where Java captures it — not at throw time. Runtime-generated
exceptions (NPE, AIOOBE with Java's exact message formats, ClassCastException,
ArithmeticException, NegativeArraySizeException, ArrayStoreException) go
through the same construction path.

`System.exit` sets a pending exit code and unwinds with a synthetic throw;
`StackOverflowError` is raised by a frame cap (32k frames) and its instance
is built *without* running its constructor (which would overflow again).

## What was deliberately left out (gaps)

These are recorded honestly, each with the failure mode when hit:

| gap | observable behavior |
| --- | --- |
| lambdas / LambdaMetafactory | `BootstrapMethodError` at the first lambda |
| streams | `UnsupportedOperationException` |
| real threads / synchronization | `start()` is a no-op; `wait/notify` outside a monitor throws IllegalMonitorStateException |
| runtime GC | memory grows for the process lifetime |
| reflection (setAccessible, proxies) | not implemented |
| String.format / regex engine | `split` handles literal separators only |
| files & networking (java.nio) | not implemented |
| full bytecode verification | structural checks + javac-trust |

## Verification-first development

The development loop that produced the current pass rate: a 17-program
corpus, each compiled with javac 21 and executed on GGava and HotSpot with
byte-for-byte stdout + exit-code comparison (`xtest`). Every behavioral bug
found this way was fixed at the semantic level, never by special-casing the
test: e.g. the void-method operand-stack discipline (two distinct bugs:
native dispatch pushed void results, and interpreter returns pushed void
results), the caller-pc advance ordering on dispatch, wide-value (`dup2`/
`pop2`/`dup2_x2`) semantics under GGava's one-value-per-wide representation,
and interface-methodref resolution for `A.super.m()` calls.

## Java 25 execution mode (real java.base)

`ggava --jdk <java.base-dir> -cp <app-dir> Main` runs application classes
as pure real bytecode against the genuine JDK 25 `java.base` (extracted
via `jimage`; 7,428/7,429 classes parse; lazy class loading from the
directory). The real classfiles provide structure — fields, statics,
instance layout, exception tables, metadata — while a curated override
table (`ggava-stdlib/src/jdk25.rs`) supplies native semantics for the JDK
interior that presupposes a full HotSpot: charset/StreamEncoder (PrintStream
writes through GGava's buffered stdout/stderr), Unsafe internals, and
reflection machinery. Everything else — Object, Enum, the wrapper caches,
the whole exception hierarchy including printStackTrace, AbstractCollection
toString — runs as real bytecode through the quickened interpreter.

invokedynamic support: StringConcatFactory (as before), LambdaMetafactory
(`Obj::Lambda` with both capture shapes), ObjectMethods record semantics
(JDK 25's moved signature; the returned MethodHandle is invoked with the
call-site args like the JVM does), SwitchBootstraps.typeSwitch for sealed
pattern switches, and CONSTANT_Dynamic bootstraps.

Known gaps (deliberate): java.util.stream, String.format, regex, file I/O,
threads beyond inline `run()`, helpful NPE messages (JEP 358), and GC
(arena allocation). Each gap fails with a named error rather than
misbehaving.

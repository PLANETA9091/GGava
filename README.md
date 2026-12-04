# GGava

A Java-compatible runtime and toolchain written in Rust.

GGava runs existing Java programs — `javac`-compiled classfiles, unmodified —
and is engineered to substantially outperform OpenJDK HotSpot on
cold-start-dominated workloads. Compatibility is defined by behavior: a
program is compatible if it produces the same observable output, exceptions,
and side effects as it does on HotSpot. Every performance claim is measured
against HotSpot on the same hardware with the same inputs, and the results
report distinguishes what was achieved from what was aimed for.

## Status (work in progress)

**Implemented and tested:**

- `ggava-classfile` — full JVMS chapter-4 classfile parser: constant pool
  (all 17 tag types, modified UTF-8 incl. surrogate and `C0 80` handling),
  fields, methods, `Code`/`LineNumberTable`/`ConstantValue`/
  `BootstrapMethods`/`SourceFile` attributes, bounds-checked reading with
  structured errors. Includes a `javap -c -p`-style disassembler formatter.
  15 unit tests.
- `ggava-runtime` — the execution engine: slab-based object heap (stable
  refs, GC-ready boundary), string interner, classpath (directories and
  JARs), runtime class representation with merged vtable/itable dispatch
  tables built at load time, lazy class initialization (`<clinit>`,
  superclass first, recursion-safe), and the bytecode interpreter covering
  the full JVMS opcode set: all arithmetic with exact Java overflow/NaN
  semantics, typed arrays with bounds and store checks, exceptions with
  handler dispatch and stack-trace capture at construction,
  `invokedynamic` string concatenation (`StringConcatFactory` semantics,
  including `\u0002` constant slots). Java-exact `Double.toString` /
  `Float.toString` — verified against HotSpot 21 byte-for-byte, including
  the subnormal cases (`Double.MIN_VALUE` → `4.9E-324`) — and
  `parseDouble`/`parseFloat` with Java's grammar and whitespace trimming.
  13 unit tests.

**In progress:**

- Native `java.*` standard library (java.lang/util/io bootstrap classes)
- `ggava` launcher CLI, `ggava-javap` tool
- Differential test harness vs HotSpot over a growing Java corpus
- Criterion benchmark suites and a reproducible HotSpot comparison harness
- Design notes, results report, engineering log (`docs/`, `ENGINEERING_LOG.md`)

## Workspace layout

```
crates/
  classfile        JVMS 4 classfile parser + disassembly formatting
  ggava-runtime    heap, classes, interpreter, resolution, number formatting
  ggava-stdlib     native implementations of the java.* surface
  ggava-cli        `ggava` launcher (classpath/JAR, main resolution)
  ggava-javap      `ggava-javap` classfile disassembler
  xtest            differential test harness (GGava vs HotSpot)
corpus/            Java compatibility corpus sources
harness/           reproducible benchmark harness (GGava vs HotSpot)
docs/              design notes and results report
```

## Building

Requires Rust 1.75+ (developed on 1.100):

```
cargo build --release
cargo test --workspace
```

## License

Apache-2.0

/# GGava

A Java-compatible runtime and toolchain written in Rust.

GGava aims to run existing Java programs — `javac`-compiled classfiles,
unmodified — with the same observable output, exceptions and side effects as
OpenJDK HotSpot. Compatibility is the gate: a performance number only counts if
the program's output was verified byte-for-byte against HotSpot on the same
inputs. Results distinguish what was measured from what is still aimed for.

## Status (work in progress)

**Measured and tested:**

- **Compatibility:** the `xtest` differential suite passes 19/19 corpus programs
  byte-identical to HotSpot 21 (stdout and exit code). The `ggava-javap`
  disassembler and `classfile` crate cover the JVMS chapter-4 format.
  Unit tests: 15 (classfile), 13 (runtime).
- **Startup:** a `Hello` program starts about 24x faster than HotSpot 21
  (p50 1.1 ms vs 26.4 ms, 10.9 MB vs 42.0 MB peak RSS). This measures
  process startup, not interpreter quality: HotSpot's cost is dominated by
  `libjvm` initialization, which GGava does not perform.
- **Steady-state workloads:** HotSpot is faster on most of the current
  benchmarks (Fib 1.7x, Primes 3.6x, StringBuilder 1.1x, ArrayList+HashMap
  1.3x). `Sort` (100k ints) is the exception, where GGava is 2.7x faster.
  See `docs/RESULTS.md` for the full table and methodology.
- **Minecraft server (in progress):** the dedicated server
  (`net.minecraft.server.Main --nogui`) completes its boot sequence and runs
  for at least 60 s on GGava (ENGINEERING_LOG, session 40). Accepting client
  connections on port 25565 has **not yet been verified**.

**Not yet implemented or not yet done:**

- Full `java.*` standard library coverage (natives are added per boot need)
- Garbage collector and memory-region design described in ROADMAP.md
  (a basic collector exists in `gc.rs`; the rest is planned)
- Criterion benchmark suites and a reproducible HotSpot comparison harness
  (`harness/compare.py` exists; coverage is limited)

## Source of truth for progress

Four documents overlap. When they disagree, trust them in this order:

1. `ENGINEERING_LOG.md` — per-session record with measurements
2. `docs/RESULTS.md` — measured benchmark results
3. `STATUS.md` — detailed boot-ladder history
4. `ROADMAP.md` — plain-language plan (some sections are historical)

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
harness/           benchmark comparison script (GGava vs HotSpot)
docs/              design notes and results report
scripts/           build, boot and difftest scripts
```

## Building

Requires a recent stable Rust toolchain (the minimum supported version has not
been verified):

```
cargo build --release
cargo test --workspace
```

## Minecraft server test setup

The Minecraft boot tests need Minecraft server classes in
`mc-test/mc-classes/`. These are **not part of this project** and are not
distributed here: they belong to Mojang and are covered by the Minecraft EULA.
`scripts/restore_toolchain.sh` re-extracts that directory by downloading the
official server jar from Mojang and verifying its SHA-1. The directory is excluded from version control (see `.gitignore`).

Third-party libraries used in the test classpath are listed in `NOTICE`.

## License

Apache-2.0 (see `LICENSE`). Third-party components keep their own licenses;
see `NOTICE`.

# ROADMAP — plain words, no jargon

## What is this project?

**GGava** is a Java engine written in Rust. A "Java engine" is a program that can
run other programs written in Java. The real one from Oracle is called the JVM.
GGava is our own, from-scratch version of that.

**The goal:** make GGava run the **real Minecraft server** — the actual official
server program, unmodified — all the way until it's working. That is the "100%
parity" target.

## Hybrid execution engine (the Java-bridge idea)

Strategic direction for the middle game: GGava does not have to run
everything itself on day one. The engine can run in a HYBRID mode where
some workloads are still executed by a real JVM (HotSpot) while the paths
we have already lifted run on GGava natively:

- Mode A (pure GGava, the end goal): everything on our engine. We keep
  rewriting the whole of Java here — this remains the goal, not a
  concession.
- Mode B (hybrid bridge): boot GGava for the application and its lifted
  libraries, and delegate specific subsystems that are still too far from
  byte-exact (e.g. exotic JNI, graphics, or encryption primitives) to a
  HotSpot child process over a local socket bridge. GGava owns the
  lifecycle; HotSpot is a replaceable coprocessor.
- Mode C (HotSpot reference): full real-JVM run, kept as the differential
  oracle (the j25/corpus suites already compare byte-exact).

The value of Mode B: users get a working program TODAY while every bridge
call is a measured, ranked lift target. Each subsystem that becomes
byte-exact on GGava drops out of Mode B — the hybrid shrinks monotonically
until Mode A is all that remains.

## How progress is measured: the "boot ladder"

Each step of the way we do the same thing:

1. Start the Minecraft server on GGava.
2. It runs for a while, then stops at the **first thing GGava doesn't do yet**
   — like walking down a hallway until you hit a wall.
3. We fix that one thing, then walk again.

So the server gets further each run. The walls we've broken through are the
progress. Each fix is committed to GitHub, and each run's log is saved.

## Where we are right now

As of ENGINEERING_LOG session 40, the dedicated server completes its boot
sequence on GGava and keeps running for at least 60 seconds without crashing.
What is **not** yet verified: that it opens port 25565 and accepts a client
connection. The stage table below reflects that.

(The log is the source of truth. Earlier versions of this page described the
boot as stopped at a language-file bug; that bug was fixed in a later session.)

## Memory: our own system, not a copy of Java's

A garbage collector's job is simple to say: figure out which objects the
program still needs, and reuse the memory of everything else. Java's engines
(G1, ZGC and friends) solve it with machines that carry 25 years of
compatibility weight: they assume many different workloads, many cores, many
allocation rates, and they pay for that generality on every single reference
write. We don't have those constraints — we have one engine and one goal — so
we build the memory system for **our** engine:

1. **Region arenas (the fast path).** Objects are carved out of big blocks of
   memory with a bump pointer: allocation is "take the next N bytes, maybe
   roll to a new block" — a couple of instructions, no search for a free
   slot. No bookkeeping per reference write (Java's write barriers) because
   our collector doesn't need them.
2. **Region-level reclamation.** The collector marks what is reachable
   (already working today) and then frees **whole regions** whose contents
   are all dead, instead of walking slot by slot. Partially-alive regions
   survive untouched; their dead objects are reused in place.
3. **Escape analysis (the zero-cost path).** Objects that provably never
   leave the method that created them — iterators, builders, lambda capture
   boxes in hot loops — never touch the heap at all: they live in frame-local
   scratch that resets when the method returns.
4. **Interning the hottest kinds.** Repeated small objects (boxed numbers
   beyond Java's own caches, short repeated strings, empty arrays) collapse
   to one shared instance instead of a million copies.

Every number here gets **measured** in the boot ladder and in small
benchmarks, never promised: allocation fast path cost, boot peak memory, how
long a collection takes at 10 million live objects.

Status today: the bridge collector (mark from roots + sweep, with a
recent-allocation safety window and a two-cycle age rule) is shipped and
stressed by the test suites; it freed 46% of the heap in the Minecraft boot.
The region arena and escape-analysis steps are the next work items, landed in
that order because each one builds on the one before.

### The 6 stages

| # | Stage | What it means in plain words | Status |
|---|-------|------------------------------|--------|
| 1 | Engine basics | Can run simple Java programs (hello world, math, strings, classes) | ✅ Done |
| 2 | Real libraries | Can run big real-world Java code: collections, files, threads, networking basics | ✅ Done |
| 3 | Minecraft bootstrap | The server starts loading: registries, data coders, item/block tables | ✅ Boot completes (session 40) |
| 4 | License check | The server reads `eula.txt` and continues — the engine survives the whole startup sequence | 🔶 **We are here** — `eula.txt` is accepted and boot passes it; port 25565 not yet verified |
| 5 | World + tick loop | The server generates a world and runs the game loop | ⬜ Not started |
| 6 | Playable | Players can connect; features filled in to full parity | ⬜ Not started |

### Walls broken this week (stage 3) — historical

Each of these was a real crash, now fixed and tested:

1. **Lambda arguments** — Java's "short function" syntax passed arguments in the
   wrong slots, so shape calculations crashed. Fixed.
2. **Reading values out of a HashMap** — `for (x : map.values())` returned
   nothing. Minecraft builds its flag tables this way. Fixed.
3. **`Set.copyOf`** — copying a set produced a list full of nulls, because the
   underlying array-fill routine never filled. Fixed.
4. **Constructor references** ("remember how to build an object later",
   like `Block::new`) — got doubled/shifted arguments. Fixed.
5. **Number unboxing** — when code hands a boxed number (`Integer`) to a piece
   of code expecting a raw number (`int`), the real engine converts it
   automatically; GGava now does the same. This unblocked the **entire datafixer
   schema system** — the machinery Minecraft uses to upgrade old saved worlds.
6. **Stream spliterators** — walking a list inside a stream yielded nothing.
   Fixed with a native spliterator.
7. **Interface default methods on lambdas** — "extra" methods an interface
   provides for free now work on lambda objects. This fixed `Stream.concat`.
8. **Storing lambdas in typed arrays** — the type check now understands
   interface inheritance. Fixed.

### Walls broken this session (session 25)

1. **Number unboxing for regular calls** — the earlier unbox fix silently
   never ran for normal method calls (an off-by-one with the receiver slot).
   After the fix, the last two "boxed number into raw-number field" crashes
   disappeared (found with a new probe that names the exact code storing a
   boxed number into a raw field).
2. **Walking maps inside streams** — `map.entrySet().stream()` read the
   engine's internal map fields directly and produced nothing. Now a native
   spliterator walks maps correctly (repro: MapStream 3/3).
3. **A crash from mixing up two kinds of IDs** — interface default-method
   lookup used an ID as a table index and could crash the engine. Fixed.

### Just shipped: a real garbage collector

The engine now collects garbage: it marks everything reachable from the
interpreter's roots (call frames, static fields, caches, native side-stores)
and frees the rest, with two safety nets (recent allocations are never
collected; objects must survive one full collection cycle before they can be
freed). The full test suites pass both normally and with collection forced to
run constantly. In the Minecraft boot the collector freed 5.5 million of 12
million objects (46% was garbage), and for the first time the boot got past
the phase that used to die at 3 GB — it now reaches the game's language-file
loading step, about four minutes deeper than ever before.

### A former wall (historical — passed in session 32)

Reading the language file (a UTF-8 JSON) crashes inside the standard UTF-8
decoder: it reads the byte buffer at position −1. The diagnosis is precise:
the decoder asks the buffer for its read-position and gets −1, which is the
default value of a *different* field (`mark`) declared right before it — so
the engine resolves the field named `position` to the wrong slot in the
object's field layout. A 12-line standalone repro runs this same code path
without any Minecraft involvement, and it fails identically with the
collector off, so the garbage collector is not involved. Next step: print
the field layout the engine computes for the buffer classes at load time,
find why `position` maps to `mark`'s slot, fix it, and rerun the boot.

## The plan, step by step

**Step 1 — constructor-reference fix (doing now).** Apply the known fix, run
the automated test suites (they must all pass), boot the server again.

**Step 2 — keep breaking walls in stage 3.** Repeat the wall-fix cycle. The
remaining known suspects in this area: Java streams internals, more collection
views, and resource-location parsing. Each one: reproduce small → fix → test →
commit → boot.

**Step 3 — reach the license check (stage 4).** When the server prints the
familiar `You need to agree to the EULA` message and stops *for the right
reason* (because we haven't accepted the license yet — not because of a crash),
stage 4 is done. That is the next big visible milestone.

**Step 4 — world + tick loop (stage 5).** Accept the license, let it generate a
world, and keep fixing walls until the tick loop runs and saves chunks.

**Step 5 — full parity work (stage 6).** Players joining, physics, mobs,
redstone, etc. This is a long tail of smaller features; the same
fix-test-commit loop, tracked as a checklist in the repo.

## How you can check progress yourself (no trusting needed)

1. **The git history is the ledger.** Every fix is a commit with a description:
   `git log --oneline` in the GGava repo.
2. **Every boot run is saved.** The log files (`mc_s2*.log`) show exactly how
   far the server got that run.
3. **The suites are the proof of no regressions.** After every fix we run:
   - `j25_difftest.sh` — runs 18 Java programs on GGava and compares the output
     with the real Java. Score printed: `18 passed, 0 failed`.
   - `xtest` — 19 targeted engine tests: `19 passed, 0 failed`.
4. **You can boot the server yourself:**
   ```
   ./target/release/ggava --jdk jdk25-base -cp mc-classes net.minecraft.server.Main --nogui
   ```
   however far it gets is the current state.

## Honest caveats

- The sandbox this work runs in gets wiped every few hours; the work survives
  because everything is pushed to GitHub and re-restored each session. Nothing
  is lost, but it costs time each session.
- Two crashes behave slightly differently between runs (nondeterministic). One
  is the constructor-reference bug above; the other (a stale internal index)
  now has a guard that prints exactly where it comes from when it hits.
- Nothing here is faked: every claimed fix has a test that passed before/after,
  and every claimed boot progress has a log file.

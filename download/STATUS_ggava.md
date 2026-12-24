# GGava MC Boot — STATUS (end of round 81)

## ***PORT_OPEN 25565 ACHIEVED — boot b239 (r81), harness-recorded
## (`1798135711 PORT_OPEN rss_kb=...` in mc_b239.log.rss; ss-detected;
## /dev/tcp connect succeeds; server process alive at 2.3GB RSS,
## worldgen grinding). The last acceptance criterion from round 70+ is MET.
## mc_ping status-response still times out — the remaining rung is the
## ACCEPT->channelRegistered->handshake->status path (b240 in flight).***

## r82 PUSHED (c1fd8846): selector machinery GREEN. SockSel26 (new j25
## gate test): registered -> select(1000) -> accept, byte-exact vs HotSpot
## — j25 difftest 20/20. Fixes: (1) EPollEventRaw to the real kernel ABI
## (16B, data@8 — the 12B layout made the kernel register data=0, so the
## selector matched no key); (2) Unsafe.getInt(J)/getLong(J) raw off-heap
## forms (EPoll.getDescriptor/getEvents read the pollArray through them);
## (3) VarHandle.getAndBitwiseOr for JDK 25 Socket.state + the malformed
## "(Ljava/lang/Object;){v}){v}" format fixed in getAndAdd too (those
## primitive shapes never existed!); (4) [itable-miss] print gated.
## OPEN RUNG: probes/NettyAccept26.java — bind ok=true on GGava, but
## child-active/child-read never fire (netty NioIoHandler select-processing
## -> accept -> child register -> fireChannelActive). The probe is IN the
## battery as the canary (18/19).

## Remote tip: `r81` + `r81b` — PUSHED. Netty25 repro GREEN (`netty bind ok=true`,
## byte-exact vs HotSpot incl. exit code). Gates: probe battery 18/18
## (Netty25 joined the gate) + j25 difftest 19/19.

## ROUND 81: the netty 4.2 bind chain is FIXED — five root causes, all
## decoded from the 25-line repro, each verified by the repro before/after.

Note: the sandbox was wiped between rounds 76 and 81; the unpushed
r77-r80 work died with it. Everything below was re-derived this round.
restore_toolchain.sh now points REPO at /home/z/my-project/ggava (new
clone location).

ROOT CAUSES (each a distinct bug behind "bind fails"):
1. netty 4.2 STEE$5.run interpreted body runs a SUSPEND-OR-SHUTDOWN
   dance after every inner run() pass: canSuspend is false for the NIO
   loop, so each pass CASes state 4 -> ST_SHUTTING_DOWN (5), and the
   finally's confirmShutdown advances to ST_SHUTDOWN + cleanup. In real
   netty run() returning means the loop died; under GGava it returns
   every batch. NEW DISPATCH FEATURE: strong native overrides
   (Vm::strong_overrides, consulted BEFORE the vtable AND the itable —
   both dispatch funnels; (name,desc) pre-filter keeps hot-path dispatch
   free of the chain walk). $5.run is strong-overridden: one inner run()
   pass, no state mutation.
2. Sentinel NAME: promise_complete/promise_is_done looked up static
   "UNCANCELLED"; netty 4.1 AND 4.2 call it UNCANCELLABLE. With unc=None,
   is_done_v treated the pending UNCANCELLABLE state as DONE: trySuccess
   no-oped (regFuture stuck UNCANCELLABLE forever) and isDone fired
   early (the bind task ran before the register completed, read
   isSuccess=false + cause=null and failed the bind with a null cause).
3. Batch bound MOVED off isShuttingDown onto confirmShutdown: the old
   counter made isShuttingDown TRUE on the 2nd in-body call, and netty
   4.2's SingleThreadIoEventLoop.run tail runs prepareToDestroy() when
   isShuttingDown — the SELECTOR was closed after the very first pass.
   confirmShutdown is the tail's only clean exit (`if (!confirmShutdown())
   { if (!canSuspend()) continue; } return;`): strong override with the
   counter (1st call false, 2nd true) ends each pass cleanly; outside
   the run tail it answers the real state check.
4. Drain blind spot: netty's ThreadFactory wraps the event-loop body —
   FastThreadLocalRunnable.runnable -> ThreadExecutorMap$2 -> $5 — so the
   rcls == ThreadExecutorMap$2 special case never matched; the generic
   branch ran the wrapper chain once and marked the body DONE, starving
   every later task. Both drains now unwrap the wrapper AND run one pass
   for EVERY eligible body (the first-match-only drain drained the
   GlobalEventExecutor forever while the bind task sat in the
   NioEventLoop's queue).
5. Listener fire: netty 4.2 DefaultPromise fields are `listener` (first
   listener) + `listeners` (DefaultFutureListeners holder whose
   `listeners` RefArray carries the rest) — there is NO `li` field. The
   old lookup matched nothing, so ZERO listeners ever fired: register0's
   async tail (invokeHandlerAddedIfNeeded + safeSetSuccess(regFuture) —
   register0 is FULLY async in 4.2: the continuation is a listener on the
   inner regPromise) never ran. This was b237's "initializer's register
   callback lost". promise_complete now fires `listener` + the holder
   array (+ legacy `li` fallback).
Plus: promise_is_success native (SUCCESS sentinel = success; the
interpreted isSuccess returned false for trySuccess(null) results).
Drain forensics gated behind GGAVA_BOOT_DBG (byte-exact outputs).
probe_battery: 18 probes — Netty25 joins the gate (compiled with
mc-classes, run byte-exact vs HotSpot).

## ROUND 76: Netty25 repro built (25-line log replaces 3.5M-line boots); bind regression fully solved except ONE last rejection

THE INSTRUMENT (biggest win): a 25-line netty ServerBootstrap repro
(probes/Netty25.java, compiled separately — needs netty on the classpath)
that reproduces the boot's bind failure OUTSIDE the boot. Every step now
costs seconds instead of 5-minute boot cycles.

FIXES SHIPPED THIS ROUND (gate 19/19, Sock25 = isolated socket difftest):
1. GC roots for native side-stores: vm.extra_gc_roots seeded in gc.rs;
   LBQ/PQ natives keep it in sync — task objects parked in the queues no
   longer get swept (b207's swept channel/promise refs — root fix works:
   task-fields dump now shows live classes).
2. Unwind exception rooting (interp.rs dispatch_throw): the exception is
   rust_roots-pushed for the whole unwind, unrooted at caught/return —
   handler matching's class-load allocations could sweep it mid-unwind.
3. obj_wait cooperative: monitor waits now run one netty body pass
   (drain_netty_once, own OBJ_WAIT_GUARD) before the bounded real wait —
   a blind 250ms condvar block starved the cooperative VM.
4. newTaskQueue cap fix: args[1] is a QueueFactory OBJECT (or NULL) for
   the (factory) overload — Ref(0).as_int() panicked (value.rs:43).
5. trySuccess/tryFailure natives on DefaultPromise (same machinery as
   setSuccess/setFailure) — register0 completes the channel regFuture
   via trySuccess; visibility for the completion flow.
6. sock-bind traces gated behind GGAVA_BOOT_DBG (Sock25 byte-exact).

THE REMAINING BLOCKER (exact, from the repro):
- The register task now runs (IO promises complete: store#0/#1).
- doBind0 -> SingleThreadEventExecutor.execute -> offerTask:
  `isShuttingDown()` resolves to the INTERPRETED netty body (state field
  >= 2, set by an earlier cleanup) and throws
  `RejectedExecutionException: event executor terminate` (offerTask:413)
  — the bind task never enters the queue.
- My native isShuttingDown IS registered on SingleThreadEventExecutor
  (+4 shadowing classes) and its caller-gate returns FALSE for outside
  callers — yet the interpreted body ran for THIS call. Next: find who
  dispatches offerTask's isShuttingDown to the interpreted body (resolution
  path/inlining), and who sets the state field to ST_SHUTTING_DOWN (2)
  before the bind submission — likely the $5.run cleanup (confirmShutdown
  -> shutdown path) triggered by the first inline body pass.

R77 TARGETS:
1. Trace/fix the state-field write: netty's SingleThreadEventExecutor
   `state` (STATE_UPDATER VarHandle) — who writes 2 before the bind.
2. Make offerTask's isShuttingDown hit the native gate (or the real state).
3. Repro green (bind ok, sock-bind fires) -> boot 217 -> ctl ADD -> accept
   -> mc_ping.py status response.

## Remote tip: `r75` — PUSHED. j25 difftest 18/18.

## ROUND 75: the promise storm identified; queues backed natively; bind failure = GC sweeping Rust-local refs

Recycle #8 recovered (clone+adopt+restore_toolchain, gate 18/18). This
round rewrote the netty plumbing with native-backed structures and pinned
the remaining failure with caller-frame instrumentation (b201-b204):

FINDINGS:
1. The "complete already" storm (~460k/boot) is the netty THREAD BODY
   runnable (SingleThreadEventExecutor$5): GGava's batch bound (the
   isShuttingDown override) makes the loop's run() RETURN every batch, so
   $5.run's finally completes the terminationFuture EVERY batch.
   Harmless once setSuccess is try-semantics (no-op when done).
2. The bind DOES reach doBind0 (AbstractBootstrap$1.run appears in the
   completion chain) and then FAILS inside the bind chain BEFORE
   Net.bind: DefaultChannelPromise.setFailure fires with the exception
   object ALREADY SWEPT by GC (cls=swept, msg=<none>, cause=<null>).
3. GC root gap: gc.rs scans interpreter frames (line 161-164) but objects
   held in RUST-LOCAL refs during interpreted chains are not roots
   (gc.rs:251 documents the gap). The bind exception is born mid-chain,
   swept by the interval GC (400000), and arrives dead at setFailure.
4. GC off (GGAVA_GC_INTERVAL=100000000) kills the boot with OOM before
   the bind phase — so the fix must be proper roots, not less GC.

CHANGES SHIPPED THIS ROUND (all gated 18/18):
- java/util/concurrent/LinkedBlockingQueue: native side-store
  (offer/poll/peek/isEmpty/size/remove/take/put/drainTo) — interpreted
  poll re-returned the same head forever (b196-b199).
- java/util/PriorityQueue: native side-store (FIFO) — netty's
  scheduled-task queue.
- newTaskQueue overrides on ALL THREE shadowing classes (base,
  SingleThreadIoEventLoop, NioEventLoop), LBQ capacity capped 65536.
- DefaultPromise.setSuccess/setFailure natives: try-semantics + native
  listener fire via the `li` field (DefaultFutureListeners holder, first
  ref field). Delegating to the interpreted body caused mutual recursion
  stack overflows (b194/b195) — do NOT delegate; the native fire is the
  way.
- Caller-frame traces at the no-op and first-store sites ([promise]
  noop#/store#/bind-cause).

b206 addendum: at GC_INTERVAL=800000 the sweep is UNCHANGED (structural,
not timing), and [sock-socket] count = 0 — the server channel's fd is
never even CREATED this boot: the bind chain fails at channel-OPEN
(ServerSocketChannelImpl init / fd registration), before Net.bind. The
opened fd/exception objects die as Rust-local refs. r76 must fix the
root gap, then re-verify the open path first.

R76 TARGETS (in order):
0. Verify fd creation path: [sock-socket] must fire (channel open).
1. GC roots for Rust-local refs during interpreted chains: track refs
   passed to / returned by native helpers (a pinned-refs set with
   dereg, or conservative scan of the native-call stack). The bind
   exception must survive to setFailure; verify with the [promise]
   bind-cause trace showing a real class name.
2. Read the bind failure cause properly, fix it — b190-era evidence says
   the fd path (Net.bind) worked with the SAME GC interval, so the swept
   refs are the delta.
3. Then: listener ctl ADD (ev=16) flush -> EPoll.wait readiness ->
   accept -> mc_ping.py status response.

## Remote tip: `r74` — PUSHED. j25 difftest 18/18.

## ROUND 74: ping-path campaign — cooperative scheduler built, promise storm killed; bind regression is the r75 target

Recycle #7 (full wipe) recovered via clone+adopt-.git + restore_toolchain.sh
(gate 18/18). Then four netty fixes, each verified by boot b181-b193:

1. **Event-loop bodies must stay schedulable** (b183/b185 evidence): the
   drain marked the netty loop body done=true after its second batch, so
   the interestOps=16 flush (needs ONE more select pass to call
   EPoll.ctl) never ran. Fix: runnable_is_loop_body — netty
   ThreadExecutorMap$2 runnables stay done=false and get one batch per
   park. CAUTION: Util$9 must NOT be admitted (unbounded loop — b187
   starved the whole boot).
2. **Batch bound counters must reset per invocation** (b185 evidence):
   the isShuttingDown override (one false, then true forever) left every
   run() exiting before selectNow after the bind phase. Fix:
   stee_reset_all() before each drained loop-body batch.
3. **Daemon filter must admit the netty loops** (b186 evidence: drain-run
   count 0): netty loop threads are daemon=true (ThreadPerTaskExecutor)
   and both drains skipped daemon bodies outright.
4. **Task queue + promise completion** (b188-b192 evidence): 390k
   park-drained IllegalStateException("complete already: DefaultPromise")
   — every netty batch died completing an already-successful promise
   (stale task re-run / double completion paths). Fixes: newTaskQueue
   overridden to LinkedBlockingQueue (must be on ALL of
   SingleThreadEventExecutor + SingleThreadIoEventLoop + NioEventLoop —
   each shadows the last), and DefaultPromise.setSuccess/setFailure
   natives with try-semantics (no-op when done, return this).

RESULT b193: park-drained 390k -> 0 (storm dead), single initServer,
single props, VM resident and spinning — BUT sock-bind 25565 = 0 and the
port is NOT open: the idempotent completions changed the bind
choreography. The bind-spin (promise_is_done inline drain) previously
depended on the register task completing the promise; under no-op
completions + LBQ queue something completes differently and the doBind
task never runs.

R75 TARGETS (in order):
1. Trace the register task: which promise does it complete, who completes
   it, and why the bind task never submits/executes under (LBQ queue +
   no-op completions). The [promise] complete-already trace shows which
   promise refs are being no-opped — correlate with the register promise.
2. Consider gating no-op semantics: complete-already should only no-op
   for promises whose result field is ALREADY the same value (success ->
   success); failures should still complete for the FIRST caller.
3. Then listener ctl ADD (ev=16) -> EPoll.wait readiness -> accept ->
   mc_ping.py status response. b183 data shows the round trip works up to
   the interestOps write; the flush needs one healthy select pass.
4. Park trace flood is fixed (rate limit: first 12 + every 4096th + new
   pend-size).

Push mechanics: workspace .git = the real repo lineage (adopted clone);
push = git push origin mc directly.

## Remote tip: `r73` — PUSHED. j25 difftest 18/18.

## ROUND 73: THE DOUBLE-INIT BUG IS FIXED — SINGLE INITSERVER, LISTENER BOUND, SERVER RESIDENT

Recycle #6 hit (full wipe: no cargo/repo/JDK). Re-provisioned from remote
r72b: adopted the clone's .git into the workspace (fixes push mechanics
for good), restore_toolchain.sh rebuilt jdk25-base (27015 classes) + MC
corpus (30868 classes), registry wipe again (corrupt .cache gotcha), gate
18/18.

ROOT CAUSE (proven with b179 instrumentation — drain-run/trecs-restart
traces):
1. Main.main calls spin (thread ctor + start), then RETURNS — GGava's
   exit path treats main-return as shutdown and runs the SHUTDOWN drain
   (lib.rs drain_non_daemon_threads), which executes the Server body
   (initServer #1 — props#1).
2. The body parks internally (waitForTasks). The shutdown drain never
   set running_bodies (and never sets IN_PARK_DRAIN), so unsafe_park's
   park drain re-entered and RE-EXECUTED the still-running body from
   scratch — initServer #2 (props#2), two listeners.
3. The r72 in-flight guard existed only in the park drain; the shutdown
   drain (lib.rs) was the unguarded second runner.

FIX (r73): running_bodies guard + set/clear added to lib.rs's drain too.
b180: props x1, sock-bind 25565 x1, PORT OPEN, VM resident. The boot
ladder milestone "single listener, no replay" is DONE.

REMAINING (r74 target — the ping path):
- Ping connects but times out. The netty event loop body is drained
  (pend has ThreadExecutorMap$2) but EPoll.wait is NEVER CALLED
  (epoll_wait count 0) and the listener fd (8013) is never ADDed to an
  epfd (only wakeup eventfds are). The server thread ends up spinning in
  BlockableEventLoop.waitForTasks parks (1.8GB of park traces — gate the
  park trace harder).
- Next: trace SingleThreadEventLoop.run/EpollEventLoop.run reachability,
  find where the listener registration should call epoll_ctl ADD, make
  epoll_wait_nat fire, then accept/read/write the status ping.

## Remote tip: `9a01b051` r72 — PUSHED. j25 difftest 18/18.

## ROUND 72: full recycle-#5 restore + double-initServer mechanism localized
- RECYCLE #5 was the nastiest: .git reverted to the sandbox lineage (no mc
  branch, no remotes), crates/ reduced to 2 files, NO root Cargo.toml/src,
  jdk25-base WITHOUT java/, mc-classes WITHOUT net/, tools/jdk gone,
  eula.txt/server.properties gone. Full recovery:
  1. clone remote mc (fca68788 r71b) to /tmp/ggava-remote (NOTE: cp -rln
     made HARD LINKS — the clone shares inodes with the workspace);
  2. scripts/restore_toolchain.sh: jdk25-base rebuilt (27015 classes via
     jimage extract+flatten), MC corpus rebuilt (30868 classes, server.jar
     SHA1 33680f5f... verified), Temurin 25.0.5.1+2;
  3. GOTCHA: corrupt .cargo/registry .cache after recycle -> `rm -rf
     .cargo/registry` and re-download (cargo internal error "failed to
     download adler2" even --offline);
  4. GOTCHA: tools/jdk must be a SYMLINK to tools/jdk-25.0.5.1+2 with an
     ABSOLUTE target;
  5. eula.txt + server.properties from the clone. Gate 18/18 restored.
- DedicatedServer$1 decompiled = console handler thread (daemon, drain
  skips it) — INNOCENT.
- NEW EVIDENCE (b177 park traces with cur=/pend=): ONE Server thread
  ctor/start; the body's waitForTasks park printed its trace =>
  IN_PARK_DRAIN was FALSE => the server body runs DIRECTLY on the main
  stack with no drain active. pend list at the replay boundary:
  DedicatedServer$1, ThreadExecutorMap$2 (netty event loop), Util$9,
  CleanerImpl (daemon), and @22d89f (NON-INSTANCE — the spin-lambda
  runnable, likely modeled as Obj::RefArray).
- FIX ATTEMPTED (r72): running_bodies HashSet in Vm; the drain skips
  bodies already on the stack, flag cleared after run() returns. b178:
  STILL 2x "Loading properties"/2 binds (regs 7->6 — behavior changed).
  So the replay is NOT a nested-drain re-entry.
- NEXT SESSION (cheap, decisive):
  1. Add '[drain-run] t=<ref> runnable=<ref>' right at call_virtual_
     general_st in unsafe_park's loop — counts Server-body invocations.
  2. Count 'park-drained' exception prints in b178 (0 in b172).
  3. Determine how call_virtual_general_st dispatches a NON-INSTANCE
     (RefArray) receiver — the spin lambda may resolve run() oddly.
  4. Trace vm.thread_recs insert sites (ctor, thread_start, the drain's
     done-mark, GC) to catch the done=true->false transition.
- Push mechanics after .git revert: local commits live on the sandbox
  lineage; to publish, cp the changed files into /tmp/ggava-remote (or
  format-patch + am) and push from THERE (origin = real repo).


## Remote tip: `28eba9ce` r71 — PUSHED. j25 difftest 18/18 byte-exact.

## ROUND 70-71: fdVal fix verified; the REAL remaining bug = double initServer
- RECYCLE #4 hit at session start (everything wiped except jdk25-base +
  token). Restore recipe worked again; the rustup install came up CORRUPT
  (rustc "not applicable") — fix: `rustup toolchain uninstall stable-*` +
  `rustup toolchain install stable --profile minimal` (add to the recipe).
- The fdVal fix (r70->r71, ioutil_fd_val now falls back to the instance fd
  field like fd_num_ex) is VERIFIED: '[epoll-ctl] epfd=7908 ADD fd=8013
  ev=1' — the listener registers with its real fd + EPOLLIN. The root
  cause chain (setfdVal writes the field, fdVal read the empty side store
  -> every channel registered with fd=-1) is closed.
- THE REAL REMAINING BUG: DedicatedServer.initServer RUNS TWICE ("Loading
  properties", "Generating keypair", "Selecting global world spawn", the
  netty bind — ALL x2). Bind stacks (24 frames, [sock-bind]) prove both
  binds bottom at MinecraftServer.lambda$spin$0 -> runServer -> initServer;
  two channels (fdref e03bb/2fe6b3), ONE "Server thread" object — the BODY
  ran twice. SO_REUSEPORT load-balances connects to the second listener,
  which is never registered to any selector -> connects black-holed ->
  accept never fires -> ping unanswered.
- GC thread_recs eviction disabled (a reset candidate) — replay CONTINUED,
  so the done=true->false reset comes from elsewhere. New park traces print
  current_thread + all pending runnables; b175 shows
  'pend=<noname>@17b2f8(DedicatedServer$1),<noname>@de5a3(io/netty/...)'
  and the pre-replay waitForTasks park was a TOP-LEVEL park
  (IN_PARK_DRAIN was false).
- NEXT SESSION: (1) decompile DedicatedServer$1 (anonymous inner, pending
  in the drain) — prime suspect; (2) find the done-flag reset / the second
  invocation path of the spin lambda; (3) after single-init restored,
  expect accept to fire and the status ping to answer.


## Remote tip: `7e822e7d` r69 — PUSHED. j25 difftest 18/18 byte-exact.

## THE MILESTONE (rounds 68-69, this session)
**Boot 162: GGava LISTENS on 25565 and accepts TCP connections** — past the
NoiseSpawnFinder wedge that held boots 150-161. Boot 165 (r69): BOTH server
binds OK (SO_REUSEPORT fix), NO "FAILED TO BIND", NO "Failed to initialize
server", VM alive, 139 holder-bind heals fired, the init runs the spawn-
finder fitness grind (60M+ allocs climbing, no exception — the prior boots
wedged at 24M). The MC status ping (scripts/mc_ping.py) is still UNANSWERED:
the netty pipeline accepts but never responds — THE NEXT RUNG.

## The fix that opened the port (r68, 54dec5e3)
The worldgen spawn path consults a Holder.Reference whose OWNER registry is
an EMPTY instance (ownerByValue=0; the loaded registry with 240+ bound
entries is elsewhere) — the corpus's registry-access propagation gap into
the NoiseRouter/SpawnTargetPoint context. Fix: a global holder-bind store —
mr_freeze's bind loop records ResourceKey.toString -> element Ref; the
Holder.Reference.value() native heals unbound references by key-string
before throwing (ResourceKey strings are unique, so the heal binds the
same object the corpus would). Diagnostics added: [mr-freeze] (freeze/
bind counts), [hld-unbound] (failing lookups), [sock-bind] (bind fd/addr/
errno). Also: java.util.zip.Deflater natives via flate2 (init(IIZ)J /
deflateBytesBytes packed consumed<<32|written / reset/end/getAdler/
setDictionary) and sun.nio.fs.LinuxNativeDispatcher.init no-op — the
b162 cause chain (ManagementFactory NPE / LinuxND.init / Deflater.init)
is gone in b163+.

## The socket rung (r69, 7e822e7d)
The corpus makes TWO TCP binds to 0.0.0.0:25565 (fd 8013 OK, fd 8018
EADDRINUSE) — SO_REUSEADDR alone can't allow the same-address rebind;
net_bind0 now sets SO_REUSEPORT too. Boot 165: both binds OK.

## NEXT SESSION'S FIRST TARGETS
1. The netty pipeline silence: the listener accepts, the handshake+status
   request get no response. Trace the accept path ([ggava-t] thread traces
   are on), check whether the channel's read fires and where the server's
   status handler (the ClientboundStatusResponse packet) would be built.
2. The spawn grind duration: boot 165 was ~25 min into the fitness loop at
   60M allocs with no error — if it completes, the server reaches
   "Preparing spawn"/"Done"/the tick loop; if GGava's interp is too slow
   for the 2000-sample loop, consider a corpus-side spawn bypass native
   (findSpawnPosition) or faster density-function caching.
3. The two listeners: SO_REUSEPORT makes both bind; the kernel
   load-balances accepts between them — harmless (same process), but if
   the pipeline misbehaves, check whether MC really means to bind twice on
   26.3 (the server.properties' server-ip path).

## Environment state (survives in place)
- Repo: /home/z/my-project (branch mc, tip r69). Toolchain .cargo/.rustup,
  tools/jdk (Temurin 25.0.5.1+2), jdk25-base (27,015), mc-classes (30,868),
  corpus/classes, target/release/ggava — ALL PRESENT (restore recipe two
  sections down still applies after a recycle).
- Boot: cd /home/z/my-project && rm -rf world && GGAVA_BOOT_DBG=1
  GGAVA_OVR=1 GGAVA_GC_INTERVAL=400000 GGAVA_GC_DANGLE=1 RUST_BACKTRACE=full
  MALLOC_ARENA_MAX=1 timeout 9000 ./target/release/ggava --jdk jdk25-base
  -cp mc-test/mc-classes net.minecraft.server.Main --nogui
  (run_in_background; log in download/mc_bN.log; expect a 200MB+ log with
  the OVR traces). Ping: python3 scripts/mc_ping.py.
- HotSpot CONTROL: still hangs in the same early phase even with
  --enable-native-access=ALL-UNNAMED (9 warning lines, 590s) — GGava is the
  ONLY engine running this corpus; no HotSpot baseline achievable.


## Remote tip: `bab4eea2` r67 — PUSHED. j25 difftest 18/18 byte-exact.

## ROUND 67: recycle #2 restored; the registry-load chain PROVEN functional end-to-end
- Recycled again (tree survived, git HEAD reset to main, rustup+Temurin+binary
  gone, corpora wiped). Proven restore: commit dirty snapshot on main ->
  fetch mc + `git checkout -b mc FETCH_HEAD` -> sed the restore script's
  "$ROOT/GGava/" -> "$ROOT/" -> run it (idempotent: rustup, Temurin,
  jimage-extract 27,015, re-extract MC 30,868, build_corpus). Patch state
  NOTE: the r66-session's [res-find] trace was never committed and is lost;
  r67 adds [unixnd] opendir/readdir traces (GGAVA_OVR=1) instead.
- Boot 159 evidence (THE BIG ONE): the worldgen registry load chain is
  FUNCTIONAL on GGava: 331 opendir calls, 89 worldgen registry dirs walked
  (ALL of them — density_function, noise_settings, structure_set, template_pool,
  biome, carver, feature, material_condition/rule, processor_list, world_preset,
  multi_noise_biome_source_parameter_list, block_state_provider,
  flat_level_generator_preset included), the built-in datapacks enumerated
  (trade_rebalance, redstone_experiments pack.mcmeta reads) and 7,991 JSON/
  worldgen file opens with zero logged parse errors. The load is NOT a
  walk/read problem.
- Still wedged at the same point: NoiseSpawnFinder -> "Trying to access
  unbound value 'ResourceKey[minecraft:worldgen/density_function /
  minecraft:overworld/continents]'" (SpawnTargetPoint.sampleFitness <-
  NoiseBasedChunkGenerator.getOrigin <- ServerLevel.<init> <- createLevels).
  So the break is AFTER the reads: the corpus's Holder.Reference binding /
  registry-instance propagation between the load-time RegistryAccess and the
  worldgen context consulted at spawn. NEXT SESSION'S TARGETS:
  1. Trace MappedRegistry.registerFromManager/bind (add a trace on the
     MappedRegistry methods or a corpus-side [ks] dump keyed by registry
     instance) — establish whether the load-time registry gets filled
     (count entries) and WHICH instance the spawn path consults.
  2. The corpus's Holder.Reference.value/bind field: an unbound reference
     thrown means the holder object exists but value=null — trace the bind
     calls (Holder$Reference::bind) vs the get(key) path at spawn.
  3. HotSpot control retry with --enable-native-access=ALL-UNNAMED is
     RUNNING this round (hs_server3.log in /tmp/hs-server) — read its
     result before the next boot: if HotSpot completes createLevels with
     the same classpath, the corpus is sound and every remaining gap is
     GGava-side.
- The [unixnd] traces (open/opendir/readdir, GGAVA_OVR=1) are committed and
  cheap to re-enable; the [cls-res]/[cl-res]/[cl-loader] BOOT_DBG traces
  remain available for the classpath-resource layer.


## Remote tip: `a83df484` r66 — PUSHED. j25 difftest 18/18 (the suite is 18 by design; "19/19" was the xtest suite).

## THIS ROUND: full sandbox restore + the digest rung
- Sandbox was recycled: repo re-cloned to the initial snapshot. Restore path
  (now PROVEN): git fetch the remote (token at /tmp/my-project/ggava/.ggava-token,
  remote github.com/PLANETA9091/GGava branch mc), `git checkout -b mc FETCH_HEAD`
  (NOTE: the repo root = /home/z/my-project itself; the checkout switches the
  WHOLE tree and REMOVES the tracked-on-main download/ — restore it with
  `git checkout main -- download/`!), then `bash scripts/restore_toolchain.sh`
  (rustup + Temurin 25.0.5.1+2 + jimage-extracted jdk25-base 27,015 classes +
  the MC 26.3 server.jar extraction + build_corpus). mc-classes (30,868
  classfiles) SURVIVED the wipe. Patch the script's "$ROOT/GGava/" -> "$ROOT/"
  first (the layout changed).
- j25 difftest gate: 18/18 byte-exact (the restored corpus/classes rebuilt).

## THE DIGEST RUNG (fixed this round)
Boot 154-157 still threw "does not implement
java.security.MessageDigestSpi.engineDigest()[B". Root cause chain:
1. mc-classes has NO JDK classes (the boot loads MessageDigest from
   jdk25-base — javap against mc-classes lies, it resolves from javap's own
   JDK).
2. The corpus's MessageDigest declares NO engineUpdate/engineDigest — they
   are ABSTRACT in MessageDigestSpi and the concrete impls live in provider
   subclasses the shim lacks. The corpus's update(byte[]) and update(byte[],
   int,int) bodies call them.
3. The pre-wipe SPI-bridge patch ALSO misplaced the digest/digest2/reset/
   getDigestLength entries into the DOT-form "java.security.MessageDigestSpi"
   add() instead of the slash-form "java/security/MessageDigest" add() — the
   classload override loop (vm.rs:1188) keys by the slash name, so the
   corpus's digest() body ran and hit the abstract engineDigest.
Fix: update([BII)V native (Guava AbstractByteHasher.putLong path) + the
digest family moved back to the slash-form entry. DProbe: SHA-256
74f81fe167d9… byte-exact vs HotSpot through update(B)+update([B)+update([BII)
+digest. Boot 157 PASSES the digest phase now.

## THE NEW FRONTIER (next session's first target)
Worldgen registry load. Boot 157/158: the digest phase passes, createLevels
runs, and NoiseSpawnFinder.findSpawnPosition throws
"IllegalStateException: Trying to access unbound value
'ResourceKey[minecraft:worldgen/density_function/...]' from registry"
(SpawnTargetPoint.sampleFitness <- NoiseSpawnFinder.getSpawnPositionAndFitness
<- NoiseBasedChunkGenerator.getOrigin <- ServerLevel.<init> <- createLevels).
A crash report is written to crash-reports/ (read it first!).
Evidence so far:
- The datapack JSONs exist: mc-classes/data has 8,369 JSONs incl.
  worldgen/density_function/overworld/continents.json; the .mcassetsroot
  markers exist and Class.getResource("/data/.mcassetsroot") returns TRUE
  ([cls-res] traces in the boot log).
- PProbe (scripts/PProbe.java — needs SharedConstants.tryDetectVersion()
  first) shows the pack layer is HotSpot-IDENTICAL on GGava:
  namespaces=[minecraft], and GGava even runs FixedPathPackResources.
  listResources with DataResult$Success frames (the walk machinery works).
- The corpus's VanillaPackResources (26.3) is a WRAPPER over
  FixedPathPackResources layers built from the static ROOT_DIR_BY_TYPE map
  (populated by Class.getResource("/<dir>/.mcassetsroot")) — no
  getResources("data") involved (the r58 note is stale for 26.3).
- The registry load (WorldLoader -> RegistryDataLoader.loadContentsFromManager
  with WORLDGEN_CONTEXT) runs SILENTLY and leaves the registries empty — the
  next trace targets: whether the manager's file READS return content (the
  pack path reads, not classpath reads), whether the JSON parse via Gson
  succeeds, and where the DatapackRegistries get propagated into
  ServerLevel's worldgen context.
- The b156 [unixnd] trace (GGAVA_OVR=1): ZERO NIO file opens in the whole
  boot — the datapack JSONs are never read via the NIO dispatcher; the
  registry load's file access must go through the pack layers' walk
  (opendir0/readdir exist but have NO traces yet — add [unixnd] traces on
  opendir0/readdir0 in the next session to see whether the walk yields any
  entries).
- HotSpot CONTROL (the same classpath + Main --nogui): hung in the same
  early phase (9 lines of native-access warnings, no "Loading properties")
  within a 300s timeout — the corpus is NOT trivially runnable on HotSpot
  either; next session, retry the control with
  --enable-native-access=ALL-UNNAMED and a longer window to establish the
  real baseline before blaming GGava.
- Non-fatal warnings en route (ignore): JNA classes, system-info telemetry
  (NoClassDefFoundError on erroneous classes), ProcessImpl.forkAndExec,
  LinuxNativeDispatcher.init, "Failed to save level".

## Environment state (survives in place)
- Repo: /home/z/my-project (branch mc, tip r66). Toolchain .cargo/.rustup,
  tools/jdk (Temurin 25.0.5.1+2), jdk25-base (27,015), mc-classes (30,868),
  corpus/classes, target/release/ggava — ALL PRESENT.
- Boot: cd /home/z/my-project && rm -rf world && GGAVA_BOOT_DBG=1
  GGAVA_GC_INTERVAL=400000 GGAVA_GC_DANGLE=1 RUST_BACKTRACE=full
  MALLOC_ARENA_MAX=1 timeout 9000 ./target/release/ggava --jdk jdk25-base
  -cp mc-test/mc-classes net.minecraft.server.Main --nogui
  (run_in_background; the log lands in download/mc_bN.log). Read the crash
  report in crash-reports/ after each boot.
- Probes: DProbe (digest parity), PProbe (pack/registry layer; needs
  tryDetectVersion), EProbe, KProbe, FProbe, QProbe, GCProbe, PDProbe,
  GProbe, CProbe, SProbe, MProbe, ServerProbe, BProbe (scripts/).
- javap is at tools/jdk/bin/javap; a JRE-only java-21 exists too.

## Remote tip: `a38a37cb` r65 — PUSHED. Difftest 19/19.

## THE BIND WEDGE IS SOLVED (r65 — the biggest fix of the campaign)
netty 4.2's AbstractChannelHandlerContext.bind compiles to:
  if (inEventLoop()) { inline dispatch to HeadContext.bind }
  else { safeExecute(executor, () -> this.bind(...)) }
The else-lambda re-binds the SAME context BY DESIGN; it terminates only
because the task eventually runs on the loop's thread where
inEventLoop() = (loop.thread == Thread.currentThread()) flips true.
The drain model never flipped it: the drain ran each thread-rec's body
on the main interpreter context (currentThread = boot thread) while
loop.thread (set by startThread, when its Vacant!=null guard let it run)
was the rec's own Thread object. b140-b149: ~3M spins, every cycling
lambda$bind$3 captured the TailContext.

Fix (in the isDone-drain's per-rec body, jdk25.rs):
1. Swap vm.boot_thread/current_thread to the rec's Thread instance (the
   thread_recs KEY) for the duration; restore before continue.
2. Adopt loop.thread = the rec's thread when unset (startThread's guard
   can see Vacant != null and skip).

Result: [swap] loop.thread=Some(Ref(rec)) inEventLoop=1 → the bind chain
dispatches INLINE → the socket binds → the promise completes. Boot 150
got PAST the wedge entirely: register → bind → createLevels →
BiomeManager.obfuscateSeed — the FULL end-to-end flow now runs into
world generation. The server lifecycle (runServer/stopServer) executed.

## THE LAST GAP (next session's first target)
MessageDigest SPI bridge. Facts established:
- update(B)/update([B)/update([BII) registered natively; DProbe proves
  SHA-256 digest = byte-identical to HotSpot (74f81fe167d9… for
  update(1,2)+update([3,4,5]); the probe's %02x print is a cosmetic
  sign-extension bug in the probe only).
- The boot's Guava path still throws "does not implement
  java.security.MessageDigestSpi.engineUpdate([BII)V" — thrown by the
  INTERFACE-dispatch fallback (interp.rs:1621) which looks up overrides
  under the DOT-form class name. Registered the bridge under BOTH slash
  and dot forms ("java/security/MessageDigestSpi" +
  "java.security.MessageDigestSpi") — boot 153 STILL threw, so the
  dispatch's lookup key/path needs one more trace step (print ifn +
  the desc at the 1621 throw, or check whether the shim instance's
  class resolution produces a THIRD name form). That ONE fix should
  release world generation → spawn prep → "Done (…)" → PORT_OPEN 25565.
- Other warnings seen en route (non-fatal): system-info/graphics/storage
  telemetry (NoClassDefFoundError on erroneous classes), LinuxNativeDispatcher
  UnsupportedOperationException — all caught by MC's own telemetry.

## Probes (scripts/): QProbe, GCProbe, PDProbe, GProbe, CProbe, SProbe,
KProbe (mask litmus, green), FProbe (forName, green), EProbe (inEventLoop
adoption, green), DProbe (MessageDigest digest parity, green), BProbe,
ServerProbe, MProbe. Boot recipe in the previous round's header (still
valid): GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=400000 GGAVA_GC_DANGLE=1
RUST_BACKTRACE=full MALLOC_ARENA_MAX=1, world wiped per boot.
Read FIRST in the next boot's log: grep "does not implement java.security"
(the full method name), the [swap] lines (inEventLoop must be 1), and
ss -ltn | grep 25565.

## Environment state (survives in place)
- Repo: /home/z/my-project/ggava/repo at a38a37cb (r61-r65 on branch mc).
- Toolchain .cargo/.rustup, jdk25-base corpus, mc-classes — present.
- After a recycle: bash /tmp/my-project/scripts/restore_r58.sh, then
  make_difftests.py, then j25_difftest.sh (expect 19/19).

## Remote tip: `3076d6a0` r64 — PUSHED. Difftest 19/19.

## r63 + r64 — the reflection/mask chain, fully root-caused and fixed
The boot's bind wedge (b137-b142) = the netty pipeline mask chain:
1. r63: method_resolve_slot/mh_find_constructor pushed RAW class names
   ('java/lang/Class') instead of descriptors ('Ljava/lang/Class;') ->
   reflective lookups never matched -> netty's ChannelHandlerMask.mask0 /
   isSkippable returned null -> contexts' executionMask broken ->
   findContextOutbound skipped everything -> walk off the list -> NPE ->
   safeExecute swallowed it -> the head bind step never ran.
2. r63: JavaLangReflectAccess.getRoot registered (Field.getInt path).
3. r64 (THE BIG ONE): method_invoke's two boundary bugs, made live once
   r62's on-demand slots let reflective calls actually dispatch:
   a. Varargs NOT spread: Method.invoke hands (obj, Object[] args) as one
      ref; the array went through as a single argument.
   b. Static placeholder leaked into Java frames: the [null, params…]
      convention belongs to dispatch_call/NATIVE boundaries only; call_slot's
      Java-frame setup fills locals[0]=args[0], so every static's aload_0
      read the placeholder and params shifted by one (anon-class captures
      landed null → Vacant receiver NPEs).

KProbe now matches HotSpot EXACTLY:
  isSkippable(bind/HeadContext)=false
  mask0(HeadContext)=131071 = 0b11111111111111111  (HotSpot: same)

## Boot 142 (r64) still cycles at the bind chain — CURRENT LEAD
The [promise] captures show bind-step lambda tasks (lambda$bind$3 ←
safeExecute ← runTask) re-running; drain-poll shows real task refs cycling
(448+ consumed). With correct masks the walk SHOULD reach the head. Boot
143 was relaunched with the polled task's CLASS NAME added to [drain-poll]
(the Instance class / Lambda ifname) — its log at the wedge shows WHICH
tasks cycle: real lambda$bind$3 rounds (chain advancing but the head step
dying silently?) vs stale re-offers (the walk stuck on ctx.prev pointers).
That log line decides the next fix in ONE step.

## All probes saved (scripts/, /tmp/probe): QProbe (MPSC queue = HotSpot),
GCProbe (queue+GC 100/100), PDProbe (PD0 clinit completes), KProbe (mask
litmus — green), FProbe (forName nested classes — green), GProbe (chunk
churn), CProbe (queue constants), SProbe (ServerSocketChannel bind —
green), ServerProbe (full ServerBootstrap — real-thread model, REE +
unpark(Object) gap), MProbe (needs the getRoot → Field.getInt path; still
CCEs — use KProbe instead).

## Parked gaps (found but not yet fixed)
- LockSupport.unpark(Object)V NOT registered (AQS signalNext needs it) —
  the probe/real-thread model blocks on it; the boot's drain model doesn't
  reach it yet. Register as unpark → unsafe_park-style resume.
- The real-thread model terminates the event loop via the confirmShutdown
  throw (REE 'event executor terminated') — ServerProbe only; the boot's
  drain bypasses the wrapper.

## Boot 144 recipe (repo dir /home/z/my-project/ggava/repo)
rm -rf world && GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=400000
GGAVA_GC_DANGLE=1 RUST_BACKTRACE=full MALLOC_ARENA_MAX=1 nohup timeout
9000 ./target/release/ggava --jdk /home/z/my-project/jdk25-base -cp
/home/z/my-project/GGava/mc-test/mc-classes net.minecraft.server.Main
--nogui > /home/z/my-project/download/mc_b144.log 2>&1 &
Read first: grep "\[drain-poll\]" mc_b143.log | tail (task classes!) and
grep "\[promise\]" (the spinning recv + callers). If the cycling tasks are
lambda$bind$3 rounds with ASCENDING ctx refs → the chain advances; check
the head step's fate. If the SAME ctx ref re-offers → the walk/prev chain.
Then: ss -ltn | grep 25565.

## Environment state (survives in place)
- Repo: /home/z/my-project/ggava/repo at 3076d6a0 (r61-r64 on branch mc).
- Toolchain .cargo/.rustup, jdk25-base corpus, mc-classes — present.
- scripts/: restore_r58.sh, j25_difftest.sh, make_difftests.py (regenerate
  /tmp/dt/src after recycle) + all 8 probes.
- After a recycle: bash /tmp/my-project/scripts/restore_r58.sh, then
  make_difftests.py, then j25_difftest.sh (expect 19/19).

## Remote tip: `7c49bd7e` r63 — PUSHED. Difftest 19/19.

## What r63 fixed (proven by probes)
1. **r62's own resolver bug** (method_resolve_slot + mh_find_constructor):
   object param names pushed RAW ('java/lang/Class') instead of descriptor
   form ('Ljava/lang/Class;') -> reflective invokes of object-param methods
   slot-missed -> null returns -> netty ChannelHandlerMask.mask0/isSkippable
   returned null -> pipeline executionMask broken -> findContextOutbound
   skipped every context -> walk off the list -> NPE -> safeExecute
   swallowed it -> the bind chain's head step never ran. KProbe now shows
   isSkippable dispatching INTO the corpus method.
2. JavaLangReflectAccess.getRoot registered (Field.getInt accessor path).

## THE REMAINING BLOCKER — precisely characterized (next session's target)
KProbe after r63: isSkippable's anon-class ChannelHandlerMask$2.run NPEs —
`[npe-dbg] null receiver for getMethod in ChannelHandlerMask$2 qpc=0 bc=0
stack=Vacant,...` — the anon instance's capture fields (val$handlerType…)
are STILL VACANT when run() reads them: **the anonymous-class ctor's
putfield captures never land** (ctor arg/capture desync). Every pipeline
mask computation goes through this exact anon-class path, so the bind
chain still dies at step 1. Also matches the earlier `[frame-dbg] arg
mismatch … want=0 got=2` warnings (Bits::unaligned static call) — suspect
the invokespecial/new+dup arg extraction or ctor arg_widths packing.
Boot 141 (first on r63) still wedges identically: bind promise pending,
1.8M isDone spins, 512 drain polls, alloc frozen at 28M.

## The debug infrastructure that makes next round fast
- **ServerProbe** (scripts/): ServerBootstrap.bind in miniature — wedges on
  GGava, binds instantly on HotSpot. BUT it uses the REAL-THREAD model
  (event loop terminates via the confirmShutdown throw -> REE, and
  LockSupport.unpark(Object) is NOT registered — AQS signalNext needs it;
  consider registering unpark(Object) as a first step).
- **KProbe**: isSkippable/mask0 on HeadContext — THE mask litmus test. Next
  target: make KProbe print isSkippable=false and mask0(HeadContext) with
  the bind bit set; that unblocks the pipeline walk; then boot 142.
- QProbe (MPSC queue), GCProbe (queue+GC — 100/100 under GC pressure),
  PDProbe (PD0 clinit) — all green, keep for regression.
- Boot forensics live in [pass]/[drain-poll]/[promise] traces (r63).

## Boot 142 recipe (repo dir /home/z/my-project/ggava/repo)
rm -rf world && GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=400000
GGAVA_GC_DANGLE=1 RUST_BACKTRACE=full MALLOC_ARENA_MAX=1 nohup timeout
9000 ./target/release/ggava --jdk /home/z/my-project/jdk25-base -cp
/home/z/my-project/GGava/mc-test/mc-classes net.minecraft.server.Main
--nogui > /home/z/my-project/download/mc_b142.log 2>&1 &
Then: KProbe first (mask must be green), [pass]/[drain-poll] during the
boot, ss -ltn | grep 25565.

## Environment state (survives in place)
- Repo: /home/z/my-project/ggava/repo at 7c49bd7e (r61+r62+r63 on branch mc).
- Toolchain .cargo/.rustup, jdk25-base corpus, mc-classes — present.
- scripts/: restore_r58.sh, j25_difftest.sh, make_difftests.py (regenerate
  /tmp/dt/src after recycle), QProbe/PDProbe/GProbe/GCProbe/SProbe/KProbe/
  ServerProbe/MProbe (MProbe hits a Field.getInt reflection gap — use
  KProbe instead).
- After a recycle: bash /tmp/my-project/scripts/restore_r58.sh, then
  make_difftests.py, then j25_difftest.sh (expect 19/19).

## Remote tip: `2da7656d` r62 — PUSHED. Difftest 19/19 GENUINELY green.

## THE ROOT CAUSE OF THE BIND WEDGE (proven by probes, not theory)
sun.misc.Unsafe.<clinit> died with `NoClassDefFoundError: bool`:
field_type_mirror mapped descriptor "Z" -> "bool" while resolve_class only
knows "boolean" -> getDeclaredField("memoryAccessWarned") (a BOOLEAN field)
threw -> the whole Unsafe/UnsafeAccess/UnsafeRefArrayAccess clinit chain
died -> jctools MpscUnboundedArrayQueue (the event loop's taskQueue) could
offer (index CAS) but never consume (element slots never written) ->
runAllTasks saw an "empty" queue with 2 tasks queued -> the bind task never
ran -> boot wedged at alloc 36M (b132/b133/b134/b135).

## r62 fixes (all in crates/ggava-stdlib/src/jdk25.rs + interp.rs)
1. "Z" -> "boolean" in field_type_mirror.
2. Class.isHidden()Z -> false (JDK25 memory-access warning path).
3. getBooleanVolatile/putBooleanVolatile registered.
4. arrayIndexScale differentiates by array class: [B 1, [S [C 2, [I [F and
   ALL object arrays 4, [J [D 8 (jctools requires ref scale in {4,8}).
5. Unsafe object ops support Obj::RefArray (base 16, scale 4, NULL slots
   read as null); object-mode misses return null (was Int(0) -> value.rs
   unreachable panic).
6. box_value packs [null, value] (call_slot does NOT prepend the static
   placeholder — Long.valueOf panicked on args[1] via Field.get boxing).
7. method_invoke: on-demand slot resolution for Method mirrors missing from
   METHOD_SLOTS (reads clazz/name/parameterTypes) + boxes Z/B/S/C returns.
8. findConstructor implemented (kind=3 stash: allocate + <init> + return).
9. dispatch_throw materializes a real Throwable for Throw::new(NULL)
   natives (catch handlers otherwise store null; t.getMessage() NPEs).
10. RefArray comp strings fixed: 6 sites had comp "[Ljava/lang/Class;"
    (class_of prepends "[" -> runtime class "[[Ljava/lang/Class;" -> CCE
    in Constructor.toString / checkcast [Ljava/lang/Object;).

Evidence: QProbe (MPSC offer/peek/poll/size byte-identical to HotSpot on
this binary), PDProbe (PD0 clinit completes; direct-buffer address reads
nonzero 0x10000000). Probes saved in scripts/QProbe.java, scripts/PDProbe.java.

## THE ONE REMAINING BLOCKER (boot 136 evidence, log download/mc_b136.log)
Boot crosses the 24M wall (28M+), keypair done, promise drains cycle
(3000+), BUT the event loop's taskQueue (MpscUnboundedArrayQueue!) holds
qsize=2 pre AND post run() across 100+ drain passes ([pass] traces) — the
2 tasks never get consumed — while the SAME queue class works perfectly in
QProbe on the SAME binary. Next diagnostic (boot 137, first task):
extend the [pass] trace to dump producerIndex / consumerIndex /
producerBuffer slots of the stuck queue (QProbe-style field reads) — that
shows whether the 2 "tasks" are real runnables or index skew (e.g. offers
that predate the working Unsafe path, or a queue created under a failed
clinit with stubbed indexes). Then either drain them or find the producer.
Parked lead: [frame-dbg] "arg mismatch java/nio/Bits::unaligned()Z want=0
got=2 static=true" — static-call arg extraction off by 2 somewhere.

## Boot 137 recipe (from repo dir /home/z/my-project/ggava/repo)
rm -rf world && GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=400000 GGAVA_GC_DANGLE=1
RUST_BACKTRACE=full MALLOC_ARENA_MAX=1 nohup timeout 9000
./target/release/ggava --jdk /home/z/my-project/jdk25-base -cp
/home/z/my-project/GGava/mc-test/mc-classes net.minecraft.server.Main
--nogui > /home/z/my-project/download/mc_b137.log 2>&1 &
Watch: grep "[pass]" mc_b137.log (qsize + new slot dump), grep pulse
(alloc past 36M), "Starting Minecraft" / "Preparing spawn" / "Done" /
ss -ltn | grep 25565.

## Environment state (survives in place)
- Repo: /home/z/my-project/ggava/repo at 2da7656d (r61+r62 pushed).
- Toolchain .cargo/.rustup, jdk25-base corpus, mc-classes — all present.
- scripts/: restore_r58.sh, j25_difftest.sh, make_difftests.py (regenerate
  /tmp/dt/src after recycle!), QProbe.java, PDProbe.java.
- After a recycle: bash /tmp/my-project/scripts/restore_r58.sh (copies
  scripts back), then make_difftests.py, then j25_difftest.sh (expect 19/19).

## Boot state (end of round 61)
- Boot 132 (pid killed at turn end, log **download/mc_b132.log**): keypair OK → 800+ promise
  drain passes → bind path spinning (syncUninterruptibly at ServerConnectionListener) →
  LevelStorageSource / CrashReport.preload territory → alloc_total 36M, STILL CLIMBING.
  Port 25565 NOT yet open at turn end. The process dies with this session — relaunch is
  turn-1 work next session.
- Environment survives in-place: repo at /home/z/my-project/ggava/repo (commit 61ff682d),
  toolchain in .cargo/.rustup, jdk25-base corpus, mc-classes in repo. No restore needed —
  if ggava/repo is gone, run /home/z/my-project/scripts/restore_r58.sh (copies back from
  /tmp/my-project/scripts/ if that survived; token in /tmp/my-project/ggava/.ggava-token).

## Next steps (boot 133)
1. Relaunch (from repo dir):
   `rm -rf world && GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=400000 GGAVA_GC_DANGLE=1 RUST_BACKTRACE=full MALLOC_ARENA_MAX=1 nohup timeout 9000 ./target/release/ggava --jdk /home/z/my-project/jdk25-base -cp /home/z/my-project/GGava/mc-test/mc-classes net.minecraft.server.Main --nogui > /home/z/my-project/download/mc_b133.log 2>&1 &`
2. Watch: `grep -a "pulse" mc_b133.log | tail` (alloc must climb past 36M), "Starting
   Minecraft server" / "Preparing spawn" / "Done" / `ss -ltn | grep 25565`. The
   promise-drained IllegalStateException stream is EXPECTED (drain-pass exit noise) — don't
   panic on it; panic on alloc freezing.
3. If it wedges: check whether the spinner is still syncUninterruptibly (bind task not
   executing) → v3 = also override `SingleThreadEventExecutor.confirmShutdown` to return
   true (clean run() exit, no unwind) and/or check the bind task actually queued
   (execute() override). Also recurring benign: park-drained UnsupportedOperationException
   at LockSupport.unpark (jdk.internal...) — one drained body dies, boot continues.
4. Keep the difftest 19/19 invariant after every commit.

## Known gaps / deferred
- VarHandle findStaticVarHandle (needs Unsafe.staticFieldBase/Offset) — VarHT trimmed to
  instance shapes.
- MhT covers findStatic/findVirtual/insertArguments; bindTo/identity not yet.
- Recipe warnings print raw `{}` (SLF4J interpolation missing) — cosmetic.
- confirmShutdown throw per drain pass = wasteful unwind; v3 refinement above.
- Logs: download/mc_b129.log, mc_b130.log (dispatch-trace evidence), mc_b131.log,
  mc_b132.log, crash-*.txt (in download/ too). Scripts: scripts/restore_r58.sh,
  j25_difftest.sh, make_difftests.py (regenerate /tmp/dt/src after recycle).

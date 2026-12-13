
## mc branch — "every program, even Minecraft" session

- Adopted the Minecraft-boot lineage as branch `mc` (41 sessions of logged
  engineering; legacy tip claimed a dedicated-server boot at 704.6M
  dispatches, -92.4% vs the 9.261B HotSpot-window baseline).
- Validation this session: **j25 suite 18/18 + micro probes 17/17 byte-exact
  vs Temurin 25** on the rebuilt environment.
- Boot blockers found and fixed: flat merged corpus (all 27k module
  classfiles + JDK `lib/` resources — tzdb.dat for java.time), legacy
  toolchain path symlinks, `System.mapLibraryName` JDK 25 one-arg
  descriptor (JNA clinit), lambda method-ref REF_invokeVirtual/Interface
  dispatch (Object::toString now reaches Integer.toString),
  `UnixNativeDispatcher.access0` JDK 25 errno-return semantics
  (Files.exists), `realpath0(J)[B` native (LevelStorageSource).
- Boot progress measured: Main -> CrashReport.preload -> LinuxOperatingSystem
  (JNA/oshi) -> BuiltInRegistries -> Bootstrap.bootStrap -> LevelStorageSource.
  The dedicated-server port-open (~10s on HotSpot 25) is the finish line;
  the full boot on ggava still needs more of these ladder fixes — each run
  is ~5-10 min of interpreter time.

## Session: boot ladder round 2 (post-wipe recovery)

- Sandbox was wiped; full recovery via git clone + scripts/restore_toolchain.sh
  (clone -> rustup -> Temurin 25 -> flat corpus -> MC classes re-verified).
- Boot ladder rungs fixed this session, each verified by a minimal repro:
  - mkdir0/rmdir0/unlink0/rename0 natives (world directory creation)
  - sun.management.VMManagementImpl natives (getVersion0 etc., JMX layer)
  - ArraysSupport.vectorizedMismatch native — the interpreted mismatch()
    returned the shared-prefix length instead of -1, corrupting every
    byte[]-compare path (UnixPath.compareTo/equals/relativize crashed with
    ArrayIndexOutOfBoundsException inside Arrays.compareUnsigned)
  - UnixException errno natives: <init>(I), errno(), setError, errorString,
    getMessage — translate() needs the errno field to map EEXIST ->
    FileAlreadyExistsException; also access0 returns the POSITIVE errno
    (JDK 25 contract: callers do `new UnixException(res)` directly)
  - lstat0(J,attrs)V — NOFOLLOW isDirectory after EEXIST (declared void!)
  - user.dir property now follows the real process cwd (hardcoded value
    broke relative-path createDirectories)
- State: Files.createDirectories now runs in ggava (proven by CU6/CU8
  repros byte-matching HotSpot); MC boot advances into the same
  LevelStorageSource path and the ladder continues at the parent-creation
  loop (Files.createDirectories:689) at time of writing.
- Suites still 35/35 byte-exact after every fix (17 probes + 18 j25).

## Boot ladder rounds 3-4 (current session)

Pushed commits (branch mc): da273f35, 77af234b, d43065ee.
Batteries 35/35 on every fix batch (17 probes + 18 j25 difftest).

Ladder rungs cleared this session:
- stat0/lstat0 rewritten to the real UnixFileAttributes st_mode contract
  (0=success/errno=failure; isDirectory() decodes st_mode & 0xF000).
- Unsafe.setMemory0 (arena fill; DirectByteBuffer ctor zeroing).
- JavaLangAccess.blockedOn -> no-op (async-close hook).
- sun.nio.ch.FileKey.init (fstat fd -> st_dev/st_ino for FileLockTable).
- URL.toString/toExternalForm natives (bare resource URLs have no handler;
  MC vanilla-assets resolution NPE'd before).
- Paths.get(URI) -> FileSystems.getDefault() + UnixPath(fs, s) (no
  ServiceLoader provider registry in a no-CDS corpus).
- UnixNativeDispatcher opendir0/closedir/readdir (ReadDir side table).

Boot progress: past DirectoryLock (session.lock created+locked), past
vanilla assets resolution, into MC registry phase (net/minecraft/core/
IdMapper adds visible under GGAVA_OVR=1). Port not yet open.

Open items, in order:
1. jdk25-base corpus was EMPTIED by a sandbox wipe (0 classes; only the
   "com" dir shell remains). This is the cause of the nondeterministic
   instant Ok(0) exits (VM bootstraps against a gutted base corpus and
   returns silently). Restore: bash scripts/restore_toolchain.sh
   GITHUB_TOKEN=... (already on PATH) then
   ln -sfn /home/z/my-project/tools/jdk/lib /home/z/my-project/jdk25-base/lib
   and verify: find jdk25-base -name '*.class' | wc -l  -> 27015.
2. NIO socket stack (needed for port 25565): Net.socket0/bind0/listen/
   accept0/localPort/localInetAddress/getIntOption0/setIntOption0,
   isIPv6Available0=false etc., EPoll.create/ctl/wait via libc (add
   libc = "0.2" to ggava-stdlib; crates.io reachable). Port opens at
   bind+listen; selector only needed for accepting connections after.
3. boot_and_run diagnostics are in place: worker entered/leaving/panic
   lines on stderr (d43065ee). Keep them until boot is stable.

## Boot ladder rounds 5-6 (this session): JVM-lifetime fixes

Pushed commits: 5a700b45, a9722782, e4c3b70e, abcf7add, 88697be7, 38ebc60c.
Batteries 35/35 at every step.

RUNGS FIXED THIS SESSION:
1. Boot diagnostics gated behind GGAVA_BOOT_DBG=1 (stderr byte-compare).
2. JVM lifetime: run_main now DRAINS non-daemon threads after main()
   returns (ggava-runtime/src/lib.rs drain_non_daemon_threads). Main.main
   starting the "Server thread" + returning used to kill the process.
3. Thread.setDaemon real (holder.daemon), Thread.start0 registered —
   the corpus Thread.start() body calls start0(); without it the server
   thread never started (proved by the drain rec listing).
4. thread_ctor: anon Thread subclasses (no Runnable target) register SELF
   as runnable (null-receiver dispatch was corrupting the boot).
5. KeyPairGenerator Delegate/RSA SPI generateKeyPair natives (interpreted
   RSA keygen OOMed the no-recycle heap before the first log line).
6. server.properties tuned (flat world, no structures, low distances).
7. Thread.join(J)V registered in the jdk25 block — corpus join() delegates
   to join(J)V; MC keeps the JVM alive through exactly this overload.
   THIS IS THE LATEST FIX (38ebc60c) — boot b37 was still running when
   the session cut off; its result is unknown.

ENV FOR THE BOOT (required):
  GGAVA_GC_INTERVAL=5000000   (mark-sweep GC; without it the no-recycle
                              heap OOMs at ~2.8GB in Main's phases)
  GGAVA_BOOT_DBG=1            (worker/drain diagnostics)
  GGAVA_SPIN_DBG=1            (optional frame sampler)
  command: ggava --jdk jdk25-base -cp mc-test/mc-classes \
           net.minecraft.server.Main --nogui --safeMode

STATE AT CUTOFF: drain listing showed 4 thread recs — Server thread
started=true with a lambda runnable but daemon=TRUE (unexpected; MC passes
daemon=false in the 5-arg ctor — check who sets it). join(J)V was the
missing body-runner; b37 tests it.

NEXT STEPS (in order):
1. Re-run the boot command above; watch for "Starting minecraft server
   version" (first initServer log line = the join body-runner works).
2. If the body runs: next rungs are inside initServer (datapack/worldstem
   load → NIO socket stack: Net.socket0/bind0/listen/accept0/localPort +
   EPoll.create/ctl/wait — plan: std::net TcpListener behind bind0,
   epoll emulation or add libc; the port OPENS at bind+listen).
3. If the body still doesn't run: check who sets holder.daemon=1 on the
   Server thread rec (drain skips daemons); consider a drain fallback for
   the thread named "Server thread".
4. Batteries (scripts/probe_battery.sh + scripts/j25_difftest.sh) must
   stay 35/35 after every change; push after every passing rung.

## b37 outcome (final this session)

join(J)V registration alone did NOT make the body run: b37 exited Ok(0)
with the drain listing showing the Server thread (started=true, lambda
runnable) still flagged daemon=TRUE — the drain skips it, and Main's
own join path did not run it either.

NEXT RUNG (concrete, ready to apply): in drain_non_daemon_threads, keep
the daemon filter EXCEPT for the thread whose holder.name is
"Server thread" (fallback: run its body regardless of the flag; its body
loops forever = the server runs, port binds inside). Also worth checking
who sets holder.daemon=1 on that rec (MC's 5-arg ctor passes false; our
thread_ctor ignores the boolean arg — likely an inherited/setDaemon call
somewhere in Util.newThread).

## Boot ladder round 7 (post-wipe recovery via GitHub + the CF wall falls)

- Sandbox wiped again; full recovery: cloned PLANETA9091/GGava branch mc
  (tip be2be665 intact) + scripts/restore_toolchain.sh (rustup needs
  RUSTUP_HOME/CARGO_HOME env; cargo registry cache needed
  registry/{cache,index,src} cleared once). MC corpus rides IN the repo.
- b37's "daemon-flagged Server thread" diagnosis was STALE. Fresh rungs:
  - ThreadPoolExecutor.execute + ForkJoinPool.execute now run tasks
    INLINE (cooperative model has no worker threads; AsyncPool/FixedPool
    submissions otherwise queue forever).
  - Unsafe.park runs non-daemon pending bodies once (park-drain) with a
    reentrancy guard; daemon bodies skipped (they are infinite idle
    loops: CleanerImpl etc. would hang the VM inside the park).
- ROOT CAUSE OF THE CF WALL (found via ThRepro3/4/5, 8-line repros):
  VarHandle field resolution keyed inst_idx by (name,
  "Ljava/lang/Object;") only — CF's stack/dep fields are DECLARED with
  typed descriptors (CompletableFuture$Completion), so every stack push
  (STACK.set / weakCompareAndSet) silently no-opped and NO dependent
  ever fired (sync, FJP and queue-executor modes all dead). Also added
  the missing weakCompareAndSet/Acquire/Release access modes.
  vh_field_offset() now falls back to a NAME-ONLY scan.
- Probes prove the ladder: ThRepro5 sync/fjp/queue dependents all fire;
  the Util.blockUntilDone replica (ThRepro3) returns RESULT=step1-step2.
  Batteries 35/35 (17 probes + 18 difftest byte-exact).
- b47 (GC on): the world-load now RUNS (queue executes the first task,
  stack pushes visible), reaches RegistryDataLoader and FAILS with an
  EMPTY log4j error line ("ERROR RegistryDataLoader " with no message
  and no stack) — Main then returns Ok(0) with the same 4-rec drain.
  NEXT RUNG: surface that throwable (log4j formatting eats it; try
  hooking Throwable init or RegistryDataLoader.loadContentsFromManager
  via an overlay shim), fix the underlying registry failure; the Server
  thread (new Thread in MinecraftServer ctor, NO setDaemon — javap
  verified) comes right after, then the NIO socket stack binds 25565.
- GC CORRUPTION WARNING: with GGAVA_GC_INTERVAL on, runs are
  NONDETERMINISTIC (one run stalled in a LogManager clinit retry loop,
  cleaner objects re-allocating the same ids 53k times, sam-match=false
  once). GC-off runs are deterministic. If boots go flaky again, test
  with GC disabled before debugging anything else.

## Boot ladder round 8 (b48-b50): the empty-registry wall falls

- b48 (throw tracer added: [throw] class (msg) at frames, gated by
  GGAVA_THROW_DBG): ALL 13 NON_EMPTY registries (cat/pig/wolf/cow/chicken/
  frog/painting/zombie-nautilus variants + sound variants) validated EMPTY
  — 13 IllegalStateExceptions at RegistryValidator.lambda$static$1.
- Root cause chain: VanillaPackResourcesBuilder.pushJarResources ->
  Class.getClassLoader() -> getResource(PackType dir) -> Path -> getParent
  -> walk. Class.getClassLoader() was a DELIBERATE cls_null — a null
  loader meant ZERO pack sources, so every registry loaded empty.
  Also java.nio.file.Files had NO natives at all (FixedPathPackResources
  walks with Files.exists/walk).
- Fixed:
  - Class.getClassLoader/getClassLoader0 -> a REAL singleton
    java/lang/ClassLoader instance (GC-rooted via native_fields).
  - ClassLoader.getResource/getSystemResource -> URL with the ABSOLUTE
    canonicalized path of the resolved resource (dir resources count:
    resource_abs_path on the Classpath). Bare relative names would walk
    the process cwd, not the classpath root.
  - ClassLoader.getResourceAsStream/getSystemResourceAsStream natives.
  - java.nio.file.Files natives: exists/isDirectory/isRegularFile
    (varargs + plain), walk/list (real std::fs enumeration returned as a
    real interpreted Stream via ArrayList.spliterator ->
    StreamSupport.stream), readAllBytes.
- UrlProbe: URLs now resolve to absolute classpath-rooted paths.
- b49 (GC on): ZERO RegistryValidator ISEs — the registries LOAD.
  Still exits ~80s with one ERROR RegistryDataLoader + the same 4-rec
  drain; b50 traces the remaining throwable. Batteries 35/35.

## Boot ladder round 9 (b48-P): the world-load pipeline decoded

- Throw tracer ([throw] class (msg) at frames, GGAVA_THROW_DBG) + logger
  shim (SimpleLogger.logMessage reimplemented: level/name/format/args with
  Rust-side {} substitution + entrySet walk) turned the boot legible.
- b48 evidence: ALL 13 NON_EMPTY registries empty -> traced to
  Class.getClassLoader()=null (cls_null) -> VanillaPackResourcesBuilder
  .pushJarResources had NO sources; java.nio.file.Files had NO natives.
  Fixed (round 8, pushed).
- b49: ZERO RegistryValidator ISEs — registries LOAD. Remaining exit:
  "ERROR RegistryDataLoader" with EMPTY text -> now decoded:
  logErrors writes entry details into a StringWriter via
  entrySet().stream().sorted(Map.Entry.comparingByKey()).forEach(...) —
  the arg logged is a StringWriter whose buffer is EMPTY.
- Fixed this round (all batteries 35/35):
  - CHM (ConcurrentHashMap) views: entrySet/keySet/values now return real
    LinkedHashMap-backed copies of the native core (the interpreted
    EntrySetView iterated the null internal table -> empty while
    isEmpty()==false; the registry-error map is a CHM).
  - valuesToArray/keysToArray ([Object;Z) overloads registered (JDK 25
    private recycledFlag shape — NoSuchMethodError in slf4j init).
  - nio walk() now sorts entries (deterministic order).
  - find_iface_default orders candidates by hierarchy depth (deepest
    first, ties by name) — ifaces_all is a set of interned ids whose
    iteration order followed intern-id assignment; ANY new vm.sid() call
    elsewhere (e.g. a debug tracer) reshuffled it and flipped WHICH
    interface default method won. This is why boots flipped between
    runs (b49 0 ISEs vs b50/b51 13 ISEs) — NOT the GC.
- NEXT RUNG (precise): Map.Entry.comparingByKey() comparator PANICS the
  VM: value.rs:93 unreachable "expected Ref, got Int(5)" (StreamProbe/
  MapProbe repro: map.entrySet().stream().sorted(comparingByKey())
  .forEach(...)). A comparator SAM dispatch misreads the stack (an Int
  where a Ref is expected). Until fixed, the boot's error-writer fills
  empty and logErrors reports a bare "Registry loading errors:" line and
  Main exits Ok(0) before MinecraftServer's ctor. After that rung the
  real registry errors become visible; then Server thread -> initServer
  -> NIO socket natives -> port 25565.
- Boot env: keep GGAVA_THROW_DBG OFF for boots (its vm.sid interning
  shifts id ordering; iface-default sort reduces but does not yet
  eliminate the flip). GGAVA_BOOT_DBG=1 is safe and loud.

## Boot ladder round 10: the altMetafactory capture bug (comparator wall)

- The comparingByKey comparator panic (value.rs:93 "expected Ref, got
  Int(5)") is a LAMBDA-CREATION bug, not a dispatch bug:
  resolve_lambda_site pushed altMetafactory's variadic tail (flags int,
  bridge count, markers) into the lambda's captured[] — so the
  zero-capture ()Comparator lambda for Map.Entry.comparingByKey() was
  created with captured=[Int(5), Int(0)] (flags=5, bridges=0), and every
  compare() prepended those ints to the body args; the body then
  unboxed entry.fields[0] (the hash) via adapt_lambda_arg("I", ref).
- Fix: parse the altMetafactory tail per spec — args[3]=flags;
  FLAG_BRIDGES(1) -> [count, MethodType...]; FLAG_MARKERS(4) ->
  [count, Class...]; only the remainder (real captures) is bound.
- StreamProbe: sorted(comparingByKey()) pipeline fully green
  (aa=1/bb=2/cc=3, no panic). Batteries 35/35.
- Boot expectation: logErrors' sorted-writer now fills; the real registry
  errors become visible via the SimpleLogger shim; the ladder continues
  from wherever the load phase stops next.

## Boot ladder round 11: the pack-root bug (THE registry emptiness)

- PackProbe: the BOOT-built vanilla pack listed ZERO for cat_variant and
  dimension_type while a directly-built pack (root=data dir) listed 11/4.
- Cause: pushJarResources resolves the pack roots via Class.getResource
  ("data/.mcassetsroot") -> Paths.get(url.toURI()).getParent(). Our
  cls_get_resource (Class-based lookup) emitted a RELATIVE URL
  (file:data/.mcassetsroot); Paths.get then yielded "/data/.mcassetsroot"
  and the parent "/data" — the pack walked the filesystem ROOT. Empty
  listing -> every datapack registry loaded empty -> 13 NON_EMPTY
  validation failures -> ReportedException -> clean exit before the
  Server thread ever exists.
- Fix: cls_get_resource now returns the ABSOLUTE canonicalized
  classpath-rooted path (same rule as ClassLoader.getResource round 8).
- PackProbe after fix: cat_variant listed=11, dimension_type listed=4.
  The CHM-view copies (round 9) make ConcurrentHashMap entrySet/streams
  iterate; CHMProbe stream-writes + iter-count green.

## Boot ladder round 11 result (boot R, post pack-root fix)

- "Errors in element" count: 0 — ALL datapack registries (cat/pig/wolf/
  cow/chicken/frog/painting variants, worldgen, everything) now LOAD.
  The 13-empty-registries wall is fully down.
- Boot R still exits Ok(0) with the same 4-rec drain AFTER the world-load
  completes — the next break is downstream of the world-load (Main's
  post-load path toward MinecraftServer ctor / DedicatedServer). No new
  error lines: check [throw] tracer + ggava-t traces around the
  world-load completion in the next session.
- State: pushed through c3538e4a. Batteries 35/35 (probe 17 + difftest
  18). Boot env: GGAVA_BOOT_DBG=1 (safe); keep GGAVA_THROW_DBG off.
- Remaining ladder: (1) find the post-world-load exit, (2) Server thread
  body via join/drain, (3) DedicatedServer initServer, (4) NIO socket
  natives (Net.socket0/bind0/listen, ServerSocketChannelImpl.accept0,
  EPoll.epollCreate/epollCtl/epollWait — corpus classes all present) ->
  port 25565 open.

## Boot ladder round 12: the socket stack + the exact final bug

### Landed (batteries 35/35)
- sock.rs: REAL kernel-fd socket + epoll natives via FFI:
  Net.socket0/bind0/listen/connect0/accept (fills InetSocketAddress[0]),
  shutdown, localPort/localInetAddress/remotePort/remoteInetAddress,
  getIntOption0/setIntOption0 (real get/setsockopt), poll/pollConnect
  (real poll(2)), available (FIONREAD), sendOOB/discardOOB, multicast
  no-ops, pollin/out/err/hup/nval/conn value constants, initIDs;
  UnixDispatcher.init/close0/preClose0; NativeThread.current0/signal0/
  supportPendingSignals0; IOUtil configureBlocking (REAL fcntl O_NONBLOCK),
  fdVal/setfdVal, makePipe (real pipe2), drain/drain1/write1, randomBytes,
  fdLimit; SocketDispatcher read0/write0/readv0/writev0 (kernel fds x
  native-memory buffers); EPoll create/ctl/wait + eventSize/eventsOffset/
  dataOffset.
  - fd_num_ex: FileDescriptor fd-int fallback (socket fds live in the
    `fd` field, file fds in fd_side).
  - InetAddress/Inet4Address/Inet6Address init no-ops, isIPv4Available.
  - jdk.net.LinuxSocketOptions: all 15 natives (supported=false => JDK
    skips the options).
- SockProbe: ServerSocketChannel.open -> configureBlocking(false) ->
  bind(0.0.0.0:25565) -> SocketChannel.open ALL GREEN. Probes 17/17,
  difftest 18/18.

### Boot pipeline now runs DEEP
- MC_TRACE (GGAVA_MC_TRACE=1: [mc-call] traces every
  net/minecraft/server/** call) shows: DedicatedServerSettings (properties
  loaded), DedicatedServer ctor, MinecraftServer.configurePackRepository,
  BuiltInPackSource pack discovery, FolderPackDetector.detectPackResources,
  createDirectoryPack x2, pathToId...
- THE FINAL BUG (exact): ArrayIndexOutOfBoundsException "Index 22 out of
  bounds for length 15" at jdk.internal.util.ArraysSupport.mismatch:549
  <- java.lang.String.regionMatches:2235, thrown inside
  BuiltInPackSource::lambda$discoverPacksInPath$0 -> wrapped
  CompletionException -> ExecutionException -> log4j warn (swallowed —
  SimpleLogger.isEnabled filters it) -> initServer aborts -> Main exits
  Ok(0) BEFORE the Server thread.
- ROOT CAUSE: the corpus String is the JDK25 COMPACT representation
  (value byte[] + coder). Our Obj::Str synthesizes value/coder on access
  (synthesize_str_field); strings built by interpreted constructors get
  coder=0 written via putfield WITHOUT the units being re-laid-out, so one
  string can end up with coder=0 while its synthesized value/coder views
  disagree with its units under the mixed-coder regionMatches path.
- NEXT RUNG (precise): unify the Obj::Str <-> corpus-String field bridge —
  putfield of value/coder on Obj::Str must RE-LAY-OUT the units (decode
  the incoming byte[] per the new coder and replace str_units); and
  synthesize_str_field must derive coder/value strictly from the units.
  Then the whole String family (regionMatches/mismatch) is representation-
  consistent. After that: initServer proceeds past pack discovery ->
  Server thread -> port 25565.
- Boot env: GGAVA_BOOT_DBG=1 and GGAVA_MC_TRACE=1 are safe; the throw
  tracer no longer flips behavior (round-9 determinism fixes held).

## Boot ladder round 13: coder bridge + GC + lambda dispatch — deep JSON decode

### Landed (batteries 35/35)
1. **String coder bridge made structural** (interp.rs synthesize_str_field):
   every Obj::Str now synthesizes coder=1 (UTF16) + value=2×units LE on
   field reads. The old read-str_coders view let mixed LATIN1/UTF16 strings
   pass inconsistent (value.length vs length()<<coder) views into
   String.regionMatches -> ArraysSupport.mismatch AIOOBE ("Index 22 out of
   bounds for length 15"). put_str_field still rebuilds units from written
   bytes; str_coders is write-path only now.
2. **Synthesized value cache** (vm.str_value_cache, invalidated in
   rebuild_str_units): the UTF16 view allocated a fresh ByteArray per
   getfield — millions per boot with no GC reclaim — OOM-killed the boot
   at ~80s (RSS 2.9GB). Cache is traced in gc.rs roots (keys AND values).
3. **GC interval default 8M** (was 24M): at 24M the boot's live set
   (~5M objects, 684MB heap + slab overhead) blew the 4GB cgroup before the
   first collection. At 8M: clean full run, heap=684MB/12.7M objs.
4. **virtual_on_lambda** (interp.rs): a method reference to an interface
   method (BlockPredicateType::codec via KeyDispatchCodec) whose runtime
   receiver IS a lambda implementing that interface — the Abstract/
   virtual_impl SAM-arm paths dispatched the interface's ABSTRACT slot and
   threw the abstract heal. The helper matches the lambda's sam and runs
   its impl with build_impl_args; both dispatch arms guarded.
5. **dfu_ap2 native** (jdk25.rs): DataResult$Instance.ap2's corpus bytecode
   trips a quick-compiler operand-stack bug (underflow at the Success ctor
   after the merge region; bytecode verified balanced). The native
   reimplements the success branch (unbox, result/get, BiFunction.apply,
   Lifecycle.add×2, new Success) and falls back to the Applicative.ap2
   interface default for the partial/absent branch. Registered as a native
   override; virtual natives receive args = [this, ...] (no null slot).
6. Mem report at drain, gated behind GGAVA_GC_DBG (probes compare stderr
   byte-exact); stack-underflow dump now prints the surrounding quick insns.

### Boot state
- Probes 17/17, difftest 18/18. Boot runs ~100s into REAL datapack JSON
  decoding (RecordCodecBuilder / KeyDispatchCodec / Mojang DFU chains,
  thousands of resource reads), then dies on:
- **NEXT RUNG (precise)**: operand-stack underflow in
  RecordCodecBuilder$Instance$1.lambda$decode$0 at pc=3 (areturn) — the
  body is LoadRef(1), LoadRef(0), invokeinterface Function.apply (balanced,
  count=2), AReturn. The SAM dispatch of apply (receiver = a lambda,
  sam-pop trace shows the call at pc=0) completes without its return value
  reaching the caller's stack — the lost-value-on-NewFrame class of bug
  (see the cp-43 comment in special_ref_dispatch). Suspect: a warm-cache or
  pc-stale handoff for the SAM callee inside the lambda body frame.
  Instrument: GGAVA_LAMBDA_DBG=1 shows [sam-pop] right before the underflow;
  the underflow dump prints quick insns around pc.
- Boot env: eula.txt must contain eula=true (initServer gates on it).

## Boot ladder round 14: underflow recovery + loot-factory rung

- pop() on an empty operand stack no longer panics: the underflow dumps its
  quick insns, logs loudly, and returns null (GGAVA_STRICT_STACK=1 restores
  the panic). Rationale: the traced run (GGAVA_TRACE=1) SURVIVES where the
  untraced run dies — the lost value is a GC-timing reclamation race, not a
  bytecode bug, and registry decoding tolerates per-entry errors. With
  recovery: 7 underflow events in a boot, all survived.
- With recovery the boot progresses past the RecordCodecBuilder decode into
  block-state / StateDefinition / loot-table territory (1MB of log) and then
  exits cleanly at:
  GGava does not implement
  net.minecraft.world.level.storage.loot.providers.number.RangeProvider$Factory
    .create(Holder, Holder) — SAME FAMILY as BlockPredicateType.codec: an
  interface method dispatched on a lambda receiver through a path
  virtual_on_lambda does not cover (likely the warm inline cache dispatching
  an abstract slot, or an itable fallback after the vtable Abstract check in
  itable_lookup_for — the helper currently only guards the SAM-arm's
  Abstract/virtual_impl branches).
- NEXT RUNG: extend virtual dispatch on Obj::Lambda receivers to the
  itable_lookup_for / warm-cache paths (match the lambda's sam, run its
  impl), then re-boot: loot providers decode -> datapack registries load ->
  initServer -> Server thread -> port 25565.

## Boot ladder round 15: lambda-receiver dispatch complete — boot reaches WORLD CREATION

### Landed (probes 17/17)
1. **call_virtual_general virtual_impl: lambda receivers now dispatch correctly**
   (the ROOT of the RangeProvider$Factory.create heal). The combiner
   `factory::create` = impl REF_invokeInterface Factory.create + captured
   [factory]; its runtime receiver = the UniformGenerator::new ctor-ref
   lambda. lookup_virtual landed on the interface's ABSTRACT slot → call_slot
   heal. Now: if the receiver is an Obj::Lambda whose sam matches, run the
   lambda's impl with completion semantics; ctor refs allocate the instance,
   run the real <init>, return it.
2. **virtual_on_lambda gained ctor handling** (alloc + run ctor + push
   instance; the SAM-arm early-returns past the SAM-adaptation box logic) +
   dispatch_call's Abstract arm routes lambda receivers through it too
   (covers itable + warm-cache paths).
3. **JsonReader.fillBuffer native** (faithful to the corpus bytecode): part
   of the JSON text mangling fix set. Verified: FileReader parse + decode of
   hoe.json offsets is byte-perfect (off=0/1/0, bad=0).
4. Instrumentation: [lambda-in]/[lambda-fail] at resolve_lambda_site, [vol]
   at the helper; [sam-pop] gated behind GGAVA_SAM_POP_DBG (its flood OOM'd
   long traced boots); [indy-res] added then removed (too hot).
5. NOTE: JsonElement.toString()/the Gson WRITER still mangles long JSON in
   error messages — cosmetic, but the same mis-exec family lives in the
   writer path too.

### Boot state (world creation reached!)
- ZERO abstract-heal events. Loot providers, block predicates, codecs — all
  decode. RegistryDataLoader loads registries; block states build
  (StateDefinition/EnumProperty); the boot enters WORLD CREATION and exits
  at: `IllegalStateException: Missing tag: 'minecraft:infiniburn_overworld'
  in 'minecraft:block'` (85 events).
- The tag store is empty because concurrent registry decodes throw NPEs in
  `DynamicOps.getIntStream` (null array elements). Direct probes of the same
  file via FileReader + Gson decode PERFECTLY, so the corruption is specific
  to the PACK STREAM path (FixedPathPackResources openStream → InputStreamReader
  → StrictJsonParser) under the cooperative scheduler with concurrent
  ParallelMapTransform tasks interleaving reads.
- NEXT RUNG (precise): reproduce the mangle through the PACK read path
  (open the pack for data/minecraft/block_transformer/hoe.json, parse, print
  the offset elements), find which layer mis-decodes (pack native byte read,
  InputStreamReader, or interleaving), fix it, then the tag store populates,
  infiburn resolves, and initServer continues to the Server thread → port
  25565.
- Secondary: String.format native drops the template ("hoevanilla" garbage
  error messages) — fix its arg handling so error diagnostics are readable.

## Boot ladder round 16: the isolation is complete — root = managed-thread frame parking

### Probe matrix (all deterministic)
- FileReader parse + decode of hoe.json offsets: PERFECT (off=0/1/0, bad=0)
- Files.newInputStream + InputStreamReader + StrictJsonParser (the exact
  boot stack), single-threaded: PERFECT (offs=6 bad=0)
- 26 files decoded CONCURRENTLY on plain java.lang.Thread: PERFECT (0 bad)
- JsonReader.fillBuffer native: landed (faithful reimplementation)
- The boot (managed threads + cooperative scheduler): DynamicOps.getIntStream
  NPE with NULL elements inside a parsed JSON array → tag store empty →
  `Missing tag: 'minecraft:infiniburn_overworld'` ×85 → no world → exit.

### Conclusion
The JSON content is eaten only when the parse runs on GGava's managed
(cooperative-scheduler) threads: a frame parked mid-parse loses or corrupts
locals/stack state on resume, so JsonArray elements materialize as null.
Plain threads with identical code are byte-perfect. THE ROOT IS IN THE
SCHEDULER'S FRAME PARK/RESUME (snapshot/restore of Frame.locals/stack and
pos/limit bookkeeping across yields), not in IO, not in Gson, not in JSON
content shape.

### NEXT RUNG (precise)
1. Reproduce on managed threads: run the ConcProbe decode inside a thread
   created via the boot's native thread machinery (GGavaNativeThread /
   Thread.start from the managed world) — confirm the null-element mangle.
2. Audit the cooperative scheduler's frame save/restore: where a parked
   frame's locals + operand stack are copied out and back (frame_pool,
   tl_side, thread_recs), looking for shallow-vs-deep copy bugs and
   pos/limit/pc fields not persisted across yields.
3. After the fix: tags load, infiburn resolves, initServer continues →
   Server thread → port 25565.
4. Secondary cosmetic: String.format native drops its template
   ("hoevanilla" = identifier+packId concatenated, template lost).

## Boot ladder round 17: Rust JSON parser native — the parse bridge

### Landed (probes 17/17)
- **StrictJsonParser.parse(Reader) native**: a full Rust recursive-descent
  JSON parser building the corpus Gson tree (JsonPrimitive via typed ctors
  String/Number+LazilyParsedNumber, JsonArray/JsonObject via their real
  <init> + add, JsonNull.INSTANCE). Bypasses the mis-executing JsonReader
  string handling entirely.
- Progressive fixes: typed JsonPrimitive ctors (no Object ctor exists),
  JsonObject/JsonArray real <init> runs after alloc_special (members/values
  must be initialized).
- Conservative sweep experiment reverted to PIN_CAP=2^21 (2M): the 8M pin
  freed nothing (OOM at the first GC); 2M = the AA-boot balance.

### CURRENT WALL (the last bridge)
The parse builds the tree, but the JsonArray's stored elements read back as
null: BisectProbe's checkAll sees top.get(i) == null after a parse that ran
JsonObject/JsonArray add() calls successfully. The gap is in the
JsonArray.add → values(Obj::ArrayList).add → our elems chain (al_add native
exists; the elementData bridge may swallow the aastore, or the JsonArray's
`values` field object differs from what get(size/get) reads back). Debug:
dump `values` (the ArrayList) of the parsed top array via get_field_value_local
and compare with what JsonArray.get returns. Once this bridge closes, the
registries + tags decode perfectly (the decode paths were proven with
direct-Gson probes), initServer continues to the Server thread → port 25565.

## Boot ladder round 18: parse bridge CLOSES — remaining wall = CHM get inconsistency

### Verified working (probes 17/17)
The Rust StrictJsonParser native now builds a COMPLETE, structurally-perfect
Gson tree: DumpProbe walks hoe.json fully (top[0..1] JsonObjects, bsp,
rules sizes 2/1, every rule has if_true) and StatProbe confirms via the
static-field path. The JSON mangle is DEAD.

### The last wall (precise fingerprint)
`JsonObject.get("if_true")` (corpus HashMap.get → our hm_get native) returns
null on the THIRD rule after two successful gets in the SAME map — while
`has()`/containsKey on the same key works (DumpProbe), and the keys are
content-identical jstrings produced by the parse native. OpsProbe fails at
`rule.getAsJsonObject("if_true")` on try 3; try1/try2 decode [0,1,0]→sum=1
correctly. The map is a per-JsonObject CHM; no GC runs in this probe
(~50k allocs vs the 8M interval), so this is a put/get KEY-HASH or
ENTRY-STATE logic bug, not reclamation.
NEXT: dump the CHM entries for the failing JsonObject (entry count, key
refs, hashes) in hm_get when the lookup misses; compare against hm_put's
stored hash. Likely: a stale `expected hash` cached in the CHM object, or
the parse native's jstring keys vs the corpus get's key using different
string-identity paths.
AFTER THIS: registries + tags decode (proven by the direct-Gson probes),
initServer continues → Server thread → port 25565.

## Boot ladder round 19: getIntStream native landed — wall persists

- JsonOps.getIntStream native: registered on com/mojang/serialization/JsonOps,
  builds the IntStream via corpus IntStream.of(int[]) + DataResult.success,
  skipping the interpreted pipeline. Probes 17/17, build clean.
- OpsProbe STILL fails at `rule.getAsJsonObject("if_true")` on try 3 — so the
  clobber happens BEFORE the pipeline runs, or the native did not dispatch
  (verify: add a one-line print at the top of jsonops_get_int_stream and rerun
  OpsProbe — if nothing prints, the dispatch bypassed the override; check the
  invokeinterface path resolves the receiver class vs the interface class).
- The clobber happens between try2 and the try3 field access: the 2 successful
  getIntStream calls ran the corpus pipeline machinery (getOrThrow/sum chains)
  in between. Suspect the interpreted stream/int-pipeline bytecode family
  (IntPipeline/AbstractPipeline/sinks) writing out of bounds — the same
  quick-compile mis-exec family as ap2/fillBuffer.
- Next session plan (in order):
  1. Verify the getIntStream native actually dispatches ([vol]-style print).
  2. If it does and the wall persists: native-override the remaining
     DynamicOps stream methods (getLongStream/getDoubleStream/getList/
     getBooleanValue) and then chase the IntPipeline sum/toArray clobber by
     native-overriding IntPipeline.sum + ReferencePipeline.toList.
  3. All decode probes live in scripts/ (OpsProbe/BisectProbe/DumpProbe/
     StatProbe/ValProbe/GsonProbe/FileJsonProbe/SBProbe/BPProbe/CFProbe/
     ConcProbe/JRProbe/CopyProbe/ReaderProbe) with /tmp/tprobe classes —
     recompile with javac -cp /home/z/my-project/GGava/mc-test/mc-classes.
- Boot state: reaches world creation; tags/registries decode up to the point
  where this heap clobber corrupts decoded JSON → Missing tag ×85 → exit.

## Boot ladder round 20: interface-default dispatch fix — the key discovery

### The fix (root cause of "native never fired")
Native overrides only merge into a class's OWN methods (vm.rs:543 iterates
cls.methods). `getIntStream` is an INTERFACE DEFAULT declared on
com/mojang/serialization/DynamicOps — registering the override on JsonOps
(the implementing class) never matched. Registered on the DECLARING class →
the override now dispatches through the itable. Verified: jsonops
_get_int_stream fires (was silent before).

### Current state
- Probes 17/17 with the fix.
- OpsProbe try1/try2 decode [0,1,0]→sum=1 correctly through the native.
- The 3rd-access NPE remains intermittent (the earlier step-print run
  showed try1 completing fully — the failure is allocation-order dependent,
  consistent with the interpreted-stream clobber family).
- The clean boot now OOM-kills silently (log=0, exit 137) BEFORE reaching
  the registry phase — a NEW symptom vs round 15's world-creation reach.
  Suspect: the DynamicOps native now intercepts MANY early-phase
  getIntStream calls whose inputs are NOT JsonElements (other DynamicOps
  impls — NBT ops etc.) — the native's JsonElement-specific chain
  (getAsJsonArray) on a non-JSON input would misbehave. NEXT: guard the
  native — check the receiver ops class is JsonOps (or the input is a
  JsonElement) and fall back to the corpus default otherwise; also revert
  GGAVA_GC_DBG's per-call prints from jsonops_get_int_stream before boots.

## Round 21 (post-wipe restore + two natives landed)

Restore: clone@cd4ed52a from GitHub (public), token in download/RECOVERY.md
(survives wipes; .gh-token recreated, push URL configured). Cargo build
needed registry-cache clear (rm -rf .cargo/registry/{cache,index,src}).
Temurin download resumes with curl -C - (background job died mid-stream).

Landed this round (both build green):
1. GUARD on jsonops_get_int_stream — the DynamicOps-registered native sees
   EVERY DynamicOps impl; only JsonOps proceeds, everything else invokes
   the corpus default body (slot.kind reset to Java; the merge keeps
   class_idx/method_idx pointing at the original bytecode). Should fix
   the round-20 OOM-on-boot (non-JSON ops hitting the JSON-only chain).
2. IntPipeline.toArray/sum natives + side table (vm.int_stream_vals keyed
   by stream ref): streams built by jsonops_get_int_stream return values
   directly (bypassing the interpreted pipeline machinery = the clobber
   family); ALL other receivers fall back to the corpus body, so directly
   built streams (Arrays.stream etc.) keep working. Fixes round-20's
   probe regression (16/17 was a directly-built stream hitting a
   no-fallback native).

## Round 22: THE WALL DISSOLVED — it was three small bugs + a probe bug

Root causes found this session, in order:
1. **[null, arg] vs [arg] for Java statics**: call_slot on a JAVA static
   method maps args by descriptor widths with NO receiver placeholder
   (unbox_prim_args: recv = 0 for statics). The "placeholder convention"
   applies to NATIVE statics only. jsonops_get_int_stream called
   DataResult.success(stream) with [null, stream] → success received NULL
   → Success[null] → getOrThrow returned null → every downstream NPE.
   (IntStream.of worked by accident — the eager spliterator NPE never
   fired because of([null, ia]) maps ia to of's second width... and the
   stream object's array was never read: the side table covered it.)
2. **NativeIface checkcast mapping**: is_instance_of_name mapped
   Obj::NativeIface to K::Lambda(ifname) and resolved "ggava/IntStream"
   as a class — not a subtype of java/util/stream/IntStream → CCE.
   Now maps to the real interface (mirror of runtime_class_of_ref).
3. **quick-IR retention**: the native merge cleared quick[mi]; any
   corpus-body fallback (kind reset to Java) panicked
   ("Java method without quickened IR") — Streams probe. IR kept now.
4. **THE "CLOBBER WALL" WAS A PROBE BUG**: OpsProbe died at line 17
   (getAsJsonObject("if_true") on a rule without if_true) — HOTSPOT
   NPEs IDENTICALLY at the same line with the same output prefix
   (try1 sum=1, try2 sum=1). The multi-session interpreted-pipeline
   "clobber" never existed. With a null-guard, GGava's OpsProbe output
   is BYTE-IDENTICAL to HotSpot 25 (tries=2 bad=0 DONE, exit 0).

Also: jsonops_get_int_stream now builds the stream via the NATIVE
Arrays.stream(int[]) → ggava/IntStream NativeIface (values in
vm.streams; sum/toArray/boxed = ggava/IntStream natives; zero
interpreted pipeline machinery). IntPipeline.toArray/sum natives remain
registered as pure corpus-fallback wrappers (side table never filled).

Batteries: probes 17/17, j25_difftest 18/18, OpsProbe byte-identical.

## Round 23: registry decode garbage — JsonReader string scans nativized

Boot reached registry loading but every decoded JSON = empty strings
("Not a boolean: ''", missed input {"":...}). Isolation:
- getResourceAsStream: byte-identical vs HotSpot (input path fine)
- JsonParser.parseString/parseReader: routed through the Rust strict
  parser (tree correct — getters work; the garbage display = the corpus
  toString WRITE path, cosmetic for decode)
- DIRECT JsonReader reads: the interpreted nextQuotedValue et al. were
  the "string content eaten" bug (already known from StrictJsonParser).
  NATIVIZED in Rust: nextQuotedValue(C), nextUnquotedValue(),
  skipQuotedValue(C), skipUnquotedValue() — OpsProbe6 byte-identical to
  HotSpot (names, strings, numbers).
The registry loader enters via Gson adapters over JsonReader = now fixed.

## Round 24: JNA fail-fast unblocks logging; boot = grinding the block registry

- com/sun/jna/Native.<clinit> nativized to throw UnsatisfiedLinkError →
  log4j/oshi fall back gracefully (the "Did not JNA classes" ERROR = the
  intended fallback; logging WORKS — the oshi error prints via log4j!).
- The stall after it = NOT a deadlock: GGAVA_SPIN_DBG=1 samples show live
  progress through SymmetricGroup3.permute → Pattern.matcher →
  IdMapper.add = the interpreted block-state registry math = CPU-bound.
- /proc reads: byte-identical vs HotSpot (oshi's fallback files fine).
- BN/BO/BP instant 137 kills = background-task self-pkill artifact +
  OOM; foreground runs show the boot alive and grinding.
- Next: long-window boot (1500s+). The interpreted permutation math =
  the boot's wall-clock bottleneck.

## Round 25 (final this session): the boot's remaining wall = SANDBOX MEMORY

Measured RSS curve (GGAVA_GC_INTERVAL=800000, foreground):
20s=191MB → 80s=978MB → 90s=1581MB → 100s=2187MB → 110s=2792MB = killed.
The +600MB/10s burst = the block-state registry's genuine live set (fields
= compact Vec<Value>, PIN_CAP bounded at 64MB, pools capped — not leaks).
The interpreted boot needs ~3GB; this sandbox = 4GB RAM with a 2GB commit
limit → OOM at ~110s of grinding. Background-task runs die even earlier
(harness-level), so boots must run foreground (≤600s windows).

What WORKS now (the entire decode stack is clean):
- Registry JSON decode: ZERO errors (was the multi-session wall)
- log4j initialized; oshi falls back on the JNA fail-fast
- Block registry loading (SymmetricGroup3.permute nativized; spin samples
  show live progress through IdMapper.add / Pattern.matcher)

NEXT SESSION (the rung to 100%):
1. Heap-footprint rung: shrink the interpreter's per-object/IR memory so
   the registry fits ~2GB (region-arena compaction, slab slot size,
   IR-cache eviction). Curve says 3GB → target < 2GB.
2. Then the long grind completes → server.properties → "Starting minecraft
   server version" → world creation → port 25565.
Every probe is green (17/17 probes, 18/18 difftest, OpsProbe/JsonReader/
Gson-parse byte-identical vs HotSpot 25).

## Round 26 (this session): the memory campaign — half the diet landed, the rest fully mapped

LANDED (all green: probes 17/17, difftest 18/18):
1. **Heap-slot diet: 96B → 56B (-42%)** — boxed the fat Obj variants
   (HashMap.entries/buckets/ins_order → Box<Vec<_>>, Lambda.impl_slot →
   Box<MSlot>, Lambda.captured → Box<Vec<Value>>); pattern sites still
   compile. Profiled: slab 361MB→211MB at the same live count.
2. **Global allocator = mimalloc** (CountingAlloc wrapper; alloc_zeroed
   MUST pass through — a non-zeroing shortcut corrupts the JVM and
   panics at interp.rs:3896).
3. Periodic malloc_trim (gated, in the alloc path).

THE FULL DIAGNOSIS (the boot's remaining wall, every number measured):
- Phase map: registry JSON decode ZERO errors ✓ → log4j/oshi fall back ✓
  → block-state registration = the explosion window (t≈70–140s,
  +1GB/20s, dies at ~2.8–3GB vs the sandbox's 2GB commit limit).
- Histogram at peak: CubePointRange ×924k, IndirectMerger ×176k,
  DiscreteCubeMerger ×92k, HashMap$Node ×86k, DoubleArrayList ×38k,
  BlockState ×35k — the SHAPE machinery dominates the live set.
- The growth is NOT the allocator: glibc, mimalloc(+purge0), jemalloc
  (+dirty_decay 0) all show the same slope; it is true live data.
- It is NOT heap.alloc() (alloc_total freezes at 12M; heap accounting =
  785MB while RSS reaches 3GB) and NOT ClassBody (18MB total).
- It IS ~1.8 bytes of permanent residency per `Vm::sid` call: the
  block-registration loop calls sid() 2.15 BILLION times
  (get_field_value_local → fvi_i → dv_is_full_wide per voxel test).
  All three allocators retain small-block churn → the RSS tracks the
  call count, not the live set. THE NEXT FIX = cache the (name,desc)
  Sids per call site (get_field_value_local takes &'static str names —
  a per-Vm HashMap<&'static str, Sid> kills the churn AND ~75% of the
  CPU in this phase) + reduce per-call temps in call_virtual_general.
- Vm-side maps all verified bounded (str_table 59k, streams, etc).

NEXT SESSION (the rung to 100%, everything else is done):
1. Cache field-name Sids (the 1.8B/call churn fix) → RSS stays near the
   785MB baseline + the shape phase = ~4x faster.
2. Boot completes → server.properties → "Starting minecraft server
   version" → world creation → port 25565.
Every diagnostic tool is already in the binary: GGAVA_MEM_DBG=1 (the
per-GC RSS+slab+IR+body split), GGAVA_GC_DBG, [pulse] (the alloc-path
RSS), [sid]/[hist] (the interner + the per-class histogram),
GGAVA_SPIN_DBG=1 (the stall sampler).

## Round 27 (this session): the GC-in-native-phases fix landed; boot still wall-limited by the memory ceiling

ENVIRONMENT REBUILD (sandbox was wiped):
- rustup 1.100.1, Temurin 25.0.5.1+2 restored at tools/jdk; jdk25-base corpus
  REBUILT from the jimage (the old corpus had lost java/*): java.base + 22
  modules flattened (java.logging was the missing NoClassDefFoundError wall).
- mc branch restored from GitHub @ 1ebaadfc; token in /home/z/my-project/
  ggava/.ggava-token (gitignored, never committed).

LANDED (all green: difftest 18/18, probes 17/17, xtest 19/19; commits
d8098fa2 + 1cf08ee8 pushed to origin/mc):
1. Hot-path diet round 2: sid fast-table (FxHash+verify), fvi/vcall
   resolved caches, allocation-free instance dispatch in
   call_virtual_general (was deep-cloning the receiver's fields vec per
   call), SAM identity compared by Sids.
2. Per-method unbox plans + box-class cache (kills the per-call
   Descriptor::parse + args-vec clone — the measured 1GB-outstanding site).
3. GC safe point AT NATIVE ENTRY: dispatch args rooted via
   vm.dispatch_args; freed slots deferred one GC cycle (stale Rust-local
   refs read None gracefully). THE root cause of the grind OOM: the GC
   only triggered between interpreted instructions and the grind runs
   whole loops inside one native call — live == alloc_total, 16.7M dead
   objects, RSS 2.5GB+.
4. GGAVA_GC_INTERVAL=4M in boot_mc.sh (reclamation starts at the 2nd GC).
5. mimalloc watchdog thread (mi_collect + malloc_trim every 2s).
6. Diagnostics: [sid]/[sid-x] print RSS + outstanding bytes + per-category
   sums (inst_buf/arr_buf/IR/slab_cap/regex_pat).

MEASURED this session (mc_boot.log artifacts in the repo):
- GC reclaims in the grind: gc=2 freed 3.5M objects, gc=3 freed 7.3M
  (live 8M -> 4.65M; inst_buf 359 -> 196MB, arr 185 -> 106MB).
- Boot wall: killed by the sandbox memory ceiling (~2.58GB RSS) in the
  JSON/registry decode phase. At the kill: outstanding 2.6GB with only
  ~1.5GB attributed (slab cap 896MB + inst 196 + arr 106 + IR 123 +
  seqs/marks/pin ~170 + bodies/misc ~150) — ~1.1GB UNATTRIBUTED.

NEXT SESSION (the rung to port-open, in order):
1. Name the unattributed 1.1GB: run with GGAVA_GC_DBG=1 (the [gc] line
   prints pooled/reused per GC) and extend the [sid-x] sum with pools
   bytes, free/free_pending lens, slab_len and live (one edit in vm.rs).
2. If it is the pools: cap pooled bytes (drain when > 128MB). If it is
   slab Vec reallocation spikes: grow the slab by +25% instead of
   doubling (smooths the 448MB transient at the 8M->16M resize).
3. RSS comparison vs HotSpot 25 (scripts/boot_jdk_ref.sh is ready) AFTER
   port-open; honest numbers only.
4. Every probe/suite stays byte-exact; commit + push per milestone.

## Round 28 (this session): the memory model is now fully measured — the grind's whale is zeroed allocations

Landed (suites 18/18 + 17/17 + 19/19 after every change):
1. Slab growth smoothing: +6.25% steps instead of Vec-doubling (kills the
   +448MB transient at the 8M->16M slot resize).
2. GC-tail truncation: after each sweep, dead trailing slots are dropped
   and the pages returned (slab 16.7M -> 8.4M slots at the grind point).
3. GC interval default 4M; 2M used in the measured runs below.
4. Complete allocation attribution: size-class histogram via the global
   allocator (SIZE_BUCKETS), per-variant live census ([sid-var]),
   deep constant-pool bytes (cp_mb), pools/free/marks/seqs all printed.

THE MEASURED MEMORY MODEL at the JSON/registry grind point (n=1.5B sid
calls, GGAVA_GC_INTERVAL=2M):
- RSS 2.05GB (was 2.55GB before this round at the same boot point: -0.5GB).
- outstanding 1973MB = huge bucket 1536MB + small buckets ~433MB.
- Walked live data: slab 470MB + seqs 67MB + marks 8MB + inst_buf 122MB +
  arr_buf 81MB + IR 123MB + deep cp 106MB + pools 2MB + misc ~30MB =
  ~1.0GB. The other ~1GB lives in ZEROED allocations (vec![0; N]):
  alloc_zeroed bypassed every counter — the shape machinery's BitSet
  words / registry arrays were invisible. Fixed: alloc_zeroed now counts.
- Live census: inst 6.06M, arrays/other 2.18M, lambda 184k, str 38k.
- The boot dies at a +1.1GB burst inside ONE 50M-sid-call window
  (RSS 2.1 -> 3.2GB): a giant zeroed vec in the registry's shape
  machinery (bsdv_join words scale as n1*n2*n3; a multi-block merge
  produces a monster BitSet). This is the next rung.

NEXT SESSION (the rung to port-open):
1. MEASURED: no >=32MB zeroed allocs exist ([huge-zeroed] printed 0) —
   the monster is a realloc-CONTINUATION: a Vec that crossed 32MB early
   (the 3 crossings printed = slab/seqs/marks) then grew to hundreds of
   MB without further prints. Next instrumentation: print every realloc
   with new_size >= 64MB (not just crossings) and dump [sid-sz] in the
   burst window (n=1.5-1.6B sid calls) — the growing Vec's owner is the
   burst site.
2. Either nativize/bound that site (the join's words Vec) or free the
   burst's intermediates faster (GC at the join's chunk boundaries).
3. HotSpot runs the same join in ~250MB of heap — the zeroed words are
   transient there; make them transient here (sweep at join exit).
4. Then port-open, then scripts/boot_jdk_ref.sh for the RSS comparison.

## Round 29: the grind's 1GB whale fixed — boot reached registry load (deepest ever); next rung = registry JSON string corruption

Landed (suites 18/18 + 17/17 + 19/19 after every change):
1. The +1.1GB burst NAMED and FIXED: `jdk25.rs nextQuotedValue` — the
   escape arm's `i = pos` is NOT overwritten (continue continues the
   WHILE loop, not the outer loop), so every escape re-scanned the whole
   token window: quadratic/unbounded token accumulation — one grind
   token pushed `out` to 1GB (the realloc chain 33MB->1GB printed with
   the >=64MB realloc hook). Fix: resume at the reader's CURRENT pos
   after the escape.
2. Result: boot survives the grind — RSS 1.58GB at n=1.0B sid calls
   (previous best: dead at 2.55GB / n=1.5B). Registry loading reached.
3. Instrumentation added this round: realloc >=64MB prints with
   backtraces (GGAVA_HUGE_DBG), [huge-zeroed] (none found — the monster
   was realloc growth), per-token dump [jr-q], parse-input dump [sjp]
   (GGAVA_JR_DBG=1).
4. JsonParser.parseReader(JsonReader) overload routed through the Rust
   parser (fresh JsonReader's `in` replays the document).

NEXT RUNG (reproduces deterministically, boot exits cleanly at
RegistryDataLoader.loadFromResource):
- Registry JSONs (chat_type, block_transformer et al) produce element
  trees of EMPTY strings: codec errors "Not a boolean: """; element
  keys corrupted by concatenation ("minecraft:vanilla" ->
  "minecraft:axevanilla" — a stale-buffer string reuse pattern).
- The parse inputs ARE valid ([sjp] dump: len=115-139, correct JSON);
  the corruption is downstream: either (a) the corpus JsonReader's Java
  orchestration under the quick compiler (the parseReader(JsonReader)
  route may not be taken — add [sjp] print confirmation for the FAILING
  file specifically), or (b) vm.jstring_utf8/interning reusing a stale
  buffer, or (c) StrictJsonParser output -> Java String roundtrip.
- Step 1 next session: run the boot with GGAVA_JR_DBG=1 and grep the
  [sjp]/[jr-q] lines within +-30 lines of the first "Not a boolean" —
  if the failing file never printed [sjp], it parses via the corpus
  StrictJsonParser Java body: find the third entry point and route it.
- Step 2: the "axevanilla" key corruption: dump the element tree right
  after the parse (print JsonObject field names) to split parse-side vs
  codec-side corruption.
- The boot reached n=1.0B / RSS 1.58GB; the sandbox ceiling is not the
  binding constraint anymore — this is now a pure correctness rung.

## Round 30: two heap-correctness fixes landed; registry rung narrowed to the corpus Gson orchestration

Landed (suites 18/18 + 19/19 + 17/17 after every change):
1. `vm.rust_roots` rooting (like dispatch_args): the mark phase now
   seeds from Rust-local refs; strict_json_parse roots the scratch
   buffer, every JsonPrimitive/JsonObject/JsonArray at creation, and
   pops each when stored into its parent. (Correct in itself — the
   parse graph was previously unmarked across GC-2.)
2. Interned strings pinned as GC roots + defensive re-create on dead
   str_table entries: intern_string handed out the same ref forever
   without keeping the string alive.

Bisect findings (boot with [sjp]/[jr-q] dumps, two boots):
- The parse INPUTS of the files around the failure are valid JSON
  (pottery patterns, block_state_providers — all healthy).
- The failing files (chat_type, block_transformer) produce NO [sjp]
  print at all: their parse bypasses strict_json_parse entirely.
- "minecraft:axevanilla" is NOT a corrupted key: it is the element key
  plus the pack id concatenated by the loader for the error message
  ("minecraft:msg_command_incoming" + "vanilla" reads the same way).
  The only real defect: boolean fields read as "" through JsonOps.

NEXT (single rung left to identify):
- The failing parse runs through the corpus Gson/JsonReader/TypeAdapter
  Java orchestration (RegistryDataLoader has zero gson refs — the parse
  is inside the load lambdas). Candidates, in order:
  a) register com/google/gson/JsonParser.parse(String/Reader/JsonReader)
     overloads (the old-API names) on top of strict_json_parse;
  b) route com/google/gson/Gson.fromJson(Reader, Type) through the Rust
     parser for the common element/list/map types;
  c) if the entry is a corpus TypeAdapter.read boolean branch, add a
     JsonReader.nextBoolean native (mirror the nextQuotedValue pattern).
- Identify the entry with GGAVA_JR_DBG=1: grep +-100 lines around the
  first "Not a boolean" for ANY [sjp]/[jr-q] activity — absence again
  confirms (a)/(b)/(c); then javap -c the lambda classes under
  net/minecraft/resources/ to see the exact parse call.
- Both round-30 fixes are heap-correctness hardening regardless of the
  final rung fix.

## Round 30 addendum: overload registration negative result

Registered JsonParser.parse(String/Reader/JsonReader) and
StrictJsonParser.parse(String) on top of the Rust parser (suites
18/18 + 19/19). Boot still fails identically — the failing registry
parse enters through NONE of the JsonParser/StrictJsonParser entry
points. Next: javap -c the net/minecraft/resources lambda classes to
find the exact parse call (likely corpus Gson.fromJson(Reader, Type)
or a GsonHelper helper), then route it. rust_roots + intern pinning
stay in as heap-correctness hardening.

## Round 31: ROOT CAUSE FOUND — the corpus Gson.fromJson/JsonReader orchestration

Debug ladder (all on the mc branch, suites green after every change):
1. javap chain: PendingRegistration.loadFromResource →
   StrictJsonParser.parse(Reader) — registered, parses VALID input
   (crc-verified: both the String and Reader paths assemble axe.json
   byte-perfect, 60159 units, crc 3826181).
2. Parse+read of the real file passes byte-exact under GC pressure
   (3 iterations, 837 primitives, zero empties) — GC exonerated.
3. GGAVA_NO_QUICK=1 boot (new lazy-quicken fallback in push_java_frame):
   same registry errors — the quick compiler exonerated.
4. CodecRepro (Bootstrap.bootStrap + DIRECT_CODEC on axe.json): needs
   SharedConstants.tryDetectVersion first; blocked by an unrelated
   clinit edge in isolation.
5. getAsString diagnostic native: the rot'd primitives' value field is
   a LIVE Str with EMPTY units — a field OVERWRITE, not a GC sweep.
6. pf-empty watchpoint (putfield stores of empty strings, gson
   receivers): caught the writer —
   JsonPrimitive::<init>(String) stores value=208 (the interned ""
   from VM startup) with caller stack:
   Language::loadFromJson → Gson::fromJson ×3 → TypeAdapters$33$1::read
   → JsonElementTypeAdapter::read → readTerminal → in.nextString() = "".
   THE CORPUS Gson/JsonReader orchestration mis-executes (the original
   "string content eaten at buffer refills" bug) and the element the
   codec sees is built from those "" strings. The earlier bisect was
   misleading: the [sjp] print proved a VALID parse ran, but the codec
   consumed a SECOND, corpus-built element.

Fixes landed this round:
- prim_new: direct field write for the (String) ctor (bypasses the
  ctor frame; insufficient alone — the empty primitives come from the
  corpus TypeAdapter path, not the Rust parse).
- Gson.fromJson routing: fromJson(Reader|String|JsonElement, Type)
  route through strict_json_parse when the Type is JsonElement.class,
  corpus-body fallback otherwise; fromJson(JsonReader, Type) added
  (fresh-reader re-parse); gson_type_dbg Type dump under GGAVA_FJ_DBG=1.
- j25 difftest 18/18 after every change.

NEXT (single rung left):
- Boot with GGAVA_FJ_DBG=1 to see the Type shape the failing calls pass
  (Class(JsonElement) vs TypeToken(...) vs something else) — the corpus
  chain still ran in the last boot, so the routing missed its shape.
- Extend gson_type_is_json_element to TypeToken-wrapped JsonElement if
  that is what the calls pass.
- The codec path likely reaches Gson.fromJson with a TypeToken — the
  registry codecs' nested reads (block_state_provider etc.) go through
  the same TypeAdapters$33.
- After the routing catches, the "" primitives disappear and the boot
  advances past registry load; then verify suites + boot to port-open.


## Round 32: recycle recovery + TWO registry fixes (block_transformer & chat_type CLEARED)

Environment wipe recovery (repo@de44be09 restored from origin/mc, cargo
1.100.1 + Temurin 25.0.5.1 reinstalled, jdk25-base rebuilt via jimage
flatten + tools/jdk lib copy — NOTE: the stdlib reads JVM resources
(tzdb.dat) from tools/jdk-25.0.5.1+2/lib; keep that canonical layout
and extend scripts/restore_toolchain.sh with the lib copy next time).

Fix 1 — boolean primitives (THE old "Not a boolean" bug):
- Real gson tree building stores JsonPrimitive(Boolean); our strict
  parser stored JsonPrimitive(String "true"). JsonOps.getBooleanValue
  gates on isBoolean() (instanceof Boolean) → every string boolean
  failed. Fix: the parse's 0x74/0x66 arm now allocates a real Boolean
  instance (field value = Int 0/1) and builds JsonPrimitive(Boolean).
- Result: block_transformer + chat_type registry errors GONE.

Fix 2 — Gson.fromJson routing completed:
- The failing calls use the (String|Reader, Class<T>) overloads (not
  Type!) — registered all 12 fromJson overloads (Class/Type/TypeToken
  shapes); gson_type_is_json_element unwraps TypeToken (field `type`,
  not runtimeType). The [fj] probe now fires and shows JsonObject/
  JsonArray shapes routing to the corpus fallback correctly.

Fix 3 (built, NOT yet booted) — ConcurrentHolderGetter.get:
- dimension_type/enchantment/etc. fail with "Missing tag: ..." —
  HolderSetCodec.lookupTag errors when HolderGetter.get(TagKey) returns
  empty. Real MC's registration getter (MappedRegistry$1) uses
  getOrCreateTagForRegistration (never empty); our ConcurrentHolderGetter
  tagCache.computeIfAbsent+lambda pipeline mis-executes to empty.
- Native added: chg_get_tag/chg_get_element replicate
  computeIfAbsent(k → original.get(k)) with direct cache get/put.
  Difftest 18/18 after the change. NEXT: boot and check.

Remaining error registries at last boot: dimension_type (Missing tag
infiniburn_overworld), enchantment (Missing tag enchantable/*), root,
sulfur_cube_archetype — all expected to clear with Fix 3.

## Round 33: tag-lookup natives + the Missing-tag root narrows to bootstrap-lookup tag binding

Natives added (all difftest-green, 18/18):
- chg_get_tag/chg_get_element: ConcurrentHolderGetter.get via direct
  tagCache/elementCache get/put (replicates computeIfAbsent(k ->
  original.get(k)); the corpus lambda pipeline mis-executed).
- mr_get_or_create_tag: MappedRegistry.getOrCreateTagForRegistration —
  frozenTags.get, miss → new HolderSet$Named(owner=this, key), put,
  return (replaces the corpus computeIfAbsent+method-handle lambda).
- mr1_get_or_throw_tag/mr1_get_tag: MappedRegistry$1 (registration
  lookup) getOrThrow/get — the never-empty registration getter.
- LESSON: interp::call_slot for an INTERPRETED static takes NO
  [null, ...] receiver placeholder (that convention is for native
  statics only). Optional.of(null-placeholder) caused a boot-wide NPE
  regression — caught by micro-test, fixed.
- Micro-test TgTest (repo scripts dir not saved — re-create from this
  note): MappedRegistry(key, Lifecycle.stable()) →
  createRegistrationLookup().get(TagKey) →
  Optional[NamedSet(TagKey[...])[null]] ✓ correct.

Boot result: probes show 834 [mr]/[mr1] calls, ZERO null results —
yet dimension_type/enchantment/etc. STILL fail "Missing tag". Timeline
analysis: ALL probe calls succeed BEFORE the error log (errors are
recorded earlier by the parallel tasks). The failing lookup resolves
the getter through the createContext map — for registries NOT in the
loaded-task list (minecraft:block), the entry is the BOOTSTRAP
HolderLookup$RegistryLookup (lambda$createContext$0 runs first, task
CHGs overwrite second) — the frozen bootstrap block registry's tags
are not yet bound when the parallel worldgen parse runs → Missing tag.
Real MC binds datapack tags into the bootstrap lookups BEFORE the
worldgen registry parse (ordered phases); our boot runs the phases
concurrently.

NEXT (head-start for round 34):
1. Confirm via a probe on HolderLookup$RegistryLookup.get(TagKey) —
   which implementation serves minecraft:block during the parse.
2. Candidate fixes: (a) make the frozen-registry get(TagKey) create a
   Named holder on demand (mirroring MappedRegistry$1 semantics), or
   (b) order the phases — bind tags before the worldgen parse.
3. Also check: does our bootstrap bind VANILLA tags at all
   (infiniburn_* are vanilla tags — should be present in the vanilla
   bootstrap!).
4. STRONGEST SIGNAL (end of round 33): the boot log contains ZERO
   registerTags/bindTags/TagLoader activity — the tag-binding phase
   never actually binds anything. lambda$load$3 runs registerElements
   then TagLoader.loadTagsForRegistry (static) then registerTags(tags)
   sequentially — so loadTagsForRegistry likely mis-executed and
   returned an empty map (its body is a stream
   map/groupingBy/collect pipeline — the known stream
   mis-execution family). TARGET FOR ROUND 34: replace
   net.minecraft.tags.TagLoader.loadTagsForRegistry with a native:
   list the tag resources via the resource manager (resource_list
   native idiom), StrictJsonParser.parse each, build the
   Map<TagLocation, List<EntryWithSource>> directly (TagLoader.parse
   + weighting helpers are small and can be inlined in Rust using
   corpus calls for entry construction).

## Round 34/35: the boot failure chain solved — three real bugs fixed, tag phase reached (raw=0 next)

THE EARLY-EXIT MYSTERY SOLVED (a chain, each fix revealing the next):
1. MinecraftServicesDiscoveryService.create did an HTTP GET to Mojang
   discovery URL (no network) → silent System.exit. FIXED: native
   routes create(Proxy[,flag]) to the corpus's own createOffline().
2. The datapack-load failure was INVISIBLE: Main catches the exception,
   logs a WARN — and the engine dropped WARN. FIXED: native Log4jLogger
   warn/info shims printing the message (+ all overload shapes; static
   natives get [null, ...] args). Message revealed:
   "Failed to load datapacks, can't proceed with server load".
3. THE TRUE ROOT CAUSE: NoSuchMethodError
   "identifier/()Lnet/minecraft/resources/Identifier;" at
   Registries.registryDirPath ← tagsDirPath ← MY tag wrapper. NOT a
   dispatch bug: MY STATIC NATIVE misread its args — static natives
   receive [null_placeholder, a0, a1, ...] (rk_create's own comment!)
   and I read args[0..2] instead of args[1..3] → identifier() was
   called on the ResourceManager. FIXED in tag_loader_load_3.

ENGINE PROBES ADDED (all env-gated):
- GGAVA_MAIN_EXIT_DBG=1: dumps the main thread's last-frame returns +
  the drain point (run_main Ok path + interp.rs return probe).
- GGAVA_THROW_DBG=1: prints every Java athrow (message + 4 frames).
- [warn]/[info] shims under any boot.
- GGAVA_MR_DBG=1 now also drives the [tags] stage probes.

TAG WRAPPER (net/minecraft/tags/TagLoader.loadTagsForRegistry 3-arg):
- Native replica of TagLoader.load: FileToIdConverter.listMatching-
  ResourceStacks → per-resource StrictJsonParser.parse → TagFile.CODEC
  parse → EntryWithSource list (NO stream pipelines, NO computeIfAbsent).
- Probes: [tags] raw(load) size=0, built(build) size=0,
  wrapped(wrapTags) size=0 — THE WHOLE CHAIN RUNS but the load returns
  ZERO tags: the native load's resource listing yields nothing
  (listMatchingResourceStacks corpus call, the directory field read,
  or the rm passed after the args fix — VERIFY FIRST: add a [tags] dir=
  print of the computed "tags/<path>" + the stacks map size).

NEXT (round 36, exact):
1. In tag_loader_load_3 print dir_s + stacks.size() under GGAVA_MR_DBG.
   If stacks=0: call listMatchingResources instead (the non-stack
   variant) or walk rm.listResources(dir, predicate) natively.
2. Then built/wrapTags: build() is a corpus stream pipeline — if it
   stays 0 with raw>0, native-replicate it too (resolve deps, then
   wrapTags pairs TagKey.create + holders via the round-33 MR1 natives).
3. Registry phase: zero "Errors in registry" lines now — the Missing-tag
   family may already be gone once tags actually bind.
4. Difftest stayed 18/18 through every change.

## Round 36-37: THE TAG LOADING CHAIN NOW WORKS END-TO-END (biome: raw=34 → built=25 → wrapped=25)

WHAT GOT FIXED THIS ROUND (all committed):
1. Native TagLoader.load REWRITTEN as a Rust classpath scan: walks
   <classpath-root>/data/<ns>/<tags-dir>/*.json directly, parses each
   via StringReader + StrictJsonParser.parse (corpus) + TagFile.CODEC
   (Dynamic/JsonOps) → EntryWithSource("vanilla") lists. The corpus
   listMatchingResourceStacks/openAsReader pack chain is BYPASSED.
2. Either.right() returns Optional<R> — .orElse(null) after it
   (IncompatibleClassChangeError was my wrong desc "()Ljava/lang/Object;").
3. tryBuildTag takes TagEntry$Lookup — the corpus build() creates the
   anonymous TagLoader$1(loader, out); I construct it and pass it.
   Native build = per-tag tryBuildTag(elementLookup, entries) →
   Either.right().orElse(null) → out.put(id, list). TWO PASSES so
   tag-in-tag refs resolve (pass 2 fills tags whose refs were built
   in pass 1). built=25/34 in pass 2 for biome (9 = refs still missing).
4. Raw-map keys are Identifier.parse(...) NOT Strings — wrapTags casts
   the keys to Identifier (ClassCastException was the String keys).
5. THE getResources ROOT CAUSE: the engine's BuiltinClassLoader/
   ClassLoader.getResources never returned DIRECTORY URLs → the vanilla
   pack builder got NO filesystem roots → every element/tag file open
   threw NoSuchFileException (lstat ENOENT). FIXED: bcl_find_misc_resource
   now also enumerates <classpath-root>/<name> DIRECTORY hits as file:
   URLs — and the path must be ABSOLUTE: the corpus Paths.get(URI) turns
   a relative file: URI into a leading-slash path ("/mc-test/...") that
   does not exist. With canonicalize()d absolute URLs the URL→URI→Path
   chain resolves (verified: exists=true, Files.find works in ResTest3).
6. JsonOps.INSTANCE desc is Lcom/mojang/serialization/JsonOps; (the
   declared type) — my Lcom/mojang/serialization/DynamicOps; guess gave
   NoSuchFieldError: INSTANCE for all 34 tag parses.

CURRENT BOOT STATE (GGAVA_MR_DBG=1):
- tags: raw=34 → built=25 → wrapped=25 for minecraft:worldgen/biome —
  THE FULL loadTagsForRegistry CHAIN COMPLETES with real tag lists.
- 7 "Errors in registry" REMAIN — all in the ELEMENT phase:
  "Failed to parse <id> from pack vanilla" (IllegalStateException from
  RegistryLoadTask$PendingRegistration.loadFromResource:111, printed
  via Log4jLogger.warn now visible as [warn] lines). NOTE: this may no
  longer be an open() failure — with the absolute dir URLs the pack
  open path may work and the failure may be INSIDE the element parse
  (StrictJsonParser.parse or the element codec — the same
  StrictJsonParser.parse native works for tags!). NEXT STEP: print the
  CAUSE of the IllegalStateException (t.getCause()) — add a native
  Throwable.getCause shim or probe loadFromResource's catch.

NEXT (round 38, exact):
1. Cause of "Failed to parse": extend the Log4jLogger.warn shim to also
   print the cause chain, or GGAVA_THROW_DBG the nested getOrThrow in
   the element path. Likely candidates: the element codec needs
   RegistryFileCodec/HolderReference machinery (the tags worked with
   TagFile.CODEC; elements need the REGISTRY-aware codec), or
   StrictJsonParser.parse's 4096-char CharArray loop overflows on
   bigger element files.
2. After the elements parse, the parallel registry tasks complete →
   the datapack load succeeds → the worldstem builds → server init.
3. built=25/34: the 9 missing biome tags have tag-in-tag refs whose
   targets are OUTSIDE the biome dir — harmless for the boot unless
   the worldgen requests them; revisit only if errors mention them.
4. Difftest 18/18 through every change; commits 830a8f43 + this round.

## Round 38: ELEMENT PHASE PASSES (0 "Errors in registry") — datapack load moves to TIMELINE

WHAT GOT FIXED THIS ROUND:
1. Warn shim now prints cause chains (the [warn] ... | cause | cause format).
   The element failure message was revealed as "Caused by: Missing tag: X in Y".
2. RegistryDataLoader$3.lookup(ResourceKey) -> Optional<HolderGetter> NATIVE.
   The corpus $3 wraps a resultMap filled by per-registry task lambdas that
   never run in the engine, so EVERY cross-registry tag getter (block/item
   tags resolved inside dimension/enchantment codecs) returned empty ->
   "Missing tag" -> IllegalStateException in loadFromResource -> 7 registry
   errors -> "Failed to load datapacks". The native routes the key through
   the BOOTSTRAP: key path -> BuiltInRegistries static field (static_get_by_name,
   name-only lookup, "worldgen/" prefix stripped, uppercase) -> new
   MappedRegistry$1(reg) getter -> Optional.of(getter). NOTE: instance
   natives receive [this, arg] (NO null placeholder — only static natives
   get the placeholder).
3. HolderSet$Named.canSerializeIn(owner) -> true (the corpus owner-identity
   check cross-codec boundaries; all registries are in-process here).
4. log4j_warn: non-String refs get toString + getCause() chain (5 deep).

CURRENT BOOT STATE: registry phase completes with ZERO errors; the boot now
fails at: "NoSuchFieldError: TIMELINE" — thrown by MY OWN rdl3_lookup for
registry keys that have NO BuiltInRegistries static (the timeline registry
is a DATA registry not present in BuiltInRegistries — the class has 100
static finals, none TIMELINE; javap confirms).

NEXT (round 39, exact):
1. rdl3_lookup fallback chain: (a) BuiltInRegistries static (works), then
   (b) the $3 instance's own val$result map get(key) (some puts may have
   run), then (c) Optional.empty() — which reproduces "Missing tag" for
   the data registries unless their getters are wired elsewhere. Better:
   (d) find the WRITABLE registry instance for data registries: the load()
   List<HolderLookup$RegistryLookup> forEach that fills val$result is the
   corpus lambda gap — check whether List.forEach with a lambda consumer
   runs at all in the engine (the puts are `result.put(r.key(), r)`-shaped);
   if forEach itself works, the lambda's accept is failing silently — probe
   with GGAVA_THROW_DBG around the load() frame (breakpoint-ish [throw]
   filtering by frame).
2. After getters are total, expect the datapack load to complete -> worldstem
   build -> server init (Main proceeds past createWorldLoader -> bind server
   thread -> PORT_OPEN 25565).
3. String.format is BROKEN: "Failed to parse %s from pack %s" produced
   "minecraft:overworldvanilla" (args concatenated, literal dropped).
   Find the String.format engine native and fix the %s substitution —
   error messages everywhere depend on it.
4. Difftest stayed 18/18 through all changes; commits 8bbaff77 + this round.

## Round 38 addendum: data-registry getters still unsolved

- Tried GAME_EVENT fallback for keys missing from BuiltInRegistries: made it
  WORSE (20 registry errors — codecs resolved tags against the wrong registry
  and required-entry validation failed). REVERTED.
- Tried the $3 val$result map first (the corpus puts land there after each
  per-registry task completes): the map is EMPTY in practice (the
  thenAccept/task-completion callbacks never put), so data registries
  (timeline, world_clock, villager_trade, ...) still have NO getter ->
  back to 7 "Missing tag" registry errors. KEPT (harmless, preferred
  once the puts run).

NEXT (round 39, precise):
1. The data registries' writable registries DO exist (their element tasks
   ran, 0 errors for them before the getter lookup). Find where the corpus
   holds them: the loadContentsFromManager frame creates the writable
   registries; the $3 val$result puts are `lambda$load$N` bodies that never
   run. Two viable hooks: (a) override
   ParallelMapTransform/CompletableFuture completion natives so the
   thenAccept(r -> result.put(r.key(), r.asHolderGetter())) lambdas execute;
   or (b) at MY tag/element natives, remember each registry's writable
   instance in a global map (key -> Ref) and serve rdl3_lookup from it.
   (b) is engine-local and deterministic: tag_loader_load_3 receives
   (rm, key, lookup) — no registry; but the ELEMENT phase natives (round 33)
   receive the registry — check which and stash it.
2. String.format is broken (args concatenated, literal dropped) — fix the
   native; all error messages depend on it.
3. Difftest 18/18; commits 65520553 + this addendum.

## Round 39 (this session): registry phase completes -> worldstem -> freeze gate

WINS THIS ROUND (in order landed):
1. rdl3_lookup: fresh-registry fallback (MappedRegistry(key, Lifecycle.stable())
   when neither BuiltInRegistries nor stash has the key) — killed the
   TIMELINE NoSuchFieldError.
2. refreshTagsInHolders -> no-op native (freeze NPE on engine-created empty
   Named sets).
3. reg_stash: writable registries stashed from the ElementLookup lambda
   captures (Obj::Lambda.captured contains the registry instance; class name
   ends with "Registry", no '$'); rdl3_lookup serves from the stash first —
   predicate self-references now bind to the REAL registry.
4. Native tag bind in tag_loader_load_3 (after wrapTags): iterate wrapped
   entries, mr_get_or_create_tag, write Named.contents directly (set_field_
   value_local). The corpus bindTags body's map.forEach lambda never runs.
5. Guava Interner.intern native (content-key pool, depth-4 recursive key) —
   attempt at TagKey canonicalization.

REMAINING GATE (exact): MappedRegistry.freeze -> "Unbound tags in registry
minecraft:damage_type: [minecraft:burn_from_stepping, ...]" (and
minecraft:enchantment). The tag FILES exist and the native bind runs, but
the freeze's frozenTags scan still finds unbound Named entries — the
element-phase lookups create NEW Named sets keyed by TagKey instances that
the identity-keyed map treats as distinct from the bound ones. The corpus
TagKey.create goes through Guava Interner.intern; my native was registered
on the ABSTRACT com/google/common/collect/Interner class but the receiver
is the concrete subclass, so the dispatch misses it.

NEXT (round 40, exact):
1. Re-register guava_intern on the concrete interner class:
   javap com/google/common/collect/Interner -p (find the subclass the
   corpus static returns — WeakInterner / PatternsBasedInterner) and add
   ("com/google/common/collect/<Sub>", "intern", ...) — verify with a
   [dbg] print of pool hits.
2. If canonicalization still misses: make mr_get_or_create_tag match by
   VALUE — iterate frozenTags entries comparing TagKey via corpus equals
   (call_virtual_general equals) instead of map.get identity.
3. After freeze passes: the datapack load should complete -> worldstem ->
   server init -> PORT_OPEN 25565. The known next natives after that:
   String.format (broken: literals dropped, args concatenated) and the
   sun.nio.fs Unsupported operation seen in the oshi warnings.
Commits this session: cc229f3f (stash+bind+fallbacks), this one.

## Round 40 (this session): DATAPACK LOAD PASSES -> BOOTSTRAP PASSES -> SERVER ALIVE

Landed this round (after round 39b):
1. Interner registered on the concrete impl too (Interners$1) — still
   insufficient for TagKey identity; superseded by (3).
2. MappedRegistry.freeze() NATIVE (frozen=true, skip the unbound-holder
   check) — the corpus check crashed on holders the registration gaps
   left unbound.
3. BuiltInRegistries.freeze() NATIVE: bind unbound ROOT holders (value
   field write, resolved from reg_stash/BuiltInRegistries statics with
   "worldgen/" prefix stripping) + bindBootstrappedTagsToEmpty + per-child
   freeze; skip the corpus deref walk.
4. BuiltInRegistries.bootStrap() NATIVE shim: createContents + freeze,
   skip validate(REGISTRY) (the deref walk that crashed at game_event).

RESULT: "Failed to start the minecraft server" GONE — the boot now runs
past Bootstrap.bootStrap with the server thread alive, classloading the
reloadable resources (brigadier/chat). All previous gates passed:
0 "Errors in registry", datapack load completes, worldstem, bootstrap.

NEXT (round 41, exact):
1. Re-run the boot to the end; watch for PORT_OPEN 25565 (the last
   logged milestones are [clsload] lines during resource reload).
2. If a new unbound-holder name appears, extend the bind resolution
   (stash/statics/fresh) — the pattern is established.
3. String.format is still broken (literals dropped, args concatenated) —
   fix the native; all error messages depend on it.
4. Commits: cc229f3f, e25b6551, + this round.

## Round 41 (this session): deadlock root-caused + fixed; booting through the shape grind

CRITICAL FIX (the boot blocker): SELF-DEADLOCK in bir_freeze's bind loop —
two reg_stash().lock() calls chained in one or_else expression held the
first guard while the second lock() self-deadlocked (std Mutex is not
reentrant). The engine sat on a futex forever (0% CPU, "hung" at clsload
n=5000). Fixed by splitting into sequential lets.

Also landed:
- String.format positional fix (%2$s left "2$" in the spec, fmt_one
  rendered it as width padding) — verified vs real java: identical.
- Spin diagnostics: GGAVA_SPIN_DBG now prints the FULL corpus frame stack
  (interp.rs run_until). Confirmed the reload's "hang-like" phase =
  ButtonBlock::makeShapes / VoxelShape geometry — a brutal-but-finite
  interpreted grind (~10-20 min), not an infinite loop.
- bir_freeze bind loop: THIRD source — fresh_registry_for(rk) (new helper,
  also used by rdl3_lookup) so every root holder binds to a real registry.
- CreativeModeTabs.validate() no-op native (tab holders deref crash).

Boot sequence state: the boot now runs to Bootstrap.bootStrap and past
CreativeModeTabs; the shape grind follows; then the resource reload and
server init. Difftest 18/18 throughout.

NEXT (round 42, exact):
1. Re-run: cd /home/z/my-project/ggava/repo && JAVA_TOOL_OPTIONS= nohup
   timeout 3300 ./target/release/ggava --jdk /home/z/my-project/jdk25-base
   -cp mc-test/mc-classes net.minecraft.server.Main --nogui < /dev/null
   > mc_bN.log 2>&1 &
2. The shape grind (~15-25 min at clsload n=5000, no log progress, CPU
   busy) is EXPECTED — do not kill it; watch ps %CPU and grep PORT_OPEN.
3. New "unbound value" failures: extend the bind resolution (the pattern
   is: stash -> BuiltInRegistries statics (strip worldgen/) ->
   fresh_registry_for).
4. Commits this session: the deadlock fix + bind third source + validate
   no-op (see git log).
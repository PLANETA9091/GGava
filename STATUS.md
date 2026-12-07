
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

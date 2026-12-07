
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

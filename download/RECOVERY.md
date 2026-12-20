# GGava recovery needed — sandbox wipe (workspace GGava lost)

## What happened

This session opened to a fully recycled sandbox: `/home/z/my-project/GGava/`
is empty. The `.git` directory (branch `mc`, tips `be2be665`/`e2fcad3a`),
the Rust sources (`crates/`), the build (`target/release/ggava`), the
toolchain (rustup/cargo, Temurin 25 JDK at `tools/jdk`), the flat JDK
corpus (`jdk25-base`, needs 27,015 classfiles + `lib/` resources — only
1,799 files survive) and the Minecraft corpus (`mc-test/mc-classes`,
30,868 classfiles) are all gone.

Recovery attempts made this session (all negative):
- GGava dir listing — empty; parent repo has 1 commit with 0 GGava files
- No bare repo, no `.zai-reserve` backup (empty), no stash/reflog objects
- No `gh` config, no `~/.git-credentials`/`~/.netrc`
- No remote URL in any surviving file, shell history, or env var
- `z-ai` CLI exposes AI functions only (no storage/git endpoints)
- `upload/` is empty

The branch `mc` was pushed after every passing rung last session, so a
clone from the original `origin` restores everything. What is lost is the
`origin` URL — it lived in `GGava/.git/config`, which was wiped.

## What survived

- `download/STATUS.md` — the full engineering history: every ladder fix,
  the boot command, and the required environment. The resume recipe is
  all there.
- `download/boot_b37_at_cutoff.log`, `download/boot_progress.txt` —
  evidence logs from the last boot.
- `scripts/boot_watch.sh` — the boot watcher.
- `jdk25-base` — partial corpus skeleton (1,799 files; `com/ conf/ jdk/
  org/ sun/`); rebuilt fully by the restore script once the JDK exists.

## What is needed to resume

1. **The `origin` URL of the GGava repo** (or a zip/upload of the repo at
   branch `mc`) placed in `/home/z/my-project/upload/` or cloned by me
   once the URL is known.
2. Then I re-run the standard restore: clone → rustup/cargo → Temurin 25
   → rebuild `jdk25-base` flat corpus → re-extract MC classes → cargo
   build → batteries 35/35.
3. Boot exactly as documented in STATUS.md:
   `GGAVA_BOOT_DBG=1 GGAVA_GC_INTERVAL=5000000 ./target/release/ggava
   --jdk jdk25-base -cp mc-test/mc-classes net.minecraft.server.Main
   --nogui --safeMode`

## Where the ladder stands (from STATUS.md)

- Fixed through commit `be2be665`: JVM-lifetime drain, Thread.start0,
  anon-subclass runnable registration, KeyPairGenerator natives,
  Thread.join(J)V, GC enablement, server.properties tuning.
- Next rung (ready to apply): the drain must run the "Server thread" body
  even though it shows `daemon=true` (b37 evidence in
  `boot_b37_at_cutoff.log`); after that the NIO socket stack
  (Net.socket0/bind0/listen/accept + EPoll) opens port 25565.

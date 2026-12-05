#!/usr/bin/env bash
# Full environment restore after a sandbox wipe. Idempotent; skips finished steps.
# Env: GGava clone already present at /home/z/my-project/GGava (repo is authoritative).
set -euo pipefail
ROOT=/home/z/my-project
TOOLS=$ROOT/tools
JDK_DIR=$TOOLS/jdk-25.0.5.1+2

# 1. Rust (stable, minimal profile)
if ! command -v "$ROOT/.cargo/bin/cargo" >/dev/null 2>&1 || ! "$ROOT/.cargo/bin/cargo" --version >/dev/null 2>&1; then
  curl -sSfL -o /tmp/rustup-init.sh https://sh.rustup.rs
  chmod +x /tmp/rustup-init.sh
  RUSTUP_HOME=$ROOT/.rustup CARGO_HOME=$ROOT/.cargo /tmp/rustup-init.sh -y --profile minimal --default-toolchain stable >/dev/null
  # if the registry cache is stale/corrupt: rm -rf $ROOT/.cargo/registry/{cache,index,src}
fi

# 2. Temurin JDK 25.0.5.1+2
if [ ! -x "$JDK_DIR/bin/java" ]; then
  mkdir -p "$TOOLS"
  curl -sL -o /tmp/temurin.tar.gz "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"
  tar xzf /tmp/temurin.tar.gz -C "$TOOLS"
  ln -sfn "$JDK_DIR" "$TOOLS/jdk"
fi

# 3. jdk25-base: jimage extract of ALL modules, flattened to one class tree + conf/security
if [ ! -f "$ROOT/jdk25-base/java/lang/String.class" ]; then
  rm -rf "$ROOT/jdk25-base" /tmp/jimage-all
  mkdir -p "$ROOT/jdk25-base"
  "$JDK_DIR/bin/jimage" extract --dir /tmp/jimage-all "$JDK_DIR/lib/modules"
  (cd /tmp/jimage-all && for m in */; do
     find "$m" -name '*.class' -not -name 'module-info.class' | while read -r f; do
       rel="${f#*/}"
       mkdir -p "$ROOT/jdk25-base/$(dirname "$rel")"
       cp -n "$f" "$ROOT/jdk25-base/$rel"
     done
   done)
  mkdir -p "$ROOT/jdk25-base/conf/security"
  cp "$JDK_DIR/conf/security/java.security" "$ROOT/jdk25-base/conf/security/java.security"
fi

# 4. MC classes: if gitignored *.class are missing, re-extract from the official server.jar
if [ "$(find "$ROOT/GGava/mc-test/mc-classes" -name '*.class' 2>/dev/null | wc -l)" -lt 30000 ]; then
  SHA=33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c   # 26.3 bundler, verified
  curl -s -o /tmp/server.jar "https://piston-data.mojang.com/v1/objects/$SHA/server.jar"
  echo "$SHA  /tmp/server.jar" | sha1sum -c -
  rm -rf /tmp/mcx && mkdir -p /tmp/mcx
  (cd /tmp/mcx && unzip -q /tmp/server.jar 'META-INF/libraries/*' 'META-INF/versions/*')
  for j in $(find /tmp/mcx/META-INF/libraries -name '*.jar') /tmp/mcx/META-INF/versions/26.3/server-26.3.jar; do
    unzip -qon "$j" -d "$ROOT/GGava/mc-test/mc-classes/"
  done
fi

# 5. Harness classes + corpus
mkdir -p /tmp/restore/sht /tmp/restore/imt
(cd "$ROOT/GGava/mc-test" && "$JDK_DIR/bin/javac" -cp mc-classes -d /tmp/restore/sht ShapeTest.java SH.java OpTT.java && \
 "$JDK_DIR/bin/javac" -cp mc-classes -d /tmp/restore/imt ImTest.java && \
 "$JDK_DIR/bin/java" -cp mc-classes:/tmp/restore/sht ShapeTest > /tmp/restore/sht/expected.txt 2>&1 && \
 "$JDK_DIR/bin/java" -cp mc-classes:/tmp/restore/imt ImTest > /tmp/restore/imt/expected.txt 2>&1)
(cd "$ROOT/GGava" && JAVAC="$JDK_DIR/bin/javac" bash scripts/build_corpus.sh)

echo "restore done: $(find "$ROOT/jdk25-base" -name '*.class' | wc -l) base classes, $(find "$ROOT/GGava/mc-test/mc-classes" -name '*.class' | wc -l) mc classes"

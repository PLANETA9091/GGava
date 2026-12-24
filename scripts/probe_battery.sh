#!/usr/bin/env bash
# 18-probe micro battery: byte-exact stdout+stderr and exit code vs HotSpot 25.
# Netty25 (the netty 4.2 ServerBootstrap bind repro) compiles separately with
# the MC libraries on the classpath — it is the boot regression canary.
set -u
JAVA25="${JAVA25:-/home/z/my-project/tools/jdk/bin}"
JDK_BASE="${JDK_BASE:-/home/z/my-project/jdk25-base}"
GGAVA="${GGAVA:-./target/release/ggava}"
SRC="$(dirname "$0")/../probes"
REPO="$(cd "$(dirname "$0")/.." && pwd)"
MC_CLASSES="$REPO/mc-test/mc-classes"
OUT=/tmp/probe-classes

mkdir -p "$OUT"
# All probes EXCEPT Netty25 share the plain classpath.
find "$SRC" -maxdepth 1 -name '*.java' ! -name 'Netty25.java' ! -name 'NettyAccept26.java' -exec "$JAVA25/javac" -d "$OUT" {} + || exit 1
"$JAVA25/javac" -cp "$MC_CLASSES" -d "$OUT" "$SRC/Netty25.java" "$SRC/NettyAccept26.java" || exit 1

pass=0; fail=0
for f in "$SRC"/*.java; do
  app="$(basename "$f" .java)"
  # Netty25 needs the netty classes (from the MC libraries) at runtime too.
  if [ "$app" = "Netty25" ] || [ "$app" = "NettyAccept26" ]; then
    CP="$OUT:$MC_CLASSES"
  else
    CP="$OUT"
  fi
  "$JAVA25/java" -cp "$CP" "$app" > /tmp/hs_p.txt 2>&1; hs=$?
  timeout 120 "$GGAVA" --jdk "$JDK_BASE" -cp "$CP" "$app" > /tmp/gg_p.txt 2>&1; gg=$?
  if [ $hs -eq $gg ] && diff -q /tmp/hs_p.txt /tmp/gg_p.txt >/dev/null; then
    echo "$app: PASS"; pass=$((pass+1))
  else
    echo "$app: FAIL (hs=$hs gg=$gg)"; diff /tmp/hs_p.txt /tmp/gg_p.txt | head -4; fail=$((fail+1))
  fi
done
echo "probes: $pass passed, $fail failed"
[ $fail -eq 0 ]

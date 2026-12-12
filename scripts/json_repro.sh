#!/usr/bin/env bash
# Minimal repro harness: MC-classpath JSON tests, real java vs GGava.
set -u
JAVA25="${JAVA25:-/home/z/my-project/tools/jdk/bin}"
JDK_BASE="${JDK_BASE:-/home/z/my-project/jdk25-base}"
GGAVA="${GGAVA:-./target/release/ggava}"
SRC="$(dirname "$0")/../j25x/src"
OUT="$(dirname "$0")/../j25x/classes"
MC="$(dirname "$0")/../mc-test/mc-classes"

mkdir -p "$OUT"
"$JAVA25/javac" --release 25 -cp "$MC" -d "$OUT" "$SRC"/*.java || exit 1

pass=0; fail=0
for f in "$SRC"/*.java; do
  app="$(basename "$f" .java)"
  "$JAVA25/java" -cp "$OUT:$MC" "$app" > /tmp/hs_jx.txt 2>&1; hs=$?
  timeout 120 "$GGAVA" --jdk "$JDK_BASE" -cp "$OUT:$MC" "$app" > /tmp/gg_jx.txt 2>&1; gg=$?
  if [ $hs -eq $gg ] && diff -q /tmp/hs_jx.txt /tmp/gg_jx.txt >/dev/null; then
    echo "$app: PASS (byte-exact)"; pass=$((pass+1))
  else
    echo "$app: FAIL (hs=$hs gg=$gg)"; diff /tmp/hs_jx.txt /tmp/gg_jx.txt | head -10; fail=$((fail+1))
  fi
done
echo "json repro: $pass passed, $fail failed"
[ $fail -eq 0 ]

#!/usr/bin/env bash
# Java 25 differential test: GGava (--jdk mode, real java.base) vs HotSpot 25.
# Byte-exact stdout+stderr and matching exit codes required for PASS.
set -u
JAVA25="${JAVA25:-/home/z/my-project/tools/jdk-25.0.5.1+2/bin}"
JDK_BASE="${JDK_BASE:-/home/z/my-project/jdk25-base}"
GGAVA="${GGAVA:-./target/release/ggava}"
SRC="$(dirname "$0")/../j25/src"
OUT="$(dirname "$0")/../j25/classes"

mkdir -p "$OUT"
"$JAVA25/javac" --release 25 -d "$OUT" "$SRC"/*.java || exit 1

pass=0; fail=0
for f in "$SRC"/*.java; do
  app="$(basename "$f" .java)"
  "$JAVA25/java" -cp "$OUT" "$app" > /tmp/hs_j25.txt 2>&1; hs=$?
  timeout 90 "$GGAVA" --jdk "$JDK_BASE" -cp "$OUT" "$app" > /tmp/gg_j25.txt 2>&1; gg=$?
  if [ $hs -eq $gg ] && diff -q /tmp/hs_j25.txt /tmp/gg_j25.txt >/dev/null; then
    echo "$app: PASS (byte-exact, exit $hs)"; pass=$((pass+1))
  else
    echo "$app: FAIL (hs=$hs gg=$gg)"; diff /tmp/hs_j25.txt /tmp/gg_j25.txt | head -5; fail=$((fail+1))
  fi
done
echo "j25 difftest: $pass passed, $fail failed"
[ $fail -eq 0 ]

#!/usr/bin/env bash
# 17-probe micro battery: byte-exact stdout+stderr and exit code vs HotSpot 25.
set -u
JAVA25="${JAVA25:-/home/z/my-project/tools/jdk/bin}"
JDK_BASE="${JDK_BASE:-/home/z/my-project/jdk25-base}"
GGAVA="${GGAVA:-./target/release/ggava}"
SRC="$(dirname "$0")/../probes"
OUT=/tmp/probe-classes

mkdir -p "$OUT"
"$JAVA25/javac" -d "$OUT" "$SRC"/*.java || exit 1

pass=0; fail=0
for f in "$SRC"/*.java; do
  app="$(basename "$f" .java)"
  "$JAVA25/java" -cp "$OUT" "$app" > /tmp/hs_p.txt 2>&1; hs=$?
  timeout 120 "$GGAVA" --jdk "$JDK_BASE" -cp "$OUT" "$app" > /tmp/gg_p.txt 2>&1; gg=$?
  if [ $hs -eq $gg ] && diff -q /tmp/hs_p.txt /tmp/gg_p.txt >/dev/null; then
    echo "$app: PASS"; pass=$((pass+1))
  else
    echo "$app: FAIL (hs=$hs gg=$gg)"; diff /tmp/hs_p.txt /tmp/gg_p.txt | head -4; fail=$((fail+1))
  fi
done
echo "probes: $pass passed, $fail failed"
[ $fail -eq 0 ]

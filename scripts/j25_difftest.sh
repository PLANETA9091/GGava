#!/usr/bin/env bash
# GGava difftest battery: run every probe on Temurin 25 (golden) and GGava
# (actual), diff stdout, print a PASS/FAIL matrix.
set -u
JDK=/home/z/my-project/tools/jdk
GGAVA=/home/z/my-project/GGava/target/release/ggava
CORPUS=/home/z/my-project/jdk25-base
SRC=/home/z/my-project/GGava/mc-test
OUT=/tmp/battery
RESULTS=/home/z/my-project/GGava/BATTERY-RESULTS.txt

rm -rf "$OUT"
mkdir -p "$OUT/classes" "$OUT/golden" "$OUT/actual"

"$JDK/bin/javac" -d "$OUT/classes" "$SRC"/*.java || { echo "javac failed"; exit 1; }

pass=0; fail=0
: > "$RESULTS"
for f in "$SRC"/*.java; do
  cls=$(basename "$f" .java)
  "$JDK/bin/java" -cp "$OUT/classes" "$cls" > "$OUT/golden/$cls.txt" 2>&1
  hs=$?
  "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" "$cls" > "$OUT/actual/$cls.txt" 2>&1
  gg=$?
  if diff -q "$OUT/golden/$cls.txt" "$OUT/actual/$cls.txt" > /dev/null 2>&1; then
    line="PASS $cls"
    pass=$((pass+1))
  else
    line="FAIL $cls (hs=$hs gg=$gg)"
    fail=$((fail+1))
  fi
  echo "$line" | tee -a "$RESULTS"
done
echo "PASS=$pass FAIL=$fail" | tee -a "$RESULTS"

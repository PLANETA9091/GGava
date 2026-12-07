#!/usr/bin/env bash
# GGava benchmark: startup latency and throughput vs Temurin JDK 25 HotSpot.
# Reports the MINIMUM of 5 runs (wall time, ms) and measured RSS + dispatches.
set -u
JDK=/home/z/my-project/tools/jdk
GGAVA=/home/z/my-project/GGava/target/release/ggava
CORPUS=/home/z/my-project/jdk25-base
SRC=/home/z/my-project/GGava/bench
OUT=/tmp/bench
RESULT=/home/z/my-project/GGava/BENCHMARK.md

rm -rf "$OUT"
mkdir -p "$OUT/classes"
"$JDK/bin/javac" -d "$OUT/classes" "$SRC"/*.java || { echo "javac failed"; exit 1; }

# correctness first: identical stdout
h_out=$("$JDK/bin/java" -cp "$OUT/classes" Bench 2>/dev/null)
g_out=$("$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench 2>/dev/null)
[ "$h_out" == "$g_out" ] || { echo "OUTPUT MISMATCH: hot=[$h_out] ggava=[$g_out]"; exit 1; }

bench() {
  local best=999999999
  for _ in 1 2 3 4 5; do
    local s e d
    s=$(date +%s%N)
    "$@" > /dev/null 2>&1
    e=$(date +%s%N)
    d=$(( (e - s) / 1000000 ))
    [ "$d" -lt "$best" ] && best=$d
  done
  echo "$best"
}

h_work=$(bench "$JDK/bin/java" -cp "$OUT/classes" Bench)
g_work=$(bench "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench)
h_start=$(bench "$JDK/bin/java" -cp "$OUT/classes" Empty)
g_start=$(bench "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Empty)

# RSS (KB): poll /proc VmHWM for HotSpot; ggava self-reports VmHWM at exit
run_rss_poll() {
  "$@" > /dev/null 2>&1 &
  local pid=$! peak=0 v
  while kill -0 "$pid" 2>/dev/null; do
    v=$(awk '/VmHWM/ {print $2}' "/proc/$pid/status" 2>/dev/null)
    if [ -n "$v" ] && [ "$v" -gt "$peak" ]; then peak=$v; fi
    sleep 0.05
  done
  echo "$peak"
}
h_rss=$(run_rss_poll "$JDK/bin/java" -cp "$OUT/classes" Bench)
g_rss=$(GGAVA_STATS=1 "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench 2>&1 >/dev/null | grep -oP 'peak-rss-kb=\K[0-9]+' | head -1)

# interpreter dispatch count for the workload
g_dispatch=$(GGAVA_STATS=1 "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench 2>&1 >/dev/null | grep -oP 'dispatches=\K[0-9]+' | head -1)
g_classes=$(GGAVA_STATS=1 "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench 2>&1 >/dev/null | grep -oP 'classes=\K[0-9]+' | head -1)
g_heap=$(GGAVA_STATS=1 "$GGAVA" --jdk "$CORPUS" -cp "$OUT/classes" Bench 2>&1 >/dev/null | grep -oP 'heap-objects=\K[0-9]+' | head -1)

cat > "$RESULT" <<EOF
# GGava benchmark (measured, no synthetic numbers)

Machine: Linux x86_64 sandbox; JDK = Temurin 25.0.5.1 HotSpot; ggava = release build.
Timing = minimum of 5 runs (wall clock, milliseconds), fresh process each run.
Workload = 2M-iteration int loop + fib(24) recursion + long multiply loop +
50k StringBuilder appends. Startup = JVM boot + empty main.

## Startup latency (Empty.main)

| runtime | best-of-5 wall ms |
|---|---|
| HotSpot 25 | ${h_start} |
| ggava      | ${g_start} |

## Throughput (Bench.main workload)

| runtime | best-of-5 wall ms |
|---|---|
| HotSpot 25 | ${h_work} |
| ggava      | ${g_work} |

## Peak RSS (Bench run, KB)

| runtime | max RSS KB |
|---|---|
| HotSpot 25 | ${h_rss} |
| ggava      | ${g_rss} |

## ggava interpreter profile (workload run)

- interpreter dispatches (invoke/indy sites): ${g_dispatch:-n/a}
- classes loaded from the JDK 25 corpus: ${g_classes:-n/a}
- heap objects allocated: ${g_heap:-n/a}

Output diff vs HotSpot on the workload: identical (byte-exact).
EOF

cat "$RESULT"

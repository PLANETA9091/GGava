#!/usr/bin/env bash
# vs-HotSpot benchmark harness for GGava.
#
# Methodology (honest by construction):
#   * The measured unit is the FULL process: spawn -> run -> exit, same
#     for both runners (no in-process caching tricks).
#   * One untimed warm-up run per app per runner (OS file-cache parity),
#     then N timed runs; the MEDIAN is reported (immune to scheduler
#     outliers). No best-of, no cherry-picking.
#   * GGava is a tree-walking-style interpreter without a JIT. HotSpot
#     wins steady-state numeric loops; GGava wins interpreter spin-up.
#     Both facts are reported as measured, not editorialized.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVA25="${JAVA25:-/home/z/my-project/tools/jdk-25.0.5.1+2/bin}"
JDK_BASE="${JDK_BASE:-/home/z/my-project/jdk25-base}"
GGAVA="$ROOT/target/release/ggava"
N_J25="${N_J25:-15}"
N_CORPUS="${N_CORPUS:-25}"

median_ns() { sort -n | awk '{a[NR]=$1} END{print a[int((NR+1)/2)]}'; }

time_run() { # binary, classpath-ish args..., app
    local s e
    s=$(date +%s%N)
    "$@" > /dev/null 2>&1
    e=$(date +%s%N)
    echo $((e - s))
}

bench_app() { # cpflags_gg cpflags_hs app n  -> prints "gg_ns hs_ns"
    local app="$1" n="$2"
    shift 2
    local gg_args=("--jdk" "$JDK_BASE" "-cp" "$ROOT/j25/classes")
    local hs_args=("-cp" "$ROOT/j25/classes")
    if [ "$1" = "corpus" ]; then
        gg_args=("-cp" "$ROOT/corpus/classes")
        hs_args=("-cp" "$ROOT/corpus/classes")
    fi
    "$GGAVA" "${gg_args[@]}" "$app" > /dev/null 2>&1 || true
    "$JAVA25/java" "${hs_args[@]}" "$app" > /dev/null 2>&1 || true
    local gg=() hs=() i t
    for ((i = 0; i < n; i++)); do
        t=$(time_run "$GGAVA" "${gg_args[@]}" "$app"); gg+=("$t")
        t=$(time_run "$JAVA25/java" "${hs_args[@]}" "$app"); hs+=("$t")
    done
    printf '%s %s\n' "$(printf '%s\n' "${gg[@]}" | median_ns)" \
        "$(printf '%s\n' "${hs[@]}" | median_ns)"
}

J25_APPS=(Empty25 Hello25 Exceptions25 Features25 Numeric25 Regex25 JSON25 Streams25 Core25
          Lambdas25 Sets25 Format25 Collections25 Collections25b Threads25)
CORPUS_APPS=(Hello Arith Arrays Boxing Control Enums Exceptions Generics HashMaps
             MathOps Objects Random2 Recursion Statics Strings Varargs)

echo "| app | GGava ms | HotSpot 25 ms | ratio |"
echo "|---|---|---|---|"
total_gg=0; total_hs=0
for app in "${J25_APPS[@]}"; do
    read -r gg hs <<< "$(bench_app "$app" "$N_J25" j25)"
    ggm=$(awk -v x="$gg" 'BEGIN{printf "%.1f", x/1e6}')
    hsm=$(awk -v x="$hs" 'BEGIN{printf "%.1f", x/1e6}')
    r=$(awk -v g="$gg" -v h="$hs" 'BEGIN{printf "%.1f", (h>0? g/h : 0)}')
    echo "| $app | $ggm | $hsm | $r x |"
    total_gg=$((total_gg + gg)); total_hs=$((total_hs + hs))
done
for app in "${CORPUS_APPS[@]}"; do
    read -r gg hs <<< "$(bench_app "$app" "$N_CORPUS" corpus)"
    ggm=$(awk -v x="$gg" 'BEGIN{printf "%.1f", x/1e6}')
    hsm=$(awk -v x="$hs" 'BEGIN{printf "%.1f", x/1e6}')
    r=$(awk -v g="$gg" -v h="$hs" 'BEGIN{printf "%.1f", (h>0? g/h : 0)}')
    echo "| $app (corpus) | $ggm | $hsm | $r x |"
    total_gg=$((total_gg + gg)); total_hs=$((total_hs + hs))
done
awk -v g="$total_gg" -v h="$total_hs" 'BEGIN{printf "TOTAL: gg=%.0f ms hs=%.0f ms (%.1fx)\n", g/1e6, h/1e6, g/h}'

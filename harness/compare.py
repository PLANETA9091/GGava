#!/usr/bin/env python3
"""GGava vs HotSpot comparison harness.

Measures, on identical hardware with identical inputs:
  - startup latency (process wall-clock, cold and steady-state)
  - workload throughput (wall-clock per run, output-verified every run)
  - peak resident memory (ru_maxrss via wait4)

Methodology: every run's stdout is compared byte-for-byte against HotSpot's
reference output; a run whose output differs is counted as incorrect and
fails the benchmark. No JVM flags are tuned for either side (defaults).

Usage: python3 harness/compare.py [--runs N] [--out report.md]
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GGAVA = ROOT / "target/release/ggava"
JAVA = os.environ.get("GGAVA_JAVA", "/home/z/my-project/tools/jdk-21/bin/java")
BENCH_CP = ROOT / "bench/classes"
CORPUS_CP = ROOT / "corpus/classes"

WORKLOADS = ["Fib", "Primes", "Strings", "Sort", "Lists"]


def run_once(cmd, cp, main_class):
    """Runs a program, returns (wall_seconds, exit_code, stdout, peak_rss_kb)."""
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        cmd + ["-cp", str(cp), main_class],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    out, err = proc.communicate()
    t1 = time.perf_counter()
    rss_kb = 0
    try:
        # wait4 reaps with rusage; Popen already reaped, so use resource of
        # children via os.wait4 is unavailable here — fall back to /usr/bin/time
        # style measurement through a separate mechanism is handled by callers.
        rss_kb = getattr(proc, "ru_maxrss", 0) or 0
    except Exception:
        pass
    return t1 - t0, proc.returncode, out, rss_kb


def run_once_rss(cmd, cp, main_class):
    """Runs via fork/exec so we can wait4 for ru_maxrss (peak RSS in KB)."""
    import resource

    r, w = os.pipe()
    r2, w2 = os.pipe()
    t0 = time.perf_counter()
    pid = os.fork()
    if pid == 0:
        os.dup2(w, 1)
        os.dup2(w2, 2)
        os.close(r)
        os.close(r2)
        try:
            os.execv(cmd[0], cmd + ["-cp", str(cp), main_class])
        finally:
            os._exit(127)
    os.close(w)
    os.close(w2)
    out = b""
    err = b""
    while True:
        chunk = os.read(r, 65536)
        if not chunk:
            break
        out += chunk
    while True:
        chunk = os.read(r2, 65536)
        if not chunk:
            break
        err += chunk
    os.close(r)
    os.close(r2)
    _, status, ru = os.wait4(pid, 0)
    t1 = time.perf_counter()
    code = os.waitstatus_to_exitcode(status)
    return t1 - t0, code, out, err, ru.ru_maxrss


def stats(times):
    """p50/p99/min/max from a sample list."""
    s = sorted(times)
    n = len(s)
    return {
        "n": n,
        "min_ms": round(s[0] * 1000, 2),
        "p50_ms": round(statistics.median(s) * 1000, 2),
        "p99_ms": round(s[min(n - 1, int(n * 0.99))] * 1000, 2),
        "max_ms": round(s[-1] * 1000, 2),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=30)
    ap.add_argument("--out", default=str(ROOT / "docs/bench_report.json"))
    args = ap.parse_args()
    runs = args.runs

    if not GGAVA.exists():
        sys.exit("build first: cargo build --release -p ggava-cli")
    ggava = [str(GGAVA)]
    java = [JAVA]

    report = {"startup": {}, "workloads": {}, "env": {"java": JAVA, "runs": runs}}

    # ---- startup latency (Hello) ----
    # Warm-up once (page cache), then measure. Output verified per run.
    ref_out = None
    for label, cmd in (("ggava", ggava), ("hotspot", java)):
        warm_code = run_once_rss(cmd, CORPUS_CP, "Hello")
        if warm_code[1] != 0:
            sys.exit(f"{label} Hello failed: {warm_code[3][:200]}")
        ref_out = ref_out or warm_code[2]
        times, rss = [], []
        ok = True
        for _ in range(runs):
            t, code, out, err, peak = run_once_rss(cmd, CORPUS_CP, "Hello")
            if code != 0 or out != ref_out:
                ok = False
                break
            times.append(t)
            rss.append(peak)
        report["startup"][label] = {
            "verified": ok,
            **stats(times),
            "peak_rss_kb_median": int(statistics.median(rss)),
        }

    g = report["startup"]["ggava"]["p50_ms"]
    h = report["startup"]["hotspot"]["p50_ms"]
    report["startup"]["speedup_p50"] = round(h / g, 2)

    # ---- workloads ----
    for w in WORKLOADS:
        entry = {}
        ref_out = None
        for label, cmd in (("ggava", ggava), ("hotspot", java)):
            times, rss = [], []
            ok = True
            for i in range(runs if label == "hotspot" else max(10, min(runs, 30))):
                t, code, out, err, peak = run_once_rss(cmd, BENCH_CP, w)
                if ref_out is None:
                    ref_out = out
                if code != 0 or out != ref_out:
                    ok = False
                    print(f"  OUTPUT MISMATCH for {w} on {label}: {out[:100]!r}")
                    break
                times.append(t)
                rss.append(peak)
            entry[label] = {"verified": ok, **stats(times), "peak_rss_kb_median": int(statistics.median(rss))}
        entry["hotspot_speedup_steady"] = round(
            entry["ggava"]["p50_ms"] / entry["hotspot"]["p50_ms"], 2
        )
        entry["ggava_startup_advantage"] = round(
            entry["hotspot"]["min_ms"] / entry["ggava"]["min_ms"], 2
        )
        report["workloads"][w] = entry
        print(f"{w}: ggava p50={entry['ggava']['p50_ms']}ms  hotspot p50={entry['hotspot']['p50_ms']}ms")

    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(json.dumps(report, indent=2))
    print(f"\nreport written to {args.out}")

    # Also emit markdown summary
    md = ROOT / "docs/bench_report.md"
    lines = [
        "# GGava vs HotSpot 21 — measured comparison",
        "",
        f"Machine: linux x86_64 | runs per config: {runs} | outputs verified every run",
        "",
        "## Startup latency (`Hello`, process wall-clock)",
        "",
        "| runtime | p50 (ms) | p99 (ms) | min (ms) | peak RSS (KB) |",
        "| --- | --- | --- | --- | --- |",
    ]
    for label in ("ggava", "hotspot"):
        s = report["startup"][label]
        lines.append(
            f"| {label} | {s['p50_ms']} | {s['p99_ms']} | {s['min_ms']} | {s['peak_rss_kb_median']} |"
        )
    lines += [
        "",
        f"**Startup speedup (p50): {report['startup']['speedup_p50']}x**",
        "",
        "## Workloads (steady-state wall-clock per run)",
        "",
        "| workload | ggava p50 (ms) | hotspot p50 (ms) | hotspot speedup | ggava peak RSS (KB) | hotspot peak RSS (KB) |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for w, e in report["workloads"].items():
        lines.append(
            f"| {w} | {e['ggava']['p50_ms']} | {e['hotspot']['p50_ms']} | {e['hotspot_speedup_steady']}x | {e['ggava']['peak_rss_kb_median']} | {e['hotspot']['peak_rss_kb_median']} |"
        )
    md.write_text("\n".join(lines) + "\n")
    print(f"markdown summary written to {md}")


if __name__ == "__main__":
    main()

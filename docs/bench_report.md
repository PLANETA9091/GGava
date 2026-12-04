# GGava vs HotSpot 21 — measured comparison

Machine: linux x86_64 | runs per config: 8 | outputs verified every run

## Startup latency (`Hello`, process wall-clock)

| runtime | p50 (ms) | p99 (ms) | min (ms) | peak RSS (KB) |
| --- | --- | --- | --- | --- |
| ggava | 2.17 | 2.21 | 2.09 | 10928 |
| hotspot | 27.62 | 29.14 | 26.47 | 41796 |

**Startup speedup (p50): 12.73x**

## Workloads (steady-state wall-clock per run)

| workload | ggava p50 (ms) | hotspot p50 (ms) | hotspot speedup | ggava peak RSS (KB) | hotspot peak RSS (KB) |
| --- | --- | --- | --- | --- | --- |
| Fib | 60.05 | 28.05 | 2.14x | 10932 | 42006 |
| Primes | 142.42 | 40.64 | 3.5x | 10932 | 42244 |
| Strings | 53.11 | 44.4 | 1.2x | 10932 | 42752 |
| Sort | 28.21 | 82.48 | 0.34x | 10932 | 46056 |
| Lists | 89.04 | 74.08 | 1.2x | 13708 | 48916 |

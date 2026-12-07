# GGava benchmark (measured, no synthetic numbers)

Machine: Linux x86_64 sandbox; JDK = Temurin 25.0.5.1 HotSpot; ggava = release build.
Timing = minimum of 5 runs (wall clock, milliseconds), fresh process each run.
Workload = 2M-iteration int loop + fib(24) recursion + long multiply loop +
50k StringBuilder appends. Startup = JVM boot + empty main.

## Startup latency (Empty.main)

| runtime | best-of-5 wall ms |
|---|---|
| HotSpot 25 | 22 |
| ggava      | 5 |

## Throughput (Bench.main workload)

| runtime | best-of-5 wall ms |
|---|---|
| HotSpot 25 | 37 |
| ggava      | 952 |

## Peak RSS (Bench run, KB)

| runtime | max RSS KB |
|---|---|
| HotSpot 25 | 2864 |
| ggava      | 5164 |

## ggava interpreter profile (workload run)

- interpreter dispatches (invoke/indy sites): 550218
- classes loaded from the JDK 25 corpus: 73
- heap objects allocated: 54

Output diff vs HotSpot on the workload: identical (byte-exact).

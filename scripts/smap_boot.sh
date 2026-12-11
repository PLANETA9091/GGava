#!/usr/bin/env bash
# Sample per-mapping growth + thread count during the boot grind.
set -u
cd /home/z/my-project/ggava/repo
GGAVA_MEM_DBG=0 ./target/release/ggava --jdk /home/z/my-project/jdk25-base \
  -cp mc-test/mc-classes net.minecraft.server.Main --nogui > /tmp/boot_smaps.log 2>&1 &
PID=$!
echo "pid=$PID"
sleep 10
for i in $(seq 1 8); do
  if ! kill -0 $PID 2>/dev/null; then echo "died at sample $i"; break; fi
  echo "=== t=$((15*i))s rss=$(grep VmRSS /proc/$PID/status | awk '{print $2}') threads=$(grep Threads /proc/$PID/status | awk '{print $2}')" >> /tmp/maps_samples.txt
  # anonymous mappings sorted by size (kb), top 8
  awk -F'[- ]' 'NR>0 && $0 ~ /rw-p 00000000 00000000/ { addr=$1 }' /proc/$PID/maps > /dev/null 2>&1
  python3 - "$PID" >> /tmp/maps_samples.txt <<'PYEOF'
import sys
pid = sys.argv[1]
lines = open(f"/proc/{pid}/smaps").read().split("\n")
out = []
cur = None
for l in lines:
    parts = l.split()
    if not parts:
        continue
    if "-" in parts[0] and ("rw" in parts[1] if len(parts) > 1 else False):
        cur = parts[-1] if parts[-1] != "0" else "[anon]"
    if l.startswith("Private_Dirty:") and cur:
        kb = int(parts[1])
        if kb > 8192:
            out.append((kb, cur))
out.sort(reverse=True)
for kb, name in out[:8]:
    print(f"  {kb//1024:6d}MB {name}")
PYEOF
  sleep 15
done
kill -9 $PID 2>/dev/null
tail -40 /tmp/maps_samples.txt

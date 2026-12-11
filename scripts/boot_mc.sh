#!/usr/bin/env bash
# Minecraft server boot on GGava (mc branch ladder run).
# Logs the boot to <log> and samples RSS every 5s to <log>.rss until
# port 25565 opens or the process dies or the window ends.
set -u
cd "$(dirname "$0")/.."
LOG="${1:-mc_boot.log}"
DUR="${2:-580}"
export GGAVA_MEM_DBG="${GGAVA_MEM_DBG:-1}"
# 4M GC interval: the default 8M meant the second GC (the first that can
# actually reclaim — two-cycle aging) needed 16M allocations, and the
# grind's garbage killed the boot at ~13M allocs / 2.5GB RSS before it.
export GGAVA_GC_INTERVAL="${GGAVA_GC_INTERVAL:-4000000}"
GGAVA="JAVA_TOOL_OPTIONS= ./target/release/ggava --jdk ${JDK_BASE:-/home/z/my-project/jdk25-base} -cp mc-test/mc-classes net.minecraft.server.Main --nogui"
eval "$GGAVA" > "$LOG" 2>&1 &
PID=$!
echo "boot pid=$PID start=$(date +%s)" | tee "$LOG.rss"
END=$((SECONDS + DUR))
OPEN=0
while [ $SECONDS -lt $END ]; do
  if ! kill -0 $PID 2>/dev/null; then
    echo "$(date +%s) process EXITED" >> "$LOG.rss"
    break
  fi
  RSS=$(grep VmRSS /proc/$PID/status 2>/dev/null | awk '{print $2}')
  echo "$(date +%s) rss_kb=${RSS:-?}" >> "$LOG.rss"
  if [ "$OPEN" = 0 ] && (ss -ltn 2>/dev/null || netstat -ltn 2>/dev/null) | grep -q ':25565'; then
    OPEN=1
    echo "$(date +%s) PORT_OPEN rss_kb=${RSS:-?}" >> "$LOG.rss"
    echo "$(date +%s) PORT_OPEN rss_kb=${RSS:-?}" | tee -a "$LOG"
    break
  fi
  sleep 5
done
if [ $OPEN = 0 ] && kill -0 $PID 2>/dev/null; then
  RSS=$(grep VmRSS /proc/$PID/status 2>/dev/null | awk '{print $2}')
  echo "$(date +%s) WINDOW_END rss_kb=${RSS:-?} (still running, killing)" >> "$LOG.rss"
  kill -9 $PID 2>/dev/null
else
  wait $PID 2>/dev/null; echo "$(date +%s) exit=$?" >> "$LOG.rss"
fi
tail -40 "$LOG"

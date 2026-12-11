#!/usr/bin/env bash
# Reference run: boot the same MC server on HotSpot JDK 25 and sample RSS
# every 5s until port 25565 opens or the window ends. Run AFTER the GGava
# boot (same port, same memory budget).
set -u
cd "$(dirname "$0")/.."
LOG="${1:-jdk_boot.log}"
DUR="${2:-420}"
JAVA=/home/z/my-project/tools/jdk/bin/java
"$JAVA" -Xms512M -Xmx2G -DPaper.IgnoreJavaVersion=true -Dfile.encoding=UTF-8 \
  -cp mc-test/mc-classes net.minecraft.server.Main --nogui > "$LOG" 2>&1 &
PID=$!
echo "jdk pid=$PID start=$(date +%s)" | tee "$LOG.rss"
END=$((SECONDS + DUR))
OPEN=0
while [ $SECONDS -lt $END ]; do
  if ! kill -0 $PID 2>/dev/null; then
    echo "$(date +%s) process EXITED" >> "$LOG.rss"; break
  fi
  RSS=$(grep VmRSS /proc/$PID/status 2>/dev/null | awk '{print $2}')
  echo "$(date +%s) rss_kb=${RSS:-?}" >> "$LOG.rss"
  if [ "$OPEN" = 0 ] && (ss -ltn 2>/dev/null || netstat -ltn 2>/dev/null) | grep -q ':25565'; then
    OPEN=1
    echo "$(date +%s) PORT_OPEN rss_kb=${RSS:-?}" >> "$LOG.rss"
    break
  fi
  sleep 5
done
if [ $OPEN = 0 ] && kill -0 $PID 2>/dev/null; then
  RSS=$(grep VmRSS /proc/$PID/status 2>/dev/null | awk '{print $2}')
  echo "$(date +%s) WINDOW_END rss_kb=${RSS:-?}" >> "$LOG.rss"
fi
kill -9 $PID 2>/dev/null
grep -E "PORT_OPEN|WINDOW_END|EXITED" "$LOG.rss" | tail -3

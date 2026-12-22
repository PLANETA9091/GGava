#!/bin/bash
# MC boot ladder watcher: run the boot for up to 25 min, poll for port 25565
# and fatal errors, log progress to /tmp/boot_progress.txt.
cd /home/z/my-project/GGava || exit 1
rm -rf world world_nether world_the_end
rm -f /tmp/boot_progress.txt
timeout 1500 ./target/release/ggava --jdk /home/z/my-project/jdk25-base \
  -cp mc-test/mc-classes net.minecraft.server.Main --nogui < /dev/null \
  > /tmp/mc_b22.log 2>&1 &
BOOT_PID=$!
for i in $(seq 1 75); do
  sleep 20
  SZ=$(stat -c %s /tmp/mc_b22.log 2>/dev/null || echo 0)
  PORT=$(ss -ltn 2>/dev/null | grep -c 25565)
  ALIVE=$(kill -0 $BOOT_PID 2>/dev/null && echo 1 || echo 0)
  RSS=$(ps -o rss= -p $BOOT_PID 2>/dev/null | tr -d ' ')
  echo "t=$((i*20))s alive=$ALIVE rss=${RSS}KB log=$SZ port=$PORT" >> /tmp/boot_progress.txt
  if [ "$PORT" -gt 0 ]; then echo "PORT-OPEN" >> /tmp/boot_progress.txt; break; fi
  if [ "$ALIVE" = "0" ]; then echo "PROCESS-EXITED" >> /tmp/boot_progress.txt; break; fi
done
wait $BOOT_PID 2>/dev/null
ss -ltn 2>/dev/null | grep -q 25565 && echo "PORT-OPEN-FINAL" >> /tmp/boot_progress.txt
tail -c 2000 /tmp/mc_b22.log >> /tmp/boot_progress.txt 2>/dev/null

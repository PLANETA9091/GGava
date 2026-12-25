#!/usr/bin/env bash
# Rebuild /home/z/my-project/jdk25-base from the installed Temurin JDK:
# jimage-extract the runtime modules and FLATTEN every module's classes
# into the root (the GGava classloader reads flat package dirs). Keep
# lib/ (tzdb.dat etc.) and conf/. ~27016 classfiles when done.
set -euo pipefail
JDK="${JDK:-/home/z/my-project/tools/jdk-25.0.5.1+2}"
BASE=/home/z/my-project/jdk25-base
rm -rf /tmp/jimg "$BASE"
mkdir -p "$BASE" /tmp/jimg
"$JDK/bin/jimage" extract --dir /tmp/jimg "$JDK/lib/modules" 2>/dev/null || \
  "$JDK/bin/jimage" extract --dir /tmp/jimg --include regex:.* "$JDK/lib/modules"
# Flatten: copy each module tree's contents into BASE (java.base first so
# core classes land, then the rest merge over it).
for m in "$BASE" /tmp/jimg/*/; do
  mod="$(basename "$m")"
  [ "$mod" = "jdk25-base" ] && continue
  cp -r "/tmp/jimg/$mod/." "$BASE/" 2>/dev/null || true
done
# conf + lib (tzdb.dat lives in lib; the byteorder props in conf)
cp -r "$JDK/conf/." "$BASE/conf/" 2>/dev/null || true
mkdir -p "$BASE/lib"
cp -r "$JDK/lib/." "$BASE/lib/" 2>/dev/null || true
echo "flattened: $(find "$BASE" -type f | wc -l) files"
echo "classfiles: $(find "$BASE" -name '*.class' | wc -l)"

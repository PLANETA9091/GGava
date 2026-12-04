#!/usr/bin/env bash
# Compiles the Java corpus with the reference javac into corpus/classes.
set -euo pipefail
JAVAC="${JAVAC:-/home/z/my-project/tools/jdk-21/bin/javac}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
rm -rf "$ROOT/corpus/classes"
mkdir -p "$ROOT/corpus/classes"
"$JAVAC" -d "$ROOT/corpus/classes" "$ROOT"/corpus/src/*.java
echo "compiled $(ls "$ROOT"/corpus/src/*.java | wc -l) files -> corpus/classes"

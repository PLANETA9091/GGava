#!/usr/bin/env bash
# Parse one classfile with GGava's real classfile parser in parse-only mode
# (no disassembly printing). Prints "PARSE_OK <path> <class>" or the error.
f="$1"
export GGAVA_PARSE_ONLY=1
out=$("/home/z/my-project/GGava/target/release/ggava-javap" "$f" 2>&1)
rc=$?
if [ $rc -eq 0 ]; then
  echo "$out"
else
  err=$(printf '%s' "$out" | head -1)
  echo "PARSE_FAIL $f :: $err"
fi

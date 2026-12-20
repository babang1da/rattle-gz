#!/usr/bin/env bash
# Runs unpack's xz decoder on every file of tukaani-project/xz tests/files (data only, never executed) and compares
# with the system xz: same exit class (0 ok, 1 error, 2 warning) and byte-identical output (when both fail, the partial
# output is not compared: where an error is noticed decides how much was written before it).
# Usage: tests/xz_official.sh PATH/TO/tests/files [path/to/unpack]
set -u
dir=$1; U=$(readlink -f "${2:-$(dirname "$0")/../bin/unpack}")
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
pass=0; fail=0; same_err=0
for f in "$dir"/*.xz "$dir"/*.lzma; do
  [ -f "$f" ] || continue
  n=$(basename "$f")
  timeout 60 xz -dc "$f" > "$tmp/want" 2>/dev/null; wr=$?
  timeout 60 "$U" xz -dc "$f" > "$tmp/got" 2>"$tmp/err"; gr=$?
  [ $wr -gt 2 ] && wr=1; [ $gr -gt 2 ] && gr=1
  if [ $wr = $gr ] && { [ $wr = 1 ] || cmp -s "$tmp/want" "$tmp/got"; }; then pass=$((pass+1)); [ $wr != 0 ] && same_err=$((same_err+1))
  else fail=$((fail+1)); echo "DIFF $n: xz exit $wr (${wr}), unpack exit $gr: $(head -c 150 "$tmp/err")"; fi
done
echo "official files: $pass same as xz ($same_err of them are errors or warnings in both), $fail different"
[ $fail = 0 ]

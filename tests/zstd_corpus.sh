#!/usr/bin/env bash
# Compresses each corpus file with the real zstd CLI at many settings and checks that `unpack zstd -d` restores it byte for byte
# (SHA-256 of the output, and the file-to-file mode for one setting). Also runs the integrity test (-t).
# Usage: tests/zstd_corpus.sh UNPACK ZSTD WORKDIR FILE...      env: SETTINGS="1 3 ..." overrides the list of zstd options
set -u
U=$1; Z=$2; W=$3; shift 3
mkdir -p "$W"
SETTINGS=${SETTINGS:-"-1|-3|-5|-9|-12|-15|-19|-3 --long=27|-19 --long=27|--ultra -22|--ultra -22 --long=27|-3 --no-check|-3 --zstd=wlog=18"}
pass=0; fail=0
for f in "$@"; do
  want=$(sha256sum < "$f" | cut -d' ' -f1)
  IFS='|' read -ra S <<< "$SETTINGS"
  for opt in "${S[@]}"; do
    # shellcheck disable=SC2086
    nice -n 10 "$Z" -q -T2 -f $opt -c "$f" > "$W/c.zst" || { echo "SKIP $f [$opt]: zstd failed"; continue; }
    long=""; case "$opt" in *--long*) long="--long=27";; esac
    got=$(nice -n 10 "$U" zstd -dc $long "$W/c.zst" | sha256sum | cut -d' ' -f1)
    if [ "$got" = "$want" ] && nice -n 10 "$U" zstd -t $long "$W/c.zst" 2>/dev/null; then pass=$((pass+1)); echo "ok   $(basename "$f") [$opt] $(stat -c %s "$W/c.zst") bytes"
    else fail=$((fail+1)); echo "FAIL $(basename "$f") [$opt]"; fi
  done
  # file to file mode
  nice -n 10 "$Z" -q -T2 -3 -f "$f" -o "$W/file.zst" && rm -f "$W/file" && nice -n 10 "$U" zstd -d "$W/file.zst" -o "$W/file" && cmp -s "$W/file" "$f" && { pass=$((pass+1)); echo "ok   $(basename "$f") file-to-file"; } || { fail=$((fail+1)); echo "FAIL $(basename "$f") file-to-file"; }
  rm -f "$W/c.zst" "$W/file" "$W/file.zst"
done
echo "corpus: $pass ok, $fail failed"
[ $fail = 0 ]

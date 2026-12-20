#!/usr/bin/env bash
# Fetch the unofficial prebuilt Rattle compiler, verify it against a second independent build, install it.
# Usage: scripts/fetch-toolchain.sh [INSTALL_DIR]     (default: $HOME/.local/share/plot-toolchain)
# Needs: curl, sha256sum, tar, and either `zstd` or python3 + `pip install zstandard`. ~1.3 GB download, ~4 GB disk.
# Pins: see docs/TOOLCHAIN.md. Stops (exit 1) if anything does not match. Never picks one build over the other.
set -euo pipefail
dest=${1:-$HOME/.local/share/plot-toolchain}
A_URL=https://github.com/mikamika06/rattleup/releases/download/rattle-3237c1496/rattle-x86_64-linux.tar.zst
B_URL=https://github.com/Decryptu/rattle-prebuilt/releases/download/build-3237c1496/rattle-bootstrapped.tar.zst
A_SHA=71fce15c5c67b74e81a5236d9e5d1a3018adb6ad7244cd82bafa6cd810b3d78f
B_SHA=90d6f508b55c08c34d7ed2f948891975eb593b5cfc6d047a7a9200d4191fb03c
COMPILER_SHA=f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0
mkdir -p "$dest/a" "$dest/b" "$dest/xa" "$dest/xb"
fetch() { [ -s "$2" ] || curl -fL --retry 3 -o "$2" "$1"; echo "$3  $2" | sha256sum -c -; }
fetch "$A_URL" "$dest/a/rattle.tar.zst" "$A_SHA"
fetch "$B_URL" "$dest/b/rattle.tar.zst" "$B_SHA"
unz() {
  if command -v zstd >/dev/null; then tar --zstd -xf "$1" -C "$2"
  else python3 -I - "$1" "$2" <<'PY'
import sys, tarfile
import zstandard
with open(sys.argv[1], 'rb') as f:
    with tarfile.open(fileobj=zstandard.ZstdDecompressor().stream_reader(f), mode='r|') as t:
        t.extractall(sys.argv[2], filter='data')
PY
  fi
}
[ -d "$dest/xa/rattle-x86_64-linux" ] || unz "$dest/a/rattle.tar.zst" "$dest/xa"
[ -d "$dest/xb/rattle" ] || unz "$dest/b/rattle.tar.zst" "$dest/xb"
ha=$(sha256sum "$dest/xa/rattle-x86_64-linux/bin/rattle" | cut -d' ' -f1)
hb=$(sha256sum "$dest/xb/rattle/rattle/build/rattle" | cut -d' ' -f1)
echo "build A compiler: $ha"; echo "build B compiler: $hb"
if [ "$ha" != "$hb" ] || [ "$ha" != "$COMPILER_SHA" ]; then echo "MISMATCH: the two builds (or the pin) differ. Do not use this toolchain." >&2; exit 1; fi
# shared source files must be byte-identical (build A ships part of the tree under toolchain/root)
a=$dest/xa/rattle-x86_64-linux/toolchain/root; bad=0; same=0
for d in antt logic; do
  while IFS= read -r f; do
    if [ -f "$dest/xb/rattle/$f" ]; then if cmp -s "$a/$f" "$dest/xb/rattle/$f"; then same=$((same+1)); else bad=$((bad+1)); echo "differs: $f" >&2; fi; fi
  done < <(cd "$a" && find $d -type f)
done
echo "shared source files: $same identical, $bad different"
[ "$bad" = 0 ] || exit 1
ln -sfn "$dest/xa/rattle-x86_64-linux" "$dest/rattle"
echo "OK. Toolchain at $dest/rattle  (build with: scripts/build.sh $dest/rattle)"

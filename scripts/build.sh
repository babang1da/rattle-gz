#!/usr/bin/env bash
# Build bin/unpack with the pinned Rattle toolchain (O3, proofs checked). Output: bin/unpack
# Usage: scripts/build.sh [TOOLCHAIN_DIR]     UNPACK_UNPROVED=1 skips the proof check (much faster to build)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
tc=${1:-${RATTLE_HOME:-$HOME/.local/share/unpack-toolchain/rattle}}
mkdir -p "$here/bin"
mode=--proved; [ -z "${UNPACK_UNPROVED:-}" ] || mode=--unproved
env -i PATH=/usr/bin:/bin HOME=/tmp/unpack-build-home RATTLE_HOME="$tc" \
  "$tc/bin/rattle-run" $mode --release --build-only --name unpack -o "$here/bin/unpack" "$here" 2>&1 | grep -v '^note: this build checks no proof' || true
ls -l "$here/bin/unpack"

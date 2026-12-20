#!/usr/bin/env bash
# Build bin/unpack (xz, tar, zip, safe extraction) with the pinned Rattle toolchain and check all proofs. Output: bin/unpack
# Usage: scripts/build-unpack.sh [TOOLCHAIN_DIR]     GZ_UNPROVED=1 skips the proof check (much faster to build)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
tc=${1:-${RATTLE_HOME:-$HOME/.local/share/gz-toolchain/rattle}}
extra=(); [ -z "${GZ_UNPROVED:-}" ] || extra=(--unproved)
exec env -i PATH=/usr/bin:/bin HOME=/tmp/gz-build-home ${REUSE:+REUSE=1} ${REBUILD:+REBUILD=$REBUILD} \
  python3 -I "$here/scripts/build_crates.py" --bin unpack --toolchain "$tc" ${extra[@]+"${extra[@]}"} --out "$here/bin/unpack"

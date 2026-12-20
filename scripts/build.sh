#!/usr/bin/env bash
# Build bin/gz with the pinned Rattle toolchain and check all proofs (a few minutes). Output: bin/gz
# Usage: scripts/build.sh [TOOLCHAIN_DIR]     GZ_UNPROVED=1 skips the proof check (about 6x faster to build)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
tc=${1:-${RATTLE_HOME:-$HOME/.local/share/gz-toolchain/rattle}}
extra=(); [ -z "${GZ_UNPROVED:-}" ] || extra=(--unproved)
exec env -i PATH=/usr/bin:/bin HOME=/tmp/gz-build-home ${REUSE:+REUSE=1} ${REBUILD:+REBUILD=$REBUILD} \
  python3 -I "$here/scripts/build_crates.py" --toolchain "$tc" ${extra[@]+"${extra[@]}"} --out "$here/bin/gz"

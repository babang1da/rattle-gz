#!/usr/bin/env bash
# Downloads the reference `zstd` 1.5.7 (Debian trixie package, the C implementation) into DIR and checks its SHA-256 against
# the Debian package index pinned below. Nothing is installed system-wide. Afterwards: DIR/zstd runs the reference.
# Usage: bench/fetch-zstd-ref.sh DIR      (needs curl, dpkg-deb, sha256sum)
set -euo pipefail
d=${1:?usage: fetch-zstd-ref.sh DIR}
mkdir -p "$d/dl" "$d/root"
get() { # file sha256
  curl -fsSL --retry 3 -o "$d/dl/$1" "https://deb.debian.org/debian/pool/main/libz/libzstd/$1"
  echo "$2  $d/dl/$1" | sha256sum -c - >/dev/null || { echo "checksum mismatch for $1" >&2; exit 1; }
  dpkg-deb -x "$d/dl/$1" "$d/root"
}
get zstd_1.5.7+dfsg-1_amd64.deb 6da09b6aad171ef9b50d6a2bb4c62f756b3561aac5e05b452b80516223e5e0f5
get libzstd1_1.5.7+dfsg-1_amd64.deb 2f6a2aeacfc925eba8b00ac9139bc4bfccf8cacb09eb93de067074b26948eef9
cat > "$d/zstd" <<SH
#!/bin/sh
exec env LD_LIBRARY_PATH="$d/root/usr/lib/x86_64-linux-gnu" "$d/root/usr/bin/zstd" "\$@"
SH
chmod +x "$d/zstd"
"$d/zstd" --version

#!/bin/sh
# unpack installer: puts one static binary on your PATH, with unxz and xzcat links (and `xz` only if you ask).
#   curl -fsSL https://raw.githubusercontent.com/babang1da/rattle-gz/main/install-unpack.sh | sh
# Options (env): GZ_REPO=babang1da/rattle-gz  GZ_VERSION=latest  GZ_BIN_DIR=$HOME/.local/bin  GZ_NO_LINKS=1  GZ_XZ_LINK=1  GZ_BASE_URL=<mirror of the release assets>
# GZ_XZ_LINK=1 also links `xz` to unpack: only decompression is implemented, so it would shadow a real xz. Off by default.
# Linux x86-64 only (Rattle targets x86-64 Linux; macOS/Windows: use Docker or WSL).
set -eu
REPO=${GZ_REPO:-babang1da/rattle-gz}
VER=${GZ_VERSION:-latest}
BIN_DIR=${GZ_BIN_DIR:-$HOME/.local/bin}
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo "unpack: needs Linux x86-64 (use Docker or WSL elsewhere)" >&2; exit 1; }
if [ -n "${GZ_BASE_URL:-}" ]; then base=$GZ_BASE_URL
elif [ "$VER" = latest ]; then base="https://github.com/$REPO/releases/latest/download"; else base="https://github.com/$REPO/releases/download/$VER"; fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
echo "unpack: downloading $base/unpack-linux-x86_64"
curl -fsSL "$base/unpack-linux-x86_64" -o "$tmp/unpack"
curl -fsSL "$base/unpack-linux-x86_64.sha256" -o "$tmp/unpack.sha256"
want=$(cut -d' ' -f1 "$tmp/unpack.sha256"); got=$(sha256sum "$tmp/unpack" | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "unpack: checksum mismatch, not installing" >&2; exit 1; }
mkdir -p "$BIN_DIR"; install -m 0755 "$tmp/unpack" "$BIN_DIR/unpack"
if [ -z "${GZ_NO_LINKS:-}" ]; then
  for n in unxz xzcat; do ln -sf "$BIN_DIR/unpack" "$BIN_DIR/$n"; done
  [ -z "${GZ_XZ_LINK:-}" ] || ln -sf "$BIN_DIR/unpack" "$BIN_DIR/xz"
fi
echo "unpack: installed $BIN_DIR/unpack"; "$BIN_DIR/unpack" --version | head -1
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) echo "unpack: add $BIN_DIR to your PATH";; esac
echo "unpack: try   unpack archive.tar.xz -C out/   |   unpack check archive.zip --json   |   unxz file.xz"

#!/bin/sh
# gz installer: puts one static binary on your PATH, with gunzip and zcat links.
#   curl -fsSL https://raw.githubusercontent.com/babang1da/rattle-gz/main/install.sh | sh
# Options (env): GZ_REPO=babang1da/rattle-gz  GZ_VERSION=latest  GZ_BIN_DIR=$HOME/.local/bin  GZ_NO_LINKS=1  GZ_BASE_URL=<mirror of the release assets>
# Linux x86-64 only (Rattle targets x86-64 Linux; macOS/Windows: use Docker or WSL).
set -eu
REPO=${GZ_REPO:-babang1da/rattle-gz}
VER=${GZ_VERSION:-latest}
BIN_DIR=${GZ_BIN_DIR:-$HOME/.local/bin}
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo "gz: needs Linux x86-64 (use Docker or WSL elsewhere)" >&2; exit 1; }
if [ -n "${GZ_BASE_URL:-}" ]; then base=$GZ_BASE_URL
elif [ "$VER" = latest ]; then base="https://github.com/$REPO/releases/latest/download"; else base="https://github.com/$REPO/releases/download/$VER"; fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
echo "gz: downloading $base/gz-linux-x86_64"
curl -fsSL "$base/gz-linux-x86_64" -o "$tmp/gz"
curl -fsSL "$base/gz-linux-x86_64.sha256" -o "$tmp/gz.sha256"
want=$(cut -d' ' -f1 "$tmp/gz.sha256"); got=$(sha256sum "$tmp/gz" | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "gz: checksum mismatch, not installing" >&2; exit 1; }
mkdir -p "$BIN_DIR"; install -m 0755 "$tmp/gz" "$BIN_DIR/gz"
if [ -z "${GZ_NO_LINKS:-}" ]; then
  # gunzip and zcat links (gz decompresses when it is called by those names); skip them with GZ_NO_LINKS=1
  for n in gunzip zcat; do ln -sf "$BIN_DIR/gz" "$BIN_DIR/$n"; done
fi
echo "gz: installed $BIN_DIR/gz"; "$BIN_DIR/gz" --version | head -1
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) echo "gz: add $BIN_DIR to your PATH";; esac
echo "gz: try   gz -k somefile   |   gz -d somefile.gz   |   gz --help"

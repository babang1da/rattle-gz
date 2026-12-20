#!/bin/sh
# Installer for gz and unpack: puts two static binaries on your PATH, with gunzip, zcat, unxz, xzcat, unzstd and zstdcat links.
#   curl -fsSL https://raw.githubusercontent.com/babang1da/rattle-gz/main/install.sh | sh
# Options (env): GZ_REPO=babang1da/rattle-gz  GZ_VERSION=latest  GZ_BIN_DIR=$HOME/.local/bin  GZ_TOOLS="gz unpack"  GZ_NO_LINKS=1
#                GZ_XZ_LINK=1 (also link `xz` to unpack: only decompression and a basic compressor exist, so it is off by default)
#                GZ_ZSTD_LINK=1 (also link `zstd` to unpack: only decompression exists, so it would shadow the real zstd; off by default)
#                GZ_BASE_URL=<mirror of the release assets>
# Each binary is checked against its published SHA-256 before it is installed. Linux x86-64 only (a Rattle limit; use Docker or WSL elsewhere).
set -eu
REPO=${GZ_REPO:-babang1da/rattle-gz}
VER=${GZ_VERSION:-latest}
BIN_DIR=${GZ_BIN_DIR:-$HOME/.local/bin}
TOOLS=${GZ_TOOLS:-gz unpack}
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo "install: needs Linux x86-64 (use Docker or WSL elsewhere)" >&2; exit 1; }
if [ -n "${GZ_BASE_URL:-}" ]; then base=$GZ_BASE_URL
elif [ "$VER" = latest ]; then base="https://github.com/$REPO/releases/latest/download"; else base="https://github.com/$REPO/releases/download/$VER"; fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$BIN_DIR"
for t in $TOOLS; do
  case $t in gz|unpack) ;; *) echo "install: unknown tool $t (gz or unpack)" >&2; exit 1;; esac
  echo "install: downloading $base/$t-linux-x86_64"
  curl -fsSL "$base/$t-linux-x86_64" -o "$tmp/$t"
  curl -fsSL "$base/$t-linux-x86_64.sha256" -o "$tmp/$t.sha256"
  want=$(cut -d' ' -f1 "$tmp/$t.sha256"); got=$(sha256sum "$tmp/$t" | cut -d' ' -f1)
  [ "$want" = "$got" ] || { echo "install: checksum mismatch for $t, nothing installed for it" >&2; exit 1; }
  install -m 0755 "$tmp/$t" "$BIN_DIR/$t"
  echo "install: installed $BIN_DIR/$t: $("$BIN_DIR/$t" --version | head -1)"
  if [ -z "${GZ_NO_LINKS:-}" ]; then
    case $t in
      gz) for n in gunzip zcat; do ln -sf "$BIN_DIR/gz" "$BIN_DIR/$n"; done ;;
      unpack) for n in unxz xzcat unzstd zstdcat; do ln -sf "$BIN_DIR/unpack" "$BIN_DIR/$n"; done
              [ -z "${GZ_XZ_LINK:-}" ] || ln -sf "$BIN_DIR/unpack" "$BIN_DIR/xz"
              [ -z "${GZ_ZSTD_LINK:-}" ] || ln -sf "$BIN_DIR/unpack" "$BIN_DIR/zstd" ;;
    esac
  fi
done
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) echo "install: add $BIN_DIR to your PATH";; esac
echo "install: try   gz -k somefile   |   unpack archive.tar.xz -C out/   |   unpack check archive.zip --json   |   unzstd file.zst"

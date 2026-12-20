#!/usr/bin/env bash
# Download the xz benchmark inputs and the reference tools, check pinned SHA-256s.
# Usage: bench/fetch-xz-corpora.sh DATA_DIR      (needs curl, sha256sum, tar, xz, python3; about 1 GB of disk)
#   DATA_DIR/linux.tar.xz        Linux 6.12.123 source tarball from kernel.org (xz -6 made by the kernel maintainers)
#   DATA_DIR/silesia.tar.xz      Silesia corpus as a tar, compressed here with `xz -6 -T1`
#   DATA_DIR/silesia-mt.tar.xz   the same with `xz -6 -T4 --block-size=4MiB` (many blocks, for -T)
#   DATA_DIR/7zz                 7-Zip 25.01 static Linux binary (no root needed), only used as a reference decoder
#   DATA_DIR/xz-tests/files      the official test files of tukaani-project/xz (data only, never executed)
set -euo pipefail
d=${1:?usage: bench/fetch-xz-corpora.sh DATA_DIR}
mkdir -p "$d/dl"; cd "$d"
get() { # url file sha256
  [ -s "dl/$2" ] || curl -fsSL --retry 3 -o "dl/$2" "$1"
  echo "$3  dl/$2" | sha256sum -c - >/dev/null || { echo "checksum mismatch for $2 (from $1); not using it" >&2; exit 1; }
}
get https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.12.123.tar.xz linux.tar.xz 392e4f76ff9c70efabf4dc6d35ed340934b8b8c58e1c02fe8e19c53d842d37d5
get http://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip silesia.zip 0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af
get https://www.7-zip.org/a/7z2501-linux-x64.tar.xz 7z.tar.xz 4ca3b7c6f2f67866b92622818b58233dc70367be2f36b498eb0bdeaaa44b53f4
cp dl/linux.tar.xz linux.tar.xz
if [ ! -s silesia.tar.xz ]; then
  rm -rf x && mkdir -p x/silesia
  python3 -I -c "import zipfile; zipfile.ZipFile('dl/silesia.zip').extractall('x/silesia')"
  tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf silesia.tar -C x/silesia .
  xz -6 -T1 -c silesia.tar > silesia.tar.xz
  xz -6 -T4 --block-size=4MiB -c silesia.tar > silesia-mt.tar.xz
  rm -rf x
fi
mkdir -p x7 && tar -xJf dl/7z.tar.xz -C x7 7zz && mv x7/7zz 7zz && rmdir x7
if [ ! -d xz-tests/files ]; then
  git clone --quiet --depth 1 --filter=blob:none --sparse https://github.com/tukaani-project/xz.git xz-tests
  git -C xz-tests sparse-checkout set tests/files
  mv xz-tests/tests/files xz-tests/files-tmp && rm -rf xz-tests/tests && mv xz-tests/files-tmp xz-tests/files
fi
echo "xz-tests commit: $(git -C xz-tests rev-parse HEAD)"
ls -l linux.tar.xz silesia.tar.xz silesia-mt.tar.xz 7zz

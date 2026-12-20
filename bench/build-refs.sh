#!/usr/bin/env bash
# Build the reference tools from source in DIR: libdeflate-gzip (libdeflate 1.27), pigz 2.8 (with zlib 1.3.1), and
# note the system gzip. Needs a C compiler: $CC, or cc/gcc/clang, or `zig cc` (pip install ziglang).
# Usage: bench/build-refs.sh DIR       -> DIR/bin/{libdeflate-gzip,pigz}
set -euo pipefail
d=$(mkdir -p "${1:?usage: bench/build-refs.sh DIR}" && cd "$1" && pwd); cd "$d"
CC=${CC:-}
if [ -z "$CC" ]; then
  for c in cc gcc clang; do command -v $c >/dev/null && { CC=$c; break; }; done
fi
if [ -z "$CC" ] && python3 -m ziglang version >/dev/null 2>&1; then CC="python3 -m ziglang cc"; fi
[ -n "$CC" ] || { echo "no C compiler: install gcc/clang or 'pip install ziglang'" >&2; exit 1; }
AR=${AR:-ar}; [ "${CC#*ziglang}" = "$CC" ] || AR="python3 -m ziglang ar"
get() { [ -s "dl-$2" ] || curl -fsSL --retry 3 -o "dl-$2" "$1"; echo "$3  dl-$2" | sha256sum -c - >/dev/null || { echo "checksum mismatch: $2" >&2; exit 1; }; }
get https://github.com/ebiggers/libdeflate/archive/refs/tags/v1.27.tar.gz libdeflate.tgz ba2050017be82bac2b18b0bb0e27f1991fc2365cbe5ad5582e05371c617ab1cb
get https://github.com/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz zlib.tgz 9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23
get https://github.com/madler/pigz/archive/refs/tags/v2.8.tar.gz pigz.tgz 2f7f6a6986996d21cb8658535fff95f1c7107ddce22b5324f4b41890e2904706
rm -rf libdeflate zlib pigz bin; mkdir -p libdeflate zlib pigz bin
tar xzf dl-libdeflate.tgz -C libdeflate --strip-components=1
tar xzf dl-zlib.tgz -C zlib --strip-components=1
tar xzf dl-pigz.tgz -C pigz --strip-components=1
( cd libdeflate && $CC -O3 -DNDEBUG -D_GNU_SOURCE -I. lib/*.c lib/x86/*.c programs/gzip.c programs/prog_util.c programs/tgetopt.c -o ../bin/libdeflate-gzip )
( cd zlib && $CC -O3 -D_GNU_SOURCE -DHAVE_UNISTD_H -DZ_HAVE_UNISTD_H -c adler32.c compress.c crc32.c deflate.c infback.c inffast.c inflate.c inftrees.c trees.c uncompr.c zutil.c && $AR rcs libz.a *.o )
( cd pigz && $CC -O3 -DNDEBUG -DNOZOPFLI -D_GNU_SOURCE -I../zlib pigz.c yarn.c try.c ../zlib/libz.a -lpthread -lm -o ../bin/pigz )
bin/libdeflate-gzip -V 2>&1 | head -1 || true; bin/pigz --version
echo "built: $d/bin/libdeflate-gzip $d/bin/pigz; system gzip: $(gzip --version | head -1)"

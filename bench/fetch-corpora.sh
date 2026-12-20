#!/usr/bin/env bash
# Download the benchmark corpora from their public sources, check pinned SHA-256s, and lay them out.
# Usage: bench/fetch-corpora.sh DATA_DIR      (needs curl, sha256sum, tar, python3; about 700 MB of disk)
#   DATA_DIR/silesia.tar       Silesia corpus (12 files, sun.aei.polsl.pl), sorted tar with zeroed metadata
#   DATA_DIR/enwik8            first 10^8 bytes of English Wikipedia XML (mattmahoney.net/dc)
#   DATA_DIR/rattle-src.tar    tar of library/, logic/, examples/ of anthropics/rattle at commit 3237c1496 (source code)
#   DATA_DIR/github-events.json  26 MB of GitHub event JSON (json-iterator/test-data)
#   DATA_DIR/nginx.log         7 MB of nginx access log (elastic/examples)
set -euo pipefail
d=${1:?usage: bench/fetch-corpora.sh DATA_DIR}
mkdir -p "$d/dl"; cd "$d"
get() { # url file sha256
  [ -s "dl/$2" ] || curl -fsSL --retry 3 -o "dl/$2" "$1"
  echo "$3  dl/$2" | sha256sum -c - >/dev/null || { echo "checksum mismatch for $2 (from $1); not using it" >&2; exit 1; }
}
get http://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip silesia.zip 0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af
get http://mattmahoney.net/dc/enwik8.zip enwik8.zip 547994d9980ebed1288380d652999f38a14fe291a6247c157c3d33d4932534bc
get https://github.com/anthropics/rattle/archive/3237c1496bb7566637d2bacf51c67d8c984d4e56.tar.gz rattle-src.tar.gz 4e5d430bc3da0ac290af65d97899923e08cb2941e95258d198666c8b752446f0
get https://raw.githubusercontent.com/json-iterator/test-data/master/large-file.json github-events.json 4fc1e52c4e609febd05d75a24c84bc6957fa4d2cfb0d5fbebbac650bdc7ed8c0
get "https://raw.githubusercontent.com/elastic/examples/master/Common%20Data%20Formats/nginx_logs/nginx_logs" nginx.log 526832433ab552466dc8623390fd92dc052b4f301b2eec94836a5c42a46937df
rm -rf x && mkdir -p x/silesia x/enwik8 x/rattle
python3 -I - <<'PY'
import zipfile
zipfile.ZipFile("dl/silesia.zip").extractall("x/silesia")
zipfile.ZipFile("dl/enwik8.zip").extractall("x/enwik8")
PY
tar xzf dl/rattle-src.tar.gz -C x/rattle --strip-components=2 --wildcards '*/rattle/library' '*/rattle/logic' '*/rattle/examples'
t() { tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf "$1" -C "$2" "${@:3}"; }
t silesia.tar x/silesia .
t rattle-src.tar x/rattle .
cp x/enwik8/enwik8 enwik8
cp dl/github-events.json github-events.json
cp dl/nginx.log nginx.log
rm -rf x
ls -l silesia.tar enwik8 rattle-src.tar github-events.json nginx.log
sha256sum silesia.tar enwik8 rattle-src.tar github-events.json nginx.log

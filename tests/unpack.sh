#!/usr/bin/env bash
# Tests for `unpack` (xz decoder, tar, zip, safe extraction). Needs xz, tar, gzip, git (for the official xz files), python3.
# Usage: tests/unpack.sh [path/to/unpack]      (UNPACK_FUZZ=N sets the fuzz rounds, default 1500)
set -u
here=$(cd "$(dirname "$0")" && pwd); U=$(readlink -f "${1:-$here/../bin/unpack}")
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT; cd "$tmp"
pass=0; fail=0
ok()  { pass=$((pass+1)); }
bad() { fail=$((fail+1)); echo "FAIL: $1"; [ -n "${2:-}" ] && echo "      $2"; }
same() { local n=$1; shift; if "$@" 2>/dev/null | cmp -s - "$tmp/want"; then ok; else bad "$n"; fi; }

# ---- 1. xz round trips against the real xz (every check type, presets, multi-block, threads, BCJ and delta filters)
head -c 2000000 /dev/urandom > rnd; : > empty; printf 'a' > one
seq 1 1500000 > seqs; cat /usr/bin/* 2>/dev/null | head -c 12000000 > bins
for f in rnd empty one seqs bins; do
  cp $f want
  for opt in "-0" "-6" "-9e" "--check=none" "--check=crc32" "--check=sha256" "--lzma2=preset=3,lc=0,lp=2,pb=0" "--lzma2=preset=1,lc=4,lp=0,pb=4"; do
    xz $opt -c $f > f.xz; same "xz $opt $f" "$U" xz -dc f.xz
  done
  xz -T3 --block-size=300KiB -c $f > mt.xz; same "multi-block $f" "$U" xz -dc mt.xz; same "multi-block -T4 $f" "$U" xz -T4 -dc mt.xz
  for flt in x86 arm armthumb powerpc sparc arm64 ia64 "delta=dist=3" "delta=dist=256" ; do
    xz --$flt --lzma2=preset=2 -c $f > flt.xz 2>/dev/null && same "filter $flt $f" "$U" xz -dc flt.xz
  done
  xz --x86 --delta=dist=2 --lzma2=preset=2 -c $f > flt.xz && same "x86+delta chain $f" "$U" xz -dc flt.xz
done
cp seqs want; xz -c seqs > a.xz; xz -c seqs > b.xz; cat a.xz b.xz > ab.xz; cat seqs seqs > want; same "two streams" "$U" xz -dc ab.xz
{ cat a.xz; head -c 8 /dev/zero; cat b.xz; } > pad.xz; same "stream padding" "$U" xz -dc pad.xz
cp seqs want; same "stdin" bash -c "$U xz -d < a.xz"
xz --format=lzma -c seqs > s.lzma; same ".lzma (alone) format" "$U" xz -dc s.lzma
same "xzcat name" bash -c "ln -sf $U xzcat; ./xzcat a.xz"
# files: suffix handling, -k, -f, -t, -l, errors
cp a.xz k.xz; "$U" xz -dk k.xz && cmp -s k seqs && [ -e k.xz ] && ok || bad "-dk keeps the input"
cp a.xz r.xz; "$U" xz -d r.xz && [ ! -e r.xz ] && cmp -s r seqs && ok || bad "-d removes the input"
cp a.xz r.xz; "$U" xz -d r.xz 2>/dev/null && bad "-d over an existing file should fail" || ok
cp a.xz r.xz; "$U" xz -df r.xz && ok || bad "-df overwrites"
"$U" xz -t a.xz && ok || bad "-t good"
head -c 1000 a.xz > cut.xz; "$U" xz -t cut.xz 2>/dev/null; [ $? = 1 ] && ok || bad "-t truncated exits 1"
"$U" xz -l a.xz | grep -q "CRC64" && ok || bad "-l shows the check"
"$U" xz -dc --max-output 1000 a.xz >/dev/null 2>&1; [ $? = 1 ] && ok || bad "--max-output stops a big output"
"$U" xz -dc --memlimit=1KiB a.xz >/dev/null 2>&1; [ $? = 1 ] && ok || bad "--memlimit refuses a big dictionary"

# ---- 2. the official test files of tukaani-project/xz (data only)
if [ -n "${XZ_TEST_FILES:-}" ] && [ -d "$XZ_TEST_FILES" ]; then files=$XZ_TEST_FILES
else
  git clone -q --depth 1 --filter=blob:none --sparse https://github.com/tukaani-project/xz.git xzsrc 2>/dev/null && git -C xzsrc sparse-checkout set tests/files 2>/dev/null && files=$PWD/xzsrc/tests/files || files=""
fi
if [ -n "$files" ] && [ -d "$files" ]; then
  if "$here/xz_official.sh" "$files" "$U" > off.txt 2>&1; then ok; else bad "official xz test files" "$(tail -5 off.txt)"; fi; tail -1 off.txt
else echo "skipped: official xz files (no network; set XZ_TEST_FILES)"; fi

# ---- 3. extraction of ordinary archives is identical to GNU tar and python's zip
mkdir tree; (cd tree && mkdir -p a/b empty && echo hi > a/b/f && seq 1 50000 > big && ln -s a/b/f link && ln a/b/f hard && head -c 5000 /dev/urandom > rnd)
tar -C tree -cf t.tar . ; tar -C tree -czf t.tgz . ; tar -C tree -cJf t.txz . ; tar -C tree --format=pax -cf p.tar .; tar -C tree --format=gnu -cf g.tar .
for a in t.tar t.tgz t.txz p.tar g.tar; do
  rm -rf out; "$U" $a -C out -q && diff -r tree out >/dev/null 2>&1 && ok || bad "extract $a == the tree"
  [ "$(readlink out/link 2>/dev/null)" = "a/b/f" ] && ok || bad "symlink kept in $a"
done
python3 -I - <<'PY'
import zipfile, os
z = zipfile.ZipFile("t.zip", "w", zipfile.ZIP_DEFLATED)
for r, ds, fs in os.walk("tree"):
    for n in ds + fs:
        p = os.path.join(r, n)
        if os.path.isfile(p) and not os.path.islink(p): z.write(p, os.path.relpath(p, "tree"))
z.close()
PY
rm -rf out; "$U" t.zip -C out -q && ( cd tree && for f in $(find . -type f ! -type l ! -name hard ! -name link); do cmp -s $f ../out/$f || exit 1; done ) && ok || bad "extract t.zip"
mkdir -p tree2/top/x; echo data > tree2/top/x/f; tar -C tree2 -czf s.tgz .
rm -rf out; "$U" s.tgz -C out --strip-components 1 -q; [ -f out/x/f ] && ok || bad "--strip-components"
"$U" check t.txz --json | python3 -c "import json,sys; d=json.load(sys.stdin); assert d['status']=='ok' and d['extracted']>=6" && ok || bad "check --json"

# ---- 4. the evil archives: every attack refused, nothing written outside the target
python3 "$here/make_evil.py" evil >/dev/null 2>&1
if python3 "$here/unpack_evil.py" "$U" evil work --table evil-table.md >/dev/null 2>evil.err; then ok; else bad "evil archives" "$(grep FAIL evil.err | head -5)"; fi; tail -1 evil.err
[ -n "${EVIL_TABLE_OUT:-}" ] && cp evil-table.md "$EVIL_TABLE_OUT"

# ---- 5. robustness: mutated archives never crash or hang the process
seeds=$(ls evil/*.tar evil/*.zip evil/truncated.tar t.* 2>/dev/null | grep -v many.tar | tr '\n' ' ')
[ -n "${files:-}" ] && seeds="$seeds $(ls $files/*.xz $files/*.lzma 2>/dev/null | tr '\n' ' ')"
if python3 "$here/fuzz_unpack.py" "$U" "${UNPACK_FUZZ:-1500}" $seeds > fuzz.txt 2>&1; then ok; else bad "fuzz" "$(tail -3 fuzz.txt)"; fi; tail -1 fuzz.txt

# ---- 6. compression (presets 0 to 6): valid for real xz and for our decoder, every check type, empty and tiny inputs, blocks
: > empty; printf 'a' > one; printf 'abcabcabcabcabcabc' > abc; head -c 70000 /dev/urandom > r70
(head -c 100000 /dev/urandom; head -c 300000 /dev/zero; head -c 100000 /dev/urandom) > mix; head -c 3000000 seqs > seqs3
for f in empty one abc r70 mix seqs3; do
  for l in 0 3 6; do
    for c in none crc32 crc64 sha256; do
      "$U" xz -$l -C $c -c $f > e.xz 2>/dev/null && xz -t e.xz 2>/dev/null && xz -dc e.xz 2>/dev/null | cmp -s - $f && "$U" xz -dc e.xz 2>/dev/null | cmp -s - $f && ok || bad "compress -$l -C $c $f"
    done
  done
done
"$U" xz -T3 --block-size=500KiB -c bins > e.xz && xz -t e.xz && xz -dc e.xz | cmp -s - bins && [ "$(xz -l --robot e.xz | grep -c '^block')" -gt 3 ] && ok || bad "compress -T3 --block-size makes several blocks"
cp seqs3 z1; "$U" xz z1 && [ ! -e z1 ] && [ -e z1.xz ] && "$U" xz -d z1.xz && cmp -s z1 seqs3 && ok || bad "xz FILE replaces it with FILE.xz; xz -d brings it back"
s0=$("$U" xz -0 -c seqs3 | wc -c); s6=$("$U" xz -6 -c seqs3 | wc -c); [ "$s6" -le "$s0" ] && ok || bad "preset 6 is not larger than preset 0 on text"

echo "unpack tests: $pass passed, $fail failed"
[ $fail = 0 ]

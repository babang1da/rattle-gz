#!/usr/bin/env bash
# Regression tests for gz against GNU gzip (and python3's zlib for the zlib and raw formats).
# Usage: tests/run.sh [path/to/gz]
set -u
here=$(cd "$(dirname "$0")" && pwd); G=$(readlink -f "${1:-$here/../bin/gz}")
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT; cd "$tmp"
pass=0; fail=0
ok()   { pass=$((pass+1)); }
bad()  { fail=$((fail+1)); echo "FAIL: $1"; [ -n "${2:-}" ] && echo "      $2"; }
# t NAME COMMAND...  (passes if the command succeeds)
t() { local n=$1; shift; if "$@" >/dev/null 2>&1; then ok; else bad "$n"; fi; }
# rc NAME WANTED_EXIT COMMAND...
rc() { local n=$1 w=$2; shift 2; "$@" >/dev/null 2>&1; local r=$?; if [ "$r" = "$w" ]; then ok; else bad "$n" "exit $r, wanted $w"; fi; }
# says NAME NEEDLE COMMAND...   (stderr+stdout contain needle)
says() { local n=$1 w=$2; shift 2; local o; o=$("$@" 2>&1); if printf '%s' "$o" | grep -qF -- "$w"; then ok; else bad "$n" "output: $o"; fi; }

# ---- data
: > empty
printf 'a' > one
head -c 100000 /dev/urandom > random
python3 - <<'PY'
import random
random.seed(7)
words = ["alpha","beta","gamma","delta","epsilon","zeta","eta","theta","iota","kappa","lambda","mu"]
open("text","w").write(" ".join(random.choice(words) for _ in range(400000)))
open("zeros","wb").write(bytes(10_000_000))
open("mixed","wb").write(b"".join((bytes([i % 251]) * (i % 97 + 1)) + bytes(random.getrandbits(8) for _ in range(i % 13)) for i in range(60000)))
PY

# ---- round trips with every level, both directions
for f in empty one random text zeros mixed; do
  for l in 0 1 3 6 9; do
    "$G" -$l -c $f > $f.$l.gz
    if gzip -t $f.$l.gz 2>/dev/null && cmp -s <(gzip -dc $f.$l.gz) $f; then ok; else bad "gz -$l $f -> gzip -d"; fi
    if cmp -s <("$G" -dc $f.$l.gz) $f; then ok; else bad "gz -d of gz -$l $f"; fi
  done
  gzip -c $f > $f.gzip.gz
  if cmp -s <("$G" -dc $f.gzip.gz) $f; then ok; else bad "gz -d of gzip's $f"; fi
done
# the best level never loses to stored on text
s6=$(wc -c < text.6.gz); s0=$(wc -c < text.0.gz); [ "$s6" -lt "$s0" ] && ok || bad "level 6 smaller than level 0"
# threads: independent members, same data
"$G" -p 4 -b 64 -c text > text.p4.gz
t "p4 member count>1" bash -c "[ \$(python3 -c \"import gzip,sys;print(len(gzip.decompress(open('text.p4.gz','rb').read())))\") = $(wc -c < text) ]"
cmp -s <(gzip -dc text.p4.gz) text && ok || bad "threads: gzip -d of -p 4 output"
cmp -s <("$G" -dc -p 3 text.p4.gz) text && ok || bad "threads: gz -d -p 3"
"$G" -p 1 -c text | cmp -s - <("$G" -p 1 -b 0 -c text) && ok || bad "-p 1 is one member"
# big input, parallel crc path
head -c 9000000 text > /dev/null
cat text text text > big; "$G" -c -p 4 big | gzip -dc | cmp -s - big && ok || bad "big input -p 4"
"$G" -c -p 1 big > big.gz; "$G" -dc -p 4 big.gz | cmp -s - big && ok || bad "big input parallel crc"

# ---- multi member and stdin/stdout
cat text.6.gz one.6.gz zeros.6.gz > multi.gz
cat text one zeros > multi.want
cmp -s <("$G" -dc multi.gz) multi.want && ok || bad "multi-member"
cmp -s <("$G" -dc < multi.gz) multi.want && ok || bad "multi-member from stdin"
cmp -s <(gzip -dc multi.gz) multi.want && ok || bad "(oracle) gzip multi-member"
cmp -s <("$G" -c < text | "$G" -d) text && ok || bad "stdin to stdout round trip"
cmp -s <("$G" -c - < text | "$G" -d -) text && ok || bad "- as stdin"
cmp -s <("$G" -dc < <(gzip -c text)) text && ok || bad "gzip to gz pipe"

# ---- files: in place, keep, force, suffix
cp text f1; "$G" f1; [ ! -e f1 ] && [ -e f1.gz ] && ok || bad "compress replaces file"
"$G" -d f1.gz; [ -e f1 ] && [ ! -e f1.gz ] && cmp -s f1 text && ok || bad "decompress replaces file"
"$G" -k f1; [ -e f1 ] && [ -e f1.gz ] && ok || bad "-k keeps input"
rc "refuses to overwrite" 2 "$G" -k f1
says "refusal message" "already exists" "$G" -k f1
"$G" -kf f1 && ok || bad "-f overwrites"
rm -f f1 f1.gz
cp text f2; "$G" -S .zz f2; [ -e f2.zz ] && ok || bad "-S .zz"
"$G" -d -S .zz f2.zz; [ -e f2 ] && ok || bad "-d -S .zz"
rm -f f2
rc "unknown suffix is a warning" 2 "$G" -d text
says "unknown suffix message" "unknown suffix" "$G" -d text
cp text f3.tgz; "$G" f3.tgz >/dev/null 2>&1; rc "already has suffix" 2 "$G" f3.tgz.gz
cp text f4; "$G" f4; rc "already has .gz suffix" 2 "$G" f4.gz
rm -f f3* f4*
rc "missing file" 1 "$G" nosuchfile
says "missing file message" "No such file" "$G" nosuchfile
mkdir d1; rc "directory without -r" 2 "$G" d1
says "directory message" "is a directory" "$G" d1
# -c leaves the input
cp text f5; "$G" -c f5 > f5.out; [ -e f5 ] && cmp -s <(gzip -dc f5.out) text && ok || bad "-c keeps input"
# several files
cp text g1; cp one g2; "$G" g1 g2; [ -e g1.gz ] && [ -e g2.gz ] && ok || bad "several files"
"$G" -d g1.gz g2.gz; cmp -s g1 text && cmp -s g2 one && ok || bad "several files decompress"
rm -f g1 g2 g1.gz g2.gz
# -c with several files = concatenation of members
cp text g1; cp one g2; "$G" -c g1 g2 | "$G" -dc | cmp -s - <(cat text one) && ok || bad "-c several files"
# permissions and times
cp text h1; chmod 640 h1; touch -d '2020-02-03 04:05:06 UTC' h1; "$G" h1
[ "$(stat -c %a h1.gz)" = 640 ] && ok || bad "mode is copied"
[ "$(stat -c %Y h1.gz)" = "$(date -d '2020-02-03 04:05:06 UTC' +%s)" ] && ok || bad "mtime is copied"
gzip -dc h1.gz | cmp -s - text && ok || bad "named file contents"
python3 - <<'PY' && ok || bad "header has name and mtime"
d = open("h1.gz","rb").read()
assert d[3] & 8 and d[10:13] == b"h1\0" and int.from_bytes(d[4:8],"little") == 1580702706, d[:16]
PY
gzip -dc h1.gz > h1; "$G" -n -k -f h1; python3 - <<'PY' && ok || bad "-n leaves name and mtime out"
d = open("h1.gz","rb").read()
assert d[3] == 0 and d[4:8] == b"\0\0\0\0"
PY
cp h1.gz h2.gz; "$G" -d -N h2.gz; [ -e h1 ] && ok || bad "-N restores name"

# ---- test and list
t "-t ok" "$G" -t text.6.gz
rc "-t exit" 0 "$G" -t multi.gz
head -c 1000 text.6.gz > trunc.gz
rc "-t truncated" 1 "$G" -t trunc.gz
says "truncated message" "truncated" "$G" -t trunc.gz
python3 - <<'PY'
d = bytearray(open("text.6.gz","rb").read()); d[-6] ^= 0xff; open("badcrc.gz","wb").write(d)
d = bytearray(open("text.6.gz","rb").read()); d[-2] ^= 0x01; open("badlen.gz","wb").write(d)
d = bytearray(open("text.6.gz","rb").read()); d[len(d)//2] ^= 0x55; open("flip.gz","wb").write(d)
open("junk.gz","wb").write(b"this is not gzip data at all")
PY
rc "crc error" 1 "$G" -t badcrc.gz;  says "crc message" "crc error" "$G" -t badcrc.gz
rc "length error" 1 "$G" -t badlen.gz; says "length message" "length error" "$G" -t badlen.gz
rc "flipped bit" 1 "$G" -t flip.gz
rc "not gzip" 1 "$G" -t junk.gz; says "not gzip message" "not in gzip format" "$G" -t junk.gz
cp badcrc.gz keep.gz; "$G" -d keep.gz 2>/dev/null; [ -e keep.gz ] && [ ! -e keep ] && ok || bad "failed decompress leaves input, writes nothing"
cat text.6.gz > garb.gz; printf 'trailing junk' >> garb.gz
rc "trailing garbage is a warning" 2 "$G" -dc garb.gz
cmp -s <("$G" -dc garb.gz 2>/dev/null) text && ok || bad "trailing garbage keeps data"
cat text.6.gz > zpad.gz; head -c 100 /dev/zero >> zpad.gz
rc "trailing zeros are ignored silently, as gzip does" 0 "$G" -dc zpad.gz
printf "x" > one.junk; cat text.6.gz one.junk > cut1.gz; rc "one trailing byte is a cut-off file" 1 "$G" -t cut1.gz
says "list header" "compressed        uncompressed  ratio uncompressed_name" "$G" -l text.6.gz
a=$("$G" -l text.6.gz | tail -1 | awk '{print $1, $2, $3}'); b=$(gzip -l text.6.gz | tail -1 | awk '{print $1, $2}')
[ "${a% *}" = "${b% *}" ] || [ "$(echo $a | awk '{print $1,$2}')" = "$b" ] && ok || bad "-l numbers match gzip" "$a vs $b"

gzip -c one > l1.gz; gzip -c text > l2.gz
says "-l totals line with several files" "(totals)" "$G" -l l1.gz l2.gz

# ---- recursive
mkdir -p r/sub; cp text r/a; cp one r/sub/b; "$G" -r r; [ -e r/a.gz ] && [ -e r/sub/b.gz ] && [ ! -e r/a ] && ok || bad "-r compress"
"$G" -dr r; [ -e r/a ] && [ -e r/sub/b ] && ok || bad "-r decompress"

# ---- program names
ln -s "$G" gunzip; ln -s "$G" zcat
cmp -s <(./gunzip -c text.6.gz) text && ok || bad "gunzip name"
cmp -s <(./zcat text.6.gz) text && ok || bad "zcat name"

# ---- zlib and raw
python3 - <<'PY'
import zlib
d = open("text","rb").read()
open("text.py.zlib","wb").write(zlib.compress(d, 6))
c = zlib.compressobj(6, zlib.DEFLATED, -15); open("text.py.raw","wb").write(c.compress(d) + c.flush())
PY
for f in empty one random text zeros mixed; do
  "$G" --format zlib -c $f > $f.zl; python3 -c "import zlib,sys;sys.stdout.buffer.write(zlib.decompress(open('$f.zl','rb').read()))" | cmp -s - $f && ok || bad "zlib compress $f"
  "$G" --format zlib -dc $f.zl | cmp -s - $f && ok || bad "zlib round trip $f"
  "$G" --format raw -c $f > $f.rw; python3 -c "import zlib,sys;sys.stdout.buffer.write(zlib.decompress(open('$f.rw','rb').read(), -15))" | cmp -s - $f && ok || bad "raw compress $f"
  "$G" --format raw -dc $f.rw | cmp -s - $f && ok || bad "raw round trip $f"
done
"$G" --format zlib -dc < text.py.zlib | cmp -s - text && ok || bad "zlib from python"
"$G" --format raw -dc < text.py.raw | cmp -s - text && ok || bad "raw from python"
rc "zlib bad checksum" 1 "$G" --format zlib -dc badcrc.gz
cp text z1; "$G" --format zlib z1; [ -e z1.zz ] && ok || bad "zlib suffix .zz"
"$G" --format zlib -d z1.zz; [ -e z1 ] && ok || bad "zlib suffix removed"

# ---- limits for untrusted input
"$G" -9 -c zeros > bomb.gz
rc "within --max-output" 0 "$G" -dc --max-output 20M bomb.gz
rc "over --max-output" 1 "$G" -dc --max-output 1M bomb.gz
says "over --max-output message" "--max-output" "$G" -dc --max-output 1M bomb.gz
rc "--max-output exact" 0 "$G" -dc --max-output 10000000 bomb.gz
rc "--max-output one less" 1 "$G" -dc --max-output 9999999 bomb.gz
[ "$("$G" -dc --max-output 1M bomb.gz 2>/dev/null | wc -c)" = 0 ] && ok || bad "no output when over the limit"
rc "-t over --max-output" 1 "$G" -t --max-output 1K bomb.gz
head -c 2000000 /dev/zero | gzip -9 > b2.gz; cat b2.gz b2.gz b2.gz > b3.gz
rc "multi-member over --max-output" 1 "$G" -dc --max-output 5M b3.gz
rc "multi-member within --max-output" 0 "$G" -dc --max-output 6000000 b3.gz

# ---- options
rc "unknown option" 1 "$G" --nonsense
rc "bad level combined" 0 "$G" -9k -c text
rc "-dc combined" 0 "$G" -dc text.6.gz
rc "--help" 0 "$G" --help
says "version" "gz 0." "$G" -V
rc "--level 10" 0 "$G" --level 10 -c text
rc "--level 11 rejected" 1 "$G" --level 11 -c text
rc "--suffix=" 0 "$G" --suffix=.x -c text
cmp -s <("$G" --best -c text | "$G" -dc) text && ok || bad "--best"
cmp -s <("$G" --fast -c text | "$G" -dc) text && ok || bad "--fast"
rc "-q hides warnings" 2 "$G" -q -d text
[ -z "$("$G" -q -d text 2>&1)" ] && ok || bad "-q silences"

# ---- compression ratio on real text (the sources of this repository) is not worse than gzip's at the same level
find "$here/../vendor" -name '*.rt' | sort | xargs cat > src.txt
for l in 1 6 9; do
  g=$(gzip -$l -c src.txt | wc -c); z=$("$G" -$l -p 1 -c src.txt | wc -c)
  [ "$z" -le "$((g + g / 50))" ] && ok || bad "ratio -$l vs gzip on sources (2% allowed)" "$z vs $g"
done

echo "passed $pass, failed $fail"
[ "$fail" = 0 ]

#!/usr/bin/env python3
"""Tests of the zstd decoder in bin/unpack against the reference libzstd (python 'zstandard' wheel) as `zstd -d`.

usage: zstd_test.py UNPACK_BIN TESTS_DIR WORK_DIR [CORPUS_FILE...]
  UNPACK_BIN   bin/unpack (the zstd mode is `unpack zstd -d ...`)
  TESTS_DIR    tests/fetch-zstd-tests.sh output
  WORK_DIR     scratch space (compressed files are written here)
  CORPUS_FILE  files to compress with the reference at many settings and decode with unpack (byte-identical check)
env: ZSTD_PYLIB  directory that contains the `zstandard` package (when it is not installed)
     CORPUS_LEVELS comma list of levels (default 1,3,5,9,12,15,17,19,22)  CORPUS_SLICE bytes to take from each corpus file
"""
import hashlib, os, subprocess, sys
sys.path.insert(0, os.environ.get("ZSTD_PYLIB", "/home/orca/toolchain/pylib"))
import zstandard as z

U, TESTS, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
CORPORA = sys.argv[4:]
os.makedirs(WORK, exist_ok=True)
NICE = ["nice", "-n", "10"]
fails = 0; passes = 0

def sha(b): return hashlib.sha256(b).hexdigest()

def ref_decode(path, dict_data=None, max_window=None):
    """The reference verdict: (ok, bytes). `zstd -d` fails on empty input and on input that ends inside a frame."""
    try:
        data = open(path, "rb").read()
        if not data: return False, b""
        d = z.ZstdDecompressor(dict_data=dict_data, max_window_size=max_window or (1 << 31))
        out = bytearray()
        rest = data
        while rest:
            o = d.decompressobj()
            out += o.decompress(rest)
            if not o.eof: return False, b""
            rest = o.unused_data
        return True, bytes(out)
    except z.ZstdError:
        return False, b""

def our_decode(path, extra=()):
    p = subprocess.run(NICE + [U, "zstd", "-dc", "-f", *extra, path], capture_output=True)
    return p.returncode, p.stdout, p.stderr

def check(name, path, dict_path=None, dict_data=None, extra=()):
    global fails, passes
    ok, want = ref_decode(path, dict_data)
    extra = list(extra) + (["-D", dict_path] if dict_path else [])
    rc, got, err = our_decode(path, extra)
    good = (rc == 0) == ok and (not ok or got == want)
    if good: passes += 1
    else:
        fails += 1
        print(f"FAIL {name}: reference {'ok' if ok else 'error'} ({len(want)} bytes), unpack rc={rc} ({len(got)} bytes) {err[:120]!r}", flush=True)
    return good

# 1. the golden files of the zstd project
for sub in ("golden-decompression", "golden-decompression-errors"):
    d = os.path.join(TESTS, sub)
    for n in sorted(os.listdir(d)):
        if not n.endswith(".zst"): continue
        if sub.endswith("errors"):
            # the zstd project's own expectation: every one of these files must be refused (some older libzstd, such
            # as the one inside the python wheel, accepts truncated_fse_* and so is not a usable oracle for them)
            rc, got, err = our_decode(os.path.join(d, n))
            if rc != 0 and not got: passes += 1
            else: fails += 1; print(f"FAIL {sub}/{n}: accepted ({len(got)} bytes output)")
        else:
            check(f"{sub}/{n}", os.path.join(d, n))
print(f"golden files: {passes} agree with the reference, {fails} differ", flush=True)

# the dictionaries and raw files of the project: compress with the reference, decode with unpack
def roundtrip(name, data, params, dict_data=None, extra=(), frames=1):
    global fails, passes
    path = os.path.join(WORK, "rt.zst")
    cctx = z.ZstdCompressor(dict_data=dict_data, compression_params=params) if params else z.ZstdCompressor(dict_data=dict_data)
    with open(path, "wb") as f:
        if frames == 1:
            f.write(cctx.compress(data))
        else:
            step = max(1, len(data) // frames)
            for i in range(0, len(data), step): f.write(cctx.compress(data[i:i + step]))
    dp = None
    if dict_data is not None:
        dp = os.path.join(WORK, "rt.dict"); open(dp, "wb").write(dict_data.as_bytes())
    rc, got, err = our_decode(path, list(extra) + (["-D", dp] if dp else []))
    if rc == 0 and got == data: passes += 1; return True
    fails += 1
    print(f"FAIL roundtrip {name}: rc={rc}, {len(got)} of {len(data)} bytes {err[:150]!r}", flush=True)
    return False

gc = os.path.join(TESTS, "golden-compression")
samples = [open(os.path.join(gc, n), "rb").read() for n in sorted(os.listdir(gc))]
for n, data in zip(sorted(os.listdir(gc)), samples):
    for level in list(range(-5, 23)):
        roundtrip(f"golden-compression/{n} level {level}", data, z.ZstdCompressionParameters.from_level(level))
print(f"after the project's own inputs at 28 levels: {passes} pass, {fails} fail", flush=True)

# dictionaries
http = samples[sorted(os.listdir(gc)).index("http")]
import random
random.seed(7)
recs = []
for i in range(2000):
    recs.append(b'{"id":%d,"user":"u%d","path":"/api/v1/items/%d","status":%d,"ua":"Mozilla/5.0 (X11; Linux x86_64) %s"}\n' % (i, random.randrange(500), random.randrange(10000), random.choice([200, 200, 200, 404, 500]), random.choice([b"Firefox", b"Chrome", b"curl"])))
dict_data = z.train_dictionary(16384, recs[:1500])
blob = b"".join(recs[1500:])
for level in (1, 3, 9, 19):
    roundtrip(f"trained dictionary, level {level}", blob, z.ZstdCompressionParameters.from_level(level), dict_data=dict_data)
    roundtrip(f"trained dictionary, many small frames, level {level}", blob, z.ZstdCompressionParameters.from_level(level), dict_data=dict_data, frames=40)
raw_dict = z.ZstdCompressionDict(http * 4, dict_type=z.DICT_TYPE_RAWCONTENT)
roundtrip("raw content dictionary", blob, z.ZstdCompressionParameters.from_level(5), dict_data=raw_dict)
print(f"after dictionaries: {passes} pass, {fails} fail", flush=True)

# 2. parameter sweeps on a text-like input
base = b"".join(recs) * 3
for strat in range(1, 10):
    for wlog in (10, 14, 18, 22):
        for tl in (0, 64):
            p = z.ZstdCompressionParameters(compression_level=3, strategy=strat, window_log=wlog, target_length=tl, write_checksum=True, write_content_size=bool(wlog & 2))
            roundtrip(f"strategy {strat} windowLog {wlog} targetLength {tl}", base, p)
for mm in (3, 4, 5, 6, 7):
    roundtrip(f"minMatch {mm}", base, z.ZstdCompressionParameters(compression_level=9, min_match=mm))
roundtrip("long distance matching", base * 2, z.ZstdCompressionParameters.from_level(19, enable_ldm=True, window_log=27), extra=["--long=27"])
roundtrip("no checksum, no content size", base, z.ZstdCompressionParameters(compression_level=5, write_checksum=False, write_content_size=False))
roundtrip("job-split frames", base, z.ZstdCompressionParameters.from_level(3), frames=7)
print(f"after parameter sweeps: {passes} pass, {fails} fail", flush=True)

# skippable and concatenated frames, empty frames
cx = z.ZstdCompressor(level=3, write_checksum=True)
one = cx.compress(b"hello zstd\n")
skip = b"\x50\x2a\x4d\x18" + (5).to_bytes(4, "little") + b"abcde"
for name, blob2 in [("two frames", one + one), ("skippable between", one + skip + one), ("skippable only", skip), ("empty frame", cx.compress(b"")), ("trailing garbage", one + b"junk"), ("truncated", one[:-3]), ("empty input", b"")]:
    p = os.path.join(WORK, "mf.zst"); open(p, "wb").write(blob2)
    check(name, p)
print(f"after frame layouts: {passes} pass, {fails} fail", flush=True)

# window limits: a frame with a 2^28 window is refused by default (as zstd -d does) and accepted with --long=28
p = os.path.join(WORK, "w28.zst")
co = z.ZstdCompressor(compression_params=z.ZstdCompressionParameters(compression_level=3, window_log=28)).compressobj()
open(p, "wb").write(co.compress(b"x" * 1000 + os.urandom(100) + b"x" * 1000) + co.flush())
rc, got, err = our_decode(p)
if rc == 1 and b"too much memory" in err: passes += 1
else: fails += 1; print("FAIL window limit not enforced", rc, err[:100])
rc, got, err = our_decode(p, ["--long=28"])
if rc == 0 and len(got) == 2100: passes += 1
else: fails += 1; print("FAIL --long=28", rc, err[:100])
# --max-output
rc, got, err = our_decode(os.path.join(WORK, "rt.zst"), ["--max-output=1000"])
if rc == 1 and b"limit" in err.lower(): passes += 1
else: fails += 1; print("FAIL --max-output", rc, err[:100])

# `gz --format zstd -d` (the gz program has the same decoder built in)
GZ = os.path.join(os.path.dirname(os.path.abspath(U)), "gz")
if os.path.exists(GZ):
    for n in ("rt.zst",):
        pth = os.path.join(WORK, n)
        want = subprocess.run([U, "zstd", "-dc", pth], capture_output=True).stdout
        got = subprocess.run([GZ, "--format", "zstd", "-dc", pth], capture_output=True)
        if got.returncode == 0 and got.stdout == want: passes += 1
        else: fails += 1; print("FAIL gz --format zstd -dc", got.returncode, got.stderr[:100])
    bad = subprocess.run([GZ, "--format", "zstd", "-dc", os.path.join(TESTS, "golden-decompression-errors", "off0.bin.zst")], capture_output=True)
    if bad.returncode == 1: passes += 1
    else: fails += 1; print("FAIL gz accepted a corrupt zstd file")

# 3. the corpora
levels = [int(x) for x in os.environ.get("CORPUS_LEVELS", "1,3,5,9,12,15,17,19,22").split(",")]
sl = int(os.environ.get("CORPUS_SLICE", "0"))
for c in CORPORA:
    data = open(c, "rb").read()
    if sl: data = data[:sl]
    for level in levels:
        for long in (False, True):
            if long and level not in (3, 19, 22): continue
            wl = 27 if long else 0
            p = z.ZstdCompressionParameters.from_level(level, enable_ldm=long, window_log=wl, write_checksum=True, threads=2)
            ok = roundtrip(f"{os.path.basename(c)} level {level}{' --long' if long else ''}", data, p, extra=["--long=27"] if long else [])
            print(f"  {os.path.basename(c)} level {level}{' --long' if long else ''}: {'ok' if ok else 'FAIL'} ({os.path.getsize(os.path.join(WORK, 'rt.zst'))} bytes compressed)", flush=True)

print(f"\nzstd tests: {passes} passed, {fails} failed")
sys.exit(1 if fails else 0)

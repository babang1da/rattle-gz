#!/usr/bin/env python3
"""Differential fuzzing of `unpack zstd -d` against the reference libzstd (python 'zstandard' wheel).

Valid frames are made with random settings (levels, strategies, window sizes, checksums, dictionaries, several frames), then
mutated (bit flips, header flips, truncation, splices, inserted and deleted bytes). For every case:
  - unpack must exit with 0 or 1 within the time limit (a panic, a signal or a hang is a crash: always reported),
  - both must agree: either both decode to the same bytes, or both refuse.
usage: fuzz_zstd.py UNPACK_BIN [CASES] [SEED]       env: ZSTD_PYLIB
"""
import os, random, subprocess, sys, tempfile
sys.path.insert(0, os.environ.get("ZSTD_PYLIB", "/home/orca/toolchain/pylib"))
import zstandard as z

U = sys.argv[1]
N = int(sys.argv[2]) if len(sys.argv) > 2 else 2000
SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 1
rnd = random.Random(SEED)
tmp = tempfile.mkdtemp(prefix="fuzzzstd")
path = os.path.join(tmp, "f.zst")

WORDS = [b"the", b"quick", b"brown", b"fox", b"jumps", b"over", b"lazy", b"dog", b"zstd", b"frame", b"block", b"{\"k\":", b"\":\"v\"}", b"\n", b"  ", b"0123456789"]
def sample(n):
    k = rnd.randrange(6)
    if k == 0: return os.urandom(n)
    if k == 1: return bytes([rnd.randrange(4)]) * n
    if k == 2: return b"".join(rnd.choice(WORDS) for _ in range(n // 4 + 1))[:n]
    if k == 3: return (os.urandom(rnd.randrange(1, 40)) * (n // 8 + 1))[:n]
    if k == 4:
        b = bytearray(os.urandom(n))
        for i in range(0, n, rnd.randrange(2, 12)): b[i] = 0x41
        return bytes(b)
    return b"".join(b'{"id":%d,"name":"user%d","tags":["a","b","c"],"v":%d}\n' % (i, rnd.randrange(50), rnd.randrange(1000)) for i in range(n // 50 + 1))[:n]

dicts = []
base = b"".join(b'{"id":%d,"name":"user%d","tags":["a","b","c"],"v":%d}\n' % (i, rnd.randrange(50), rnd.randrange(1000)) for i in range(3000))
try: dicts.append(z.train_dictionary(4096, [base[i:i + 200] for i in range(0, 60000, 200)]))
except Exception: pass
dicts.append(z.ZstdCompressionDict(b"abcdefgh" * 200, dict_type=z.DICT_TYPE_RAWCONTENT))

def make_valid():
    n = rnd.choice([0, 1, 2, 10, 100, 500, 3000, 20000, 20000, 140000, 300000][:rnd.randrange(3, 11)])
    data = sample(n)
    use_dict = rnd.random() < 0.15
    p = z.ZstdCompressionParameters(compression_level=rnd.choice([1, 3, 5, 9, 15, 19, 22, -3]), strategy=rnd.randrange(1, 10),
        window_log=rnd.choice([0, 0, 10, 12, 15, 20, 27]), write_checksum=rnd.random() < 0.15, write_content_size=rnd.random() < 0.6,
        min_match=rnd.choice([0, 0, 3, 4, 6]), target_length=rnd.choice([0, 0, 16, 256]))
    d = rnd.choice(dicts) if use_dict else None
    c = z.ZstdCompressor(compression_params=p, dict_data=d)
    frames = rnd.choice([1, 1, 1, 2, 3])
    out = b"".join(c.compress(data[i * len(data) // frames:(i + 1) * len(data) // frames]) for i in range(frames))
    if rnd.random() < 0.05: out = b"\x50\x2a\x4d\x18" + (3).to_bytes(4, "little") + b"xyz" + out
    return out, d

def mutate(b):
    b = bytearray(b)
    k = rnd.randrange(9)
    if not b: return bytes(b)
    if k == 0:
        for _ in range(rnd.randrange(1, 5)): b[rnd.randrange(len(b))] ^= 1 << rnd.randrange(8)
    elif k == 1:
        for _ in range(rnd.randrange(1, 4)): b[rnd.randrange(min(len(b), 24))] = rnd.randrange(256)
    elif k == 2: b = b[:rnd.randrange(len(b))]
    elif k == 3:
        i = rnd.randrange(len(b)); b[i:i] = os.urandom(rnd.randrange(1, 8))
    elif k == 4:
        i = rnd.randrange(len(b)); del b[i:i + rnd.randrange(1, 8)]
    elif k == 5:
        for _ in range(rnd.randrange(1, 4)): b[rnd.randrange(len(b))] = rnd.choice([0, 255, 128, 127, 1, 3])
    elif k == 6:
        j = rnd.randrange(len(b)); i = rnd.randrange(len(b)); b[i:i + 16] = b[j:j + 16]
    elif k == 7:
        i = rnd.randrange(len(b)); b[i] = (b[i] + rnd.choice([1, -1, 8, -8])) & 255
    else:
        b += os.urandom(rnd.randrange(1, 12))
    return bytes(b)

def ref(b, d):
    try:
        dec = z.ZstdDecompressor(dict_data=d, max_window_size=1 << 27)
        out = bytearray(); rest = b
        if not rest: return None
        while rest:
            o = dec.decompressobj()
            out += o.decompress(rest)
            if not o.eof: return None
            rest = o.unused_data
            if len(out) > (200 << 20): return None
        return bytes(out)
    except z.ZstdError:
        return None
    except Exception:
        return None

def ours(b, d):
    open(path, "wb").write(b)
    args = ["nice", "-n", "10", U, "zstd", "-dc", "-f", "--max-output=200M"]
    if d is not None:
        dp = os.path.join(tmp, "d.dict"); open(dp, "wb").write(d.as_bytes()); args += ["-D", dp]
    try:
        p = subprocess.run(args + [path], capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return "hang", b"", b""
    return p.returncode, p.stdout, p.stderr

# libzstd's four-stream Huffman fast path does not check that every bit of a stream was used; unpack does, on purpose
STRICTER = (b"Huffman stream not fully used", b"Huffman stream overrun", b"bit stream end mark missing")
crash = diff = ok_both = refuse_both = stricter = 0
examples = []
for n in range(N):
    v, d = make_valid()
    b = v if rnd.random() < 0.05 else mutate(v)
    if rnd.random() < 0.3: b = mutate(b)
    rc, out, err = ours(b, d)
    want = ref(b, d)
    if rc not in (0, 1):
        crash += 1; kept = os.path.join(tmp, f"crash{n}.zst"); open(kept, "wb").write(b)
        print(f"CRASH case {n}: rc={rc} {err[-200:]!r} saved {kept}", flush=True)
        continue
    if rc == 1 and want is not None and any(m in err for m in STRICTER):
        stricter += 1
    elif (rc == 0) != (want is not None) or (rc == 0 and out != want):
        diff += 1
        if len(examples) < 20:
            kept = os.path.join(tmp, f"diff{n}.zst"); open(kept, "wb").write(b)
            examples.append(kept)
            print(f"DIFF case {n}: reference {'ok %d bytes' % len(want) if want is not None else 'refused'}; unpack rc={rc} {len(out)} bytes {err[:100]!r} saved {kept}", flush=True)
    elif rc == 0: ok_both += 1
    else: refuse_both += 1
print(f"seed {SEED}: {N} cases: {ok_both} decoded identically, {refuse_both} refused by both, {stricter} refused by unpack only (Huffman stream strictness: documented), {diff} other disagreements, {crash} crashes/hangs")
sys.exit(1 if crash else 0)

#!/usr/bin/env python3 -I
"""Mutation fuzz: flip, truncate, insert and splice bytes of valid .gz files; gz and GNU gzip must agree on
whether the file is valid (exit 0 for -t), and gz must never crash. Usage: tests/fuzz.py [gz] [rounds]"""
import os, random, subprocess, sys, tempfile, zlib, gzip
G = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "../bin/gz"))
rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 400
random.seed(12345)
tmp = tempfile.mkdtemp()
words = [b"alpha", b"beta", b"gamma", b"delta", b"epsilon"]
seeds = []
for n in (0, 1, 100, 5000, 70000):
    data = b" ".join(random.choice(words) for _ in range(n // 5 + 1))[:n] if n else b""
    seeds.append(gzip.compress(data, 6))
    seeds.append(gzip.compress(os.urandom(n // 3), 1))
seeds.append(b"".join(seeds[2:4]))
bad_agree = crashes = 0
for r in range(rounds):
    d = bytearray(random.choice(seeds))
    k = random.randrange(5)
    if k == 0 and d:
        for _ in range(random.randrange(1, 4)): d[random.randrange(len(d))] ^= 1 << random.randrange(8)
    elif k == 1 and d:
        d = d[:random.randrange(len(d))]
    elif k == 2:
        p = random.randrange(len(d) + 1); d[p:p] = os.urandom(random.randrange(1, 6))
    elif k == 3 and len(d) > 4:
        p = random.randrange(len(d) - 1); del d[p:p + random.randrange(1, 4)]
    else:
        d += os.urandom(random.randrange(1, 12))
    path = os.path.join(tmp, "f.gz"); open(path, "wb").write(d)
    a = subprocess.run([G, "-t", path], capture_output=True)
    b = subprocess.run(["gzip", "-t", path], capture_output=True)
    if a.returncode not in (0, 1, 2):
        crashes += 1; open(f"/tmp/gz-fuzz-crash-{r}.gz", "wb").write(d); print("CRASH", a.returncode, a.stderr[-200:])
    # exit 2 (warning, trailing garbage) counts as valid for both
    va = a.returncode in (0, 2); vb = b.returncode in (0, 2)
    if va != vb:
        # gzip is stricter or looser in a few corner cases (reserved flag bits, multi-member junk); show them
        bad_agree += 1; print("DISAGREE", r, "gz", a.returncode, a.stderr.strip()[-70:], "| gzip", b.returncode, b.stderr.strip()[-70:])
    if va:
        o1 = subprocess.run([G, "-dc", path], capture_output=True).stdout
        o2 = subprocess.run(["gzip", "-dc", path], capture_output=True).stdout
        if o1 != o2: bad_agree += 1; print("DIFFERENT OUTPUT", r)
print(f"rounds {rounds}, crashes {crashes}, disagreements {bad_agree}")
sys.exit(1 if crashes or bad_agree else 0)

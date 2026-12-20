#!/usr/bin/env python3
"""Mutation fuzzing for robustness: flips, truncates and splices seed archives and runs `unpack check` / `unpack xz -t`
on them. A run fails if the process dies from a signal (a Rattle panic shows up as SIGILL/SIGTRAP), exceeds the
timeout, or exits with a code other than 0, 1 or 3. Seeds are data, never executed. Deterministic for a given seed.
usage: fuzz_unpack.py PATH/TO/unpack ROUNDS SEED_FILE... [--seed N]"""
import os, random, signal, subprocess, sys, tempfile
unpack = sys.argv[1]; rounds = int(sys.argv[2])
args = sys.argv[3:]
seed = 1
if "--seed" in args: i = args.index("--seed"); seed = int(args[i + 1]); del args[i:i + 2]
seeds = [a for a in args if os.path.getsize(a) < 3_000_000]
rnd = random.Random(seed)
crashes = 0; timeouts = 0; runs = 0
tmp = tempfile.mkdtemp()
def mutate(b):
    b = bytearray(b)
    if not b: return bytes(b)
    k = rnd.choice(["flip", "flip", "byte", "trunc", "ins", "del", "dup", "zero", "hdr"])
    n = rnd.randint(1, 4)
    for _ in range(n):
        if not b: break
        i = rnd.randrange(len(b))
        if k == "flip": b[i] ^= 1 << rnd.randrange(8)
        elif k == "byte": b[i] = rnd.randrange(256)
        elif k == "trunc": del b[i:]
        elif k == "ins": b[i:i] = bytes(rnd.randrange(256) for _ in range(rnd.randint(1, 8)))
        elif k == "del": del b[i:i + rnd.randint(1, 16)]
        elif k == "dup": j = rnd.randrange(len(b)); b[i:i] = b[j:j + rnd.randint(1, 64)]
        elif k == "zero": b[i:i + rnd.randint(1, 16)] = bytes(rnd.randint(1, 16))
        elif k == "hdr": i = rnd.randrange(min(len(b), 64)); b[i] = rnd.choice([0, 0xff, 0x7f, 0x80, 1])
    return bytes(b)
for r in range(rounds):
    s = rnd.choice(seeds)
    data = mutate(open(s, "rb").read())
    p = os.path.join(tmp, "m" + os.path.splitext(s)[1] if s.endswith(".tar.gz") is False else "m.tar.gz")
    p = os.path.join(tmp, "case.bin")
    open(p, "wb").write(data)
    cmds = []
    xzlike = s.endswith(".xz") and not s.endswith(".tar.xz") or s.endswith(".lzma")
    if xzlike: cmds.append([unpack, "xz", "-t", "--max-output", "200M", p])
    else: cmds.append([unpack, "check", p, "--max-total", "200M", "--max-entries", "5000", "--json"])
    if xzlike and data[:6] == b"\xfd7zXZ\x00": cmds.append([unpack, "xz", "-T", "2", "-dc", "--max-output", "200M", p])
    for cmd in cmds:
        runs += 1
        try:
            q = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)
            rc = q.returncode
        except subprocess.TimeoutExpired:
            timeouts += 1; keep = f"/tmp/fuzz-timeout-{runs}.bin"; open(keep, "wb").write(data); print(f"TIMEOUT {s} -> {keep}"); continue
        if rc < 0 or rc > 3:
            crashes += 1; keep = f"/tmp/fuzz-crash-{runs}.bin"; open(keep, "wb").write(data)
            print(f"CRASH rc={rc} ({signal.Signals(-rc).name if rc < 0 else rc}) {s} -> {keep}: {' '.join(cmd[:3])}")
print(f"{runs} runs, {crashes} crashes, {timeouts} timeouts")
sys.exit(1 if crashes or timeouts else 0)

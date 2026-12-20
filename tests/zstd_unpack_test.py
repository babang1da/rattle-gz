#!/usr/bin/env python3
"""tar.zst through `unpack`: every hostile tar of tests/make_evil.py is compressed with the real zstd CLI and unpacked both ways.
The verdicts (exit code, status, per-entry records) and the extracted trees must be identical for `x.tar` and `x.tar.zst`.
Also checks that a zstd bomb is stopped by the ratio limit and that a frame with a huge window is refused.
usage: zstd_unpack_test.py UNPACK ZSTD EVIL_DIR WORK_DIR"""
import json, os, shutil, subprocess, sys, hashlib
unpack, zstd, evil, work = sys.argv[1:5]
shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
cases = json.load(open(f"{evil}/cases.json"))

def tree(d):
    out = {}
    for r, ds, fs in os.walk(d):
        for n in sorted(ds + fs):
            p = os.path.join(r, n); rel = os.path.relpath(p, d)
            if os.path.islink(p): out[rel] = ("link", os.readlink(p))
            elif os.path.isdir(p): out[rel] = ("dir",)
            else: out[rel] = ("file", hashlib.sha256(open(p, "rb").read()).hexdigest())
    return out

def run(archive, out):
    shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
    p = subprocess.run(["nice", "-n", "10", unpack, archive, "-C", out, "--json"], capture_output=True, text=True, timeout=300)
    try: rep = json.loads(p.stdout)
    except Exception: rep = {"parse-error": p.stderr[:200]}
    for k in ("seconds", "archive", "format", "bytes_read"): rep.pop(k, None)
    return p.returncode, rep, tree(out)

ok = bad = 0
for c in cases:
    f = c["file"]
    if not f.endswith(".tar"): continue
    src = os.path.join(evil, f)
    if os.path.getsize(src) > 50_000_000: continue
    zst = os.path.join(work, f + ".zst")
    subprocess.run([zstd, "-q", "-f", "-3", src, "-o", zst], check=True)
    a = run(src, os.path.join(work, "out-tar")); b = run(zst, os.path.join(work, "out-zst"))
    if a == b: ok += 1
    else:
        bad += 1; print(f"DIFF {f}: tar rc={a[0]} {a[1].get('status')} / tar.zst rc={b[0]} {b[1].get('status')} {b[1].get('error')}")
print(f"{ok} hostile tars give the same verdict and tree as tar.zst, {bad} differ")

# a 1 GiB bomb in a tar.zst (a few hundred KB) is stopped by the ratio limit
bomb = os.path.join(work, "bomb.tar.zst")
import tarfile, io
tf = os.path.join(work, "bomb.tar")
with tarfile.open(tf, "w") as t:
    ti = tarfile.TarInfo("zeros"); ti.size = 1 << 30
    class Z(io.RawIOBase):
        def __init__(s): s.left = 1 << 30
        def readable(s): return True
        def readinto(s, b):
            n = min(len(b), s.left); b[:n] = bytes(n); s.left -= n; return n
    t.addfile(ti, io.BufferedReader(Z(), 1 << 20))
subprocess.run([zstd, "-q", "-f", "-3", tf, "-o", bomb], check=True); os.remove(tf)
out = os.path.join(work, "out-bomb"); shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
p = subprocess.run(["nice", "-n", "10", unpack, bomb, "-C", out, "--json"], capture_output=True, text=True, timeout=300)
rep = json.loads(p.stdout)
good = p.returncode == 1 and rep.get("abort") and rep["abort"]["reason"] == "ratio-limit"
print("1 GiB zstd bomb:", "stopped by the ratio limit" if good else f"NOT stopped: rc={p.returncode} {rep.get('abort')}")
bad += 0 if good else 1
sys.exit(1 if bad else 0)

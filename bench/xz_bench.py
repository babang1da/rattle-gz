#!/usr/bin/env python3
"""xz decoder benchmark: unpack vs xz (liblzma) vs 7-Zip. Wall time (best of N), peak RSS, and a SHA-256 of the output
checked identical across tools. Also times extraction of the kernel tarball: unpack vs GNU tar.
usage: xz_bench.py DATA_DIR PATH/TO/unpack [--runs N] [--out results.json] [--skip-extract]
Only run it on an otherwise quiet machine; it uses at most 4 threads."""
import hashlib, json, os, shutil, subprocess, sys, time
data, unpack = sys.argv[1], os.path.abspath(sys.argv[2])
runs = int(sys.argv[sys.argv.index("--runs") + 1]) if "--runs" in sys.argv else 3
outp = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else os.path.join(os.path.dirname(__file__), "xz-results.json")
sz = shutil.which("7zz") or os.path.join(data, "7zz")
def run(cmd, stdout=subprocess.DEVNULL, env=None):
    t = time.time()
    p = subprocess.Popen(cmd, stdout=stdout, stderr=subprocess.DEVNULL, env=env)
    _, st, ru = os.wait4(p.pid, 0)
    return time.time() - t, ru.ru_maxrss / 1024, os.waitstatus_to_exitcode(st)
def digest(cmd):
    h = hashlib.sha256(); n = 0
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    while True:
        b = p.stdout.read(1 << 20)
        if not b: break
        h.update(b); n += len(b)
    p.wait()
    return h.hexdigest(), n, p.returncode
res = {"unpack_sha256": hashlib.sha256(open(unpack, "rb").read()).hexdigest(), "loadavg_at_start": os.getloadavg(), "machine": {"cpus": os.cpu_count(), "xz": subprocess.run(["xz", "--version"], capture_output=True, text=True).stdout.split("\n")[0],
                   "7zz": subprocess.run([sz], capture_output=True, text=True).stdout.strip().split("\n")[0] if os.path.exists(sz) else None},
       "decode": [], "extract": []}
def tools(f, mt):
    t = [("xz -T1 -d (liblzma 5.8.1)", ["xz", "-T1", "-dc", f]), ("7zz -mmt1 (7-Zip 25.01)", [sz, "x", "-so", "-bd", "-mmt1", f]), ("unpack xz -T1 -d", [unpack, "xz", "-T1", "-dc", f])]
    if mt: t += [("xz -T4 -d", ["xz", "-T4", "-dc", f]), ("7zz -mmt4", [sz, "x", "-so", "-bd", "-mmt4", f]), ("unpack xz -T4 -d", [unpack, "xz", "-T4", "-dc", f])]
    return t
for name, mt in (("silesia.tar.xz", False), ("silesia-mt.tar.xz", True), ("linux.tar.xz", True)):
    f = os.path.join(data, name)
    if not os.path.exists(f): continue
    ref = None
    for label, cmd in tools(f, mt):
        if not os.path.exists(cmd[0]) and not shutil.which(cmd[0]): continue
        d, n, rc = digest(cmd)
        if ref is None: ref = d
        best, rss = None, 0
        for _ in range(runs):
            w, r, rc = run(cmd)
            best = w if best is None or w < best else best; rss = max(rss, r)
        row = dict(corpus=name, tool=label, wall=round(best, 3), rss_mib=round(rss, 1), out_bytes=n, mb_s=round(n / 1e6 / best, 1), sha256=d, identical=(d == ref), rc=rc)
        print(row, flush=True); res["decode"].append(row)
if "--skip-extract" not in sys.argv:
    f = os.path.join(data, "linux.tar.xz")
    if os.path.exists(f):
        tmp = os.path.join(data, "extract-tmp")
        env4 = dict(os.environ, XZ_DEFAULTS="--threads=4"); env1 = dict(os.environ, XZ_DEFAULTS="--threads=1")
        cands = [("unpack -j 4 (decode threads 4)", [unpack, f, "-C", tmp, "-q"], None), ("unpack -j 1", [unpack, f, "-C", tmp, "-q", "-j", "1"], None),
                 ("GNU tar -xJf, xz -T4", ["tar", "-xJf", f, "-C", tmp], env4), ("GNU tar -xJf, xz -T1", ["tar", "-xJf", f, "-C", tmp], env1),
                 ("unpack check (decode + policy, no writes), -j 4", [unpack, "check", f, "-q"], None)]
        for label, cmd, env in cands:
            best, rss = None, 0
            for _ in range(max(1, runs - 1)):
                shutil.rmtree(tmp, ignore_errors=True); os.makedirs(tmp)
                w, r, rc = run(cmd, env=env)
                best = w if best is None or w < best else best; rss = max(rss, r)
            row = dict(task="extract linux-6.12.123", tool=label, wall=round(best, 3), rss_mib=round(rss, 1), rc=rc)
            print(row, flush=True); res["extract"].append(row)
        # same tree?
        shutil.rmtree(tmp, ignore_errors=True)
        shutil.rmtree(tmp + "2", ignore_errors=True); os.makedirs(tmp); os.makedirs(tmp + "2")
        subprocess.run([unpack, f, "-C", tmp, "-q"]); subprocess.run(["tar", "-xJf", f, "-C", tmp + "2"], env=env4)
        diff = subprocess.run(["diff", "-r", "-q", tmp, tmp + "2"], capture_output=True, text=True)
        res["extract_same_tree_as_gnu_tar"] = (diff.returncode == 0)
        print("same tree as GNU tar:", diff.returncode == 0, diff.stdout[:300])
        shutil.rmtree(tmp, ignore_errors=True); shutil.rmtree(tmp + "2", ignore_errors=True)
# compression: our LZMA2 encoder against liblzma on the first 40 MB of Silesia (one run each: it is slow)
sil = os.path.join(data, "silesia.tar")
res["compress"] = []
if "--skip-compress" not in sys.argv and os.path.exists(sil):
    sample = os.path.join(data, "silesia-40mb.tar")
    with open(sil, "rb") as a, open(sample, "wb") as b: b.write(a.read(40_000_000))
    for lvl in (0, 3, 6):
        for label, cmd in ((f"xz -{lvl}", ["xz", f"-{lvl}", "-T1", "-c", sample]), (f"unpack xz -{lvl}", [unpack, "xz", f"-{lvl}", "-c", sample])):
            t = time.time(); size = 0
            p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            h = hashlib.sha256()
            blob = b""
            while True:
                b = p.stdout.read(1 << 20)
                if not b: break
                size += len(b); blob += b
            p.wait(); w = time.time() - t
            # verify with the reference decoder
            q = subprocess.run(["xz", "-dc"], input=blob, capture_output=True)
            ok = hashlib.sha256(q.stdout).hexdigest() == hashlib.sha256(open(sample, "rb").read()).hexdigest()
            row = dict(task="compress silesia 40 MB", tool=label, wall=round(w, 2), size=size, ratio=round(40_000_000 / size, 3), decodes_to_input=ok)
            print(row, flush=True); res["compress"].append(row)
json.dump(res, open(outp, "w"), indent=1)

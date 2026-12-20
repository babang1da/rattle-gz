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
def run(cmd, stdout=subprocess.DEVNULL):
    t = time.time()
    p = subprocess.Popen(cmd, stdout=stdout, stderr=subprocess.DEVNULL)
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
res = {"machine": {"cpus": os.cpu_count(), "xz": subprocess.run(["xz", "--version"], capture_output=True, text=True).stdout.split("\n")[0],
                   "7zz": subprocess.run([sz], capture_output=True, text=True).stdout.strip().split("\n")[0] if os.path.exists(sz) else None},
       "decode": [], "extract": []}
tools = lambda f, mt: [("xz -d (liblzma 5.8.1)", ["xz", "-dc", f]), ("7zz (7-Zip 25.01)", [sz, "x", "-so", "-bd", f]), ("unpack xz -d", [unpack, "xz", "-dc", f])] + \
        ([("unpack xz -d -T4", [unpack, "xz", "-T4", "-dc", f])] if mt else [])
for name, mt in (("silesia.tar.xz", False), ("silesia-mt.tar.xz", True), ("linux.tar.xz", False)):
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
        cands = [("unpack linux.tar.xz -C DIR", [unpack, f, "-C", tmp, "-q"]), ("GNU tar -xJf (spawns xz)", ["tar", "-xJf", f, "-C", tmp]),
                 ("unpack check (decode + policy, no writes)", [unpack, "check", f, "-q"])]
        for label, cmd in cands:
            best, rss = None, 0
            for _ in range(max(1, runs - 1)):
                shutil.rmtree(tmp, ignore_errors=True); os.makedirs(tmp)
                w, r, rc = run(cmd)
                best = w if best is None or w < best else best; rss = max(rss, r)
            row = dict(task="extract linux-6.12.123", tool=label, wall=round(best, 3), rss_mib=round(rss, 1), rc=rc)
            print(row, flush=True); res["extract"].append(row)
        # same tree?
        shutil.rmtree(tmp, ignore_errors=True)
        shutil.rmtree(tmp + "2", ignore_errors=True); os.makedirs(tmp); os.makedirs(tmp + "2")
        subprocess.run([unpack, f, "-C", tmp, "-q"]); subprocess.run(["tar", "-xJf", f, "-C", tmp + "2"])
        diff = subprocess.run(["diff", "-r", "-q", tmp, tmp + "2"], capture_output=True, text=True)
        res["extract_same_tree_as_gnu_tar"] = (diff.returncode == 0)
        print("same tree as GNU tar:", diff.returncode == 0, diff.stdout[:300])
        shutil.rmtree(tmp, ignore_errors=True); shutil.rmtree(tmp + "2", ignore_errors=True)
json.dump(res, open(outp, "w"), indent=1)

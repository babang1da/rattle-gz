#!/usr/bin/env python3
"""Zstandard decoder benchmark: `unpack zstd -d` against the reference C `zstd -d` (1.5.7), single thread, output to /dev/null.
Each corpus is compressed once by the reference zstd (cached in DATA_DIR/zstd-cache), then both decoders read the same file.
Wall time is the best of N runs; peak RSS from wait4; the SHA-256 of both outputs must equal the SHA-256 of the corpus.
usage: zstd_bench.py DATA_DIR PATH/TO/unpack PATH/TO/zstd [--runs N] [--cpus 0,1] [--out zstd-results.json] [--only silesia.tar,...] [--prepare]
DATA_DIR holds silesia.tar, enwik8, linux-300M.tar (see bench/README.md). Run it on a quiet machine; it uses one decoder thread at a time
(compression for the cache uses 2 threads)."""
import hashlib, json, os, platform, subprocess, sys, time
data, unpack, zstd = sys.argv[1], os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])
arg = lambda k, d: sys.argv[sys.argv.index(k) + 1] if k in sys.argv else d
runs = int(arg("--runs", 5)); cpus = arg("--cpus", "0,1")
outp = arg("--out", os.path.join(os.path.dirname(os.path.abspath(__file__)), "zstd-results.json"))
only = arg("--only", "").split(",") if "--only" in sys.argv else None
cache = os.path.join(data, "zstd-cache"); os.makedirs(cache, exist_ok=True)
CORPORA = [("silesia.tar", "Silesia (tar, 212 MB)"), ("enwik8", "enwik8 (100 MB)"), ("linux-300M.tar", "Linux 6.12 source (tar, first 300 MiB)")]
SETTINGS = [("-1", ["-1"]), ("-3", ["-3"]), ("-9", ["-9"]), ("-19", ["-19"]), ("-3 --long=27", ["-3", "--long=27"]), ("--ultra -22 --long=27", ["--ultra", "-22", "--long=27"])]
ULTRA_ONLY = ("silesia.tar",)   # level 22 compresses at about 1 MB/s: only the first corpus gets it
pin = ["taskset", "-c", cpus]
def run(cmd):
    t = time.time()
    p = subprocess.Popen(pin + cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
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
def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""): h.update(b)
    return h.hexdigest()
cpu = next((l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), platform.processor())
res = {"meta": {"cpu": cpu, "kernel": platform.release(), "cpus_used": cpus, "loadavg_at_start": os.getloadavg(), "runs": runs,
                "zstd": subprocess.run([zstd, "--version"], capture_output=True, text=True).stdout.strip(), "unpack": subprocess.run([unpack, "--version"], capture_output=True, text=True).stdout.strip(),
                "started": time.strftime("%Y-%m-%d %H:%M:%S UTC", time.gmtime())}, "rows": []}
for fname, label in CORPORA:
    f = os.path.join(data, fname)
    if not os.path.exists(f) or (only and fname not in only): continue
    want = sha(f); size = os.path.getsize(f)
    for tag, opts in SETTINGS:
        if tag.startswith("--ultra") and fname not in ULTRA_ONLY: continue
        z = os.path.join(cache, fname + "." + tag.replace(" ", "_").replace("-", "") + ".zst")
        if not os.path.exists(z):
            subprocess.run(["nice", "-n", "10", zstd, "-q", "-T2", "-f"] + opts + [f, "-o", z + ".tmp"], check=True); os.rename(z + ".tmp", z)
        if "--prepare" in sys.argv: continue
        long = ["--long=27"] if "--long=27" in opts else []
        tools = [("zstd -d (C, 1.5.7)", [zstd, "-d", "-c", "-q"] + long + [z]), ("unpack zstd -d", [unpack, "zstd", "-d", "-c", "-q"] + long + [z])]
        for tl, cmd in tools:
            d, n, rc = digest(cmd)
            best, rss = None, 0
            for _ in range(runs):
                w, r, rc2 = run(cmd)
                best = w if best is None or w < best else best; rss = max(rss, r)
            row = dict(corpus=fname, label=label, setting=tag, tool=tl, wall=round(best, 3), rss_mib=round(rss, 1), out_bytes=n, comp_bytes=os.path.getsize(z),
                       mb_s=round(n / 1e6 / best, 1), identical=(d == want and n == size), rc=rc2)
            print(row, flush=True); res["rows"].append(row)
if "--prepare" in sys.argv: sys.exit(0)
res["meta"]["loadavg_at_end"] = os.getloadavg()
json.dump(res, open(outp, "w"), indent=1)

# markdown
by = {}
for r in res["rows"]: by.setdefault((r["corpus"], r["setting"]), {})[r["tool"]] = r
md = [f"# Zstandard decoder benchmark\n",
      f"Measured {res['meta']['started']} on **{cpu}**, kernel {res['meta']['kernel']}, both decoders pinned to CPUs `{cpus}` (one thread each), load average {res['meta']['loadavg_at_start'][0]:.1f} at the start and {res['meta']['loadavg_at_end'][0]:.1f} at the end (shared machine). Best of {runs} runs.",
      f"Tools: {res['meta']['zstd']}; `unpack` {res['meta']['unpack']}. Both write to `/dev/null`; every output was checked against the SHA-256 of the corpus. MB/s is uncompressed bytes per second of wall-clock time.\n",
      "| corpus | zstd setting | compressed MB | zstd -d MB/s | unpack MB/s | unpack / zstd (time) | RSS MB zstd | RSS MB unpack | identical |", "|---|---|---:|---:|---:|---:|---:|---:|:--:|"]
for (c, s), d in by.items():
    a, b = d.get("zstd -d (C, 1.5.7)"), d.get("unpack zstd -d")
    if not a or not b: continue
    md.append(f"| {b['label']} | `{s}` | {b['comp_bytes'] / 1e6:.1f} | {a['mb_s']:.0f} | {b['mb_s']:.0f} | {b['wall'] / a['wall']:.2f}x | {a['rss_mib']:.0f} | {b['rss_mib']:.0f} | {'yes' if a['identical'] and b['identical'] else 'NO'} |")
rat = [d["unpack zstd -d"]["wall"] / d["zstd -d (C, 1.5.7)"]["wall"] for d in by.values() if len(d) == 2]
if rat:
    import math
    md.append(f"\nGeometric mean of unpack's time relative to zstd -d: **{math.exp(sum(map(math.log, rat)) / len(rat)):.2f}x** (worst {max(rat):.2f}x, best {min(rat):.2f}x) over {len(rat)} files.")
open(os.path.join(os.path.dirname(os.path.abspath(outp)), "ZSTD-RESULTS.md"), "w").write("\n".join(md) + "\n")
print("\n".join(md))

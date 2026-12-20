#!/usr/bin/env python3
"""Benchmark gz against GNU gzip, pigz and libdeflate's gzip. Writes results.json (every measurement).

usage: bench/run.py --data DIR --refs DIR --gz PATH --work DIR --out results.json
         [--cpus 0-3] [--reps-dec 5] [--reps-comp 2] [--corpora silesia.tar,enwik8,...] [--levels 1-9] [--quick]
  DIR for --data is the output of bench/fetch-corpora.sh, for --refs the output of bench/build-refs.sh.

Method (also in bench/README.md):
  * Every command runs with its CPU affinity limited to --cpus (default 0-3: at most four cores), input from a
    file argument, output to /dev/null (decompression) or to a file in --work (compression), page cache warm.
  * Time is wall-clock around the child; CPU is user+sys from wait4; memory is the child's peak RSS (ru_maxrss).
  * A number in a table is the best of N repetitions (the machine is shared, so the minimum is the least noisy).
  * Decompression always reads the same file per corpus: the output of `gzip -6 -n` (what most .gz files are).
  * Every decompressor's output is checked against the original (SHA-256) once, outside the timing; every
    compressor's output is decompressed by libdeflate's gzip and compared, outside the timing.
"""
import argparse, hashlib, json, os, platform, subprocess, sys, time, statistics

ap = argparse.ArgumentParser()
ap.add_argument("--data", required=True)
ap.add_argument("--refs", required=True)
ap.add_argument("--gz", required=True)
ap.add_argument("--work", required=True)
ap.add_argument("--out", default="results.json")
ap.add_argument("--cpus", default="0-3")
ap.add_argument("--reps-dec", type=int, default=5)
ap.add_argument("--reps-comp", type=int, default=2)
ap.add_argument("--corpora", default="silesia.tar,enwik8,rattle-src.tar,github-events.json,nginx.log")
ap.add_argument("--levels", default="1-9")
ap.add_argument("--quick", action="store_true", help="one repetition, levels 1,6,9 only (smoke test)")
a = ap.parse_args()

def cpuset(s):
    out = set()
    for part in s.split(","):
        if "-" in part:
            lo, hi = part.split("-"); out |= set(range(int(lo), int(hi) + 1))
        else:
            out.add(int(part))
    return out
CPUS = cpuset(a.cpus)
lo, hi = a.levels.split("-"); LEVELS = list(range(int(lo), int(hi) + 1))
if a.quick:
    a.reps_dec = a.reps_comp = 1; LEVELS = [1, 6, 9]
THREADS_MT = min(4, len(CPUS))
os.makedirs(a.work, exist_ok=True)

GZIP = "gzip"
PIGZ = f"{a.refs}/bin/pigz"
LD = f"{a.refs}/bin/libdeflate-gzip"
GZ = os.path.abspath(a.gz)

def sh(cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout.strip()

def timed(cmd, stdout):
    """Runs cmd; returns (wall seconds, cpu seconds, peak RSS in MB, exit code)."""
    t = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=stdout, stderr=subprocess.DEVNULL, preexec_fn=lambda: os.sched_setaffinity(0, CPUS))
    _, st, ru = os.wait4(p.pid, 0)
    wall = time.perf_counter() - t
    return wall, ru.ru_utime + ru.ru_stime, ru.ru_maxrss / 1024.0, os.waitstatus_to_exitcode(st)

def sha_of_output(cmd):
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    h = hashlib.sha256()
    while True:
        b = p.stdout.read(1 << 20)
        if not b: break
        h.update(b)
    p.wait()
    return h.hexdigest(), p.returncode

def sha_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            b = f.read(1 << 20)
            if not b: break
            h.update(b)
    return h.hexdigest()

meta = {
    "date": time.strftime("%Y-%m-%d %H:%M:%S UTC", time.gmtime()),
    "cpu": next((l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), "?"),
    "kernel": platform.release(),
    "cpus_used": a.cpus, "cores_total": os.cpu_count(),
    "load_start": os.getloadavg(),
    "gzip": sh([GZIP, "--version"]).splitlines()[0],
    "pigz": sh([PIGZ, "--version"]) or "pigz 2.8",
    "libdeflate": "libdeflate-gzip 1.27",
    "gz": sh([GZ, "--version"]),
    "reps_dec": a.reps_dec, "reps_comp": a.reps_comp, "multi_threads": THREADS_MT,
}
rows = []

def dec_tools(path):
    # (tool, label, threads, argv)
    return [
        ("gzip", "gzip 1.13", 1, [GZIP, "-dc", path]),
        ("pigz", "pigz -p 1", 1, [PIGZ, "-dc", "-p", "1", path]),
        ("libdeflate", "libdeflate gzip", 1, [LD, "-dc", path]),
        ("gz", "gz -p 1", 1, [GZ, "-dc", "-p", "1", path]),
        ("pigz", f"pigz -p {THREADS_MT}", THREADS_MT, [PIGZ, "-dc", "-p", str(THREADS_MT), path]),
        ("gz", f"gz -p {THREADS_MT}", THREADS_MT, [GZ, "-dc", "-p", str(THREADS_MT), path]),
    ]

def comp_tools(path, lvl):
    s = str(lvl)
    t = [
        ("gzip", "gzip 1.13", 1, [GZIP, f"-{s}", "-c", path]),
        ("pigz", "pigz -p 1", 1, [PIGZ, f"-{s}", "-c", "-p", "1", path]),
        ("libdeflate", "libdeflate gzip", 1, [LD, f"-{s}", "-c", path]),
        ("gz", "gz -p 1", 1, [GZ, f"-{s}", "-c", "-p", "1", path]),
        ("pigz", f"pigz -p {THREADS_MT}", THREADS_MT, [PIGZ, f"-{s}", "-c", "-p", str(THREADS_MT), path]),
        ("gz", f"gz -p {THREADS_MT}", THREADS_MT, [GZ, f"-{s}", "-c", "-p", str(THREADS_MT), path]),
    ]
    return t

for corpus in a.corpora.split(","):
    src = os.path.join(a.data, corpus)
    size = os.path.getsize(src)
    want = sha_file(src)
    print(f"== {corpus} ({size} bytes)", flush=True)
    ref_gz = os.path.join(a.work, corpus + ".gzip6.gz")
    with open(ref_gz, "wb") as f:
        subprocess.run([GZIP, "-6", "-n", "-c", src], stdout=f, check=True)
    ref_size = os.path.getsize(ref_gz)

    # ---- decompression
    for tool, label, th, argv in dec_tools(ref_gz):
        got, rc = sha_of_output(argv)
        ok = (got == want and rc == 0)
        walls, cpus, rss = [], [], 0.0
        if ok:
            with open(os.devnull, "wb") as dn:
                for _ in range(a.reps_dec):
                    w, c, m, rc = timed(argv, dn)
                    walls.append(w); cpus.append(c); rss = max(rss, m)
        rows.append({"corpus": corpus, "mode": "decompress", "tool": tool, "label": label, "threads": th, "level": 6,
                     "bytes_in": ref_size, "bytes_out": size, "ok": ok,
                     "wall_min": min(walls) if walls else None, "wall_med": statistics.median(walls) if walls else None,
                     "cpu_min": min(cpus) if cpus else None, "rss_mb": rss})
        print(f"  dec  {label:18s} {'ok ' if ok else 'BAD'} wall {min(walls) if walls else float('nan'):.3f}s cpu {min(cpus) if cpus else float('nan'):.3f}s rss {rss:.0f}MB", flush=True)

    # ---- compression
    outf = os.path.join(a.work, "out.gz")
    levels = list(LEVELS)
    for lvl in levels + ["ld12"]:
        if lvl == "ld12":
            tools = [("libdeflate", "libdeflate gzip", 1, [LD, "-12", "-c", src])]
            level_no = 12
        else:
            tools = comp_tools(src, lvl); level_no = lvl
        for tool, label, th, argv in tools:
            walls, cpus, rss, size_out, ok = [], [], 0.0, 0, True
            for rep in range(a.reps_comp):
                with open(outf, "wb") as f:
                    w, c, m, rc = timed(argv, f)
                walls.append(w); cpus.append(c); rss = max(rss, m)
                if rc != 0: ok = False
                if rep == 0:
                    size_out = os.path.getsize(outf)
                    got, rc2 = sha_of_output([LD, "-dc", outf])
                    if got != want or rc2 != 0: ok = False
            rows.append({"corpus": corpus, "mode": "compress", "tool": tool, "label": label, "threads": th, "level": level_no,
                         "bytes_in": size, "bytes_out": size_out, "ok": ok, "wall_min": min(walls),
                         "wall_med": statistics.median(walls), "cpu_min": min(cpus), "rss_mb": rss})
            print(f"  comp {label:18s} -{level_no:<2} {'ok ' if ok else 'BAD'} {size/size_out:5.2f}x wall {min(walls):.2f}s cpu {min(cpus):.2f}s rss {rss:.0f}MB", flush=True)
    try: os.remove(outf)
    except OSError: pass
meta["load_end"] = os.getloadavg()
json.dump({"meta": meta, "rows": rows}, open(a.out, "w"), indent=1)
print("wrote", a.out)

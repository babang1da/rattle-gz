#!/usr/bin/env python3
"""usage: timeit.py [-n N] -- CMD ARGS...   Runs CMD N times (stdout to /dev/null), prints best wall seconds and peak RSS in MiB."""
import os, sys, time, subprocess
n = 3
a = sys.argv[1:]
if a and a[0] == "-n": n = int(a[1]); a = a[2:]
if a and a[0] == "--": a = a[1:]
best, rss, ubest = None, 0, None
for _ in range(n):
    t = time.time()
    p = subprocess.Popen(a, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, st, ru = os.wait4(p.pid, 0)
    w = time.time() - t
    if best is None or w < best: best = w
    rss = max(rss, ru.ru_maxrss)
    if ubest is None or ru.ru_utime < ubest: ubest = ru.ru_utime
print(f"{best:.3f} {rss/1024:.1f} user {ubest:.3f}")

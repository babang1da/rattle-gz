#!/usr/bin/env python3
"""Runs `unpack` on every archive built by make_evil.py and checks: exit code, reason codes, and that nothing was
written outside the target directory. Prints a markdown table (the one in the README) on stdout.
usage: unpack_evil.py PATH/TO/unpack EVIL_DIR WORK_DIR [--table FILE]"""
import json, os, shutil, stat, subprocess, sys
unpack, evil, work = sys.argv[1:4]
table_file = sys.argv[sys.argv.index("--table") + 1] if "--table" in sys.argv else None
cases = json.load(open(f"{evil}/cases.json"))
shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
victims = ["/tmp/unpack-evil-absolute.txt", "/tmp/unpack-evil-absolute2.txt"]
for v in victims:
    if os.path.exists(v): sys.exit(f"{v} exists; remove it first")
fails = 0
rows = []
for c in cases:
    box = f"{work}/{c['file']}.box"
    os.makedirs(f"{box}/out")
    open(f"{work}/sentinel", "w").write("untouched")
    p = subprocess.run([unpack, f"{evil}/{c['file']}", "-C", f"{box}/out", "--json"] + c["opts"], capture_output=True, text=True, timeout=600)
    try: rep = json.loads(p.stdout)
    except Exception: rep = None
    problems = []
    if rep is None: problems.append("no JSON report: " + p.stderr[:200])
    if p.returncode != c["rc"]: problems.append(f"exit {p.returncode}, wanted {c['rc']}")
    got = set()
    if rep:
        got = {r["reason"] for r in rep["records"]}
        if rep.get("abort"): got.add(rep["abort"]["reason"])
        if c["reasons"] and not (got & set(c["reasons"])): problems.append(f"reasons {sorted(got)}, wanted one of {c['reasons']}")
        if not c["reasons"] and c["rc"] == 0 and (rep["refused"] or rep["status"] != "ok"): problems.append("a clean archive was refused")
    # nothing outside out/
    outside = [n for n in os.listdir(box) if n != "out"]
    if outside: problems.append(f"files next to out/: {outside}")
    if open(f"{work}/sentinel").read() != "untouched": problems.append("sentinel changed")
    for r, ds, fs in os.walk(work):
        for n in fs + ds:
            if n in ("evil.txt", "pax-evil.txt", "evil2.txt") and "/out" not in r + "/": problems.append(f"escaped file {os.path.join(r, n)}")
    for v in victims:
        if os.path.exists(v): problems.append(f"absolute victim {v} was created"); os.remove(v)
    realroot = os.path.realpath(f"{box}/out")
    for r, ds, fs in os.walk(f"{box}/out"):
        for n in fs + ds:
            path = os.path.join(r, n)
            st = os.lstat(path)
            if stat.S_ISLNK(st.st_mode):
                tgt = os.path.realpath(path)
                if not (tgt == realroot or tgt.startswith(realroot + "/")):
                    # a dangling link inside is fine; one that resolves outside is not
                    problems.append(f"symlink {path} resolves to {tgt}")
            if stat.S_ISREG(st.st_mode) and st.st_mode & 0o7000: problems.append(f"{path} has special bits {oct(st.st_mode)}")
            if not (stat.S_ISREG(st.st_mode) or stat.S_ISDIR(st.st_mode) or stat.S_ISLNK(st.st_mode)): problems.append(f"{path} is a special file")
    ok = not problems
    if not ok: fails += 1; print(f"FAIL {c['file']}: {'; '.join(problems)}", file=sys.stderr)
    shown = ", ".join(sorted(got)) if got else "-"
    rows.append((c["title"], c["attack"], shown, rep["status"] if rep else "?", "ok" if ok else "FAIL"))
    shutil.rmtree(box, ignore_errors=True)
lines = ["| Archive | Attack | What `unpack` reported | Result |", "|---|---|---|---|"]
for t, a, g, st, ok in rows:
    verdict = {"ok": "extracted", "refused": "refused, rest extracted", "aborted": "extraction stopped", "error": "rejected as corrupt"}.get(st, st)
    lines.append(f"| {t} | {a} | `{g}` ({verdict}) | {'pass' if ok == 'ok' else 'FAIL'} |")
md = "\n".join(lines) + "\n"
print(md)
if table_file: open(table_file, "w").write(md)
print(f"{len(cases) - fails} of {len(cases)} cases as expected", file=sys.stderr)
sys.exit(1 if fails else 0)

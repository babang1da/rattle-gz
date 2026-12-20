#!/usr/bin/env python3
"""Runs `unpack` on every archive built by make_evil.py and checks: exit code, reason codes, and that nothing was
written outside the target directory. Prints a markdown table (the one in the README) on stdout.
usage: unpack_evil.py PATH/TO/unpack EVIL_DIR WORK_DIR [--table FILE]"""
import json, os, shutil, stat, subprocess, sys
unpack, evil, work = sys.argv[1:4]
table_file = sys.argv[sys.argv.index("--table") + 1] if "--table" in sys.argv else None
cases = json.load(open(f"{evil}/cases.json"))
subprocess.run(["chmod", "-R", "u+rwx", work], capture_output=True)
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
    tar_note = "n/a"
    if "--tar" in sys.argv and not c["file"].endswith(".zip"):
        if "bomb" in c["file"] or "many" in c["file"]:
            tar_note = "not run (would write 1 GiB or 30000 files)" if "bomb" in c["file"] else "extracts all 30000"
        else:
            tb = f"{work}/{c['file']}.tarbox"; os.makedirs(f"{tb}/out")
            q = subprocess.run(["tar", "-xf", f"{evil}/{c['file']}", "-C", f"{tb}/out"], capture_output=True, text=True)
            esc = []
            for r, ds, fs in os.walk(tb):
                for n in fs + ds:
                    pth = os.path.join(r, n)
                    if not (pth + "/").startswith(f"{tb}/out/") and pth != f"{tb}/out" and n != "out": esc.append(os.path.relpath(pth, tb))
            for r, ds, fs in os.walk(f"{tb}/out"):
                for n in fs + ds:
                    pth = os.path.join(r, n)
                    if os.path.islink(pth):
                        tgt = os.path.realpath(pth)
                        if not (tgt == os.path.realpath(f"{tb}/out") or tgt.startswith(os.path.realpath(f"{tb}/out") + "/")): esc.append("link " + os.path.relpath(pth, tb) + " -> " + os.readlink(pth))
                    elif os.path.isfile(pth) and os.stat(pth).st_mode & 0o7000: esc.append(os.path.relpath(pth, tb) + " has setuid/setgid/sticky bit")
            for v in victims:
                if os.path.exists(v): esc.append(v); os.remove(v)
            links = [e for e in esc if e.startswith("link ")]
            bad = [e for e in esc if not e.startswith("link ")]
            tar_note = ("WROTE OUTSIDE: " + ", ".join(bad[:3])) if bad else ("extracted a symlink that points outside: " + links[0][5:]) if links else ("no escape" + ("" if q.returncode == 0 else f" (exit {q.returncode}, refused something)"))
            subprocess.run(["chmod", "-R", "u+rwx", tb], capture_output=True); shutil.rmtree(tb, ignore_errors=True)
    if not ok: fails += 1; print(f"FAIL {c['file']}: {'; '.join(problems)}", file=sys.stderr)
    shown = ", ".join(sorted(got)) if got else "-"
    rows.append((c["title"], c["attack"], shown, rep["status"] if rep else "?", "ok" if ok else "FAIL", tar_note))
    shutil.rmtree(box, ignore_errors=True)
cmp_tar = "--tar" in sys.argv
lines = ["| Archive | Attack | What `unpack` reported | Result |" + (" GNU tar 1.35 `tar -xf` on the same file |" if cmp_tar else ""), "|---|---|---|---|" + ("---|" if cmp_tar else "")]
for t, a, g, st, ok, tn in rows:
    verdict = {"ok": "extracted", "refused": "refused, rest extracted", "aborted": "extraction stopped", "error": "rejected as corrupt"}.get(st, st)
    lines.append(f"| {t} | {a} | `{g}` ({verdict}) | {'pass' if ok == 'ok' else 'FAIL'} |" + (f" {tn} |" if cmp_tar else ""))
md = "\n".join(lines) + "\n"
print(md)
if table_file: open(table_file, "w").write(md)
print(f"{len(cases) - fails} of {len(cases)} cases as expected", file=sys.stderr)
sys.exit(1 if fails else 0)

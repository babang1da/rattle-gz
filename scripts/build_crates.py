#!/usr/bin/env python3
"""Build gz with the Rattle compiler, one crate at a time, and check every proof.

Rattle's own build system is Bazel, which needs a C toolchain and a Rust toolchain that this project does not
want to require. This script runs the same compiler steps that Bazel's rules run (bazel/rules.bzl and
bazel/proofs.bzl in anthropics/rattle at the pinned commit): for each crate bodies, interface, contracts,
theorem and typing, then for the program its theorem and the verdict, which is the step that checks the
program's contract and compiles the proved MIR into the executable.

usage: build_crates.py [--bin gz|unpack] [--unproved] [--toolchain DIR] [--work DIR] [--out FILE] [--threads N]
  --unproved   skip every proof and just compile (6x faster, for development; the result carries no verdict)
env: REUSE=1 keeps the artifacts of crates whose sources did not change; REBUILD=a,b rebuilds those anyway.
"""
import argparse, glob, hashlib, os, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
V = f"{REPO}/vendor/rattle-zlib"
COMPILER_SHA = "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0"

# name, directory, dependencies (names), processor
CRATES = [
    ("format", f"{V}/format", []),
    ("lemmas", f"{V}/lemmas", ["format"]),
    ("bytes", f"{V}/bytes", ["format", "lemmas"]),
    ("common", f"{V}/common", ["bytes", "format", "lemmas"]),
    ("blocks", f"{V}/blocks", ["bytes", "common", "format", "lemmas"]),
    ("checksum", f"{V}/checksum", ["format", "lemmas"]),
    ("inflate", f"{V}/inflate", ["bytes", "common", "format", "lemmas"]),
    ("deflate", f"{V}/deflate", ["blocks", "bytes", "common", "lemmas"]),
    ("codec", f"{V}/codec", ["common", "deflate", "inflate"]),
    ("zip", f"{V}/zip", ["codec", "bytes", "common", "format", "lemmas", "checksum"]),
    ("gzcore", f"{REPO}/crates/gzcore", ["codec", "common", "format", "zip"]),
]
MAINS = {   # the programs this repository builds: name -> (name, directory, root file, dependencies)
    "gz": ("gz", f"{REPO}/src", f"{REPO}/src/main.rs", ["gzcore", "codec", "zip"]),
    "unpack": ("unpack", f"{REPO}/src", f"{REPO}/src/unpack_main.rs", ["codec"]),
}

LIB = ["core", "os", "access", "global", "alloc", "heap", "std"]      # the standard library's crates, in link order
LIBDEPS = ["core", "access", "alloc", "os", "std"]

ap = argparse.ArgumentParser()
ap.add_argument("--unproved", action="store_true")
ap.add_argument("--toolchain", default=os.environ.get("RATTLE_HOME") or os.path.expanduser("~/.local/share/gz-toolchain/rattle"))
ap.add_argument("--work", default=f"{REPO}/.build")
ap.add_argument("--bin", default="gz", choices=sorted(MAINS))
ap.add_argument("--out", default=None)
ap.add_argument("--threads", type=int, default=4)
args = ap.parse_args()

MAIN = MAINS[args.bin]
if args.out is None: args.out = f"{REPO}/bin/{args.bin}"
tc = os.path.abspath(args.toolchain)
work = os.path.abspath(args.work)
out = os.path.abspath(args.out)
THREADS = str(args.threads)
UNPROVED = args.unproved
root = f"{tc}/toolchain/root"
rattle = f"{tc}/bin/rattle"
os.makedirs(work, exist_ok=True)
os.makedirs(os.path.dirname(out), exist_ok=True)
for stale in (out, out + ".build-log"):   # a failed build must not leave an older binary that looks like this one
    if os.path.exists(stale):
        os.remove(stale)

got = hashlib.sha256(open(rattle, "rb").read()).hexdigest()
if got != COMPILER_SHA:
    sys.exit(f"the compiler at {rattle} has sha256 {got}, not the pinned {COMPILER_SHA}; see docs/TOOLCHAIN.md")

def lib(n, ext):
    return f"{root}/bazel-out/k8-fastbuild/bin/library/{n}/{n}.{ext}"

def art(n, ext):
    return f"{work}/{n}.{ext}"

def logic_args(step):
    """The --logic ... options of the toolchain's recorded theorem or verdict step."""
    a = [l.rstrip("\n") for l in open(f"{tc}/toolchain/steps/{step}.args")]
    res, i = [], 0
    while i < len(a):
        if a[i] in ("--logic-hashes", "--checked-logic"):
            res += [a[i], f"{root}/{a[i+1]}"]; i += 2
        elif a[i] == "--logic":
            res += [a[i], a[i + 1]]; i += 2
        else:
            i += 1
    return res

log_lines = []
def run(step_args, label):
    t = time.time()
    print(f"[{label}] ...", flush=True)
    env = {"PATH": "/usr/bin:/bin", "HOME": "/tmp/gz-build-home"}   # an empty environment: no tokens, no secrets
    os.makedirs(env["HOME"], exist_ok=True)
    p = subprocess.run([rattle] + step_args, cwd=root, env=env, capture_output=True, text=True)
    if p.returncode != 0:
        print(p.stdout[-3000:]); print(p.stderr[-8000:])
        sys.exit(f"FAILED {label}")
    notes = [l for l in p.stderr.splitlines() if l.strip() and "needs AVX-512" not in l]
    if notes:
        print("\n".join(notes[-12:]))
    log_lines.append(f"[{label}] ok {time.time()-t:.0f}s")
    print(f"[{label}] ok {time.time()-t:.0f}s", flush=True)

def antt_files(d, folder):
    base = f"{d}/{folder}"
    return [(os.path.relpath(f, base), f) for f in sorted(glob.glob(f"{base}/**/*.antt", recursive=True))] if os.path.isdir(base) else []

def specs_of(d):
    s = antt_files(d, "specs") + [("Lemmas/" + r, f) for r, f in antt_files(d, "lemmas")]
    for r, f in antt_files(d, "proofs"):
        if r == "Impls.antt" or r.startswith("Impls/"):
            s.append(("../proofs/" + r, f))
    return s

crates = {n: (d, deps) for n, d, deps in CRATES}
order = []
def visit(n):
    if n not in order:
        for d in crates[n][1]: visit(d)
        order.append(n)
for d in MAIN[3]: visit(d)

def interfaces(deps):
    a = []
    for l in LIBDEPS: a += ["--interface", lib(l, "rti")]
    for d in deps: a += ["--interface", art(d, "rti")]
    return a

def codegen(deps):
    a = []
    for l in LIBDEPS: a += ["--codegen-interface", lib(l, "rtc")]
    for d in deps: a += ["--codegen-interface", art(d, "rtc")]
    return a

def contracts_below(deps):
    a = []
    for l in LIB: a += ["--contracts", lib(l, "contracts")]
    for d in deps: a += ["--contracts", art(d, "contracts")]
    return a

def compile_crate(n, d, deps, rootfile):
    run(["bodies", "--crate-name", n, "--threads", "1", "--output", art(n, "rtb")] + interfaces(deps) + codegen(deps)
        + ["--export-output", art(n, "rtg"), rootfile], f"{n} bodies")
    run(["interface", "--crate-name", n, "--threads", "1", "--output", art(n, "rti"), "--codegen-output", art(n, "rtc")]
        + interfaces(deps) + codegen(deps) + [rootfile], f"{n} interface")

def prove_library(n, d, deps, rootfile):
    lg = logic_args("theorem")
    spec = []
    for rel, f in specs_of(d): spec += ["--antt", f"{rel}={f}"]
    run(["contracts", "--crate-name", n, "--library-crates", ",".join(LIB), "--output", art(n, "contracts"), "--threads", THREADS]
        + lg + interfaces(deps) + codegen(deps) + contracts_below(deps) + spec + ["--untracked", rootfile], f"{n} contracts")
    proofs = []
    for rel, f in antt_files(d, "proofs"):
        if not (rel == "Impls.antt" or rel.startswith("Impls/")):
            proofs += ["--antt", f"{rel}={f}"]
    run(["theorem", "--crate-name", n, "--output", art(n, "theorem-untyped"), "--threads", THREADS] + lg
        + interfaces(deps) + codegen(deps) + contracts_below(deps) + ["--contracts", art(n, "contracts")] + proofs
        + ["--untracked", rootfile], f"{n} theorem")
    below, seen = [], set()
    def collect(m):
        for x in crates[m][1]:
            if x not in seen:
                seen.add(x); collect(x); below.append(art(x, "contracts"))
    collect(n)
    typing = []
    for l in LIB: typing += ["--contracts", lib(l, "contracts")]
    for p in below: typing += ["--contracts", p]
    run(["typing", "--crate-name", n, "--output", art(n, "theorem"), "--threads", THREADS] + lg + typing
        + [art(n, "theorem-untyped")], f"{n} typing")

reuse = os.environ.get("REUSE")
rebuild = set(filter(None, os.environ.get("REBUILD", "").split(",")))
for n in order:
    d, deps = crates[n]
    done = all(os.path.exists(art(n, e)) for e in (["rti", "rtb"] + ([] if UNPROVED else ["theorem"])))
    if reuse and done and n not in rebuild:
        print(f"[{n}] reused"); continue
    compile_crate(n, d, deps, f"{d}/src/lib.rt")
    if not UNPROVED:
        prove_library(n, d, deps, f"{d}/src/lib.rt")

n, d, rootfile, deps = MAIN
compile_crate(n, d, deps, rootfile)
if UNPROVED:
    words = ["build", "--unproved", "-O3", "--whole-program", "--crate-name", n, "--output", out, "--library-crates", ",".join(LIB)]
    words += [f"{l}={lib(l, 'rti')}" for l in LIB] + [f"{x}={art(x, 'rti')}" for x in order] + [f"{n}={art(n, 'rti')}"]
    run(words, f"{n} build (UNPROVED)")
    print("DONE (unproved, no verdict):", out)
    sys.exit(0)

lg = logic_args("theorem")
run(["theorem", "--crate-name", n, "--output", art(n, "theorem"), "--threads", THREADS] + lg + interfaces(deps) + codegen(deps)
    + contracts_below(deps) + ["--untracked", rootfile], f"{n} theorem")
bodies = []
for l in LIB: bodies += ["--bodies", lib(l, "rtb")]
for x in order + [n]: bodies += ["--bodies", art(x, "rtb")]
theorems = [lib(l, "theorem") for l in LIB] + [art(x, "theorem") for x in order + [n]]
run(["verdict", "--crate-name", n, "--output", out, "--threads", THREADS] + logic_args("verdict") + bodies
    + ["-O3", "--whole-program", "--no-fallback"] + theorems, f"{n} verdict")
open(out + ".build-log", "w").write(
    f"{n}: proved build (rattle verdict step passed)\n"
    f"compiler sha256: {got}\ncrates: {', '.join(order + [n])}\n"
    f"executable sha256: {hashlib.sha256(open(out, 'rb').read()).hexdigest()}\n" + "\n".join(log_lines) + "\n")
print("DONE (proved):", out)

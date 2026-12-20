#!/usr/bin/env python3
"""Turn bench/results.json into bench/RESULTS.md and the SVG charts in docs/img/.
usage: bench/report.py [results.json] [--md bench/RESULTS.md] [--img docs/img]"""
import json, os, sys, argparse, html

ap = argparse.ArgumentParser()
ap.add_argument("results", nargs="?", default=os.path.join(os.path.dirname(__file__), "results.json"))
ap.add_argument("--md", default=os.path.join(os.path.dirname(__file__), "RESULTS.md"))
ap.add_argument("--img", default=os.path.join(os.path.dirname(__file__), "..", "docs", "img"))
a = ap.parse_args()
R = json.load(open(a.results)); meta = R["meta"]; rows = R["rows"]
os.makedirs(a.img, exist_ok=True)
MT = meta["multi_threads"]
CORPORA = []
for r in rows:
    if r["corpus"] not in CORPORA: CORPORA.append(r["corpus"])
NICE = {"silesia.tar": "Silesia (tar, 212 MB)", "enwik8": "enwik8 (100 MB)", "rattle-src.tar": "source code (tar, 59 MB)",
        "github-events.json": "JSON (26 MB)", "nginx.log": "nginx log (7 MB)"}
COLORS = {"gzip": "#8a8a8a", "pigz": "#d95f02", "libdeflate": "#1b9e77", "gz": "#3b5bdb"}
NAMES = {"gzip": "GNU gzip 1.13", "pigz": "pigz 2.8", "libdeflate": "libdeflate 1.27", "gz": "gz"}

def pick(corpus, mode, label=None, level=None, tool=None, threads=None):
    out = [r for r in rows if r["corpus"] == corpus and r["mode"] == mode and r["ok"]]
    if label is not None: out = [r for r in out if r["label"] == label]
    if level is not None: out = [r for r in out if r["level"] == level]
    if tool is not None: out = [r for r in out if r["tool"] == tool]
    if threads is not None: out = [r for r in out if r["threads"] == threads]
    return out

def mbs(r): return r["bytes_out"] / 1e6 / r["wall_min"] if r["mode"] == "decompress" else r["bytes_in"] / 1e6 / r["wall_min"]

L = []
w = L.append
w("# Benchmark results\n")
w(f"Measured {meta['date']} on **{meta['cpu']}**, kernel {meta['kernel']}, with every command pinned to CPUs `{meta['cpus_used']}` "
  f"of {meta['cores_total']} (so at most {meta['multi_threads']} threads). The machine was shared with other jobs: load average {meta['load_start'][0]:.1f} at the start, "
  f"{meta['load_end'][0]:.1f} at the end. Each number is the best of {meta['reps_dec']} runs (decompression) or {meta['reps_comp']} runs (compression).")
w(f"Tools: {meta['gzip']}; {meta['pigz']}; {meta['libdeflate']}; `{meta['gz'].splitlines()[0]}`. Reproduce: see [bench/README.md](README.md).\n")
w("MB/s is uncompressed bytes per second of wall-clock time. CPU is user+sys seconds. RSS is the peak resident memory of the process.\n")

# ------------- decompression
w("## Decompression\n")
w("All decompressors read the same file per corpus: `gzip -6 -n` of the corpus. Output goes to `/dev/null`. "
  "The single-thread rows are 1 core of work (pigz still runs a reader and a checker thread beside its inflate thread: its CPU can exceed its wall time).\n")
for mt in (False, True):
    w(f"### {'Multi-thread (' + str(MT) + ' threads)' if mt else 'Single-thread'}\n")
    w("| corpus | tool | wall s | MB/s | CPU s | peak RSS MB | vs gzip |")
    w("|---|---|---:|---:|---:|---:|---:|")
    for c in CORPORA:
        base = pick(c, "decompress", label="gzip 1.13")
        for r in [x for x in pick(c, "decompress") if (x["threads"] > 1) == mt or (mt and x["tool"] == "libdeflate")]:
            if mt and r["tool"] == "libdeflate": continue
            sp = base[0]["wall_min"] / r["wall_min"] if base else float("nan")
            w(f"| {NICE.get(c, c)} | {r['label']} | {r['wall_min']:.3f} | {mbs(r):.0f} | {r['cpu_min']:.3f} | {r['rss_mb']:.0f} | {sp:.2f}x |")
    w("")

# ------------- compression
w("## Compression\n")
w("Single-thread rows: one core of work per tool (pigz `-p 1`, gz `-p 1`: one deflate stream in one member). Multi-thread rows: pigz `-p %d` (128 KiB blocks, pigz default) and gz `-p %d` (independent 4 MiB blocks written as gzip members). Every output was decompressed by libdeflate's gzip and compared with the original.\n" % (MT, MT))
w("Ratio is original size divided by compressed size (higher is better). `libdeflate -12` is its slowest level, shown once as a ceiling.\n")
for c in CORPORA:
    for mt in (False, True):
        labels = ["gzip 1.13", "pigz -p 1", "libdeflate gzip", "gz -p 1"] if not mt else [f"pigz -p {MT}", f"gz -p {MT}"]
        w(f"### {NICE.get(c, c)}, {'multi-thread (' + str(MT) + ')' if mt else 'single-thread'}\n")
        w("| level | " + " | ".join(f"{l} ratio | {l} MB/s" for l in labels) + " |")
        w("|---|" + "---:|" * (2 * len(labels)))
        levels = sorted({r["level"] for r in pick(c, "compress")})
        for lv in levels:
            cells = []
            for l in labels:
                rr = pick(c, "compress", label=l, level=lv)
                cells += [f"{rr[0]['bytes_in'] / rr[0]['bytes_out']:.3f}", f"{mbs(rr[0]):.1f}"] if rr else ["", ""]
            if any(cells): w(f"| {lv} | " + " | ".join(cells) + " |")
        w("")
w("### Peak memory when compressing (MB, level 6)\n")
w("| corpus | " + " | ".join(["gzip 1.13", "pigz -p 1", "libdeflate gzip", "gz -p 1", f"pigz -p {MT}", f"gz -p {MT}"]) + " |")
w("|---|" + "---:|" * 6)
for c in CORPORA:
    cells = []
    for l in ["gzip 1.13", "pigz -p 1", "libdeflate gzip", "gz -p 1", f"pigz -p {MT}", f"gz -p {MT}"]:
        rr = pick(c, "compress", label=l, level=6); cells.append(f"{rr[0]['rss_mb']:.0f}" if rr else "")
    w(f"| {NICE.get(c, c)} | " + " | ".join(cells) + " |")
w("")
bad = [r for r in rows if not r["ok"]]
w(f"Failed checks: {len(bad)}" + ("" if not bad else ": " + ", ".join(f"{r['corpus']} {r['label']} -{r['level']}" for r in bad)) + "\n")
open(a.md, "w").write("\n".join(L) + "\n")

# ------------- charts
def svg_wrap(w_, h_, body, title):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w_}" height="{h_}" viewBox="0 0 {w_} {h_}" font-family="Inter, Helvetica, Arial, sans-serif" role="img" aria-label="{html.escape(title)}">'
            f'<rect width="100%" height="100%" fill="#ffffff"/>{body}</svg>')

def decompress_chart():
    labels = [("gzip 1.13", "gzip"), ("pigz -p 1", "pigz"), ("libdeflate gzip", "libdeflate"), ("gz -p 1", "gz")]
    W, rowh, left, top = 860, 26, 190, 64
    groups = [c for c in CORPORA if pick(c, "decompress")]
    H = top + len(groups) * (len(labels) * rowh + 22 + 22) + 30
    mx = max(mbs(r) for c in groups for l, _ in labels for r in pick(c, "decompress", label=l)) * 1.12
    b = [f'<text x="24" y="30" font-size="19" font-weight="700" fill="#111">Decompression speed, one thread (MB/s of output, higher is better)</text>',
         f'<text x="24" y="50" font-size="12" fill="#555">{html.escape(meta["cpu"])}; best of {meta["reps_dec"]} runs; input is gzip -6 output; output to /dev/null</text>']
    y = top
    for c in groups:
        b.append(f'<text x="24" y="{y + 14}" font-size="13" font-weight="600" fill="#222">{html.escape(NICE.get(c, c))}</text>')
        y += 22
        for l, t in labels:
            rr = pick(c, "decompress", label=l)
            if not rr: y += rowh; continue
            v = mbs(rr[0]); bw = (W - left - 90) * v / mx
            b.append(f'<rect x="{left}" y="{y + 3}" width="{bw:.1f}" height="{rowh - 8}" rx="3" fill="{COLORS[t]}"/>')
            b.append(f'<text x="{left - 8}" y="{y + 17}" font-size="12" text-anchor="end" fill="#333">{NAMES[t] if t != "pigz" else "pigz -p 1"}{" -p 1" if t == "gz" else ""}</text>')
            b.append(f'<text x="{left + bw + 6:.1f}" y="{y + 17}" font-size="12" fill="#111">{v:.0f}</text>')
            y += rowh
        y += 22
    open(os.path.join(a.img, "decompress.svg"), "w").write(svg_wrap(W, H, "".join(b), "Decompression speed"))

def scatter(corpus, fname, title):
    labels = [("gzip 1.13", "gzip"), ("pigz -p 1", "pigz"), ("libdeflate gzip", "libdeflate"), ("gz -p 1", "gz")]
    W, H, L_, R_, T_, B_ = 860, 520, 78, 150, 70, 62
    pts = {t: sorted([(r["bytes_in"] / r["bytes_out"], mbs(r), r["level"]) for r in pick(corpus, "compress", label=l)], key=lambda p: p[2]) for l, t in labels}
    allp = [p for v in pts.values() for p in v]
    if not allp: return
    import math
    xmin, xmax = min(p[0] for p in allp), max(p[0] for p in allp)
    pad = (xmax - xmin) * 0.06 or 0.1; xmin -= pad; xmax += pad
    ymin, ymax = math.log10(min(p[1] for p in allp) * 0.8), math.log10(max(p[1] for p in allp) * 1.25)
    X = lambda v: L_ + (v - xmin) / (xmax - xmin) * (W - L_ - R_)
    Y = lambda v: T_ + (1 - (math.log10(v) - ymin) / (ymax - ymin)) * (H - T_ - B_)
    b = [f'<text x="24" y="30" font-size="19" font-weight="700" fill="#111">{html.escape(title)}</text>',
         f'<text x="24" y="50" font-size="12" fill="#555">each point is one level (1 to 9); up and to the right is better; one thread; {html.escape(meta["cpu"])}</text>']
    for k in range(int(math.floor(ymin)), int(math.ceil(ymax)) + 1):
        for m in (1, 2, 5):
            v = m * 10 ** k
            if math.log10(v) < ymin or math.log10(v) > ymax: continue
            b.append(f'<line x1="{L_}" x2="{W - R_}" y1="{Y(v):.1f}" y2="{Y(v):.1f}" stroke="#eee"/>')
            b.append(f'<text x="{L_ - 8}" y="{Y(v) + 4:.1f}" font-size="11" text-anchor="end" fill="#555">{v:g}</text>')
    step = 0.5 if xmax - xmin > 2 else 0.1 if xmax - xmin < 0.6 else 0.25
    v = math.ceil(xmin / step) * step
    while v <= xmax:
        b.append(f'<line x1="{X(v):.1f}" x2="{X(v):.1f}" y1="{T_}" y2="{H - B_}" stroke="#eee"/>')
        b.append(f'<text x="{X(v):.1f}" y="{H - B_ + 18}" font-size="11" text-anchor="middle" fill="#555">{v:.2f}</text>')
        v += step
    b.append(f'<text x="{(L_ + W - R_) / 2}" y="{H - 16}" font-size="12" text-anchor="middle" fill="#333">compression ratio (original / compressed)</text>')
    b.append(f'<text transform="translate(18 {(T_ + H - B_) / 2}) rotate(-90)" font-size="12" text-anchor="middle" fill="#333">compression speed, MB/s (log scale)</text>')
    for l, t in labels:
        v = pts[t]
        if not v: continue
        b.append(f'<polyline fill="none" stroke="{COLORS[t]}" stroke-width="2" points="{" ".join(f"{X(p[0]):.1f},{Y(p[1]):.1f}" for p in v)}"/>')
        for p in v:
            b.append(f'<circle cx="{X(p[0]):.1f}" cy="{Y(p[1]):.1f}" r="4" fill="{COLORS[t]}"/>')
            if p[2] in (1, 6, 9):
                b.append(f'<text x="{X(p[0]) + 6:.1f}" y="{Y(p[1]) - 6:.1f}" font-size="10" fill="{COLORS[t]}">{p[2]}</text>')
    ly = T_ + 8
    for l, t in labels:
        b.append(f'<rect x="{W - R_ + 14}" y="{ly}" width="12" height="12" rx="2" fill="{COLORS[t]}"/><text x="{W - R_ + 32}" y="{ly + 11}" font-size="12" fill="#222">{NAMES[t]}{" -p 1" if t in ("gz",) else ""}</text>')
        ly += 22
    open(os.path.join(a.img, fname), "w").write(svg_wrap(W, H, "".join(b), title))

decompress_chart()
for c, f in (("silesia.tar", "compress-silesia.svg"), ("enwik8", "compress-enwik8.svg")):
    if pick(c, "compress"): scatter(c, f, f"Compression on {NICE.get(c, c)}: speed against ratio")
print("wrote", a.md, "and charts in", a.img)

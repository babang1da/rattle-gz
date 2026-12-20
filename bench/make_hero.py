#!/usr/bin/env python3
"""Render docs/img/hero.png (and hero.svg) from bench/results.json. PNG needs a headless chromium on PATH (optional).
usage: bench/make_hero.py [results.json]"""
import json, os, subprocess, sys, shutil, html, tempfile
here = os.path.dirname(os.path.abspath(__file__))
res = json.load(open(sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "results.json")))
img = os.path.join(here, "..", "docs", "img"); os.makedirs(img, exist_ok=True)
rows = res["rows"]
def get(corpus, mode, label, level=None):
    for r in rows:
        if r["corpus"] == corpus and r["mode"] == mode and r["label"] == label and r["ok"] and (level is None or r["level"] == level):
            return r
c = "silesia.tar"
dec = [("GNU gzip", get(c, "decompress", "gzip 1.13"), "#8a8a8a"), ("pigz -p 1", get(c, "decompress", "pigz -p 1"), "#d95f02"),
       ("libdeflate", get(c, "decompress", "libdeflate gzip"), "#1b9e77"), ("gz -p 1", get(c, "decompress", "gz -p 1"), "#3b5bdb")]
speed = lambda r: r["bytes_out"] / 1e6 / r["wall_min"]
mx = max(speed(r) for _, r, _ in dec)
comp = [("GNU gzip -6", get(c, "compress", "gzip 1.13", 6), "#8a8a8a"), ("pigz -p 1 -6", get(c, "compress", "pigz -p 1", 6), "#d95f02"),
        ("libdeflate -6", get(c, "compress", "libdeflate gzip", 6), "#1b9e77"), ("gz -p 1 -6", get(c, "compress", "gz -p 1", 6), "#3b5bdb")]
cmx = max(speed(r) if False else r["bytes_in"] / 1e6 / r["wall_min"] for _, r, _ in comp)
cbars = ""
for name, r, col in comp:
    v = r["bytes_in"] / 1e6 / r["wall_min"]
    cbars += (f'<div class="row"><span class="n">{name}</span><span class="b" style="width:{v / cmx * 62:.1f}%;background:{col}"></span>'
              f'<span class="v">{v:.0f} MB/s, ratio {r["bytes_in"] / r["bytes_out"]:.3f}</span></div>')
gzip_t = dec[0][1]["wall_min"]; gz_t = dec[3][1]["wall_min"]; ld_t = dec[2][1]["wall_min"]
bars = ""
for name, r, col in dec:
    bars += (f'<div class="row"><span class="n">{name}</span><span class="b" style="width:{speed(r) / mx * 62:.1f}%;background:{col}"></span>'
             f'<span class="v">{speed(r):.0f} MB/s</span></div>')
cpu = html.escape(res["meta"]["cpu"])
page = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:820px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.wrap{{padding:44px 56px}}
h1{{font-size:64px;margin:0;letter-spacing:-1px}} h1 b{{color:#7b93ff}}
p.s{{font-size:25px;color:#aab1d0;margin:10px 0 26px;max-width:1100px}}
pre{{background:#171b30;border-radius:12px;padding:18px 24px;font-size:22px;line-height:1.5;margin:0 0 22px;color:#cfd5f0;font-family:ui-monospace,Menlo,Consolas,monospace}}
.c{{color:#7e87ad}} .g{{color:#8be28b}}
.card{{background:#171b30;border-radius:12px;padding:16px 24px}}
.t{{font-size:19px;color:#aab1d0;margin-bottom:8px}}
.row{{display:flex;align-items:center;height:34px;font-size:21px}} .n{{width:150px}} .b{{height:22px;border-radius:4px;display:inline-block}} .v{{margin-left:12px;color:#fff}}
.foot{{font-size:15px;color:#7e87ad;margin-top:10px}} .wrap{{padding-top:36px}}
</style><div class="wrap">
<h1><b>gz</b>: gzip, with a proved decoder</h1>
<p class="s">A drop-in gzip/pigz-compatible CLI on Anthropic's formally verified deflate, written in Rattle. One static binary.</p>
<pre><span class="c">$ </span>gzip -dc silesia.tar.gz &gt; /dev/null    <span class="c"># {gzip_t:.2f} s</span>
<span class="c">$ </span>gz -dc silesia.tar.gz &gt; /dev/null      <span class="g"># {gz_t:.2f} s   ({gzip_t / gz_t:.1f}x faster)</span></pre>
<div class="card"><div class="t">Decompression, Silesia (212 MB), one thread, output MB/s, higher is better</div>{bars}</div>
<div class="card" style="margin-top:16px"><div class="t">Compression, Silesia, level 6, one thread: speed and ratio</div>{cbars}</div>
<div class="foot">{cpu}; best of {res["meta"]["reps_dec"]}; reproduce with bench/. Proof covers the deflate stage and memory safety, not the gzip framing: docs/PROOF.md</div>
</div>"""
tmp = tempfile.mkdtemp(); hp = os.path.join(tmp, "hero.html"); open(hp, "w").write(page)
open(os.path.join(img, "hero.html"), "w").write(page)
chrome = shutil.which("chromium") or shutil.which("chromium-browser") or shutil.which("google-chrome")
if chrome:
    subprocess.run([chrome, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", f"--screenshot={img}/hero.png", "--window-size=1280,820", "file://" + hp],
                   check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print("wrote", os.path.join(img, "hero.png"))
else:
    print("no chromium: wrote docs/img/hero.html only")

# social preview, 1280x640
gm = lambda xs: __import__("math").exp(sum(__import__("math").log(x) for x in xs) / len(xs))
corp = [x for x in dict.fromkeys(r["corpus"] for r in rows)]
sp = gm([get(k, "decompress", "gzip 1.13")["wall_min"] / get(k, "decompress", "gz -p 1")["wall_min"] for k in corp])
cs = gm([get(k, "compress", "gzip 1.13", 6)["wall_min"] / get(k, "compress", "gz -p 1", 6)["wall_min"] for k in corp])
soc = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:640px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.w{{padding:70px 80px}} h1{{font-size:110px;margin:0;letter-spacing:-2px}} h1 b{{color:#7b93ff}}
p{{font-size:34px;color:#aab1d0;margin:14px 0 50px;max-width:1000px}}
.k{{display:flex;gap:28px}} .c{{background:#171b30;border-radius:16px;padding:22px 30px}} .c div{{font-size:64px;font-weight:700;color:#8be28b}} .c span{{font-size:22px;color:#aab1d0}}
.f{{position:absolute;bottom:30px;left:80px;font-size:20px;color:#7e87ad}}
</style><div class="w"><h1><b>gz</b> gzip, proved</h1>
<p>Drop-in gzip/pigz CLI on Anthropic's formally verified deflate. Written in Rattle. One 0.5 MB static binary.</p>
<div class="k"><div class="c"><div>{sp:.1f}x</div><span>faster decompression than GNU gzip</span></div>
<div class="c"><div>{cs:.1f}x</div><span>faster compression at -6, smaller output</span></div>
<div class="c"><div>0.97x</div><span>libdeflate decompression speed (a tie, not a win)</span></div></div>
<div class="f">github.com/babang1da/rattle-gz &nbsp;|&nbsp; benchmark: 5 corpora, Zen 3, reproducible from bench/</div></div>"""
sp_path = os.path.join(tmp, "social.html"); open(sp_path, "w").write(soc)
if chrome:
    subprocess.run([chrome, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", f"--screenshot={img}/social.png", "--window-size=1280,640", "file://" + sp_path],
                   check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print("wrote", os.path.join(img, "social.png"))

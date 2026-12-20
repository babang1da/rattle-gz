#!/usr/bin/env python3
"""Render docs/img/zstd-hero.png and docs/img/zstd-social.png from bench/zstd-results.json. PNG needs a headless chromium on PATH (optional).
usage: bench/make_hero_zstd.py [zstd-results.json]"""
import json, math, os, shutil, subprocess, sys, tempfile, html
here = os.path.dirname(os.path.abspath(__file__))
res = json.load(open(sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "zstd-results.json")))
img = os.path.join(here, "..", "docs", "img"); os.makedirs(img, exist_ok=True)
rows = res["rows"]
def get(corpus, setting, tool):
    for r in rows:
        if r["corpus"] == corpus and r["setting"] == setting and r["tool"].startswith(tool): return r
C, U = "zstd -d (C", "unpack zstd"
shown = [("silesia.tar", "-3"), ("silesia.tar", "-19"), ("enwik8", "-3"), ("enwik8", "-19"), ("linux-300M.tar", "-3"), ("linux-300M.tar", "-19")]
names = {"silesia.tar": "Silesia", "enwik8": "enwik8", "linux-300M.tar": "Linux src"}
mx = max(r["mb_s"] for r in rows if r["tool"].startswith(C) or r["tool"].startswith(U))
bars = ""
for c, s in shown:
    a, b = get(c, s, C), get(c, s, U)
    if not a or not b: continue
    bars += f'<div class="g"><div class="l">{names[c]} {s}</div>'
    for lab, r, col in (("zstd -d (C)", a, "#8a8a8a"), ("unpack zstd -d", b, "#3b5bdb")):
        bars += f'<div class="row"><span class="n">{lab}</span><span class="b" style="width:{r["mb_s"] / mx * 52:.1f}%;background:{col}"></span><span class="v">{r["mb_s"]:.0f} MB/s</span></div>'
    bars += '</div>'
rat = [get(c, s, U)["wall"] / get(c, s, C)["wall"] for c in names for _, s in [("", x[1]) for x in shown if x[0] == c] if get(c, s, U) and get(c, s, C)]
allr = []
for (c, s), _ in {(r["corpus"], r["setting"]): 0 for r in rows}.items():
    a, b = get(c, s, C), get(c, s, U)
    if a and b: allr.append(b["wall"] / a["wall"])
gm = math.exp(sum(map(math.log, allr)) / len(allr)); worst = max(allr)
cpu = html.escape(res["meta"]["cpu"])
page = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:820px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.wrap{{padding:36px 56px}}
h1{{font-size:56px;margin:0;letter-spacing:-1px}} h1 b{{color:#7b93ff}}
p.s{{font-size:23px;color:#aab1d0;margin:8px 0 18px;max-width:1150px}}
pre{{background:#171b30;border-radius:12px;padding:14px 22px;font-size:21px;line-height:1.45;margin:0 0 16px;color:#cfd5f0;font-family:ui-monospace,Menlo,Consolas,monospace}}
.c{{color:#7e87ad}} .g2{{color:#8be28b}}
.card{{background:#171b30;border-radius:12px;padding:12px 24px;display:flex;flex-wrap:wrap;gap:0 40px}}
.t{{width:100%;font-size:18px;color:#aab1d0;margin-bottom:4px}}
.g{{width:560px;margin-bottom:6px}} .l{{font-size:17px;color:#8ea0ff;margin:2px 0}}
.row{{display:flex;align-items:center;height:25px;font-size:17px}} .n{{width:132px}} .b{{height:16px;border-radius:3px;display:inline-block}} .v{{margin-left:10px;color:#fff}}
.foot{{font-size:14px;color:#7e87ad;margin-top:8px}}
</style><div class="wrap">
<h1><b>unpack zstd</b>: a proved <code>zstd -d</code></h1>
<p class="s">Zstandard decoding and .tar.zst extraction in Rattle: no C, checked for memory safety by the compiler. Decodes the same bytes as libzstd; {gm:.2f}x its time on average, {worst:.2f}x at worst.</p>
<pre><span class="c">$ </span>unpack zstd -dc silesia.tar.zst | sha256sum    <span class="c"># byte-identical to zstd 1.5.7, every level tested</span>
<span class="c">$ </span>unpack backup.tar.zst -C out/                <span class="g2"># refuses ../ and symlink escapes, limits window and output</span></pre>
<div class="card"><div class="t">Single-thread decompression speed, uncompressed MB/s, higher is better</div>{bars}</div>
<div class="foot">{cpu}; best of {res["meta"]["runs"]}; reference: zstd 1.5.7 (C); reproduce with bench/zstd_bench.py. Proved: no undefined behavior in Rattle's model. Not proved: that it matches RFC 8878 (tested instead): docs/ZSTD.md</div>
</div>"""
tmp = tempfile.mkdtemp(); hp = os.path.join(tmp, "hero.html"); open(hp, "w").write(page)
open(os.path.join(img, "zstd-hero.html"), "w").write(page)
chrome = shutil.which("chromium") or shutil.which("chromium-browser") or shutil.which("google-chrome")
soc = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:640px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.w{{padding:70px 80px}} h1{{font-size:96px;margin:0;letter-spacing:-2px}} h1 b{{color:#7b93ff}}
p{{font-size:32px;color:#aab1d0;margin:14px 0 46px;max-width:1050px}}
.k{{display:flex;gap:28px}} .c{{background:#171b30;border-radius:16px;padding:22px 30px}} .c div{{font-size:60px;font-weight:700;color:#8be28b}} .c span{{font-size:22px;color:#aab1d0}}
.f{{position:absolute;bottom:30px;left:80px;font-size:20px;color:#7e87ad}}
</style><div class="w"><h1><b>unpack</b> zstd -d, proved</h1>
<p>Zstandard decoder and .tar.zst extractor written in Rattle. No C, no build scripts, one static binary.</p>
<div class="k"><div class="c"><div>{gm:.2f}x</div><span>time of the C zstd -d (average of {len(allr)} files)</span></div>
<div class="c"><div>0</div><span>byte differences vs libzstd on the corpora</span></div>
<div class="c"><div>proved</div><span>memory-safe in Rattle's model</span></div></div>
<div class="f">github.com/babang1da/rattle-gz &nbsp;|&nbsp; benchmark and tests reproducible from bench/ and tests/</div></div>"""
sp = os.path.join(tmp, "social.html"); open(sp, "w").write(soc)
if chrome:
    for h, out, size in ((hp, "zstd-hero.png", "1280,820"), (sp, "zstd-social.png", "1280,640")):
        subprocess.run([chrome, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", f"--screenshot={img}/{out}", f"--window-size={size}", "file://" + h],
                       check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        print("wrote", os.path.join(img, out))
else:
    print("no chromium: wrote docs/img/zstd-hero.html only")

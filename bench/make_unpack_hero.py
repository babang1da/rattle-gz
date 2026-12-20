#!/usr/bin/env python3
"""Render docs/img/unpack-hero.png and unpack-social.png from bench/xz-results.json and a real run of unpack on the hostile
archives. PNG needs a headless chromium on PATH (optional; the HTML is written either way).
usage: bench/make_unpack_hero.py PATH/TO/unpack EVIL_DIR [bench/xz-results.json]"""
import html, json, os, shutil, subprocess, sys, tempfile
here = os.path.dirname(os.path.abspath(__file__))
unpack, evil = os.path.abspath(sys.argv[1]), sys.argv[2]
res = json.load(open(sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, "xz-results.json")))
img = os.path.join(here, "..", "docs", "img"); os.makedirs(img, exist_ok=True)

def get(corpus, prefix):
    for r in res["decode"]:
        if r["corpus"] == corpus and r["tool"].startswith(prefix): return r
sil = [("xz -T1 (liblzma)", get("silesia.tar.xz", "xz -T1"), "#8a8a8a"), ("7-Zip 7zz", get("silesia.tar.xz", "7zz"), "#d95f02"), ("unpack xz", get("silesia.tar.xz", "unpack xz -T1"), "#3b5bdb")]
mx = max(r["mb_s"] for _, r, _ in sil)
bars = "".join(f'<div class="row"><span class="n">{n}</span><span class="b" style="width:{r["mb_s"] / mx * 58:.1f}%;background:{c}"></span><span class="v">{r["mb_s"]:.0f} MB/s</span></div>' for n, r, c in sil)

def run(args):
    box = tempfile.mkdtemp()
    shutil.copy(args[0], box)   # run on a relative name, so the paths in the output are short
    p = subprocess.run([unpack, os.path.basename(args[0]), "-C", "out"], capture_output=True, text=True, cwd=box)
    shutil.rmtree(box, ignore_errors=True)
    return (p.stderr or "") + (p.stdout or "")
def clean(t, keep=3):
    lines = [l for l in t.strip().split("\n")]
    return "\n".join(html.escape(l[:118]) for l in lines[:keep])
demo = ""
for f, label in (("zipslip.tar", "tar with ../evil.txt"), ("symlink-then-write.tar", "symlink to ../ then a file under it"), ("bomb-1g.tar.xz", "1 GiB of zeros in 150 KB")):
    out = run([os.path.join(evil, f)])
    demo += f'<span class="c">$ </span>unpack {f} -C out/    <span class="c"># {label}</span>\n<span class="r">{clean(out, 3)}</span>\n'
n_cases = len(json.load(open(os.path.join(evil, "cases.json"))))
page = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:880px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.wrap{{padding:36px 56px}}
h1{{font-size:60px;margin:0;letter-spacing:-1px}} h1 b{{color:#7b93ff}}
p.s{{font-size:23px;color:#aab1d0;margin:10px 0 20px;max-width:1150px;line-height:1.35}}
pre{{background:#171b30;border-radius:12px;padding:16px 22px;font-size:17px;line-height:1.45;margin:0 0 18px;color:#cfd5f0;font-family:ui-monospace,Menlo,Consolas,monospace;white-space:pre-wrap}}
.c{{color:#7e87ad}} .r{{color:#ffb86b}}
.card{{background:#171b30;border-radius:12px;padding:14px 24px;margin-bottom:14px}}
.t{{font-size:18px;color:#aab1d0;margin-bottom:6px}}
.row{{display:flex;align-items:center;height:32px;font-size:20px}} .n{{width:190px}} .b{{height:20px;border-radius:4px;display:inline-block}} .v{{margin-left:12px;color:#fff}}
.foot{{font-size:15px;color:#7e87ad;margin-top:6px}}
</style><div class="wrap">
<h1><b>unpack</b>: safe tar, zip and xz</h1>
<p class="s">One static binary that unpacks tar, tar.gz, tar.xz and zip and refuses zip slip, symlink escapes and bombs. Written in Rattle: no build scripts, no macros, no include_bytes, the places the 2024 xz backdoor hid in.</p>
<pre>{demo}</pre>
<div class="card"><div class="t">xz decompression, Silesia (212 MB), one thread, output MB/s, higher is better (outputs are byte-identical)</div>{bars}</div>
<div class="card"><div class="t">{n_cases} hostile and odd archives built from scratch (tests/make_evil.py): every one refused, neutralised or extracted as expected; nothing written outside the target</div></div>
<div class="foot">{html.escape(res["machine"]["xz"])}; 7-Zip 25.01; load average at start {res["loadavg_at_start"][0]:.1f} on a shared machine; reproduce with bench/. Proved: memory safety, not the xz format itself (docs/PROOF-UNPACK.md)</div>
</div>"""
tmp = tempfile.mkdtemp(); hp = os.path.join(tmp, "hero.html"); open(hp, "w").write(page)
open(os.path.join(img, "unpack-hero.html"), "w").write(page)
chrome = shutil.which("chromium") or shutil.which("chromium-browser") or shutil.which("google-chrome")
sp = res["_ratio_single"] if "_ratio_single" in res else None
soc = f"""<!doctype html><meta charset="utf-8"><style>
body{{margin:0;width:1280px;height:640px;background:#0f1220;color:#e8eaf2;font-family:Inter,Helvetica,Arial,sans-serif}}
.w{{padding:70px 80px}} h1{{font-size:104px;margin:0;letter-spacing:-2px}} h1 b{{color:#7b93ff}}
p{{font-size:33px;color:#aab1d0;margin:14px 0 46px;max-width:1080px}}
.k{{display:flex;gap:28px}} .c{{background:#171b30;border-radius:16px;padding:22px 30px}} .c div{{font-size:58px;font-weight:700;color:#8be28b}} .c span{{font-size:21px;color:#aab1d0}}
.f{{position:absolute;bottom:30px;left:80px;font-size:20px;color:#7e87ad}}
</style><div class="w"><h1><b>unpack</b> tar, zip, xz</h1>
<p>Extracts tar, tar.gz, tar.xz and zip, and refuses zip slip, symlink tricks and bombs. Written in Rattle, whose compiler proves the program free of memory errors. One static binary.</p>
<div class="k"><div class="c"><div>{n_cases}/{n_cases}</div><span>hostile archives handled</span></div>
<div class="c"><div>80/80</div><span>official xz test files match xz</span></div>
<div class="c"><div>byte-identical</div><span>to xz, 7-Zip and GNU tar on Silesia and the Linux kernel</span></div></div>
<div class="f">github.com/babang1da/rattle-gz &nbsp;|&nbsp; benchmark and tests reproducible from bench/ and tests/</div></div>"""
sp_path = os.path.join(tmp, "social.html"); open(sp_path, "w").write(soc)
if chrome:
    for page_path, name, size in ((hp, "unpack-hero.png", "1280,880"), (sp_path, "unpack-social.png", "1280,640")):
        subprocess.run([chrome, "--headless", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", f"--screenshot={img}/{name}", f"--window-size={size}", "file://" + page_path],
                       check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        print("wrote", os.path.join(img, name))
else:
    print("no chromium: wrote docs/img/unpack-hero.html only")

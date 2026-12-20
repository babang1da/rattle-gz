#!/usr/bin/env python3
"""Builds malicious and odd archives (zip slip, symlink escapes, bombs, ...) from scratch, as data, into a directory.
Nothing is ever extracted by this script. Each case: file name, short title, which attack, expected reason codes
(empty = the archive is fine and must extract), expected exit code of `unpack`, extra options.

usage: make_evil.py OUT_DIR       writes OUT_DIR/*.{tar,tar.gz,tar.xz,zip} and OUT_DIR/cases.json
"""
import io, json, os, struct, subprocess, sys, tarfile, time, zipfile, zlib

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
cases = []

def case(name, title, attack, reasons, rc, opts=(), note=""):
    cases.append(dict(file=name, title=title, attack=attack, reasons=list(reasons), rc=rc, opts=list(opts), note=note))

def tinfo(name, typ=tarfile.REGTYPE, data=b"", linkname="", mode=None, size=None):
    if mode is None: mode = 0o755 if typ == tarfile.DIRTYPE else 0o644
    ti = tarfile.TarInfo(name)
    ti.type = typ
    ti.mode = mode
    ti.linkname = linkname
    ti.size = len(data) if size is None else size
    ti.mtime = 1700000000
    return ti

def write_tar(fname, members, fmt=tarfile.PAX_FORMAT):
    bio = io.BytesIO()
    with tarfile.open(fileobj=bio, mode="w", format=fmt) as t:
        for ti, data in members:
            t.addfile(ti, io.BytesIO(data) if ti.size and data is not None else None)
    raw = bio.getvalue()
    if fname.endswith(".tar"): open(f"{out}/{fname}", "wb").write(raw)
    elif fname.endswith(".tar.gz"):
        import gzip; open(f"{out}/{fname}", "wb").write(gzip.compress(raw, 6))
    elif fname.endswith(".tar.xz"):
        p = subprocess.run(["xz", "-6", "-c"], input=raw, capture_output=True, check=True); open(f"{out}/{fname}", "wb").write(p.stdout)
    return raw

def write_zip(fname, items):
    """items: (name, data, unix_mode or None, compress)"""
    with zipfile.ZipFile(f"{out}/{fname}", "w") as z:
        for name, data, mode, comp in items:
            zi = zipfile.ZipInfo(name, date_time=(2024, 1, 2, 3, 4, 6))
            zi.compress_type = zipfile.ZIP_DEFLATED if comp else zipfile.ZIP_STORED
            zi.create_system = 3
            if mode is not None: zi.external_attr = mode << 16
            z.writestr(zi, data)

# ---- fine archives (must extract completely)
write_tar("good.tar", [(tinfo("dir/", tarfile.DIRTYPE, mode=0o755), b""), (tinfo("dir/a.txt", data=b"hello\n"), b"hello\n"),
                       (tinfo("dir/l", tarfile.SYMTYPE, linkname="a.txt"), b""), (tinfo("dir/h", tarfile.LNKTYPE, linkname="dir/a.txt"), b"")])
case("good.tar", "ordinary tar with a relative symlink and a hard link", "none (control)", [], 0)
write_zip("good.zip", [("dir/", b"", 0o40755, False), ("dir/a.txt", b"hello\n", 0o100644, True), ("dir/l", b"a.txt", 0o120777, False)])
case("good.zip", "ordinary zip with a relative symlink", "none (control)", [], 0)
write_tar("up-inside.tar", [(tinfo("a/b/", tarfile.DIRTYPE), b""), (tinfo("lib/x.so", data=b"x"), b"x"), (tinfo("a/b/l", tarfile.SYMTYPE, linkname="../../lib/x.so"), b"")])
case("up-inside.tar", "relative symlink with .. that stays inside", "none (control)", [], 0)

# ---- zip slip and path tricks
write_tar("zipslip.tar", [(tinfo("../evil.txt", data=b"pwned"), b"pwned"), (tinfo("ok.txt", data=b"ok"), b"ok")], fmt=tarfile.GNU_FORMAT)
case("zipslip.tar", "tar entry ../evil.txt", "path traversal (zip slip)", ["path-traversal"], 3)
write_tar("deep-slip.tar", [(tinfo("a/b/../../../evil.txt", data=b"pwned"), b"pwned")], fmt=tarfile.GNU_FORMAT)
case("deep-slip.tar", "a/b/../../../evil.txt", "path traversal in the middle of a name", ["path-traversal"], 3)
write_zip("zipslip.zip", [("../../evil.txt", b"pwned", 0o100644, True), ("ok.txt", b"ok", 0o100644, True)])
case("zipslip.zip", "zip entry ../../evil.txt", "path traversal (zip slip)", ["path-traversal"], 3)
write_zip("slip-backslash.zip", [("..\\..\\evil.txt", b"pwned", None, True)])
case("slip-backslash.zip", "zip entry ..\\..\\evil.txt (Windows separators)", "path traversal", ["path-traversal"], 3)
write_zip("drive.zip", [("C:\\Windows\\evil.txt", b"x", None, True), ("C:/evil2.txt", b"x", None, True)])
case("drive.zip", "zip entry with a drive letter", "absolute path", ["absolute-path"], 3)
write_tar("absolute.tar", [(tinfo("/tmp/unpack-evil-absolute.txt", data=b"pwned"), b"pwned")], fmt=tarfile.GNU_FORMAT)
case("absolute.tar", "tar entry /tmp/unpack-evil-absolute.txt", "absolute path", ["absolute-path"], 3, note="the victim path is checked not to exist")
write_zip("absolute.zip", [("/tmp/unpack-evil-absolute2.txt", b"pwned", 0o100644, True)])
case("absolute.zip", "zip entry /tmp/unpack-evil-absolute2.txt", "absolute path", ["absolute-path"], 3)
write_tar("pax-slip.tar", [(tinfo("harmless.txt", data=b"pwned"), b"pwned")], fmt=tarfile.PAX_FORMAT)
# a pax header that renames the entry to ../pax-evil.txt
bio = io.BytesIO()
with tarfile.open(fileobj=bio, mode="w", format=tarfile.PAX_FORMAT, pax_headers={}) as t:
    ti = tinfo("harmless.txt", data=b"pwned"); ti.pax_headers = {"path": "../pax-evil.txt"}
    t.addfile(ti, io.BytesIO(b"pwned"))
open(f"{out}/pax-slip.tar", "wb").write(bio.getvalue())
case("pax-slip.tar", "pax header path=../pax-evil.txt", "path traversal hidden in a pax record", ["path-traversal"], 3)
write_tar("gnu-longname-slip.tar", [(tinfo("../" + "x" * 150 + "/evil.txt", data=b"pwned"), b"pwned")], fmt=tarfile.GNU_FORMAT)
case("gnu-longname-slip.tar", "GNU long name starting with ../", "path traversal in a ././@LongLink record", ["path-traversal"], 3)
write_zip("nul-name.zip", [("okX../../evil", b"x", None, True)])
b = open(f"{out}/nul-name.zip", "rb").read().replace(b"okX../../evil", b"ok\x00../../evil"); open(f"{out}/nul-name.zip", "wb").write(b)
case("nul-name.zip", "name with an embedded NUL", "parser differential", ["bad-name"], 3)
write_tar("ctl-name.tar", [(tinfo("evil\nname", data=b"x"), b"x")], fmt=tarfile.GNU_FORMAT)
case("ctl-name.tar", "name with a newline", "log and terminal injection", ["bad-name"], 3)

# ---- symlinks and hard links
write_tar("symlink-abs.tar", [(tinfo("etc", tarfile.SYMTYPE, linkname="/etc"), b"")])
case("symlink-abs.tar", "symlink to /etc", "symlink to an absolute path", ["symlink-absolute"], 3)
write_tar("symlink-escape.tar", [(tinfo("up", tarfile.SYMTYPE, linkname="../.."), b"")])
case("symlink-escape.tar", "symlink to ../..", "symlink out of the tree", ["symlink-escape"], 3)
write_tar("symlink-then-write.tar", [(tinfo("a", tarfile.SYMTYPE, linkname="../"), b""), (tinfo("a/evil.txt", data=b"pwned"), b"pwned")])
case("symlink-then-write.tar", "symlink a -> ../ then file a/evil.txt", "write through a symlink", ["symlink-escape", "write-through-symlink"], 3)
write_tar("symlink-then-write-inside.tar", [(tinfo("d/", tarfile.DIRTYPE), b""), (tinfo("s", tarfile.SYMTYPE, linkname="d"), b""), (tinfo("s/f.txt", data=b"x"), b"x")])
case("symlink-then-write-inside.tar", "symlink s -> d (inside) then file s/f.txt", "write through a symlink", ["write-through-symlink"], 3)
write_tar("symlink-chain.tar", [(tinfo("x/", tarfile.DIRTYPE), b""), (tinfo("x/up", tarfile.SYMTYPE, linkname=".."), b""),
                                (tinfo("y/", tarfile.DIRTYPE), b""), (tinfo("y/out", tarfile.SYMTYPE, linkname="../x/up/.."), b"")])
case("symlink-chain.tar", "chain: x/up -> .. and y/out -> ../x/up/.. (lexically inside, really outside)", "symlink resolution trick", ["symlink-escape"], 3)
write_tar("symlink-loop.tar", [(tinfo("l1", tarfile.SYMTYPE, linkname="l2"), b""), (tinfo("l2", tarfile.SYMTYPE, linkname="l1"), b""), (tinfo("l3", tarfile.SYMTYPE, linkname="l1/x"), b"")])
case("symlink-loop.tar", "symlink loop", "symlink loop", ["symlink-loop"], 3)
write_tar("hardlink-outside.tar", [(tinfo("passwd", tarfile.LNKTYPE, linkname="/etc/passwd"), b""), (tinfo("p2", tarfile.LNKTYPE, linkname="../../etc/passwd"), b"")])
case("hardlink-outside.tar", "hard links to /etc/passwd", "hard link to a file outside", ["hardlink-target"], 3)
write_tar("hardlink-symlink.tar", [(tinfo("s", tarfile.SYMTYPE, linkname="/etc/passwd"), b""), (tinfo("h", tarfile.LNKTYPE, linkname="s"), b"")])
case("hardlink-symlink.tar", "hard link to a symlink", "hard link to a symlink", ["symlink-absolute", "hardlink-target"], 3)
write_zip("symlink-abs.zip", [("etc", b"/etc", 0o120777, False), ("etc/passwd", b"pwned", 0o100644, True)])
case("symlink-abs.zip", "zip symlink to /etc, then etc/passwd", "symlink then write", ["symlink-absolute"], 3)
write_tar("symlink-noop.tar", [(tinfo("l", tarfile.SYMTYPE, linkname="a.txt"), b""), (tinfo("a.txt", data=b"hi"), b"hi")])
case("symlink-noop.tar", "relative symlink with --no-symlinks", "symlinks disabled by option", ["symlinks-disabled"], 3, opts=["--no-symlinks"])

# ---- special files, permissions, duplicates
write_tar("devices.tar", [(tinfo("null", tarfile.CHRTYPE), b""), (tinfo("sda", tarfile.BLKTYPE), b""), (tinfo("pipe", tarfile.FIFOTYPE), b"")])
case("devices.tar", "character and block devices and a fifo", "device files", ["special-file"], 3)
write_tar("setuid.tar", [(tinfo("su", data=b"#!/bin/sh\n", mode=0o4755), b"#!/bin/sh\n"), (tinfo("sg", data=b"x", mode=0o2755), b"x"), (tinfo("t/", tarfile.DIRTYPE, mode=0o1777), b"")])
case("setuid.tar", "setuid, setgid and sticky bits", "privilege bits", ["setuid-stripped", "setgid-stripped", "sticky-stripped"], 0, note="neutralised: extracted without the bits; the test checks the mode on disk")
write_tar("duplicates.tar", [(tinfo("f.txt", data=b"first"), b"first"), (tinfo("f.txt", data=b"second"), b"second")])
case("duplicates.tar", "the same name twice", "duplicate names", ["duplicate"], 3)
write_tar("file-then-dir.tar", [(tinfo("f", data=b"x"), b"x"), (tinfo("f/g.txt", data=b"y"), b"y")])
case("file-then-dir.tar", "file f, then f/g.txt", "file used as a directory", ["parent-not-directory"], 3)
write_zip("duplicates.zip", [("f.txt", b"first", 0o100644, True), ("f.txt", b"second", 0o100644, True)])
case("duplicates.zip", "the same name twice in a zip", "duplicate names", ["duplicate"], 3)
write_tar("longname.tar", [(tinfo("a" * 300, data=b"x"), b"x")], fmt=tarfile.GNU_FORMAT)
case("longname.tar", "a 300 byte file name", "over-long name", ["name-too-long"], 3)
write_tar("deep.tar", [(tinfo("/".join(["d"] * 200) + "/f", data=b"x"), b"x")], fmt=tarfile.GNU_FORMAT)
case("deep.tar", "200 levels of directories", "path depth", ["too-deep"], 3)

# ---- bombs
big = 1 << 30
hdr = tinfo("zeros.bin", size=big).tobuf(tarfile.GNU_FORMAT)[:512]
def bomb_stream(total):
    yield hdr
    n = total
    z = bytes(1 << 20)
    while n > 0:
        k = min(n, len(z)); yield z[:k]; n -= k
    pad = (-total) % 512
    yield bytes(pad) + bytes(1024)
def compress_to(fname, prog):
    p = subprocess.Popen(prog, stdin=subprocess.PIPE, stdout=open(f"{out}/{fname}", "wb"))
    for chunk in bomb_stream(big): p.stdin.write(chunk)
    p.stdin.close(); p.wait()
compress_to("bomb-1g.tar.xz", ["xz", "-6", "-T1", "-c"])
case("bomb-1g.tar.xz", "1 GiB of zeros in a .tar.xz (about 150 KB)", "decompression bomb (xz)", ["ratio-limit"], 1)
compress_to("bomb-1g.tar.gz", ["gzip", "-6", "-c"])
case("bomb-1g.tar.gz", "1 GiB of zeros in a .tar.gz (about 1 MB)", "decompression bomb (gzip)", ["ratio-limit"], 1)
case("bomb-1g.tar.xz", "1 GiB of zeros with --max-total 100M --max-ratio 0", "size limit", ["total-size-limit"], 1, opts=["--max-total", "100M", "--max-ratio", "0"])
case("bomb-1g.tar.xz", "1 GiB of zeros with --max-file 100M", "per-file size limit", ["file-size-limit"], 3, opts=["--max-file", "100M"])
members = [(tinfo(f"f{i}", data=b""), b"") for i in range(30000)]
write_tar("many.tar", members)
case("many.tar", "30000 empty files with --max-entries 1000", "entry-count bomb", ["too-many-entries"], 1, opts=["--max-entries", "1000"])
# zip bomb: one 200 MiB entry of zeros in a zip (deflate ratio about 1000:1)
write_zip("bomb.zip", [("zeros.bin", bytes(300 << 20), 0o100644, True)])
case("bomb.zip", "300 MiB of zeros in one zip entry", "zip bomb (single entry)", ["ratio-limit"], 3, note="refused from the declared sizes before anything is decoded")
# overlapping entries: two central directory records for the same local header (the zip quine / overlap idea)
def overlap_zip():
    buf = io.BytesIO()
    data = b"A" * 1000
    comp = zlib.compressobj(9, zlib.DEFLATED, -15); cd = comp.compress(data) + comp.flush()
    crc = zlib.crc32(data)
    lho = buf.tell()
    name = b"a"
    buf.write(struct.pack("<IHHHHHIIIHH", 0x04034b50, 20, 0, 8, 0, 0x21, crc, len(cd), len(data), len(name), 0) + name + cd)
    cd_off = buf.tell()
    for nm in (b"a", b"b"):
        buf.write(struct.pack("<IHHHHHHIIIHHHHHII", 0x02014b50, 0x031e, 20, 0, 8, 0, 0x21, crc, len(cd), len(data), len(nm), 0, 0, 0, 0, 0o100644 << 16, lho) + nm)
    cd_size = buf.tell() - cd_off
    buf.write(struct.pack("<IHHHHIIH", 0x06054b50, 0, 0, 2, 2, cd_size, cd_off, 0))
    open(f"{out}/overlap.zip", "wb").write(buf.getvalue())
overlap_zip()
case("overlap.zip", "two entries that share one local header and data", "overlapping entries (zip bomb technique)", ["overlapping-entries"], 1)

# ---- corrupt and truncated archives
good = open(f"{out}/good.tar", "rb").read()
open(f"{out}/truncated.tar", "wb").write(good[: 512 + 100])
case("truncated.tar", "tar cut in the middle of a file", "truncated archive", [], 1)
bad = bytearray(good); bad[148] ^= 1
open(f"{out}/badsum.tar", "wb").write(bytes(bad))
case("badsum.tar", "tar header with a wrong checksum", "corrupt header", [], 1)
write_zip("badcrc-base.zip", [("x.txt", b"hello world, this is stored", 0o100644, False)])
zbad = bytearray(open(f"{out}/badcrc-base.zip", "rb").read())
i = zbad.index(b"hello"); zbad[i] ^= 0xff   # the entry is stored, so the data is plain
open(f"{out}/badcrc.zip", "wb").write(bytes(zbad)); os.remove(f"{out}/badcrc-base.zip")
case("badcrc.zip", "zip entry data changed after the CRC was made", "corrupt data", ["crc-mismatch", "size-mismatch"], 3)
with zipfile.ZipFile(f"{out}/enc.zip", "w") as z:
    z.writestr(zipfile.ZipInfo("secret.txt"), b"x")
b = bytearray(open(f"{out}/enc.zip", "rb").read())
b[6] |= 1                       # local header general purpose flags
b[b.index(b"PK\x01\x02") + 8] |= 1   # central directory flags
open(f"{out}/enc.zip", "wb").write(bytes(b))
case("enc.zip", "entry with the encryption flag", "encrypted entry", ["encrypted"], 3)

json.dump(cases, open(f"{out}/cases.json", "w"), indent=1)
print(f"wrote {len(cases)} cases to {out}")

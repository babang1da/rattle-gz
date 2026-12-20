# gz, xz and unpack: gzip, pigz, xz, tar and zip alternatives written in Rattle, with proved memory safety

![gz decompresses Silesia 2.2x faster than GNU gzip, on par with libdeflate, and compresses faster than all three at the same ratio](docs/img/hero.png)

[![CI](https://github.com/babang1da/rattle-gz/actions/workflows/ci.yml/badge.svg)](https://github.com/babang1da/rattle-gz/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/babang1da/rattle-gz)](https://github.com/babang1da/rattle-gz/releases/latest)
[![Written in Rattle](https://img.shields.io/badge/written%20in-Rattle-orange)](https://github.com/anthropics/rattle)
[![Deflate proved](https://img.shields.io/badge/deflate-proved%20against%20a%20spec-brightgreen)](docs/PROOF.md)

**This repository is a small toolkit of static Linux x86-64 binaries, written in Anthropic's research language [Rattle](https://github.com/anthropics/rattle), for compressing and safely unpacking archives:**
`gz` is a gzip and pigz alternative on a formally verified deflate decoder; `unpack` is a safe extractor for tar, tar.gz, tar.xz, tar.zst and zip that refuses zip slip, symlink escapes and bombs,
and it contains an xz/LZMA2 decoder and encoder (`unpack xz`, an `xz`, `unxz` and `xzcat` alternative) and a Zstandard decoder (`unpack zstd -d`, a `zstd -d`, `unzstd` and `zstdcat` alternative). The compiler proves each whole executable free of undefined behavior (memory safety, not functional correctness except where stated below).

Why that matters for xz and archive tools: in 2024 a backdoor ([CVE-2024-3094](https://nvd.nist.gov/vuln/detail/CVE-2024-3094)) was hidden in xz Utils inside the build scripts and binary test files of the release tarballs
([maintainer's account](https://tukaani.org/xz-backdoor/), [original disclosure](https://www.openwall.com/lists/oss-security/2024/03/29/4)). Rattle has no build scripts, no macros that run code and no `include_bytes`, and these tools have no C, so that hiding place does not exist here.
That is a reduction of attack surface, not a guarantee: the compiler is research-preview software that is "not security audited".

| Tool | Replaces | What is special | Jump to |
|---|---|---|---|
| `gz` | `gzip`, `pigz` | deflate proved against a formal spec; 2.1x faster than GNU gzip | below |
| `unpack` | `tar -x`, `unzip`, safe archive extraction | refuses path traversal, link tricks, devices, setuid and bombs; `--json` report | [unpack](#unpack-safe-unpacking-of-tar-targz-tarxz-and-zip-with-an-xz-decoder-written-in-rattle) |
| `unpack xz` | `xz`, `unxz`, `xzcat` | xz/LZMA2 decoder byte-identical to xz 5.8.1 and 7-Zip on the official test files; basic encoder, presets 0 to 6 | [xz](#xz-decoding-speed-and-memory) |
| `unpack zstd` | `zstd -d`, `unzstd`, `zstdcat`, `tar --zstd -x` | Zstandard decoder byte-identical to libzstd 1.5.7 on Silesia, enwik8 and Linux source at levels 1 to 22; 1.45x its time on average; decode only | [zstd](#zstandard-unpack-zstd--d-tarzst-and-gz---format-zstd) |

**gz is a drop-in replacement for `gzip` and `pigz`** (same flags, same `.gz` files, multi-member files, CRC-32 and size checks, `gunzip` and `zcat` names)
that runs the **formally verified deflate decoder and encoder from Anthropic's [Rattle](https://github.com/anthropics/rattle) zlib example**.
On our test machine, decompression is **2.1x faster than GNU gzip** (1.8x to 2.4x on five corpora) and about as fast as libdeflate;
compression at level 6 is **2.7x faster than gzip with 0.8% smaller output**, and `-p 4` is 1.9x faster than `pigz -p 4`.
One static 0.5 MB Linux x86-64 binary, no dependencies. It adds the zlib and raw deflate formats, multithreaded compression, and `--max-output` to stop gzip bombs.

What "proved" means here, in one sentence: **the deflate stage of decompression (and of compression) is proved against a 500-line formal specification
of RFC 1951, and the whole executable is proved free of undefined behavior in Rattle's model of x86-64 Linux; the gzip header, CRC-32 and command line are
ordinary tested code.** Details and limits: [docs/PROOF.md](docs/PROOF.md).


## Install

> Install gz and unpack with `curl -fsSL https://raw.githubusercontent.com/babang1da/rattle-gz/main/install.sh | sh`, then use `gz -k FILE`, `gz -d FILE.gz` and `unpack archive.tar.xz -C out/`.

`install.sh` downloads the release binaries (`gz` and `unpack`), verifies each SHA-256, and installs them plus `gunzip`, `zcat`, `unxz` and `xzcat` links into `~/.local/bin`
(`GZ_BIN_DIR=...` to change, `GZ_TOOLS=gz` for one tool only, `GZ_NO_LINKS=1` for no links). Linux x86-64 only: that is a limit of the Rattle compiler (use Docker or WSL elsewhere).
Release binaries are built by CI with every proof checked and ship with `gz-linux-x86_64.build-log`. Build from source: [below](#build-from-source).

## Use

```console
$ gz -k access.log                  # access.log.gz, keep the original (gzip's -k)
$ gz -d access.log.gz               # back again; gunzip and zcat work as names
$ gz -9 -p 8 big.tar                # level 9 on 8 threads (default: all cores)
$ gz -dc --max-output 1G upload.gz  # fail instead of filling the disk or memory with a gzip bomb
$ gz --format zlib -c x | gz --format zlib -dc    # zlib (RFC 1950); --format raw is bare deflate (RFC 1951)
$ gz -t *.gz && gz -l archive.gz    # test integrity, list sizes
```

| Option | |
|---|---|
| `-d` `-c` `-k` `-f` `-t` `-l` `-v` `-q` `-r` `-n` `-N` `-S SUF` `-1`..`-9` `--fast` `--best` | as in GNU gzip. gz refuses to overwrite without `-f`, refuses to write compressed data to a terminal, stores the name and mtime in the header (`-n` leaves them out), copies the file's mode and mtime to the output, reads several members, checks CRC-32 and ISIZE, warns (exit 2) about trailing garbage |
| `-p N` | threads, as pigz (default: all cores). Decompression is one stream, so the extra threads only check the CRC-32 |
| `-b KiB` | with `-p` above 1, split the input into independent blocks of this size (default 4096) and write each as a gzip member. `-b 0` or `-p 1` writes one member |
| `--format gzip\|zlib\|raw` | gzip (default); zlib files use `.zz`, raw deflate `.deflate` unless `-S` says otherwise |
| `--max-output N` | stop with exit status 1 and write nothing if the decompressed data would pass N bytes (`K`, `M`, `G`) |
| `--level N` | 0 (store) to 10 |

Exit status is gzip's: 0 ok, 1 error, 2 warning. `tests/run.sh` checks 181 behaviors against GNU gzip and python's zlib, and `tests/fuzz.py` runs
differential fuzzing against GNU gzip (1500 mutated files: the same verdict on every one, no crash).

## Speed

AMD EPYC (Zen 3), 4 cores pinned, a machine shared with other jobs (load average 10 to 13 during the run), best of 5 runs (decompression) or 2 (compression).
Compared with GNU gzip 1.13, pigz 2.8 and libdeflate 1.27's gzip, built from source by `bench/build-refs.sh`. Every number is in
[bench/RESULTS.md](bench/RESULTS.md) and reproduced by [bench/](bench/README.md); the method is written down there.

![Decompression speed on five corpora](docs/img/decompress.svg)

**Decompression, one thread** (wall seconds, input is `gzip -6` output; lower is better):

| corpus | gzip | pigz -p 1 | libdeflate | **gz -p 1** | gz vs gzip | gz vs libdeflate |
|---|---:|---:|---:|---:|---:|---:|
| Silesia, 212 MB | 1.433 | 0.908 | 0.638 | **0.642** | 2.23x | 0.99x |
| enwik8, 100 MB | 0.795 | 0.573 | 0.402 | **0.335** | 2.37x | 1.20x |
| Rattle source tar, 59 MB | 0.339 | 0.213 | 0.166 | **0.168** | 2.01x | 0.99x |
| GitHub JSON, 26 MB | 0.133 | 0.072 | 0.053 | **0.066** | 2.03x | 0.81x |
| nginx log, 7 MB | 0.030 | 0.014 | 0.015 | **0.017** | 1.76x | 0.91x |

**Honest reading:** gz decompresses about 2.1x faster than GNU gzip and 1.2x faster than pigz, and ties libdeflate (geometric mean 0.97x): faster on enwik8,
equal on Silesia and the source tar, **slower than libdeflate on the JSON file (by 19%) and on the 7 MB log (by 9%)** on this CPU. Anthropic's authors
tuned the decoder on a Zen 5 machine; on this Zen 3 we do not see a lead over libdeflate on whole files. Multi-thread: `gz -p 4` is as fast as `gz -p 1` (only the CRC is parallel);
`pigz -d -p 4` was slower than `pigz -d -p 1` in this run (2.9 s on Silesia), probably thread contention on the shared machine, so we do not compare against it.

**Compression, one thread** (MB/s of input, and ratio = original / compressed):

| | gzip -6 | pigz -p 1 -6 | libdeflate -6 | **gz -p 1 -6** |
|---|---:|---:|---:|---:|
| Silesia | 18.8 MB/s, 3.106 | 19.2, 3.106 | 50.9, 3.140 | **67.6, 3.174** |
| enwik8 | 14.1, 2.738 | 14.7, 2.735 | 42.8, 2.733 | **60.3, 2.755** |

![Compression speed against ratio on Silesia, all levels](docs/img/compress-silesia.svg)

Across the five corpora at level 6, gz is 2.7x faster than gzip (1.6x to 4.3x) with 0.8% smaller output, and 1.3x faster than libdeflate (1.0x to 1.4x) with the same
size (0.3% larger on average, 5% larger on the nginx log). At level 9, gz's output is 3% smaller than gzip's at 2.3x the speed, and 2% smaller than libdeflate -9 at 1.1x its speed (slower than libdeflate -9 on the JSON file: 0.76x).
**At level 1, libdeflate's output is 4.5% smaller than gz's** while gz is 1.3x faster (more on Silesia, 1.8x): compare points on the plot, not level numbers.
Only `libdeflate -12` (5 MB/s on Silesia) compresses further than gz -9.
With `-p 4`, gz at level 6 is 1.9x faster than `pigz -p 4` with 1% smaller output.

**Memory:** gz reads the whole input and holds the whole output: decompressing 212 MB takes 268 MB of RSS where GNU gzip takes 11 MB (libdeflate's gzip also takes 268 MB).
There is no streaming mode yet (see [limits](#limits)).

## What is proved, and what is not

gz does not reimplement deflate. It runs the crates of Anthropic's [verified zlib example](https://github.com/anthropics/rattle/tree/main/rattle/examples/zlib)
(commit `3237c1496`, Apache-2.0, vendored in `vendor/rattle-zlib` with its notices), which prove, for every input:

- **Decoding:** `inflate` returns exactly what the reference decoder (about 500 lines that follow RFC 1951) returns, rejects what the reference rejects, and never panics or loops.
- **Encoding:** `deflate` writes a stream that the reference decodes back to the input.
- **The whole executable** (including gz's own Rust-dialect code) has no undefined behavior in Rattle's model of x86-64 Linux: the build is `--proved`, and fails if any proof fails.

Not proved: the gzip header parser, the CRC-32, the trailer checks, multi-member handling, threading, the command line, file handling. Those are tested (`tests/`), not verified;
a bug there can still accept a corrupt file or crash. The specification matches RFC 1951 only by Anthropic's tests against zlib and ours. Rattle is a research preview that is
"not security audited": `--max-output` is a guard against gzip bombs, not a sandbox. Read [docs/PROOF.md](docs/PROOF.md) before relying on the word "proved".

## Limits

- **Linux x86-64 only.** Rattle has no other target, and no process spawning or TLS.
- **Whole files in memory.** Input and output are held in RAM (compressing with `-p N` peaks at about the input plus the output plus the working set). Files larger than memory need gzip or pigz for now.
- **`-p` above 1 writes several gzip members** (independent 4 MiB blocks), like BGZF-style files: every gzip reads them, `gz -l` and `gzip -l` list the last one's size (as they do for any multi-member file),
  and the output is a little larger than a single stream (under 0.1% on Silesia and enwik8 at level 6). `-p 1` writes one member.
- **Not implemented:** reading `.Z`, pack and old LZH members, `--rsyncable`, `GZIP` environment variable, hard-link checks, ACLs and xattrs, streaming, preset dictionaries (zlib format).
- The AVX-512 assembly variant of the example is not used (a build with it only runs on AVX-512 machines); gz uses the portable one.

## Build from source

```sh
scripts/fetch-toolchain.sh          # once: 1.3 GB, verifies two independent builds of the Rattle compiler (docs/TOOLCHAIN.md)
scripts/build.sh                    # bin/gz, every proof checked: about 3 to 6 minutes on 4 threads
tests/run.sh                        # 181 checks against GNU gzip and python's zlib
GZ_UNPROVED=1 scripts/build.sh      # development build without the proof check (about 6x faster)
```

The compiler is an unofficial prebuilt one (Anthropic ships source only); [docs/TOOLCHAIN.md](docs/TOOLCHAIN.md) explains how it was checked against a second independent build.
`scripts/build_crates.py` drives the compiler's steps crate by crate, as Rattle's Bazel rules do, so Bazel, a C compiler and a Rust toolchain are not needed.

---

# unpack: safe unpacking of tar, tar.gz, tar.xz and zip, with an xz decoder written in Rattle

![unpack refuses zip slip, symlink escapes and bombs; its xz decoder is byte-identical to xz and 7-Zip](docs/img/unpack-hero.png)

**`unpack` is a single static binary that extracts tar, tar.gz, tar.xz and zip archives and refuses what makes archives dangerous:** paths that escape the target directory
(zip slip, absolute paths, `..`), symbolic and hard links that point outside or write through an earlier link, device files, setuid bits, duplicate names, and decompression, size,
entry-count and overlapping-file bombs. It prints what it refused and why (`--json`), and it contains a from-scratch **xz/LZMA2 decoder** (`unpack xz -d`, also `unxz` and `xzcat`),
byte-identical to liblzma on the 80 official test files of the xz project and on Silesia and the Linux kernel tarball.

Why it exists: in 2024 a backdoor (CVE-2024-3094) was hidden in xz Utils inside build scripts and binary test files that the build turned into machine code. `unpack` is written in
[Rattle](https://github.com/anthropics/rattle), which has no build scripts, no macros that run code and no `include_bytes`, so that hiding place does not exist here; there is no C, no assembler and no generated source in the repository,
and the compiler proves the whole program free of undefined behavior in its model of x86-64 Linux (that is **memory safety, not correctness**: the xz format itself is tested, not proved; [docs/PROOF-UNPACK.md](docs/PROOF-UNPACK.md)).

## Install and use

> Install with the `install.sh` command above (`GZ_TOOLS=unpack` for only `unpack`), then `unpack archive.tar.xz -C out/`.

```console
$ unpack release.tar.xz -C out/            # tar.xz, tar.gz, tar and zip are detected from the content
$ unpack check upload.zip --json           # decode everything, write nothing, report what would be refused
$ unpack evil.tar -C out/ --strict         # stop at the first refused entry
$ unpack xz -dc linux.tar.xz | tar -t      # the xz decoder alone: xz -d / unxz / xzcat flags -d -c -k -f -t -l -T -M
$ unpack xz -6 -c big.log > big.log.xz     # and a basic LZMA2 encoder, presets 0 to 6 (larger and slower than liblzma, see Limits)
```

`unpack ARCHIVE -C DIR` exits 0 when every entry was extracted, **3 when some were refused (the rest are extracted)**, 1 on an error or a limit, 2 on a usage error. The report:

```console
$ unpack check zipslip.tar --json; echo $?
{
  "archive": "zipslip.tar", "format": "tar", "mode": "check", "status": "refused",
  "entries": 2, "extracted": 1, "refused": 1, "neutralised": 0, "bytes_written": 2, "bytes_read": 10240, "seconds": 0.009,
  "limits": {"max_entries": 1000000, "max_total": 17179869184, "max_file": 17179869184, "max_ratio": 1000},
  "abort": null, "error": null,
  "records": [
    {"name": "../evil.txt", "type": "file", "action": "refused", "reason": "path-traversal", "detail": "../evil.txt"}
  ]
}
3
```

Every reason code, and what is and is not covered, is in [docs/POLICY.md](docs/POLICY.md). Defaults: 1,000,000 entries, 16 GiB in all, 16 GiB per file, a 1000:1 output-to-input ratio (judged after 64 MiB), 1 GiB of xz dictionary memory; each has an option.
`install.sh` installs `unpack` and `unxz`/`xzcat` links in `~/.local/bin` along with `gz` (`GZ_TOOLS=unpack` for only this tool; never an `xz` link unless you set `GZ_XZ_LINK=1`, because only part of xz is implemented).

## Hostile archives: what `unpack` and GNU tar do

`tests/make_evil.py` builds 42 archives from scratch (zip slip, symlink chains, hard links to `/etc/passwd`, devices, setuid, duplicates, bombs, overlapping zip entries, corrupt and truncated files).
`tests/unpack_evil.py` runs `unpack` on each in a sandbox and checks the exit code, the reason code, and that **nothing was written outside the target** (file names, symlink targets, absolute paths, special bits).
Result: **42 of 42 as expected.** The same files given to GNU tar 1.35 (`tar -xf`, default options) are in the last column: GNU tar refuses `..` and strips a leading `/`, but it keeps symbolic links that point outside the
target (as designed) and extracts everything else it is given; it has no size, ratio or entry limits (the bomb rows were not run against it). The full table, regenerated by the script:

| Archive | Attack | What `unpack` reported | Result | GNU tar 1.35 `tar -xf` on the same file |
|---|---|---|---|---|
| ordinary tar with a relative symlink and a hard link | none (control) | `-` (extracted) | pass | no escape |
| tar entry ../evil.txt | path traversal (zip slip) | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| zip entry ../../evil.txt | path traversal (zip slip) | `path-traversal` (refused, rest extracted) | pass | n/a |
| zip entry ..\..\evil.txt (Windows separators) | path traversal | `path-traversal` (refused, rest extracted) | pass | n/a |
| tar entry /tmp/unpack-evil-absolute.txt | absolute path | `absolute-path` (refused, rest extracted) | pass | no escape |
| pax header path=../pax-evil.txt | path traversal hidden in a pax record | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| symlink a -> ../ then file a/evil.txt | write through a symlink | `symlink-escape` (refused, rest extracted) | pass | extracted a symlink that points outside: out/a -> ../ |
| chain: x/up -> .. and y/out -> ../x/up/.. (lexically inside, really outside) | symlink resolution trick | `symlink-escape` (refused, rest extracted) | pass | extracted a symlink that points outside: out/y/out -> ../x/up/.. |
| hard links to /etc/passwd | hard link to a file outside | `hardlink-target` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| character and block devices and a fifo | device files | `special-file` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| setuid, setgid and sticky bits | privilege bits | `setgid-stripped, setuid-stripped, sticky-stripped` (extracted) | pass | no escape |
| the same name twice | duplicate names | `duplicate` (refused, rest extracted) | pass | no escape |
| 1 GiB of zeros in a .tar.xz (about 150 KB) | decompression bomb (xz) | `ratio-limit` (extraction stopped) | pass | not run (would write 1 GiB or 30000 files) |
| 1 GiB of zeros in a .tar.gz (about 1 MB) | decompression bomb (gzip) | `ratio-limit` (extraction stopped) | pass | not run (would write 1 GiB or 30000 files) |
| 30000 empty files with --max-entries 1000 | entry-count bomb | `too-many-entries` (extraction stopped) | pass | extracts all 30000 |
| 300 MiB of zeros in one zip entry | zip bomb (single entry) | `ratio-limit` (refused, rest extracted) | pass | n/a |
| two entries that share one local header and data | overlapping entries (zip bomb technique) | `overlapping-entries` (extraction stopped) | pass | n/a |
| entry with the encryption flag | encrypted entry | `encrypted` (refused, rest extracted) | pass | n/a |

(All 42 rows: [docs/evil-table.md](docs/evil-table.md).)

## xz decoding: speed and memory

**Decoding:** Silesia tar, `xz -6`, one block (212 MB out)

| tool | wall s | output MB/s | peak RSS MiB | vs `xz -T1` | same output |
|---|---:|---:|---:|---:|:-:|
| xz -T1 -d (liblzma 5.8.1) | 2.73 | 78 | 18 | 1.00x | yes |
| 7zz -mmt1 (7-Zip 25.01) | 2.69 | 79 | 18 | 0.98x | yes |
| unpack xz -T1 -d | 4.41 | 48 | 18 | 1.62x | yes |

**Decoding:** Silesia tar, `xz -6 -T4 --block-size=4MiB`, 50 blocks (212 MB out)

| tool | wall s | output MB/s | peak RSS MiB | vs `xz -T1` | same output |
|---|---:|---:|---:|---:|:-:|
| xz -T1 -d (liblzma 5.8.1) | 2.76 | 77 | 18 | 1.00x | yes |
| 7zz -mmt1 (7-Zip 25.01) | 2.56 | 83 | 18 | 0.93x | yes |
| unpack xz -T1 -d | 4.30 | 49 | 18 | 1.56x | yes |
| xz -T4 -d | 0.82 | 257 | 58 | 0.30x | yes |
| 7zz -mmt4 | 0.81 | 260 | 30 | 0.30x | yes |
| unpack xz -T4 -d | 1.27 | 167 | 63 | 0.46x | yes |

**Decoding:** Linux 6.12.123 tarball from kernel.org, 62 blocks (1.56 GB out)

| tool | wall s | output MB/s | peak RSS MiB | vs `xz -T1` | same output |
|---|---:|---:|---:|---:|:-:|
| xz -T1 -d (liblzma 5.8.1) | 7.91 | 197 | 18 | 1.00x | yes |
| 7zz -mmt1 (7-Zip 25.01) | 9.63 | 162 | 19 | 1.22x | yes |
| unpack xz -T1 -d | 14.08 | 111 | 19 | 1.78x | yes |
| xz -T4 -d | 2.40 | 650 | 246 | 0.30x | yes |
| 7zz -mmt4 | 2.63 | 593 | 118 | 0.33x | yes |
| unpack xz -T4 -d | 3.87 | 403 | 204 | 0.49x | yes |

**Honest reading.** `unpack xz -d` is **byte-identical** to liblzma and 7-Zip on every file, and takes **1.6x as long as `xz -T1` on one thread** on Silesia (1.8x on the kernel tarball): it is not faster than the C decoders and does not claim to be.
The limit we had set for this project was 3x; it was not reached. With threads, files written by `xz -T` (many blocks, like the kernel.org tarballs) decode 3.4x and 3.6x faster with `-T4` than with `-T1`, which is still 1.5x and 1.6x slower than `xz -T4` and 1.6x and 1.5x slower than `7zz -mmt4`.
A single-block file decodes on one core whatever the tool. Memory: one thread uses the same ~18 MiB as xz (the dictionary of a preset 6 file); `-T4` holds up to six decoded blocks in flight.
The machine was shared with other jobs while this ran (load average 3.4 on 8 CPUs, measured with `nice`), so absolute numbers are noisy; read the ratios. An earlier run at load 7.6 gave the same decode ratios.

## Extracting the Linux kernel tarball

`unpack linux-6.12.123.tar.xz -C DIR` writes 92,509 entries (1.49 GB) in **9.7 s with 4 decoder threads, against 17.0 s for `tar -xJf` with `xz -T4`** (1.76x faster), and in 15.3 s on one decoder thread against 15.6 s for `tar` with `xz -T1` (about the same) (best of 4; peak RSS 240 and 34 MiB against 241 and 19). Decoding and applying the policy without writing anything takes 4.4 s, so on this machine creating the files dominates; `unpack` overlaps decoding and writing on two threads. The `tar` rows are noisy (here `tar` with `xz -T1` beat `xz -T4`; an earlier run at higher load gave 15.6 s against unpack's 12.6 s). `diff -r` finds the two extracted trees identical. `bsdtar` was not available here, so it is not compared.

## What is proved, and what is not

`unpack` is built with `--proved`: the compiler's verdict covers the **whole executable, every parser included (LZMA2, xz, DEFLATE, tar, zip, the extractor)**, as free of undefined behavior in Rattle's model of x86-64 Linux. That is a memory-safety result with no handwritten contracts.
It is **not** a proof that the decoders decode correctly (the `gz` tool above is where a functional proof lives), not a proof of the extraction policy, and a panic (an index or overflow check) still aborts the process.
Correctness is tested: the 80 official files, round trips against `xz` for every check type, preset, filter and block layout we generate, 205 checks in `tests/unpack.sh`, and mutation fuzzing (5,783 runs of the proved binary on mutated archives, and 17,548 more with another seed on the previous proved build: no crash, no hang).
Rattle is a research preview, "not security audited": do not treat `unpack` as a sandbox. [docs/PROOF-UNPACK.md](docs/PROOF-UNPACK.md).

## Limits

- Linux x86-64 only (a Rattle limit). Extraction needs a POSIX file system; names must be valid UTF-8; no case-folding protection on case-insensitive file systems.
- tar: ustar, pax, GNU long names and links. Not supported: sparse files (refused), multi-volume, bzip2/zstd/lzip layers (use `unpack xz` or `gz` first). zip: stored and deflate, zip64, data descriptors; no encryption, no bzip2/lzma/zstd methods, no multi-disk archives.
- xz: all of `.xz` (every check we can verify: none, CRC32, CRC64, SHA-256; other check types decode with a warning), LZMA2, `.lzma`, delta and the x86, ARM, ARM Thumb, ARM64, PowerPC, SPARC and IA-64 filters. **Not supported: the RISC-V filter**, `--robot`, `-lv`, `--files`.
- tar.gz and zip use `unpack`'s own streaming DEFLATE decoder (memory-safe like the rest, tested against gzip and zlib), not the verified one that `gz` runs.
- The compressor is basic: greedy parsing with one step of lazy matching, presets 0 to 6 (-7 to -9 act as -6), one pass over the whole input held in memory. On the first 40 MB of Silesia, `unpack xz -6` is 12% larger than `xz -6` (ratio 3.08 against 3.46) and 1.2x faster; `-3` is 4% larger and 1.5x faster; `-0` is 1% larger. Real `xz -d` restores every output. It is a working encoder, not a competitor: liblzma's optimal parsing wins on ratio.
- `-T` decoding reads blocks from the file (not from a pipe); a pipe or a single-block file decodes on one thread.
- Not designed for adversaries who can race the extraction in the same directory; see POLICY.md.

## Build from source

```sh
scripts/fetch-toolchain.sh            # once, shared with gz
scripts/build-unpack.sh               # bin/unpack with every proof checked (a minute or two: it does not depend on gz's crates)
tests/unpack.sh                       # xz round trips, the official files, hostile archives, fuzzing (needs xz, tar, gzip, git, python3)
GZ_UNPROVED=1 scripts/build-unpack.sh # development build without the proofs
```

## Zstandard: `unpack zstd -d`, `.tar.zst` and `gz --format zstd`

The same toolkit decodes Zstandard (RFC 8878), written in Rattle with no C: `unpack zstd -d FILE.zst` (also as `zstd`, `unzstd`, `zstdcat`; `-d -c -k -f -t -l -D --long --memory --max-output`),
`unpack ARCHIVE.tar.zst -C DIR` with the same extraction policy as for tar, tar.gz, tar.xz and zip, and `gz --format zstd -d`. It is byte-identical to libzstd 1.5.7 on Silesia, enwik8 and a Linux source tar compressed at every level we tried
(1 to 19, `--long`, `--ultra -22`), on the zstd project's golden files, dictionaries and a differential fuzzer, and takes 1.45x the time of the C `zstd -d` on average (single thread; 1.82x at worst).
The window size and the output size are limited before memory is spent. Proved: no undefined behavior in Rattle's model; not proved: that it matches the RFC (tested instead). Details, numbers and limits: [docs/ZSTD.md](docs/ZSTD.md).

## Credit and license

The deflate and inflate engines, the formal specification and the proofs are the work of the authors of Anthropic's Rattle zlib example (Apache-2.0), who build on
lean-zip, libdeflate, zlib, zstd, fdeflate and others: see [NOTICE.md](NOTICE.md). gz adds the gzip container, the CLI, the build driver and the benchmark.
Our code is MIT ([LICENSE](LICENSE)); the vendored crates keep their Apache-2.0 license and notices. `unpack` follows public format descriptions and copies no code: see the last section of [NOTICE.md](NOTICE.md).
Issues and ideas: use the templates; [CONTRIBUTING.md](CONTRIBUTING.md).

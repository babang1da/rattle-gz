# Launch kit (drafts, nothing here has been posted)

Every number below is from `bench/RESULTS.md` (best of 5 or 2 runs, AMD EPYC Zen 3, 4 pinned cores, shared machine). Re-check them after any rebuild.

## Before posting

1. Create `babang1da/rattle-gz`, push, and let CI go green (`ci.yml` builds with every proof checked: about 6 minutes plus a 1.3 GB toolchain download on a cache miss).
2. Publish a release `v0.1.0`; `release.yml` builds the proved binary and attaches `gz-linux-x86_64`, its `.sha256` and its `.build-log`. Then run `install.sh` on a clean Linux box.
3. Put the description and topics below into the repository settings; upload `docs/img/social.png` (1280x640) as the social preview.
4. Replace the advisory link in `.github/ISSUE_TEMPLATE/config.yml` if the repository name differs; enable private vulnerability reporting.
5. Re-run `bench/` on a quiet machine if you can, and update the README and this file together.

## Suggested GitHub description (291 characters)

```
gzip/pigz-compatible CLI on Anthropic's formally verified deflate (Rattle). Decoder proved against a formal spec, 2.1x faster than GNU gzip, ties libdeflate. Compression 2.7x faster than gzip at -6, multithreaded, zlib/raw, --max-output vs gzip bombs. One 0.5 MB static binary, Linux x86-64.
```

## 20 topics

`gzip` `pigz` `gunzip` `deflate` `compression` `decompression` `zlib` `libdeflate` `formal-verification` `rattle` `rattle-lang` `cli` `command-line-tool`
`multithreading` `performance` `benchmark` `static-binary` `memory-safety` `linux` `gzip-bomb`

## X (post, with `docs/img/hero.png`)

```
gz: a gzip you can point at a spec.

Drop-in for gzip/pigz, built on Anthropic's formally verified deflate (Rattle's zlib example):
- decompress 2.1x faster than GNU gzip (1.8-2.4x on 5 corpora), ties libdeflate
- -6 compression 2.7x faster than gzip, 0.8% smaller
- -p N threads, zlib/raw, --max-output for gzip bombs
- one 0.5 MB static binary

Deflate is proved against a 500-line spec; the gzip framing is only tested. Details + honest benchmark (libdeflate wins 2 of 5 files):
github.com/babang1da/rattle-gz
```

Follow-up replies (one each): the speed chart (`docs/img/decompress.svg`), the compression speed-against-ratio plot, and `docs/PROOF.md` ("what proved does and does not mean").

## Show HN

**Title:** Show HN: gz, a gzip-compatible CLI on a formally verified deflate decoder (Rattle)

**Text:**

```
gz is a gzip/pigz replacement that runs the verified zlib example from Anthropic's Rattle research language
(https://github.com/anthropics/rattle, rattle/examples/zlib) behind a normal CLI: -d -c -k -f -t -l -r -S -1..-9, stdin/stdout,
multi-member files, CRC-32 and size checks, names and mtimes, refusing to overwrite without -f. It adds -p N (threads, like pigz),
zlib and raw deflate (--format), and --max-output to stop gzip bombs.

What is proved: the inflate and deflate stages against a ~500-line reference decoder that follows RFC 1951 (functional correctness, and no
panics or non-termination), and the whole executable against undefined behavior in Rattle's model of x86-64 Linux. What is not: the gzip
header, the CRC-32, threading and the CLI. Those are plain code, tested against GNU gzip (181 checks) and fuzzed differentially (no
disagreement on 1500 mutated files). docs/PROOF.md says exactly what the build checks and what you have to trust (an unofficial prebuilt
compiler, checked against a second independent build; Rattle itself is a research preview that is not security audited).

Numbers (Zen 3, 4 pinned cores, shared machine, best of 5; every number is reproducible from bench/):
- decompression, 5 corpora: 2.1x faster than GNU gzip (1.8-2.4x). Against libdeflate it is a tie on Silesia and the source tree, 20% faster on enwik8,
  and slower on a 26 MB JSON file (-19%) and a 7 MB log (-9%).
- compression -6, one thread: 2.7x faster than gzip with 0.8% smaller output, 1.3x faster than libdeflate -6 at the same size. At -1, libdeflate's output is 4.5% smaller.
- -p 4 vs pigz -p 4 at -6: 1.9x faster, 1% smaller.
Limits: Linux x86-64 only, whole input and output in memory (no streaming yet), -p>1 writes several gzip members.

The decoder and encoder are Anthropic's, vendored with their notices; I wrote the gzip layer, the CLI, a build driver that runs the compiler's
steps without Bazel, and the benchmark. Happy to hear where the benchmark is unfair.
```

## Reddit

Pick one subreddit per day; read each one's self-promotion rules first, and put the repository link in the body, not only in a comment.

**r/commandline** (and r/linux if the mods allow it): title `gz: a gzip/pigz-compatible CLI, 2x faster than gzip, built on a formally verified deflate decoder`

```
I built a drop-in gzip/pigz replacement around the verified zlib example from Anthropic's Rattle language. Same flags and files as gzip (-d -c -k -f -t -l -r -S -1..-9,
multi-member, CRC checks), plus -p N, zlib/raw formats, and --max-output to cap decompressed size for untrusted files. One static 0.5 MB binary, Linux x86-64.

Benchmarks on 5 corpora (Silesia, enwik8, source tree, JSON, nginx log): decompression 1.8-2.4x faster than GNU gzip, on par with libdeflate (faster on one file, slower on two);
level 6 compression 2.7x faster than gzip with slightly smaller output. Everything is reproducible from bench/ in the repo, and the README says what is *not* proved.

Repo: github.com/babang1da/rattle-gz
```

**r/programming** or **r/compsci** (angle: what a proof of a decompressor does and does not give you): title `What "formally verified decompressor" covers in practice: a gzip CLI built on Anthropic's proved deflate`

```
The deflate decoder in gz is proved equal to a 500-line reference spec; the CRC, the gzip header and the CLI around it are not. This repo is a worked example of drawing that line
honestly (docs/PROOF.md), with a build that fails when a proof fails, a mutation check that shows it fails, and a differential fuzzer against GNU gzip for the part that is only tested.
The speed numbers are on the same page: 2x GNU gzip, tie with libdeflate on whole files.
```

**r/rust**: not a Rust project (Rattle's Rust dialect is only the syntax of the CLI part); skip unless a mod welcomes it.

## Claims you can make, and the ones you cannot

| Can say | Cannot say |
|---|---|
| The deflate decoder gz runs is proved against a formal spec of RFC 1951 | gz is "formally verified" or "bug free" (the gzip layer is not) |
| The executable is proved free of undefined behavior (Rattle's model) | gz is secure against malicious files (Rattle is not security audited; `--max-output` is a guard, not a sandbox) |
| 2.1x faster than GNU gzip at decompression (5 corpora, Zen 3) | faster than libdeflate (a tie, slower on 2 of 5 files) or "1.5x libdeflate" (not reproduced on Zen 3) |
| 2.7x faster than gzip -6 with smaller output; 1.9x faster than pigz -p 4 | better ratio than libdeflate at every level (it wins at -1) |
| Drop-in for the common gzip flags | a full gzip clone (see Limits in the README) |

---

# unpack launch kit (drafts, nothing here has been posted)

`unpack` lives in this repository next to `gz`. The owner decides whether to publish it as part of `babang1da/rattle-gz` or as its own repository (for example `babang1da/rattle-unpack`: then move
`src/unpack_main.rs`, `src/{xz,inflate,tar,zip,unpack}/`, `src/cli_xz.rs`, `tests/*unpack*`, `tests/make_evil.py`, `tests/xz_official.sh`, `bench/xz_*`, `bench/*unpack*`, `docs/POLICY.md`, `docs/PROOF-UNPACK.md`, `install.sh` and
the `build_crates.py` entry, and rename `GZ_*` variables). Every number below is in `bench/XZ-RESULTS.md` (re-run `bench/xz_bench.py` on a quiet machine first: the recorded run shared 8 CPUs with other jobs) or `docs/evil-table.md`.

## Before posting

1. CI (`ci.yml`) builds `unpack` with every proof checked and runs `tests/unpack.sh`; let it go green. The release workflow attaches `unpack-linux-x86_64`, `.sha256` and `.build-log`; then run `install.sh` on a clean box.
2. Upload `docs/img/unpack-social.png` (1280x640) as the social preview if `unpack` has its own repository; `docs/img/unpack-hero.png` is the README image and the X image.
3. Re-check the claims table at the end of this section against the final README.
4. Do not claim that `unpack` is faster than xz or 7-Zip (it is 1.6x slower on one thread) or that it is a sandbox.

## Suggested GitHub description (318 characters)

```
Safe unpacker for tar, tar.gz, tar.xz and zip: refuses zip slip, symlink and hardlink tricks, devices, setuid, bombs, with a JSON report. Includes an xz/LZMA2 decoder (byte-identical to xz and 7-Zip). Written in Rattle: no build scripts or macros, memory safety proved by the compiler. One static binary, Linux x86-64.
```

## 20 topics

`unpack` `extract` `tar` `zip` `xz` `lzma` `lzma2` `archive` `zip-slip` `path-traversal` `decompression-bomb` `supply-chain-security` `memory-safety` `rattle` `rattle-lang` `cli` `command-line-tool` `static-binary` `security` `linux`

## X (post, with `docs/img/unpack-hero.png`)

```
In 2024 a backdoor hid in xz's build scripts and binary test files (CVE-2024-3094).

unpack: one static binary that extracts tar, tar.gz, tar.xz and zip, written in Rattle: no build scripts, no macros, no include_bytes, no C.

- refuses zip slip, symlink/hardlink tricks, devices, setuid, bombs; --json says what and why
- own xz/LZMA2 decoder, byte-identical to xz and 7-Zip on 80 official test files + Silesia + the kernel tarball
- compiler-proved memory safety (not correctness: the xz format is tested, not proved)

Honest: 1.6x slower than liblzma on one thread. 42 hostile archives in tests/.
github.com/babang1da/rattle-gz
```

Replies, one each: the table `docs/evil-table.md` (GNU tar keeps outward symlinks, `unpack` refuses them), the decode table from `bench/XZ-RESULTS.md`, `docs/PROOF-UNPACK.md` ("what proved does and does not cover").

## Show HN

**Title:** Show HN: unpack, a tar/zip/xz extractor in Rattle that refuses zip slip, symlink tricks and bombs

**Text:**

```
unpack extracts tar, tar.gz, tar.xz and zip into a directory and refuses what makes archives dangerous: paths that leave the directory (.., absolute, drive letters), symlinks that point outside or are
written through later, hard links to files outside, devices, setuid bits (stripped), duplicate names, and bombs (output/input ratio, total size, entry count, overlapping zip entries). `unpack check x --json`
decodes everything, writes nothing, and reports each refusal with a reason code. It also has `unpack xz -d` (unxz/xzcat flags, -T for multi-block files), a from-scratch xz/LZMA2 decoder.

Why Rattle (Anthropic's research language, https://github.com/anthropics/rattle): the 2024 xz backdoor lived in build scripts and binary test files. Rattle has no build scripts, no macros that run code and no
include_bytes, there is no C in the repo, and the compiler's --proved build checks the whole program for undefined behavior in its x86-64 Linux model. That is memory safety, not correctness: the xz decoder is tested
(80/80 official test files give the same bytes and verdict as xz 5.8.1, round trips, 5,800 fuzz runs without a crash), not proved. Rattle is "not security audited" and the compiler I used is an unofficial prebuilt one
checked against a second independent build (docs/TOOLCHAIN.md); this is a better bet than C for hostile input, not a sandbox.

Numbers (8 shared CPUs, so noisy; every number reproducible from bench/): xz decode is 1.6x slower than liblzma on one thread (Silesia 4.4 s vs 2.7 s; kernel tarball 14.1 s vs 7.9 s) and 1.5-1.6x slower with -T4; output is
byte-identical to xz and 7-Zip. Extracting linux-6.12.123.tar.xz (92,509 files) takes 9.7 s against 17.0 s for GNU tar with xz -T4 (15.3 s vs 15.6 s with one decoder thread), same tree. 42 hostile archives built from scratch: all handled, nothing written outside the target;
GNU tar 1.35 refuses `..` too but keeps symlinks that point outside. Limits: Linux x86-64, no RISC-V filter, no encryption, DEFLATE for tar.gz and zip is my own decoder (gz has the verified one), and the compressor
(xz -0..-6) is basic: 12% larger than xz -6.
```

## Reddit

**r/netsec** or **r/linux** (read the self-promotion rules first): `unpack: tar/zip/xz extraction that refuses zip slip, symlink chains and bombs, written in a language with no build scripts (a response to the xz backdoor)`

```
After CVE-2024-3094 I wanted an extractor where the place that backdoor hid (build scripts, macros, binary test blobs compiled in) does not exist. unpack is written in Rattle (Anthropic's research language: no build
scripts, no macros that run code, no include_bytes) and the compiler proves the executable free of undefined behavior. It extracts tar/tar.gz/tar.xz/zip and refuses path traversal, absolute paths, symlink and
hard-link escapes (including chains the lexical check misses), devices, setuid, duplicates and bombs; `unpack check x --json` lists every refusal with a reason code. 42 hostile archives are built from scratch by
tests/make_evil.py, and the table shows what GNU tar does with the same files. Honest limits: memory safety is proved, correctness is only tested; the xz decoder is 1.6x slower than liblzma; Rattle is not security audited.
```

**r/commandline**: title `unpack: one static binary for tar, tar.gz, tar.xz and zip, with --json reports and limits against bombs`; same body, lead with usage (`unpack a.tar.xz -C out/`, `unpack check a.zip --json`, exit status 3).

## Claims you can make, and the ones you cannot

| Can say | Cannot say |
|---|---|
| Refuses 42 hostile and odd archives built from scratch, nothing written outside the target | "secure", "safe against all archives", a sandbox (races and the compiler are out of scope; Rattle is not security audited) |
| Memory safety of the whole executable is proved by the Rattle compiler's verdict | the xz or DEFLATE decoders are proved correct (they are tested); the policy is proved |
| xz output byte-identical to xz 5.8.1 and 7-Zip 25.01 on 80 official files, Silesia and the kernel tarball | faster than xz or 7-Zip (it is 1.6x slower, on one thread and with `-T4`) |
| Extracts the kernel tarball in 9.7 s vs 17.0 s for GNU tar with xz -T4, 15.3 s vs 15.6 s single-threaded (same tree; noisy shared machine) | faster than bsdtar (not measured: bsdtar was not available) |
| No build scripts, no macros, no `include_bytes`, no C in the repository | that this makes a backdoor impossible (the compiler and its prebuilt binary are trusted: docs/TOOLCHAIN.md) |
| An LZMA2 encoder for presets 0 to 6 that real `xz -d` accepts | a competitive compressor (12% larger than `xz -6`) |

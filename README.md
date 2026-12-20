# gz: a gzip and pigz alternative with a formally verified deflate decoder, 2x faster than gzip

![gz decompresses Silesia 2.2x faster than GNU gzip, on par with libdeflate, and compresses faster than all three at the same ratio](docs/img/hero.png)

[![CI](https://github.com/babang1da/rattle-gz/actions/workflows/ci.yml/badge.svg)](https://github.com/babang1da/rattle-gz/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/babang1da/rattle-gz)](https://github.com/babang1da/rattle-gz/releases/latest)
[![Written in Rattle](https://img.shields.io/badge/written%20in-Rattle-orange)](https://github.com/anthropics/rattle)
[![Deflate proved](https://img.shields.io/badge/deflate-proved%20against%20a%20spec-brightgreen)](docs/PROOF.md)

**gz is a drop-in replacement for `gzip` and `pigz`** (same flags, same `.gz` files, multi-member files, CRC-32 and size checks, `gunzip` and `zcat` names)
that runs the **formally verified deflate decoder and encoder from Anthropic's [Rattle](https://github.com/anthropics/rattle) zlib example**.
On our test machine, decompression is **2.1x faster than GNU gzip** (1.8x to 2.4x on five corpora) and about as fast as libdeflate;
compression at level 6 is **2.7x faster than gzip with 0.8% smaller output**, and `-p 4` is 1.9x faster than `pigz -p 4`.
One static 0.5 MB Linux x86-64 binary, no dependencies. It adds the zlib and raw deflate formats, multithreaded compression, and `--max-output` to stop gzip bombs.

What "proved" means here, in one sentence: **the deflate stage of decompression (and of compression) is proved against a 500-line formal specification
of RFC 1951, and the whole executable is proved free of undefined behavior in Rattle's model of x86-64 Linux; the gzip header, CRC-32 and command line are
ordinary tested code.** Details and limits: [docs/PROOF.md](docs/PROOF.md).

## Install

> Install gz with `curl -fsSL https://raw.githubusercontent.com/babang1da/rattle-gz/main/install.sh | sh`, then use `gz -k FILE` and `gz -d FILE.gz`.

`install.sh` downloads the release binary, verifies its SHA-256, and installs `gz` plus `gunzip` and `zcat` links into `~/.local/bin`
(`GZ_BIN_DIR=...` to change, `GZ_NO_LINKS=1` for no links). Linux x86-64 only: that is a limit of the Rattle compiler (use Docker or WSL elsewhere).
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

## Credit and license

The deflate and inflate engines, the formal specification and the proofs are the work of the authors of Anthropic's Rattle zlib example (Apache-2.0), who build on
lean-zip, libdeflate, zlib, zstd, fdeflate and others: see [NOTICE.md](NOTICE.md). gz adds the gzip container, the CLI, the build driver and the benchmark.
Our code is MIT ([LICENSE](LICENSE)); the vendored crates keep their Apache-2.0 license and notices.
Issues and ideas: use the templates; [CONTRIBUTING.md](CONTRIBUTING.md).
